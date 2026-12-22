//! 투자 서한 화면: 서고, 원문과 번역을 나란히 읽는 화면, 문단 메모와 소감, 내 메모 모음,
//! 서한 가져오기. 서한과 메모는 `crate::letters`가 읽고 저장한다.

use crate::{
    app::{Atlas, Page},
    domain::Kind,
    letters::{self, Block, Collection, Hit, Index, Letter, Note, NoteKind, Parsed, Progress},
    library::view::job,
    page_kit, theme,
};
use eframe::egui::{
    self, epaint::Galley, pos2, text::LayoutJob, vec2, Align, Color32, FontId, Layout, Rect,
    RichText, Sense, Stroke, TextFormat,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// Below this width the two languages stack instead of standing side by side.
const SIDE_BY_SIDE: f32 = 860.;
/// From this width the list of years stands at the left of the reader.
const YEAR_RAIL: f32 = 1080.;
/// Room at the right of each piece for its bookmark and memo marks.
const GUTTER: f32 = 30.;
/// Between the original and the translation.
const BETWEEN: f32 = 28.;
/// Pieces this far outside the visible part are only measured, not drawn.
const OVERSCAN: f32 = 600.;
/// Height guessed for a piece not yet drawn.
const GUESS: f32 = 90.;
/// File types the import takes.
const EXTENSIONS: [&str; 7] = ["html", "htm", "txt", "md", "markdown", "pdf", "json"];

/// The letters and their search indexes, read once.
pub(crate) struct Shelf {
    pub collections: Vec<Collection>,
    indexes: Vec<Index>,
}

impl Shelf {
    fn collection(&self, id: &str) -> Option<&Collection> {
        self.collections.iter().find(|c| c.id == id)
    }

    fn place(&self, collection: &str, letter: &str) -> Option<(&Collection, &Letter)> {
        let c = self.collection(collection)?;
        Some((c, c.letter(letter)?.1))
    }

    /// Pieces holding every word, in `scope` or in every collection.
    fn search(&self, query: &str, scope: Option<&str>, limit: usize) -> (Vec<Hit>, usize) {
        let mut hits = vec![];
        let mut total = 0;
        for (index, c) in self.indexes.iter().zip(&self.collections) {
            if scope.is_some_and(|id| id != c.id) {
                continue;
            }
            let (found, all) = index.search(c, query, limit.saturating_sub(hits.len()));
            hits.extend(found);
            total += all;
        }
        (hits, total)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Both,
    Original,
    Translation,
}

#[derive(Clone, Debug, PartialEq)]
struct Open {
    collection: String,
    letter: String,
}

/// A memo being written under its paragraph, or the reflection of a letter.
struct Edit {
    note: Note,
    text: String,
    /// Frames left to keep the box in view after it opens; the first also
    /// puts the cursor in it.
    focus: u8,
}

/// What a search found, kept until the words change.
struct Search {
    query: String,
    scope: Option<String>,
    hits: Vec<Hit>,
    total: usize,
}

#[derive(Default)]
struct Import {
    files: Vec<Parsed>,
    reading: usize,
    errors: Vec<String>,
    /// An imported collection to add to, instead of a new one.
    existing: Option<String>,
    title: String,
    author: String,
    busy: bool,
    failed: Option<String>,
}

/// Heights of the pieces of the letter on screen, for drawing only what shows.
#[derive(Default)]
struct Heights {
    key: String,
    header: f32,
    blocks: Vec<f32>,
}

#[derive(Default)]
pub(crate) struct State {
    shelf: Option<Arc<Shelf>>,
    loading: Cell<bool>,
    failed: Option<String>,
    notes: Vec<Note>,
    progress: Progress,
    progress_changed: Option<Instant>,
    open: Option<Open>,
    /// A collection just imported, opened once the shelf is read again.
    pending_open: Option<String>,
    mode: Mode,
    query: String,
    search: Option<Search>,
    palette: RefCell<Option<(String, Vec<Hit>)>>,
    hover: Option<(usize, Option<usize>)>,
    /// The piece and sentence a context menu was opened on.
    menu: Option<(usize, Option<usize>)>,
    heights: Heights,
    scroll_to: Option<(usize, u8)>,
    flash: Option<(usize, Instant)>,
    top: usize,
    edit: Option<Edit>,
    reflection: Option<Edit>,
    import: Option<Import>,
    undo: Option<Note>,
    removed: Option<(String, String)>,
    filter: usize,
    filter_collection: Option<String>,
    notes_query: String,
}

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

fn button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    crate::md_board::button(ui, label)
}

/// A stored time as a reader sees it: date and minute.
fn when(stamp: &str) -> String {
    crate::domain::local_time(stamp)
}

fn save_shortcut(ui: &egui::Ui) -> bool {
    ui.input_mut(|i| {
        i.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::S,
        ))
    })
}

// ---------------------------------------------------------------------------
// Loading and saving

/// Reads the bundled and imported letters, the notes and where reading
/// stopped, once.
fn load(a: &Atlas, s: &State) {
    if s.shelf.is_some() || s.loading.get() || s.failed.is_some() {
        return;
    }
    s.loading.set(true);
    job(
        a,
        |db| Ok(read_shelf(&db.conn).map_err(|e| format!("{e:#}"))),
        |a, read| {
            a.letters.loading.set(false);
            match read {
                Ok((shelf, notes, progress)) => {
                    a.letters.shelf = Some(Arc::new(shelf));
                    a.letters.notes = notes;
                    a.letters.progress = progress;
                    a.letters.failed = None;
                    a.letters.palette.replace(None);
                    a.letters.search = None;
                }
                Err(e) => a.letters.failed = Some(e),
            }
        },
    );
}

fn read_shelf(conn: &rusqlite::Connection) -> anyhow::Result<(Shelf, Vec<Note>, Progress)> {
    let mut collections = vec![letters::builtin()?];
    collections.extend(letters::imported(conn)?);
    let indexes = collections.iter().map(Index::new).collect();
    Ok((
        Shelf {
            collections,
            indexes,
        },
        letters::notes(conn)?,
        letters::progress(conn)?,
    ))
}

/// Reads the shelf again after an import or a removal. Notes and the
/// reading place in memory stay: the worker saves them in order.
fn reload(a: &mut Atlas) {
    a.letters.shelf = None;
    a.letters.loading.set(true);
    job(
        a,
        |db| {
            let mut collections = vec![letters::builtin()?];
            collections.extend(letters::imported(&db.conn)?);
            let indexes = collections.iter().map(Index::new).collect();
            Ok(Shelf {
                collections,
                indexes,
            })
        },
        |a, shelf| {
            a.letters.loading.set(false);
            a.letters.shelf = Some(Arc::new(shelf));
            a.letters.palette.replace(None);
            a.letters.search = None;
        },
    );
}

fn save_note(a: &Atlas, note: Note) {
    job(a, move |db| letters::save_note(&db.conn, &note), |_, ()| {});
}

fn remove_note(a: &Atlas, id: String, deleted: bool) {
    job(
        a,
        move |db| letters::set_note_deleted(&db.conn, &id, deleted),
        |_, ()| {},
    );
}

/// Keeps `note` with `text` in the list and in storage; an empty memo or
/// reflection is removed instead.
fn keep(a: &Atlas, s: &mut State, mut note: Note, text: &str) {
    let text = text.trim_end();
    let known = s.notes.iter().position(|n| n.id == note.id);
    if text.trim().is_empty() {
        if let Some(i) = known {
            let gone = s.notes.remove(i);
            remove_note(a, gone.id, true);
        }
        return;
    }
    if known.is_some_and(|i| s.notes[i].body == text) {
        return;
    }
    note.body = text.to_owned();
    note.updated = crate::domain::now();
    match known {
        Some(i) => s.notes[i] = note.clone(),
        None => s.notes.push(note.clone()),
    }
    save_note(a, note);
}

fn save_progress(a: &Atlas, s: &mut State) {
    if s.progress_changed.take().is_none() {
        return;
    }
    let progress = s.progress.clone();
    job(
        a,
        move |db| letters::save_progress(&db.conn, &progress),
        |_, ()| {},
    );
}

fn finish_edit(a: &Atlas, s: &mut State) {
    if let Some(edit) = s.edit.take() {
        keep(a, s, edit.note, &edit.text);
    }
}

fn finish_reflection(a: &Atlas, s: &mut State) {
    if let Some(edit) = s.reflection.take() {
        keep(a, s, edit.note, &edit.text);
    }
}

/// Saves what is waiting: the reading place and a memo or reflection being
/// written. Called when leaving the screen and when the program closes.
pub(crate) fn flush(a: &mut Atlas) {
    let mut s = std::mem::take(&mut a.letters);
    finish_edit(a, &mut s);
    finish_reflection(a, &mut s);
    save_progress(a, &mut s);
    a.letters = s;
}

/// The sidebar's 투자 서한 clicked on this screen goes back to the shelf.
pub(crate) fn to_shelf(a: &mut Atlas) {
    flush(a);
    a.letters.open = None;
    a.letters.search = None;
    a.letters.query.clear();
}

/// The shelf with nothing open, for each UI check.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reset(a: &mut Atlas) {
    to_shelf(a);
    let s = &mut a.letters;
    s.mode = Mode::Both;
    s.progress = Progress::default();
    s.import = None;
    s.undo = None;
    s.removed = None;
    s.filter = 0;
    s.filter_collection = None;
    s.notes_query.clear();
}

/// Opens a letter at a piece, from Ctrl+K or the notes list.
pub(crate) fn open_at(a: &mut Atlas, collection: String, letter: String, block: Option<usize>) {
    if a.prefs.page != Page::Letters {
        a.navigate(Page::Letters);
    }
    let mut s = std::mem::take(&mut a.letters);
    open_letter(a, &mut s, collection, letter, block);
    a.letters = s;
}

fn open_letter(a: &Atlas, s: &mut State, collection: String, letter: String, block: Option<usize>) {
    finish_edit(a, s);
    finish_reflection(a, s);
    save_progress(a, s);
    s.hover = None;
    s.menu = None;
    s.top = block.unwrap_or(0);
    let place = s.progress.places.entry(collection.clone()).or_default();
    place.letter = letter.clone();
    place.block = block.unwrap_or(0);
    s.progress_changed = Some(Instant::now());
    s.scroll_to = Some((block.unwrap_or(0), 4));
    s.flash = block.map(|b| (b, Instant::now()));
    s.open = Some(Open { collection, letter });
}

// ---------------------------------------------------------------------------
// Things done after drawing, with the whole program at hand

enum After {
    Journal { title: String, body: String },
    Copy(String),
    Open(String, String, Option<usize>),
}

/// A journal entry that quotes a letter: the original, its translation,
/// where it is from, then what the reader wrote.
pub(crate) fn journal_body(
    collection: &Collection,
    letter: &Letter,
    original: &str,
    translation: &str,
    memo: &str,
) -> String {
    let mut body = String::new();
    for part in [original, translation] {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if !body.is_empty() {
            body.push_str(">\n");
        }
        for line in part.lines() {
            body.push_str("> ");
            body.push_str(line);
            body.push('\n');
        }
    }
    let by = if collection.author.trim().is_empty() {
        String::new()
    } else {
        format!("{}, ", collection.author.trim())
    };
    body.push_str(&format!(
        "\n— {by}{} · {}\n",
        collection.title,
        letter.label(false)
    ));
    if !memo.trim().is_empty() {
        body.push('\n');
        body.push_str(memo.trim());
        body.push('\n');
    }
    body
}

fn journal_title(collection: &Collection, letter: &Letter) -> String {
    format!("{} · {}에서", collection.title, letter.label(false))
}

fn run_after(a: &mut Atlas, after: Vec<After>, ctx: &egui::Context) {
    for act in after {
        match act {
            After::Journal { title, body } => {
                a.navigate(Page::Documents(Kind::Journal));
                a.new_document_for(Kind::Journal, None);
                if let Some(doc) = a.editor.as_mut() {
                    doc.title = title;
                    doc.body = body;
                }
                a.dirty = true;
                a.edited_at = Instant::now();
                a.status = a
                    .t("투자 일기에 인용을 담았습니다", "Quoted in the journal")
                    .into();
            }
            After::Copy(text) => {
                ctx.copy_text(text);
                a.status = a.t("복사했습니다", "Copied").into();
            }
            After::Open(collection, letter, block) => open_at(a, collection, letter, block),
        }
    }
}

// ---------------------------------------------------------------------------
// 서한 읽기

/// 서한 읽기: the shelf, or the letter being read.
pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut s = std::mem::take(&mut a.letters);
    load(a, &s);
    take_drops(a, &mut s, ui);
    if s.progress_changed
        .is_some_and(|at| at.elapsed() > Duration::from_millis(1500))
    {
        save_progress(a, &mut s);
    }
    if let (Some(shelf), Some(id)) = (s.shelf.clone(), s.pending_open.clone()) {
        s.pending_open = None;
        if let Some(first) = shelf.collection(&id).and_then(|c| c.letters.first()) {
            open_letter(a, &mut s, id, first.id.clone(), None);
        }
    }
    let mut after = vec![];
    let open = s.open.clone().filter(|o| {
        s.shelf
            .as_ref()
            .is_some_and(|shelf| shelf.collection(&o.collection).is_some())
    });
    match (s.shelf.clone(), open) {
        (Some(shelf), Some(open)) => reader(a, &mut s, &shelf, &open, ui, &mut after),
        (shelf, _) => {
            if shelf.is_some() {
                s.open = None;
            }
            shelf_page(a, &mut s, shelf.as_deref(), ui)
        }
    }
    import_window(a, &mut s, ui.ctx());
    a.letters = s;
    run_after(a, after, ui.ctx());
}

/// Files dropped on the screen open the import with them.
fn take_drops(a: &Atlas, s: &mut State, ui: &egui::Ui) {
    let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect()
    });
    if !dropped.is_empty() {
        read_files(a, s, dropped);
    }
}

fn read_files(a: &Atlas, s: &mut State, paths: Vec<PathBuf>) {
    let import = s.import.get_or_insert_with(Import::default);
    for path in paths {
        import.reading += 1;
        job(
            a,
            move |_| Ok(letters::read_file(&path).map_err(|e| format!("{e:#}"))),
            |a, read| {
                let import = a.letters.import.get_or_insert_with(Import::default);
                import.reading = import.reading.saturating_sub(1);
                match read {
                    Ok(parsed) => {
                        if import.title.trim().is_empty() {
                            import.title = parsed.title.clone();
                        }
                        import.files.push(parsed);
                    }
                    Err(e) => import.errors.push(e),
                }
            },
        );
    }
}

fn shelf_page(a: &mut Atlas, s: &mut State, shelf: Option<&Shelf>, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    let mut pick = false;
    page_kit::header(
        ui,
        t(en, "투자 서한", "Investment letters"),
        t(en, "서한 읽기", "Read letters"),
        t(
            en,
            "주주 서한을 원문과 번역으로 나란히 읽고, 문단마다 느낀 점을 적어 둡니다.",
            "Read shareholder letters beside their translation and note what you think, paragraph by paragraph.",
        ),
        |ui| {
            pick = theme::new_record(ui, t(en, "＋ 서한 가져오기", "＋ Import letters"), true)
                .clicked();
        },
    );
    if pick {
        s.import.get_or_insert_with(Import::default);
    }
    ui.add_space(page_kit::GAP);
    if let Some((id, title)) = s.removed.clone() {
        let text = if en {
            format!("Removed “{title}”. Its notes stay.")
        } else {
            format!("“{title}” 묶음을 지웠습니다. 메모는 남아 있습니다.")
        };
        match page_kit::banner_with(
            ui,
            &text,
            ui.visuals().warn_fg_color,
            &[t(en, "닫기", "Dismiss"), t(en, "되돌리기", "Undo")],
        ) {
            Some(0) => s.removed = None,
            Some(_) => {
                s.removed = None;
                job(
                    a,
                    move |db| letters::set_collection_deleted(&db.conn, &id, false),
                    |a, ()| reload(a),
                );
            }
            None => {}
        }
        ui.add_space(8.);
    }
    let Some(shelf) = shelf else {
        match s.failed.clone() {
            Some(e) => {
                page_kit::empty(
                    ui,
                    t(en, "서한을 읽지 못했습니다", "Could not read the letters"),
                    &e,
                );
                ui.add_space(8.);
                if button(ui, t(en, "다시 시도", "Try again")).clicked() {
                    s.failed = None;
                    load(a, s);
                }
            }
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t(en, "서한을 펼치는 중…", "Opening the letters…"));
                });
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
        }
        return;
    };
    let output = egui::ScrollArea::vertical()
        .id_salt("letters-shelf")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            search_field(
                s,
                t(en, "모든 서한에서 찾기 (원문·번역)", "Find in every letter"),
                ui.available_width().min(460.),
                ui,
            );
            search_results(a, s, shelf, None, ui);
            ui.add_space(page_kit::GAP);
            let width = ui.available_width();
            let across = if width >= 980. { 2 } else { 1 };
            let card = (width - page_kit::GAP * (across - 1) as f32) / across as f32;
            for row in shelf.collections.chunks(across) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = page_kit::GAP;
                    for collection in row {
                        ui.allocate_ui_with_layout(
                            vec2(card, 0.),
                            Layout::top_down(Align::Min),
                            |ui| collection_card(a, s, collection, ui),
                        );
                    }
                });
                ui.add_space(page_kit::GAP);
            }
        });
    page_kit::settle_scroll(ui.ctx(), &output);
}

fn collection_card(a: &Atlas, s: &mut State, c: &Collection, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    let place = s.progress.places.get(&c.id).cloned().unwrap_or_default();
    let read = c
        .letters
        .iter()
        .filter(|l| place.read.contains(&l.id))
        .count();
    let memos = s.notes.iter().filter(|n| n.collection == c.id).count();
    let started = c.letter(&place.letter).is_some();
    let letter = resume(c, &place);
    let block = started.then_some(place.block);
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(20, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
                let colors = theme::kind_colors(Kind::Journal, ui.visuals().dark_mode);
                page_kit::letter_tile(ui, tile, &c.title, colors);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    let title = page_kit::link_title(
                        ui,
                        &c.title,
                        19.,
                        t(en, "이어 읽기", "Continue reading"),
                        &c.title,
                    );
                    if title.clicked() {
                        open_letter(a, s, c.id.clone(), letter.clone(), block);
                    }
                    let mut line = vec![];
                    if !c.author.is_empty() {
                        line.push(c.author.clone());
                    }
                    line.push(c.years());
                    line.push(if en {
                        format!("{} letters", c.letters.len())
                    } else {
                        format!("{}통", c.letters.len())
                    });
                    if c.translated() {
                        line.push(t(en, "원문 · 번역", "Original · translation").into());
                    }
                    page_kit::meta(ui, &line.join(" · "));
                });
            });
            if !c.note.is_empty() {
                ui.add_space(6.);
                ui.add(
                    egui::Label::new(RichText::new(&c.note).color(ui.visuals().weak_text_color()))
                        .wrap(),
                );
            }
            ui.add_space(10.);
            let share = if c.letters.is_empty() {
                0.
            } else {
                read as f32 / c.letters.len() as f32
            };
            ui.add(
                egui::ProgressBar::new(share)
                    .desired_height(6.)
                    .desired_width(ui.available_width()),
            );
            ui.add_space(4.);
            page_kit::meta(
                ui,
                &if en {
                    format!("{read} of {} read · {memos} notes", c.letters.len())
                } else {
                    format!("{read}/{}통 읽음 · 메모 {memos}개", c.letters.len())
                },
            );
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let label = match c.letter(&letter) {
                    Some((_, l)) if started => {
                        if en {
                            format!("Continue · {}", l.label(true))
                        } else {
                            format!("이어 읽기 · {}", l.label(false))
                        }
                    }
                    _ => t(en, "처음부터 읽기", "Start reading").into(),
                };
                if theme::primary(ui, &label).clicked() {
                    open_letter(a, s, c.id.clone(), letter.clone(), block);
                }
                if let Some(last) = c.letters.last().filter(|_| c.letters.len() > 1) {
                    let label = if en {
                        format!("Latest · {}", last.label(true))
                    } else {
                        format!("최근 · {}", last.label(false))
                    };
                    if button(ui, &label).clicked() {
                        open_letter(a, s, c.id.clone(), last.id.clone(), None);
                    }
                }
                if !c.builtin {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::deletion::button(ui, en, false).clicked() {
                            let id = c.id.clone();
                            s.removed = Some((c.id.clone(), c.title.clone()));
                            job(
                                a,
                                move |db| letters::set_collection_deleted(&db.conn, &id, true),
                                |a, ()| reload(a),
                            );
                        }
                    });
                }
            });
        });
}

/// The letter to open a collection at: where reading stopped, else the first.
fn resume(c: &Collection, place: &letters::Place) -> String {
    c.letter(&place.letter)
        .map(|(_, l)| l.id.clone())
        .or_else(|| c.letters.first().map(|l| l.id.clone()))
        .unwrap_or_default()
}

fn search_field(s: &mut State, hint: &str, width: f32, ui: &mut egui::Ui) {
    let field = ui.add(
        theme::field(&mut s.query)
            .hint_text(hint)
            .desired_width(width),
    );
    crate::ui_audit::mark(ui, &field, "letters-search", "text_field");
    if field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        s.query.clear();
    }
}

/// What the search field found, in a panel with the pieces to open.
/// `scope` keeps the search inside one collection.
fn search_results(a: &Atlas, s: &mut State, shelf: &Shelf, scope: Option<&str>, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    let query = s.query.trim().to_owned();
    if query.is_empty() {
        s.search = None;
        return;
    }
    let stale = s
        .search
        .as_ref()
        .is_none_or(|old| old.query != query || old.scope.as_deref() != scope);
    if stale {
        let (hits, total) = shelf.search(&query, scope, 200);
        s.search = Some(Search {
            query,
            scope: scope.map(str::to_owned),
            hits,
            total,
        });
    }
    let Some(search) = s.search.as_ref() else {
        return;
    };
    let mut chosen = None;
    let mut close = false;
    ui.add_space(6.);
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline(
                    if en {
                        format!("Found in {} places", search.total)
                    } else {
                        format!("{}곳에서 찾음", search.total)
                    },
                    15.,
                ));
                if search.total > search.hits.len() {
                    page_kit::meta(
                        ui,
                        &if en {
                            format!("first {} shown", search.hits.len())
                        } else {
                            format!("앞의 {}곳만 보입니다", search.hits.len())
                        },
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = button(ui, t(en, "검색 닫기", "Close search")).clicked();
                });
            });
            if search.hits.is_empty() {
                page_kit::meta(ui, t(en, "찾는 말이 없습니다.", "Nothing found."));
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt(("letters-hits", scope))
                .max_height(240.)
                .show(ui, |ui| {
                    for (i, hit) in search.hits.iter().enumerate() {
                        let Some((c, l)) = shelf.place(&hit.collection, &hit.letter) else {
                            continue;
                        };
                        let place = if scope.is_some() {
                            l.label(en)
                        } else {
                            format!("{} · {}", c.title, l.label(en))
                        };
                        let rect = page_kit::row(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.;
                                ui.label(RichText::new(&place).strong().size(13.));
                                ui.add(egui::Label::new(&hit.snippet).wrap());
                            })
                            .response
                            .rect
                        });
                        ui.add_space(4.);
                        let response =
                            ui.interact(rect, ui.id().with(("letters-hit", i)), Sense::click());
                        crate::ui_audit::mark_scrolled(ui, &response, &place, "button");
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            chosen = Some(hit.clone());
                        }
                    }
                });
        });
    if close {
        s.query.clear();
        s.search = None;
    }
    if let Some(hit) = chosen {
        open_letter(a, s, hit.collection, hit.letter, Some(hit.block));
    }
}

// ---------------------------------------------------------------------------
// The reader

/// What the drawing of one letter needs to know, made once a frame.
struct View<'a> {
    collection: &'a Collection,
    letter: &'a Letter,
    mode: Mode,
    side_by_side: bool,
    reading: page_kit::Reading,
    en: bool,
    notes: Vec<&'a Note>,
    hover: Option<(usize, Option<usize>)>,
    flash: Option<usize>,
}

impl View<'_> {
    fn on(&self, kind: NoteKind, block: usize) -> impl Iterator<Item = &&Note> {
        self.notes
            .iter()
            .filter(move |n| n.kind == kind && n.block == Some(block))
    }
}

fn reader(
    a: &mut Atlas,
    s: &mut State,
    shelf: &Shelf,
    open: &Open,
    ui: &mut egui::Ui,
    after: &mut Vec<After>,
) {
    let en = a.prefs.english;
    let Some(collection) = shelf.collection(&open.collection) else {
        return;
    };
    let Some((index, letter)) = collection
        .letter(&open.letter)
        .or_else(|| collection.letters.first().map(|l| (0, l)))
    else {
        s.open = None;
        return;
    };
    if !collection.translated() {
        s.mode = Mode::Original;
    }
    let rail = ui.available_width() >= YEAR_RAIL;
    let mut go: Option<String> = None;
    let mut full = false;
    bar(a, s, collection, index, rail, ui, &mut go, &mut full);
    if full {
        if crate::report_fullscreen::active(a) {
            crate::report_fullscreen::exit(a, ui.ctx());
        } else {
            crate::report_fullscreen::enter(a, ui.ctx());
        }
    }
    search_results(a, s, shelf, Some(&collection.id), ui);
    if let Some(note) = s.undo.clone() {
        ui.add_space(6.);
        let text = if en {
            format!("Removed a {}.", note.kind.label(true).to_lowercase())
        } else {
            format!("{}를 지웠습니다.", note.kind.label(false))
        };
        match page_kit::banner_with(
            ui,
            &text,
            ui.visuals().warn_fg_color,
            &[t(en, "닫기", "Dismiss"), t(en, "되돌리기", "Undo")],
        ) {
            Some(0) => s.undo = None,
            Some(_) => {
                s.undo = None;
                remove_note(a, note.id.clone(), false);
                s.notes.push(note);
            }
            None => {}
        }
    }
    ui.add_space(8.);
    let notes = std::mem::take(&mut s.notes);
    let flash = s
        .flash
        .filter(|(_, at)| at.elapsed() < Duration::from_millis(2400))
        .map(|(b, _)| b);
    if flash.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(120));
    }
    let mut acts = vec![];
    ui.horizontal_top(|ui| {
        if rail {
            ui.allocate_ui_with_layout(
                vec2(148., ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| year_rail(s, collection, &notes, &letter.id, en, ui, &mut go),
            );
            ui.add_space(8.);
        }
        let room = ui.available_width();
        let view = View {
            collection,
            letter,
            mode: s.mode,
            side_by_side: s.mode == Mode::Both && room >= SIDE_BY_SIDE,
            reading: page_kit::Reading::of(&a.prefs.layout),
            en,
            notes: notes
                .iter()
                .filter(|n| n.collection == collection.id && n.letter == letter.id)
                .collect(),
            hover: s.hover,
            flash,
        };
        ui.allocate_ui_with_layout(
            vec2(room, ui.available_height()),
            Layout::top_down(Align::Min),
            |ui| text(s, &view, ui, &mut acts),
        );
    });
    s.notes = notes;
    for act in acts {
        act_on(a, s, collection, letter, act, after);
    }
    if let Some(id) = go {
        open_letter(a, s, collection.id.clone(), id, None);
    }
}

/// The reader's top: the bar every post screen has (‹ 서고, the
/// neighbouring years, the year and how to show the two languages, the
/// reading tools at the right end), then the collection's name and the
/// search. `full` is set when full screen is asked.
#[allow(clippy::too_many_arguments)]
fn bar(
    a: &Atlas,
    s: &mut State,
    c: &Collection,
    index: usize,
    rail: bool,
    ui: &mut egui::Ui,
    go: &mut Option<String>,
    full: &mut bool,
) {
    use crate::reading_tools::{Action, Bar};
    let en = a.prefs.english;
    crate::reading_tools::card(ui, |ui| {
        let mut bar = Bar::new("letters");
        bar.back = Some((
            t(en, "‹ 서고", "‹ Shelf"),
            t(en, "서고로 돌아가기 · Esc", "Back to the shelf · Esc"),
        ));
        bar.fullscreen = crate::report_fullscreen::active(a);
        bar.actions = vec![
            Action::new(t(en, "‹ 이전 해", "‹ Previous")).enabled(index > 0),
            Action::new(t(en, "다음 해 ›", "Next ›")).enabled(index + 1 < c.letters.len()),
        ];
        let mut target = (&mut *s, &mut *go);
        let picked = crate::reading_tools::bar(
            ui,
            &mut target,
            bar,
            |(_, go), ui| {
                if !rail {
                    egui::ComboBox::from_id_salt("letters-year")
                        .selected_text(c.letters[index].label(en))
                        .height(420.)
                        .show_ui(ui, |ui| {
                            for l in &c.letters {
                                if ui
                                    .selectable_label(l.id == c.letters[index].id, l.label(en))
                                    .clicked()
                                {
                                    **go = Some(l.id.clone());
                                }
                            }
                        });
                }
            },
            |_, _| {},
        );
        *full = picked.fullscreen;
        match picked.action {
            Some(0) if index > 0 => *go = Some(c.letters[index - 1].id.clone()),
            Some(1) if index + 1 < c.letters.len() => *go = Some(c.letters[index + 1].id.clone()),
            _ => {}
        }
        if picked.back {
            finish_edit(a, s);
            finish_reflection(a, s);
            save_progress(a, s);
            s.open = None;
            s.query.clear();
            s.search = None;
            return;
        }
        // The collection, how it reads and the search share their own line
        // under the bar, which keeps the bar to the moves every post has.
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // The tallest part of the line; without it the search, laid
                // out first, was centred in a shorter row.
                let line = egui::vec2(ui.available_width(), 38.);
                let layout = Layout::right_to_left(Align::Center);
                ui.allocate_ui_with_layout(line, layout, |ui| {
                    search_field(
                        s,
                        t(en, "이 묶음에서 찾기", "Find in this collection"),
                        220.,
                        ui,
                    );
                    if c.translated() {
                        let modes = [
                            t(en, "나란히", "Side by side"),
                            t(en, "원문만", "Original"),
                            t(en, "번역만", "Translation"),
                        ];
                        // Laid out left to right in the width it took last frame, so the
                        // modes keep their order in this right-to-left row.
                        let id = ui.id().with("letters-mode-width");
                        let width = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(240.);
                        let shown = ui.allocate_ui_with_layout(
                            egui::vec2(width, 38.),
                            Layout::left_to_right(Align::Center),
                            |ui| page_kit::segmented(ui, &modes, s.mode as usize),
                        );
                        let used = shown.response.rect.width();
                        if (used - width).abs() > 0.5 {
                            ui.ctx().data_mut(|d| d.insert_temp(id, used));
                            ui.ctx().request_repaint();
                        }
                        if let Some(pick) = shown.inner {
                            s.mode = [Mode::Both, Mode::Original, Mode::Translation][pick];
                            s.scroll_to = Some((s.top, 4));
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(theme::headline(&c.title, 17.)).truncate());
                    });
                });
            });
    });
}

/// Whether a letter is open, so full screen stays while it is.
pub(crate) fn reading(a: &Atlas) -> bool {
    a.letters.open.is_some()
}

fn year_rail(
    s: &State,
    c: &Collection,
    notes: &[Note],
    current: &str,
    en: bool,
    ui: &mut egui::Ui,
    go: &mut Option<String>,
) {
    let place = s.progress.places.get(&c.id);
    let noted: HashSet<&str> = notes
        .iter()
        .filter(|n| n.collection == c.id)
        .map(|n| n.letter.as_str())
        .collect();
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(6, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(("letters-years", &c.id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    for l in &c.letters {
                        let on = l.id == current;
                        let read = place.is_some_and(|p| p.read.contains(&l.id));
                        let label = if c.builtin || l.title.trim().is_empty() {
                            l.year.to_string()
                        } else {
                            l.label(en)
                        };
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
                        let visuals = ui.visuals();
                        if on || response.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                6.,
                                if on {
                                    theme::tint(visuals.window_fill, visuals.hyperlink_color, 0.16)
                                } else {
                                    visuals.faint_bg_color
                                },
                            );
                        }
                        let ink = if on {
                            visuals.strong_text_color()
                        } else {
                            visuals.text_color()
                        };
                        theme::single_line(
                            ui,
                            Rect::from_min_max(rect.min + vec2(10., 6.), rect.max - vec2(34., 0.)),
                            &label,
                            if on {
                                theme::title_font(14.)
                            } else {
                                FontId::proportional(14.)
                            },
                            ink,
                        );
                        if noted.contains(l.id.as_str()) {
                            ui.painter().circle_filled(
                                pos2(rect.right() - 26., rect.center().y),
                                3.,
                                visuals.hyperlink_color,
                            );
                        }
                        if read {
                            ui.painter().text(
                                pos2(rect.right() - 11., rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                "✓",
                                FontId::proportional(12.),
                                visuals.weak_text_color(),
                            );
                        }
                        crate::ui_audit::mark_scrolled(ui, &response, &label, "button");
                        if on && s.scroll_to.is_some() {
                            ui.scroll_to_rect(rect, Some(Align::Center));
                        }
                        let response = if read {
                            response.on_hover_text(t(en, "다 읽음", "Read"))
                        } else {
                            response
                        };
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && !on
                        {
                            *go = Some(l.id.clone());
                        }
                    }
                });
        });
}

/// Something the reader asked for on a piece.
enum Act {
    Memo(usize),
    EditMemo(String),
    StoreMemo,
    CloseMemo,
    Underline(usize, Option<usize>),
    Bookmark(usize),
    Journal(usize, Option<usize>),
    Copy(String),
    DeleteNote(String),
    Read(bool),
    StoreReflection,
    JournalReflection,
    Top(usize),
}

fn act_on(a: &Atlas, s: &mut State, c: &Collection, l: &Letter, act: Act, after: &mut Vec<After>) {
    match act {
        Act::Memo(block) => {
            finish_edit(a, s);
            let mut note = Note::new(NoteKind::Memo, &c.id, &l.id, Some(block), None);
            note.quote = quote(l, block, None);
            s.edit = Some(Edit {
                note,
                text: String::new(),
                focus: 3,
            });
        }
        Act::EditMemo(id) => {
            if s.edit.as_ref().is_some_and(|e| e.note.id == id) {
                return;
            }
            finish_edit(a, s);
            if let Some(note) = s.notes.iter().find(|n| n.id == id).cloned() {
                s.edit = Some(Edit {
                    text: note.body.clone(),
                    note,
                    focus: 3,
                });
            }
        }
        Act::StoreMemo => {
            if let Some(edit) = s.edit.as_ref() {
                let (note, text) = (edit.note.clone(), edit.text.clone());
                keep(a, s, note, &text);
            }
        }
        Act::CloseMemo => finish_edit(a, s),
        Act::Underline(block, sentence) => {
            let found = s.notes.iter().position(|n| {
                n.kind == NoteKind::Underline
                    && n.collection == c.id
                    && n.letter == l.id
                    && n.block == Some(block)
                    && n.sentence == sentence
            });
            match found {
                Some(i) => {
                    let gone = s.notes.remove(i);
                    remove_note(a, gone.id, true);
                }
                None => {
                    let mut note =
                        Note::new(NoteKind::Underline, &c.id, &l.id, Some(block), sentence);
                    note.quote = quote(l, block, sentence);
                    s.notes.push(note.clone());
                    save_note(a, note);
                }
            }
        }
        Act::Bookmark(block) => {
            let found = s.notes.iter().position(|n| {
                n.kind == NoteKind::Bookmark
                    && n.collection == c.id
                    && n.letter == l.id
                    && n.block == Some(block)
            });
            match found {
                Some(i) => {
                    let gone = s.notes.remove(i);
                    remove_note(a, gone.id, true);
                }
                None => {
                    let mut note = Note::new(NoteKind::Bookmark, &c.id, &l.id, Some(block), None);
                    note.quote = quote(l, block, None);
                    s.notes.push(note.clone());
                    save_note(a, note);
                }
            }
        }
        Act::Journal(block, sentence) => {
            finish_edit(a, s);
            let memo = s
                .notes
                .iter()
                .filter(|n| {
                    n.kind == NoteKind::Memo
                        && n.collection == c.id
                        && n.letter == l.id
                        && n.block == Some(block)
                })
                .map(|n| n.body.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            let (original, translation) = sides(l, block, sentence);
            after.push(After::Journal {
                title: journal_title(c, l),
                body: journal_body(c, l, &original, &translation, &memo),
            });
        }
        Act::JournalReflection => {
            let text = s
                .reflection
                .as_ref()
                .map(|e| e.text.clone())
                .unwrap_or_default();
            finish_reflection(a, s);
            let mut body = format!("— {} · {}\n\n", c.title, l.label(false));
            body.push_str(text.trim());
            body.push('\n');
            after.push(After::Journal {
                title: journal_title(c, l),
                body,
            });
        }
        Act::Copy(text) => after.push(After::Copy(text)),
        Act::DeleteNote(id) => {
            if s.edit.as_ref().is_some_and(|e| e.note.id == id) {
                s.edit = None;
            }
            if let Some(i) = s.notes.iter().position(|n| n.id == id) {
                let gone = s.notes.remove(i);
                s.undo = Some(gone.clone());
                remove_note(a, gone.id, true);
            }
        }
        Act::Read(read) => {
            let place = s.progress.places.entry(c.id.clone()).or_default();
            place.read.retain(|id| id != &l.id);
            if read {
                place.read.push(l.id.clone());
            }
            s.progress_changed = Some(Instant::now());
        }
        Act::StoreReflection => {
            if let Some(edit) = s.reflection.as_ref() {
                let (note, text) = (edit.note.clone(), edit.text.clone());
                keep(a, s, note, &text);
            }
        }
        Act::Top(block) => {
            if block != s.top {
                s.top = block;
                let place = s.progress.places.entry(c.id.clone()).or_default();
                place.letter = l.id.clone();
                place.block = block;
                s.progress_changed = Some(Instant::now());
            }
        }
    }
}

/// The original and translation of a piece, or of one sentence of it.
fn sides(l: &Letter, block: usize, sentence: Option<usize>) -> (String, String) {
    let Some(piece) = l.blocks.get(block) else {
        return Default::default();
    };
    match (piece, sentence) {
        (Block::Para { en, ko }, Some(i)) if paired(en, ko) => (
            en.get(i).cloned().unwrap_or_default(),
            ko.get(i).cloned().unwrap_or_default(),
        ),
        _ => (piece.original(), piece.translation()),
    }
}

/// Whether the sentences of the two sides answer one another one by one.
fn paired(en: &[String], ko: &[String]) -> bool {
    en.len() == ko.len() && en.len() > 1
}

/// What a note keeps of the words it was made on.
fn quote(l: &Letter, block: usize, sentence: Option<usize>) -> String {
    let (original, translation) = sides(l, block, sentence);
    let cut = |text: &str| -> String {
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.chars().count() > 400 {
            format!("{}…", flat.chars().take(400).collect::<String>())
        } else {
            flat
        }
    };
    [cut(&original), cut(&translation)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The letter's text, drawn only where it shows.
fn text(s: &mut State, view: &View, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let width = ui.available_width();
    let column = if view.side_by_side {
        width - 16.
    } else {
        view.reading.column().min(width - 16.)
    };
    let key = format!(
        "{}/{}/{:?}/{}/{}/{}",
        view.collection.id,
        view.letter.id,
        view.mode,
        view.side_by_side,
        column.round(),
        view.reading.size
    );
    if s.heights.key != key || s.heights.blocks.len() != view.letter.blocks.len() {
        s.heights = Heights {
            key,
            header: 140.,
            blocks: vec![0.; view.letter.blocks.len()],
        };
    }
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("letters-text", &view.collection.id, &view.letter.id))
        .auto_shrink([false, false]);
    if let Some((block, frames)) = s.scroll_to {
        let y = if block == 0 {
            0.
        } else {
            s.heights.header + (0..block).map(|b| height(&s.heights, b)).sum::<f32>() - 12.
        };
        area = area.vertical_scroll_offset(y.max(0.));
        s.scroll_to = (frames > 1).then_some((block, frames - 1));
        ui.ctx().request_repaint();
    }
    let mut hover = None;
    let scrolling = s.scroll_to.is_some();
    let output = area.show_viewport(ui, |ui, viewport| {
        page_kit::reading_column(ui, column, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let top = ui.cursor().top();
            letter_head(view, ui);
            s.heights.header = ui.cursor().top() - top;
            let mut y = s.heights.header;
            let mut first = None;
            for (b, block) in view.letter.blocks.iter().enumerate() {
                let h = height(&s.heights, b);
                let near = y + h >= viewport.min.y - OVERSCAN && y <= viewport.max.y + OVERSCAN;
                if near {
                    let start = ui.cursor().top();
                    piece(s, view, b, block, ui, acts, &mut hover);
                    s.heights.blocks[b] = ui.cursor().top() - start;
                } else {
                    ui.allocate_space(vec2(ui.available_width(), h));
                }
                if first.is_none() && y + height(&s.heights, b) > viewport.min.y + 8. {
                    first = Some(b);
                }
                y += height(&s.heights, b);
            }
            letter_end(s, view, ui, acts);
            if let Some(b) = first.filter(|_| !scrolling) {
                acts.push(Act::Top(b));
            }
        });
    });
    page_kit::settle_scroll(ui.ctx(), &output);
    if hover != s.hover {
        s.hover = hover;
        ui.ctx().request_repaint();
    }
}

fn height(h: &Heights, b: usize) -> f32 {
    match h.blocks.get(b) {
        Some(v) if *v > 0. => *v,
        _ => GUESS,
    }
}

fn letter_head(view: &View, ui: &mut egui::Ui) {
    let en = view.en;
    ui.add_space(12.);
    ui.label(theme::overline(ui, &view.collection.title).color(ui.visuals().hyperlink_color));
    ui.add_space(4.);
    ui.label(theme::headline(
        view.letter.label(en),
        view.reading.display(),
    ));
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        let mut parts = vec![];
        if !view.collection.author.is_empty() {
            parts.push(view.collection.author.clone());
        }
        if !view.letter.date.is_empty() {
            parts.push(view.letter.date.clone());
        }
        parts.push(if en {
            format!("{} paragraphs", view.letter.paragraphs())
        } else {
            format!("문단 {}개", view.letter.paragraphs())
        });
        page_kit::meta(ui, &parts.join(" · "));
        if view.letter.src.starts_with("https://") {
            let link = ui.hyperlink_to(
                RichText::new(t(en, "원문 보기 ↗", "Original ↗")).size(13.),
                &view.letter.src,
            );
            crate::ui_audit::mark(ui, &link, "원문 보기", "link");
        }
    });
    ui.add_space(2.);
    page_kit::meta(
        ui,
        t(
            en,
            "문단을 오른쪽 클릭하면 밑줄 · 메모 · 책갈피 · 투자 일기로 인용 · 복사를 고릅니다.",
            "Right-click a paragraph to underline, note, bookmark, quote to the journal or copy.",
        ),
    );
    ui.add_space(22.);
}

/// How one side of a piece is drawn: which sentence lights up, which are
/// underlined.
#[derive(Default)]
struct Marks {
    hover: Option<usize>,
    hover_all: bool,
    underlined: HashSet<usize>,
    underlined_all: bool,
}

/// Lays out `sentences` as one paragraph; returns where each sentence ends,
/// counted in characters.
fn layout(
    ui: &egui::Ui,
    sentences: &[String],
    font: FontId,
    line_height: f32,
    width: f32,
    marks: &Marks,
) -> (Arc<Galley>, Vec<usize>) {
    let visuals = ui.visuals();
    let accent = visuals.hyperlink_color;
    let ink = visuals.text_color();
    let mut job = LayoutJob::default();
    job.wrap.max_width = width.max(40.);
    let mut ends = vec![];
    let mut count = 0;
    for (i, sentence) in sentences.iter().enumerate() {
        let text = if i == 0 {
            sentence.clone()
        } else {
            format!(" {sentence}")
        };
        let lit = marks.hover == Some(i) || marks.hover_all;
        let under = marks.underlined_all || marks.underlined.contains(&i);
        let background = if lit {
            theme::tint(visuals.window_fill, accent, 0.16)
        } else if under {
            theme::tint(visuals.window_fill, visuals.warn_fg_color, 0.14)
        } else {
            Color32::TRANSPARENT
        };
        job.append(
            &text,
            0.,
            TextFormat {
                font_id: font.clone(),
                color: ink,
                background,
                line_height: Some(line_height),
                underline: if under {
                    Stroke::new(1.5_f32, visuals.warn_fg_color)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
        count += text.chars().count();
        ends.push(count);
    }
    (ui.fonts(|f| f.layout_job(job)), ends)
}

/// The sentence under `pos` in a galley drawn at `origin`.
fn sentence_at(
    galley: &Galley,
    ends: &[usize],
    origin: egui::Pos2,
    pos: egui::Pos2,
) -> Option<usize> {
    let local = pos - origin;
    if local.x < 0. || local.y < 0. || local.x > galley.size().x || local.y > galley.size().y {
        return None;
    }
    let index = galley.cursor_from_pos(local).ccursor.index;
    ends.iter()
        .position(|end| index < *end)
        .or(ends.len().checked_sub(1))
}

fn piece(
    s: &mut State,
    view: &View,
    b: usize,
    block: &Block,
    ui: &mut egui::Ui,
    acts: &mut Vec<Act>,
    hover: &mut Option<(usize, Option<usize>)>,
) {
    let gap = (view.reading.size * 0.95).round();
    let response = match block {
        Block::Rule => {
            ui.add_space(gap);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "·   ·   ·",
                FontId::proportional(14.),
                ui.visuals().weak_text_color(),
            );
            ui.add_space(gap);
            return;
        }
        Block::Heading { en, ko } => {
            ui.add_space(gap * 0.6);
            let font = theme::title_font(view.reading.title() - 2.);
            let line = (view.reading.title() * 1.35).round();
            sentences_row(
                view,
                b,
                std::slice::from_ref(en),
                std::slice::from_ref(ko),
                font,
                line,
                false,
                ui,
                hover,
            )
        }
        Block::Para { en, ko } => {
            let font = crate::theme::reading_font(view.reading.size);
            let line = (view.reading.size * view.reading.line).round();
            sentences_row(view, b, en, ko, font, line, true, ui, hover)
        }
        Block::Table { code, ko } => table(view, b, code, ko, ui),
    };
    let menu_target = s.menu;
    if response.secondary_clicked() {
        s.menu = Some((
            b,
            hover.and_then(|(hb, sentence)| (hb == b).then_some(sentence).flatten()),
        ));
    }
    response.context_menu(|ui| {
        let sentence = menu_target
            .filter(|(mb, _)| *mb == b)
            .and_then(|(_, sentence)| sentence);
        menu(view, b, block, sentence, ui, acts);
    });
    // Marks in the gutter: a ribbon for a bookmark, a pen to write a memo.
    let rect = response.rect;
    let gutter = Rect::from_min_size(pos2(rect.right() - GUTTER + 6., rect.top()), vec2(22., 22.));
    let visuals = ui.visuals().clone();
    if view.on(NoteKind::Bookmark, b).next().is_some() {
        let x = gutter.center().x;
        let (top, bottom) = (rect.top() - 2., rect.top() + 16.);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                pos2(x - 5., top),
                pos2(x + 5., top),
                pos2(x + 5., bottom),
                pos2(x, bottom - 4.),
                pos2(x - 5., bottom),
            ],
            visuals.hyperlink_color,
            Stroke::NONE,
        ));
    }
    if !matches!(block, Block::Rule) {
        let pen = gutter.translate(vec2(0., 22.));
        let pen_response = ui
            .interact(pen, ui.id().with(("letters-pen", b)), Sense::click())
            .on_hover_text(t(view.en, "메모 쓰기", "Write a note"));
        crate::ui_audit::mark_scrolled(ui, &pen_response, &format!("문단 메모 {b}"), "button");
        if response.hovered() || pen_response.hovered() {
            ui.painter().text(
                pen.center(),
                egui::Align2::CENTER_CENTER,
                "✏",
                FontId::proportional(15.),
                if pen_response.hovered() {
                    visuals.hyperlink_color
                } else {
                    visuals.weak_text_color()
                },
            );
        }
        if pen_response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            acts.push(Act::Memo(b));
        }
    }
    memos(s, view, b, ui, acts);
    ui.add_space(gap);
}

/// The original and the translation of a paragraph or heading, side by side
/// or one of them, with the sentence under the pointer lit on both sides.
#[allow(clippy::too_many_arguments)]
fn sentences_row(
    view: &View,
    b: usize,
    en: &[String],
    ko: &[String],
    font: FontId,
    line: f32,
    sentences: bool,
    ui: &mut egui::Ui,
    hover: &mut Option<(usize, Option<usize>)>,
) -> egui::Response {
    let width = ui.available_width();
    let pair = sentences && paired(en, ko);
    let ko = if ko.iter().all(|s| s.trim().is_empty()) {
        &[][..]
    } else {
        ko
    };
    let shown: Vec<&[String]> = match view.mode {
        Mode::Both if !ko.is_empty() => vec![en, ko],
        Mode::Translation if !ko.is_empty() => vec![ko],
        _ => vec![en],
    };
    let both = shown.len() == 2;
    let side_by_side = both && view.side_by_side;
    let text_width = width - GUTTER;
    let column = if side_by_side {
        (text_width - BETWEEN) / 2.
    } else {
        text_width
    };
    let lit = view.hover.filter(|(hb, _)| *hb == b);
    let mut underlined = HashSet::new();
    let mut underlined_all = false;
    for note in view.on(NoteKind::Underline, b) {
        match note.sentence {
            Some(i) if pair || !both => {
                underlined.insert(i);
            }
            Some(_) => {}
            None => underlined_all = true,
        }
    }
    let marks = |_: usize| Marks {
        hover: lit.and_then(|(_, sentence)| sentence).filter(|_| sentences),
        hover_all: lit.is_some_and(|(_, sentence)| sentence.is_none()) && sentences,
        underlined: underlined.clone(),
        underlined_all,
    };
    let galleys: Vec<_> = shown
        .iter()
        .enumerate()
        .map(|(i, side)| layout(ui, side, font.clone(), line, column, &marks(i)))
        .collect();
    let height = if side_by_side {
        galleys.iter().map(|(g, _)| g.size().y).fold(0., f32::max)
    } else {
        galleys.iter().map(|(g, _)| g.size().y).sum::<f32>()
            + if both { (line * 0.45).round() } else { 0. }
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if view.flash == Some(b) {
        ui.painter().rect_filled(
            rect.expand2(vec2(6., 4.)),
            6.,
            theme::tint(ui.visuals().window_fill, ui.visuals().hyperlink_color, 0.10),
        );
    }
    let mut origins = vec![];
    let mut y = rect.top();
    for (i, (galley, _)) in galleys.iter().enumerate() {
        let origin = if side_by_side {
            pos2(rect.left() + i as f32 * (column + BETWEEN), rect.top())
        } else {
            let origin = pos2(rect.left(), y);
            y += galley.size().y + (line * 0.45).round();
            origin
        };
        let ink = if both && i == 1 && !side_by_side {
            ui.visuals().weak_text_color()
        } else {
            ui.visuals().text_color()
        };
        ui.painter().galley(origin, galley.clone(), ink);
        origins.push(origin);
    }
    if side_by_side {
        let x = rect.left() + column + BETWEEN / 2.;
        ui.painter().vline(
            x,
            rect.y_range(),
            Stroke::new(1_f32, ui.visuals().window_stroke.color.gamma_multiply(0.5)),
        );
    }
    if let Some(pos) = response.hover_pos() {
        let mut found = None;
        for (i, (galley, ends)) in galleys.iter().enumerate() {
            if let Some(sentence) = sentence_at(galley, ends, origins[i], pos) {
                found = Some(sentence);
            }
        }
        // Sentences line up across the sides only when they pair one by one.
        let sentence = if both && !pair { None } else { found };
        *hover = Some((b, sentence));
    }
    response
}

fn table(view: &View, b: usize, code: &str, ko: &[String], ui: &mut egui::Ui) -> egui::Response {
    let width = ui.available_width() - GUTTER;
    let explain = ko.iter().any(|s| !s.trim().is_empty()) && view.mode != Mode::Original;
    let side_by_side = explain && view.side_by_side;
    let column = if side_by_side {
        (width - BETWEEN) / 2.
    } else {
        width
    };
    let mono = FontId::monospace((view.reading.size * 0.72).round().max(11.));
    let start = ui.cursor().min;
    let inner = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = BETWEEN;
        let code_side = |ui: &mut egui::Ui| {
            if view.mode == Mode::Translation && explain {
                return;
            }
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt(("letters-table", b))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(code).font(mono.clone()))
                                    .extend()
                                    .selectable(true),
                            );
                        });
                });
        };
        let prose = |ui: &mut egui::Ui| {
            let line = (view.reading.size * view.reading.line).round();
            for part in ko.iter().filter(|s| !s.trim().is_empty()) {
                ui.add(
                    egui::Label::new(
                        RichText::new(part)
                            .size(view.reading.size - 1.)
                            .line_height(Some(line)),
                    )
                    .wrap(),
                );
            }
        };
        if side_by_side {
            ui.allocate_ui_with_layout(vec2(column, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(column);
                code_side(ui)
            });
            ui.allocate_ui_with_layout(vec2(column, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(column);
                prose(ui)
            });
        } else {
            ui.allocate_ui_with_layout(vec2(column, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(column);
                code_side(ui);
                if explain {
                    ui.add_space(8.);
                    prose(ui);
                }
            });
        }
    });
    let rect = Rect::from_min_max(
        start,
        pos2(start.x + width + GUTTER, inner.response.rect.bottom()),
    );
    ui.interact(rect, ui.id().with(("letters-table-row", b)), Sense::click())
}

/// The right-click menu of a piece.
fn menu(
    view: &View,
    b: usize,
    block: &Block,
    sentence: Option<usize>,
    ui: &mut egui::Ui,
    acts: &mut Vec<Act>,
) {
    let en = view.en;
    let is_text = matches!(block, Block::Para { .. });
    if is_text {
        let underlined = view
            .on(NoteKind::Underline, b)
            .any(|n| n.sentence == sentence);
        let label = match (underlined, sentence.is_some()) {
            (true, _) => t(en, "밑줄 지우기", "Remove underline"),
            (false, true) => t(en, "이 문장에 밑줄", "Underline this sentence"),
            (false, false) => t(en, "문단에 밑줄", "Underline the paragraph"),
        };
        if ui.button(label).clicked() {
            acts.push(Act::Underline(b, sentence));
            ui.close_menu();
        }
    }
    if ui.button(t(en, "메모 쓰기", "Write a note")).clicked() {
        acts.push(Act::Memo(b));
        ui.close_menu();
    }
    let marked = view.on(NoteKind::Bookmark, b).next().is_some();
    if ui
        .button(if marked {
            t(en, "책갈피 빼기", "Remove bookmark")
        } else {
            t(en, "책갈피 꽂기", "Bookmark")
        })
        .clicked()
    {
        acts.push(Act::Bookmark(b));
        ui.close_menu();
    }
    ui.separator();
    let quote_label = if sentence.is_some() {
        t(
            en,
            "이 문장을 투자 일기로 인용",
            "Quote this sentence in the journal",
        )
    } else {
        t(
            en,
            "이 문단을 투자 일기로 인용",
            "Quote this paragraph in the journal",
        )
    };
    if ui.button(quote_label).clicked() {
        acts.push(Act::Journal(b, sentence));
        ui.close_menu();
    }
    let (original, translation) = sides(view.letter, b, sentence);
    let copy = [original, translation]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let copy_label = if sentence.is_some() {
        t(en, "문장 복사", "Copy sentence")
    } else {
        t(en, "문단 복사", "Copy paragraph")
    };
    if ui.button(copy_label).clicked() {
        acts.push(Act::Copy(copy));
        ui.close_menu();
    }
}

/// The memos of a piece, opened out under it; one of them may be written.
fn memos(s: &mut State, view: &View, b: usize, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let en = view.en;
    let width = ui.available_width() - GUTTER;
    let editing = s
        .edit
        .as_ref()
        .filter(|e| {
            e.note.collection == view.collection.id
                && e.note.letter == view.letter.id
                && e.note.block == Some(b)
        })
        .map(|e| e.note.id.clone());
    let mut drawn_editor = false;
    for note in view.on(NoteKind::Memo, b) {
        ui.add_space(10.);
        if editing.as_deref() == Some(note.id.as_str()) {
            editor(s, en, width, ui, acts);
            drawn_editor = true;
            continue;
        }
        let response = memo_card(note, en, width, ui);
        if response.clicked() {
            acts.push(Act::EditMemo(note.id.clone()));
        }
    }
    if editing.is_some() && !drawn_editor {
        ui.add_space(10.);
        editor(s, en, width, ui, acts);
    }
}

fn memo_card(note: &Note, en: bool, width: f32, ui: &mut egui::Ui) -> egui::Response {
    let visuals = ui.visuals().clone();
    let accent = visuals.hyperlink_color;
    let inner = egui::Frame::new()
        .fill(theme::tint(visuals.window_fill, accent, 0.07))
        .stroke(Stroke::new(
            1_f32,
            theme::tint(visuals.window_stroke.color, accent, 0.3),
        ))
        .corner_radius(8)
        .inner_margin(egui::Margin {
            left: 16,
            right: 12,
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(width - 28.);
            ui.spacing_mut().item_spacing.y = 4.;
            ui.add(egui::Label::new(RichText::new(&note.body).size(15.)).wrap());
            ui.label(
                RichText::new(format!(
                    "{} · {} · {}",
                    note.kind.label(en),
                    when(&note.updated),
                    t(en, "눌러서 고치기", "click to edit")
                ))
                .size(12.)
                .color(visuals.weak_text_color()),
            );
        });
    let rect = inner.response.rect;
    ui.painter().vline(
        rect.left() + 1.5,
        rect.y_range().shrink(6.),
        Stroke::new(3_f32, accent),
    );
    let response = ui
        .interact(
            rect,
            ui.id().with(("letters-memo", &note.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::Text);
    crate::ui_audit::mark_scrolled(ui, &response, &note.body, "button");
    response
}

fn editor(s: &mut State, en: bool, width: f32, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let Some(edit) = s.edit.as_mut() else {
        return;
    };
    let id = edit.note.id.clone();
    let known = !edit.text.is_empty() || edit.note.body != String::new();
    let frame = egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(Stroke::new(1_f32, ui.visuals().hyperlink_color))
        .corner_radius(8)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(width - 20.);
            let response = ui.add(
                egui::TextEdit::multiline(&mut edit.text)
                    .hint_text(t(
                        en,
                        "이 문단에서 느낀 점, 떠오른 질문, 내 투자에 옮길 점",
                        "What you think of this paragraph, a question, what to carry into your investing",
                    ))
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .frame(false),
            );
            crate::ui_audit::mark(ui, &response, "letters-memo-editor", "text_field");
            if edit.focus == 3 {
                response.request_focus();
            }
            if response.has_focus() && save_shortcut(ui) {
                acts.push(Act::StoreMemo);
            }
            if response.lost_focus() {
                acts.push(Act::StoreMemo);
            }
            ui.horizontal(|ui| {
                page_kit::meta(
                    ui,
                    t(
                        en,
                        "다른 곳을 누르거나 Ctrl+S를 누르면 저장됩니다.",
                        "Saved when you click elsewhere or press Ctrl+S.",
                    ),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary(ui, t(en, "저장하고 닫기", "Save and close")).clicked() {
                        acts.push(Act::CloseMemo);
                    }
                    if known && button(ui, t(en, "지우기", "Delete")).clicked() {
                        acts.push(Act::DeleteNote(id.clone()));
                    }
                });
            });
        });
    // A memo opens under its paragraph, which may run past the bottom of the
    // window: keep the whole box in the middle of the view while the heights
    // of the pieces around it settle.
    if edit.focus > 0 {
        ui.scroll_to_rect(frame.response.rect, Some(Align::Center));
        edit.focus -= 1;
        ui.ctx().request_repaint();
    }
}

fn letter_end(s: &mut State, view: &View, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let en = view.en;
    ui.add_space(28.);
    page_kit::rule(ui);
    ui.add_space(18.);
    let read = s
        .progress
        .places
        .get(&view.collection.id)
        .is_some_and(|p| p.read.contains(&view.letter.id));
    ui.spacing_mut().item_spacing.y = 8.;
    ui.horizontal(|ui| {
        ui.label(theme::headline(
            t(en, "이 서한에서 느낀 점", "What I took from this letter"),
            19.,
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if read {
                t(en, "✓ 다 읽음", "✓ Read")
            } else {
                t(en, "다 읽음으로 표시", "Mark as read")
            };
            if button(ui, label).clicked() {
                acts.push(Act::Read(!read));
            }
        });
    });
    let saved = view
        .notes
        .iter()
        .find(|n| n.kind == NoteKind::Reflection)
        .map(|n| (*n).clone());
    let fits =
        |e: &Edit| e.note.collection == view.collection.id && e.note.letter == view.letter.id;
    if !s.reflection.as_ref().is_some_and(fits) {
        let note = saved.clone().unwrap_or_else(|| {
            Note::new(
                NoteKind::Reflection,
                &view.collection.id,
                &view.letter.id,
                None,
                None,
            )
        });
        s.reflection = Some(Edit {
            text: note.body.clone(),
            note,
            focus: 0,
        });
    }
    let Some(edit) = s.reflection.as_mut() else {
        return;
    };
    let response = ui.add(
        crate::theme::area(&mut edit.text)
            .hint_text(t(
                en,
                "이 서한을 읽고 남기고 싶은 생각, 내 투자에 옮길 점",
                "What stays with you, and what you would carry into your own investing",
            ))
            .desired_rows(5)
            .desired_width(f32::INFINITY)
            .font(FontId::proportional(view.reading.size.min(17.))),
    );
    crate::ui_audit::mark(ui, &response, "letters-reflection", "text_field");
    if (response.has_focus() && save_shortcut(ui)) || response.lost_focus() {
        acts.push(Act::StoreReflection);
    }
    let changed = saved.as_ref().map_or("", |n| n.body.as_str()) != edit.text.trim_end();
    ui.horizontal(|ui| {
        if changed {
            page_kit::meta(
                ui,
                t(
                    en,
                    "다른 곳을 누르거나 Ctrl+S를 누르면 저장됩니다.",
                    "Saved when you click elsewhere or press Ctrl+S.",
                ),
            );
        } else if let Some(n) = &saved {
            page_kit::meta(
                ui,
                &format!("{} · {}", t(en, "저장됨", "Saved"), when(&n.updated)),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !edit.text.trim().is_empty()
                && button(ui, t(en, "투자 일기로", "To journal")).clicked()
            {
                acts.push(Act::JournalReflection);
            }
            if changed && theme::primary(ui, t(en, "저장", "Save")).clicked() {
                acts.push(Act::StoreReflection);
            }
        });
    });
    ui.add_space(48.);
}

// ---------------------------------------------------------------------------
// 내 메모

/// Every memo, reflection, underline and bookmark, newest first.
pub(crate) fn show_notes(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut s = std::mem::take(&mut a.letters);
    load(a, &s);
    let mut after = vec![];
    notes_page(a, &mut s, ui, &mut after);
    a.letters = s;
    run_after(a, after, ui.ctx());
}

fn notes_page(a: &Atlas, s: &mut State, ui: &mut egui::Ui, after: &mut Vec<After>) {
    let en = a.prefs.english;
    page_kit::header(
        ui,
        t(en, "투자 서한", "Investment letters"),
        t(en, "내 메모", "My notes"),
        t(
            en,
            "서한을 읽으며 남긴 메모 · 소감 · 밑줄 · 책갈피를 모아 봅니다. 누르면 그 자리로 갑니다.",
            "The notes, reflections, underlines and bookmarks you left while reading. Open one to go to its place.",
        ),
        |_| {},
    );
    ui.add_space(page_kit::GAP);
    let Some(shelf) = s.shelf.clone() else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(t(en, "메모를 불러오는 중…", "Loading notes…"));
        });
        return;
    };
    if let Some(note) = s.undo.clone() {
        let text = if en {
            format!("Removed a {}.", note.kind.label(true).to_lowercase())
        } else {
            format!("{}를 지웠습니다.", note.kind.label(false))
        };
        match page_kit::banner_with(
            ui,
            &text,
            ui.visuals().warn_fg_color,
            &[t(en, "닫기", "Dismiss"), t(en, "되돌리기", "Undo")],
        ) {
            Some(0) => s.undo = None,
            Some(_) => {
                s.undo = None;
                remove_note(a, note.id.clone(), false);
                s.notes.push(note);
            }
            None => {}
        }
        ui.add_space(8.);
    }
    let kinds = [
        t(en, "전체", "All"),
        NoteKind::Memo.label(en),
        NoteKind::Reflection.label(en),
        NoteKind::Underline.label(en),
        NoteKind::Bookmark.label(en),
    ];
    if let Some(pick) = page_kit::segmented(ui, &kinds, s.filter) {
        s.filter = pick;
    }
    ui.add_space(10.);
    let kind = s.filter.checked_sub(1).map(|i| NoteKind::ALL[i]);
    let words: Vec<String> = s
        .notes_query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut list: Vec<&Note> = s
        .notes
        .iter()
        .filter(|n| kind.is_none_or(|k| n.kind == k))
        .filter(|n| {
            s.filter_collection
                .as_ref()
                .is_none_or(|c| &n.collection == c)
        })
        .filter(|n| {
            let text = format!("{}\n{}", n.body, n.quote).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect();
    list.sort_by(|x, y| y.updated.cmp(&x.updated));
    let count = page_kit::count(list.len(), false, en);
    let nothing = s.notes.is_empty();
    let mut acts: Vec<(usize, &'static str)> = vec![];
    let output = egui::ScrollArea::vertical()
        .id_salt("letters-notes")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            page_kit::list(
                ui,
                t(en, "메모 목록", "Notes"),
                Some(&count),
                |_| {},
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let field = page_kit::search(
                            ui,
                            &mut s.notes_query,
                            t(en, "메모에서 찾기", "Find in notes"),
                            egui::Id::new("letters-notes-search"),
                            200.,
                        );
                        crate::ui_audit::mark(ui, &field, "letters-notes-search", "text_field");
                    if shelf.collections.len() > 1 {
                        let current = s
                            .filter_collection
                            .as_ref()
                            .and_then(|id| shelf.collection(id))
                            .map_or(t(en, "모든 묶음", "Every collection").to_owned(), |c| {
                                c.title.clone()
                            });
                        egui::ComboBox::from_id_salt("letters-notes-collection")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        s.filter_collection.is_none(),
                                        t(en, "모든 묶음", "Every collection"),
                                    )
                                    .clicked()
                                {
                                    s.filter_collection = None;
                                }
                                for c in &shelf.collections {
                                    if ui
                                        .selectable_label(s.filter_collection.as_ref() == Some(&c.id), &c.title)
                                        .clicked()
                                    {
                                        s.filter_collection = Some(c.id.clone());
                                    }
                                }
                            });
                    }
                    });
                    ui.add_space(6.);
                    if list.is_empty() {
                        if nothing {
                            page_kit::list_empty(
                                ui,
                                t(en, "아직 남긴 메모가 없습니다.", "No notes yet."),
                                t(
                                    en,
                                    "서한 읽기에서 문단 오른쪽의 ✏를 누르거나 문단을 오른쪽 클릭해 메모·밑줄·책갈피를 남기세요.",
                                    "In Read letters, click ✏ beside a paragraph or right-click it to leave a note, underline or bookmark.",
                                ),
                            );
                        } else {
                            page_kit::list_empty(
                                ui,
                                t(en, "맞는 메모가 없습니다.", "No matching notes."),
                                t(en, "거르기나 찾는 말을 바꿔 보세요.", "Change the filter or the words."),
                            );
                        }
                    }
                    for (i, note) in list.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(6.);
                            page_kit::rule(ui);
                            ui.add_space(6.);
                        }
                        let place = shelf.place(&note.collection, &note.letter);
                        let where_ = place.map_or_else(
                            || t(en, "지워진 서한", "Removed letter").to_owned(),
                            |(c, l)| format!("{} · {}", c.title, l.label(en)),
                        );
                        ui.horizontal(|ui| {
                            page_kit::chip(ui, note.kind.label(en));
                            let title = page_kit::link_title(
                                ui,
                                &where_,
                                15.,
                                t(en, "그 자리로 가기", "Go to its place"),
                                &format!("letters-note-open-{i}"),
                            );
                            if title.clicked() && place.is_some() {
                                acts.push((i, "open"));
                            }
                            page_kit::meta(ui, &when(&note.updated));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button(ui, t(en, "지우기", "Delete")).clicked() {
                                    acts.push((i, "delete"));
                                }
                                if place.is_some()
                                    && button(ui, t(en, "투자 일기로", "To journal")).clicked()
                                {
                                    acts.push((i, "journal"));
                                }
                            });
                        });
                        if !note.body.is_empty() {
                            ui.add(egui::Label::new(RichText::new(&note.body).size(15.)).wrap());
                        }
                        if !note.quote.is_empty() {
                            let mut quote = note.quote.clone();
                            if quote.chars().count() > 260 {
                                quote = format!("{}…", quote.chars().take(260).collect::<String>());
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(quote)
                                        .size(13.)
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .wrap(),
                            );
                        }
                    }
                },
            )
        });
    page_kit::settle_scroll(ui.ctx(), &output);
    let picked: Vec<(Note, &'static str)> = acts
        .into_iter()
        .map(|(i, act)| ((*list[i]).clone(), act))
        .collect();
    for (note, act) in picked {
        match act {
            "open" => after.push(After::Open(note.collection, note.letter, note.block)),
            "journal" => {
                if let Some((c, l)) = shelf.place(&note.collection, &note.letter) {
                    let (original, translation) = match note.block {
                        Some(b) => sides(l, b, note.sentence),
                        None => Default::default(),
                    };
                    let body = if note.kind == NoteKind::Reflection {
                        format!(
                            "— {} · {}\n\n{}\n",
                            c.title,
                            l.label(false),
                            note.body.trim()
                        )
                    } else {
                        journal_body(c, l, &original, &translation, &note.body)
                    };
                    after.push(After::Journal {
                        title: journal_title(c, l),
                        body,
                    });
                }
            }
            _ => {
                if let Some(i) = s.notes.iter().position(|n| n.id == note.id) {
                    let gone = s.notes.remove(i);
                    remove_note(a, gone.id.clone(), true);
                    s.undo = Some(gone);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 서한 가져오기

fn import_window(a: &Atlas, s: &mut State, ctx: &egui::Context) {
    if s.import.is_none() {
        return;
    }
    let en = a.prefs.english;
    let imported: Vec<(String, String)> = s
        .shelf
        .as_ref()
        .map(|shelf| {
            shelf
                .collections
                .iter()
                .filter(|c| !c.builtin)
                .map(|c| (c.id.clone(), c.title.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut open = true;
    let mut pick = false;
    let mut start = false;
    let mut close = false;
    egui::Window::new(t(en, "서한 가져오기", "Import letters"))
        .id(egui::Id::new("letters-import"))
        .collapsible(false)
        .resizable(false)
        .default_width(540.)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0., 0.))
        .open(&mut open)
        .show(ctx, |ui| {
            let Some(import) = s.import.as_mut() else {
                return;
            };
            ui.set_width(520.);
            ui.add(
                egui::Label::new(t(
                    en,
                    "HTML · 텍스트 · PDF · Markdown 파일을 고르거나 이 창에 끌어다 놓으세요. 파일 하나가 서한 한 통이 되고, 원문·번역 자료가 담긴 HTML은 여러 통을 한 번에 가져옵니다. 파일 안의 스크립트는 실행하지 않습니다.",
                    "Choose HTML, text, PDF or Markdown files, or drop them here. Each file becomes one letter; an HTML page carrying original and translation data brings many at once. Scripts in a file are never run.",
                ))
                .wrap(),
            );
            ui.add_space(8.);
            ui.horizontal(|ui| {
                pick = button(ui, t(en, "파일 고르기…", "Choose files…")).clicked();
                if import.reading > 0 {
                    ui.spinner();
                    ui.label(if en {
                        format!("Reading {}…", import.reading)
                    } else {
                        format!("{}개 읽는 중…", import.reading)
                    });
                }
            });
            ui.add_space(6.);
            let mut drop = None;
            for (i, file) in import.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    let years = match (
                        file.letters.iter().map(|l| l.year).min(),
                        file.letters.iter().map(|l| l.year).max(),
                    ) {
                        (Some(lo), Some(hi)) if lo != hi => format!("{lo}–{hi}"),
                        (Some(lo), _) => lo.to_string(),
                        _ => String::new(),
                    };
                    let translated = file.letters.iter().any(Letter::translated);
                    ui.label(RichText::new(&file.file).strong());
                    page_kit::meta(
                        ui,
                        &if en {
                            format!(
                                "{} letters · {years}{}",
                                file.letters.len(),
                                if translated { " · with translation" } else { "" }
                            )
                        } else {
                            format!(
                                "{}통 · {years}{}",
                                file.letters.len(),
                                if translated { " · 번역 있음" } else { "" }
                            )
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button(t(en, "빼기", "Remove")).clicked() {
                            drop = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = drop {
                import.files.remove(i);
            }
            for e in &import.errors {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            if import.files.is_empty() {
                return;
            }
            ui.add_space(8.);
            page_kit::rule(ui);
            ui.add_space(8.);
            if !imported.is_empty() {
                ui.horizontal(|ui| {
                    if ui
                        .radio(import.existing.is_none(), t(en, "새 묶음", "New collection"))
                        .clicked()
                    {
                        import.existing = None;
                    }
                    if ui
                        .radio(import.existing.is_some(), t(en, "기존 묶음에 더하기", "Add to a collection"))
                        .clicked()
                        && import.existing.is_none()
                    {
                        import.existing = imported.first().map(|(id, _)| id.clone());
                    }
                });
            }
            if let Some(existing) = import.existing.as_mut() {
                let current = imported
                    .iter()
                    .find(|(id, _)| id == existing)
                    .map(|(_, title)| title.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("letters-import-target")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (id, title) in &imported {
                            ui.selectable_value(existing, id.clone(), title);
                        }
                    });
            } else {
                egui::Grid::new("letters-import-names")
                    .num_columns(2)
                    .spacing([10., 6.])
                    .show(ui, |ui| {
                        ui.label(t(en, "묶음 이름", "Collection"));
                        let field = ui.add(
                            theme::field(&mut import.title)
                                .hint_text(t(en, "예: 가상 상사 주주 서한", "e.g. Example Co. letters"))
                                .desired_width(340.),
                        );
                        crate::ui_audit::mark(ui, &field, "letters-import-title", "text_field");
                        ui.end_row();
                        ui.label(t(en, "쓴 사람", "Author"));
                        ui.add(
                            theme::field(&mut import.author)
                                .hint_text(t(en, "선택", "Optional"))
                                .desired_width(340.),
                        );
                        ui.end_row();
                    });
            }
            if let Some(e) = &import.failed {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let count: usize = import.files.iter().map(|f| f.letters.len()).sum();
                let ready = !import.busy
                    && import.reading == 0
                    && (import.existing.is_some() || !import.title.trim().is_empty());
                let label = if en {
                    format!("Import {count} letters")
                } else {
                    format!("{count}통 가져오기")
                };
                if crate::md_board::primary(ui, &label, ready).clicked() {
                    start = true;
                }
                if button(ui, t(en, "닫기", "Close")).clicked() {
                    close = true;
                }
                if import.busy {
                    ui.spinner();
                }
            });
        });
    if pick {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(t(en, "서한", "Letters"), &EXTENSIONS)
            .pick_files()
        {
            read_files(a, s, paths);
        }
    }
    if !open || close {
        s.import = None;
        return;
    }
    if start {
        let Some(import) = s.import.as_mut() else {
            return;
        };
        import.busy = true;
        import.failed = None;
        let target = match &import.existing {
            Some(id) => letters::Target::Existing(id.clone()),
            None => letters::Target::New {
                title: import.title.trim().to_owned(),
                author: import.author.trim().to_owned(),
            },
        };
        let all: Vec<Letter> = import
            .files
            .iter()
            .flat_map(|f| f.letters.iter().cloned())
            .collect();
        job(
            a,
            move |db| Ok(letters::import(&mut db.conn, &target, all).map_err(|e| format!("{e:#}"))),
            |a, done| match done {
                Ok(id) => {
                    a.letters.import = None;
                    a.letters.pending_open = Some(id);
                    a.status = a.t("서한을 가져왔습니다", "Letters imported").into();
                    reload(a);
                }
                Err(e) => {
                    if let Some(import) = a.letters.import.as_mut() {
                        import.busy = false;
                        import.failed = Some(e);
                    }
                }
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Ctrl+K

/// What Ctrl+K offers for `query`: pieces of letters holding the words,
/// then notes. Each is a title, a detail, and the place to open.
/// A Ctrl+K entry: title, detail, and the collection, letter and piece to open.
pub(crate) type PaletteEntry = (String, String, (String, String, Option<usize>));

pub(crate) fn palette(a: &Atlas, query: &str) -> Vec<PaletteEntry> {
    let s = &a.letters;
    let Some(shelf) = s.shelf.as_ref() else {
        load(a, s);
        return vec![];
    };
    let en = a.prefs.english;
    let query = query.trim();
    if query.chars().count() < 2 {
        return vec![];
    }
    let mut cache = s.palette.borrow_mut();
    if cache.as_ref().is_none_or(|(q, _)| q != query) {
        *cache = Some((query.to_owned(), shelf.search(query, None, 6).0));
    }
    let mut items = vec![];
    for hit in cache
        .as_ref()
        .map(|(_, hits)| hits.as_slice())
        .unwrap_or_default()
    {
        if let Some((c, l)) = shelf.place(&hit.collection, &hit.letter) {
            items.push((
                format!("{} · {}", c.title, l.label(en)),
                hit.snippet.clone(),
                (hit.collection.clone(), hit.letter.clone(), Some(hit.block)),
            ));
        }
    }
    let lower = query.to_lowercase();
    for note in s
        .notes
        .iter()
        .filter(|n| n.body.to_lowercase().contains(&lower))
        .take(5)
    {
        let place = shelf
            .place(&note.collection, &note.letter)
            .map(|(c, l)| format!("{} · {}", c.title, l.label(en)))
            .unwrap_or_default();
        items.push((
            format!("{} · {place}", note.kind.label(en)),
            note.body.lines().next().unwrap_or_default().to_owned(),
            (note.collection.clone(), note.letter.clone(), note.block),
        ));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Collection, Letter) {
        let letter = Letter {
            id: "1990".into(),
            year: 1990,
            title: String::new(),
            date: String::new(),
            src: String::new(),
            blocks: vec![
                Block::Para {
                    en: vec!["First line.".into(), "Second line.".into()],
                    ko: vec!["첫 줄.".into(), "둘째 줄.".into()],
                },
                Block::Para {
                    en: vec!["One. Two.".into()],
                    ko: vec!["하나.".into(), "둘.".into()],
                },
            ],
        };
        let collection = Collection {
            id: "c".into(),
            title: "가상 상사 주주 서한".into(),
            author: "홍길동".into(),
            note: String::new(),
            source: String::new(),
            builtin: false,
            letters: vec![letter.clone()],
        };
        (collection, letter)
    }

    #[test]
    fn times_show_the_date_and_minute() {
        let here = chrono::NaiveDate::from_ymd_opt(2026, 12, 14)
            .and_then(|day| day.and_hms_opt(12, 27, 5))
            .and_then(|time| time.and_local_timezone(chrono::Local).earliest())
            .unwrap();
        assert_eq!(when(&here.to_rfc3339()), "2026-12-14 12:27");
        assert_eq!(when("짧음"), "짧음");
    }

    #[test]
    fn a_quote_takes_one_sentence_only_when_the_sides_pair() {
        let (_, letter) = sample();
        assert_eq!(
            sides(&letter, 0, Some(1)),
            ("Second line.".into(), "둘째 줄.".into())
        );
        assert_eq!(
            sides(&letter, 1, Some(1)),
            ("One. Two.".into(), "하나. 둘.".into())
        );
        assert_eq!(
            quote(&letter, 0, None),
            "First line. Second line.\n첫 줄. 둘째 줄."
        );
    }

    #[test]
    fn the_journal_entry_quotes_both_sides_then_names_the_source_and_the_memo() {
        let (collection, letter) = sample();
        let body = journal_body(&collection, &letter, "First line.", "첫 줄.", "좋은 문장");
        assert_eq!(
            body,
            "> First line.\n>\n> 첫 줄.\n\n— 홍길동, 가상 상사 주주 서한 · 1990년 서한\n\n좋은 문장\n"
        );
        assert_eq!(
            journal_title(&collection, &letter),
            "가상 상사 주주 서한 · 1990년 서한에서"
        );
    }

    #[test]
    fn the_letters_hub_sits_under_the_research_library_with_its_two_pages() {
        let hubs = &crate::workspace::HUBS;
        assert_eq!(hubs[3].ko, "리서치 라이브러리");
        assert_eq!(hubs[4].ko, "투자 서한");
        assert_eq!(crate::workspace::group(Page::Letters), Some(4));
        assert_eq!(crate::workspace::group(Page::LetterNotes), Some(4));
        assert!(!Page::menu().contains(&Page::Letters));
    }
}

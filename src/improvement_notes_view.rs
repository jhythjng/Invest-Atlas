//! The 개선 메모 flow: F12 (or the palette) captures the screen as it is,
//! then a small dialog takes a one-line note and saves both with the screen
//! name and the recent errors. Red numbered boxes point at the places to
//! change: pressing an element on the picture boxes it, dragging draws a box
//! by hand, and each box says what kind of change it wants. A list window
//! moves notes between 개선요청 and 완료, opens the folder or the picture
//! and copies every open note as one instruction sheet.

use crate::{
    app::{Atlas, Page},
    improvement_notes::{self as notes, Ask, Bin, Draft, Entry, Mark},
    page_kit, theme,
};
use eframe::egui::{self, Rect, RichText};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};

/// Index of the shortcut in `Layout::shortcuts`.
pub(crate) const SHORTCUT: usize = 11;
/// How long the dialog waits for the screenshot before it opens without one.
const CAPTURE_WAIT: f64 = 2.;
/// Recent errors kept in memory; the newest few go into a note.
const KEPT: usize = 10;
const SAVED: usize = 5;

/// Marker on the app's own screenshot request, so the UI audit leaves the
/// picture to this module.
struct Capture;

pub(crate) fn is_ours(data: &egui::UserData) -> bool {
    data.data.as_ref().is_some_and(|data| data.is::<Capture>())
}

/// Where a dialog was moved to, as an offset from the screen's center, and
/// its size last frame. Kept while the app runs, so the next note opens
/// where the last one was left.
fn place_id(id: egui::Id) -> egui::Id {
    id.with("place")
}

/// The offset that keeps a dialog of `size` whole on `screen`.
fn kept_on(screen: Rect, size: egui::Vec2, offset: egui::Vec2) -> egui::Vec2 {
    let room = ((screen.size() - size) * 0.5).max(egui::Vec2::ZERO);
    offset.clamp(-room, room)
}

/// A dialog the user can move by its top, where it was last left.
fn movable(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let (offset, size) = ctx
        .data(|d| d.get_temp::<(egui::Vec2, egui::Vec2)>(place_id(id)))
        .unwrap_or_default();
    let offset = kept_on(ctx.screen_rect(), size, offset);
    let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_CENTER, offset);
    egui::Modal::new(id).area(area)
}

/// Remembers the size of a movable dialog after it was shown.
fn measured(ctx: &egui::Context, id: egui::Id, rect: Rect) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<(egui::Vec2, egui::Vec2)>(place_id(id))
            .1 = rect.size();
    });
}

/// Makes `rects`, the top of a movable dialog around its buttons, a handle
/// that drags it.
/// Lets `rects` move the dialog; true on the frame a move ends.
fn handle(ui: &mut egui::Ui, id: egui::Id, label: &str, rects: &[Rect]) -> bool {
    let mut stopped = false;
    for (index, rect) in rects.iter().enumerate() {
        let response = ui.interact(*rect, id.with(label).with(index), egui::Sense::drag());
        if index == 0 {
            crate::ui_audit::mark(ui, &response, label, "handle");
        }
        let grab = if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        };
        let response = response.on_hover_cursor(grab);
        if response.dragged() {
            // Read outside `data_mut`: both take the context's lock.
            let delta = response.drag_delta();
            let screen = ui.ctx().screen_rect();
            ui.ctx().data_mut(|d| {
                let (offset, size) =
                    d.get_temp_mut_or_default::<(egui::Vec2, egui::Vec2)>(place_id(id));
                *offset = kept_on(screen, *size, *offset + delta);
            });
        }
        stopped |= response.drag_stopped();
    }
    stopped
}

#[derive(Default)]
pub(crate) struct State {
    stage: Stage,
    /// The palette asked for a note; capture once it has closed.
    requested: bool,
    recent: VecDeque<String>,
    seen_error: Option<String>,
    seen_status: String,
    list: Option<List>,
    /// The areas painted black in the last picture, in points, and the
    /// pixels per point it was taken at.
    blacked: (Vec<Rect>, f32),
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Capturing(Box<Capturing>),
    Writing(Box<Writing>),
}

struct Capturing {
    since: f64,
    draft: Draft,
    marks: Vec<Rect>,
    screen: egui::Vec2,
    /// The words painted in the frame the picture is taken of.
    words: Option<Vec<(String, Rect)>>,
    controls: Vec<(Rect, bool)>,
}

struct Writing {
    draft: Draft,
    memo: String,
    focus: bool,
    error: Option<String>,
    saving: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    picture: Option<egui::TextureHandle>,
    /// Words on the screen when it was taken, in points, so a box can say
    /// what it surrounds. Words in secret fields are left out.
    words: Vec<(String, Rect)>,
    /// What could be pressed or typed in on that screen, in points.
    controls: Vec<(Rect, bool)>,
    /// The lines for what is wrong and when it is done are open.
    more: bool,
    /// The picture is open large for drawing boxes; the boxes themselves
    /// are `draft.marks`.
    marking: bool,
    /// A box being drawn: where the drag started and where it is now, in
    /// points of the window.
    drawing: Option<(egui::Pos2, egui::Pos2)>,
    /// The box whose line takes the keys next frame.
    focus_box: Option<usize>,
    /// Said under the marking view's title, such as the box limit.
    hint: Option<String>,
}

struct List {
    bin: Bin,
    entries: Result<Vec<Entry>, String>,
    counts: (usize, usize),
    message: Option<String>,
}

impl List {
    fn read(root: &std::path::Path, bin: Bin, message: Option<String>) -> Self {
        Self {
            bin,
            entries: notes::list(root, bin).map_err(|error| format!("{error:#}")),
            counts: notes::counts(root),
            message,
        }
    }
}

/// The note dialog or the list is showing, so page keys must wait.
pub(crate) fn open(a: &Atlas) -> bool {
    !matches!(a.improvement.stage, Stage::Idle) || a.improvement.list.is_some()
}

/// Starts a note from a menu: the capture waits a frame so the menu that
/// was clicked is not in the picture.
pub(crate) fn request(a: &mut Atlas) {
    a.improvement.requested = true;
}

pub(crate) fn show_list(a: &mut Atlas) {
    a.improvement.list = Some(List::read(&a.root, Bin::Open, None));
}

/// Runs first in the frame: the shortcut works on every page, in the reader
/// and the editor too, but not mid-syllable or while a key is being chosen.
pub(crate) fn keys(a: &mut Atlas, ctx: &egui::Context) {
    if !matches!(a.improvement.stage, Stage::Idle)
        || a.desk.ime_preedit
        || a.desk.key_edit.is_some()
    {
        return;
    }
    let chord = a
        .prefs
        .layout
        .shortcuts
        .get(SHORTCUT)
        .and_then(|chord| crate::workspace::parse_key(chord));
    let pressed = chord
        .is_some_and(|(modifiers, key)| ctx.input_mut(|input| input.consume_key(modifiers, key)));
    if pressed || std::mem::take(&mut a.improvement.requested) {
        start(a, ctx);
    }
}

fn start(a: &mut Atlas, ctx: &egui::Context) {
    let draft = Draft {
        memo: String::new(),
        screen: screen_name(a),
        when: chrono::Local::now(),
        errors: a
            .improvement
            .recent
            .iter()
            .rev()
            .take(SAVED)
            .rev()
            .cloned()
            .collect(),
        details: details(a, ctx),
        image: None,
        secrets: crate::feeds_view::typed_secrets(&a.feed_view),
        marks: Vec::new(),
        scale: ctx.pixels_per_point(),
        problem: String::new(),
        goal: String::new(),
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
        Capture,
    )));
    a.improvement.stage = Stage::Capturing(Box::new(Capturing {
        since: ctx.input(|input| input.time),
        draft,
        marks: Vec::new(),
        screen: ctx.screen_rect().size(),
        words: None,
        controls: Vec::new(),
    }));
    ctx.request_repaint();
}

/// Where the user was: the page, then the open company and its tab, the
/// record or the section.
fn screen_name(a: &Atlas) -> String {
    let page = a.prefs.page.label(false);
    if let Some(section) = crate::research_library::Section::current(a) {
        return format!("리서치 라이브러리 · {}", section.label(false));
    }
    if a.prefs.page == Page::Themes {
        return format!("{page} · {}", crate::themes_view::place(a));
    }
    let stock = a
        .active_stock
        .as_ref()
        .and_then(|id| a.stocks.iter().find(|stock| &stock.id == id))
        .map(|stock| stock.name.trim().to_owned())
        .filter(|name| !name.is_empty());
    if let Some(name) = stock {
        return format!(
            "{page} · {name} · {}",
            crate::research_view::company_tab_label(a.desk.tab, false)
        );
    }
    if let Some(document) = &a.editor {
        let title = document.title.trim();
        let kind = document.kind.label(false);
        return if title.is_empty() {
            format!("{kind} 편집")
        } else {
            format!(
                "{kind} 편집 · {}",
                title.chars().take(40).collect::<String>()
            )
        };
    }
    if a.prefs.page == Page::Settings {
        return format!("{page} · {}", crate::settings::section_title(a));
    }
    page.to_owned()
}

fn details(a: &Atlas, ctx: &egui::Context) -> Vec<String> {
    let size = ctx.screen_rect().size();
    vec![
        format!("앱: Investment Atlas {}", env!("CARGO_PKG_VERSION")),
        format!(
            "창: {}×{} · 배율 {:.2}",
            size.x.round(),
            size.y.round(),
            ctx.pixels_per_point()
        ),
        format!("테마: {}", a.prefs.layout.theme.name()),
    ]
}

/// Runs last in the frame: notes the errors, takes the picture when it
/// arrives and draws the dialog and the list.
pub(crate) fn finish(a: &mut Atlas, ctx: &egui::Context) {
    track(a);
    // The list first, so a note taken over it opens on top and the words
    // on it are read with the rest of the screen.
    list(a, ctx);
    capture(a, ctx);
    dialog(a, ctx);
}

/// Keeps the last few errors shown in the error dialog or the status line.
fn track(a: &mut Atlas) {
    let mut fresh = Vec::new();
    if a.error != a.improvement.seen_error {
        if let Some(error) = &a.error {
            fresh.push(error.clone());
        }
        a.improvement.seen_error = a.error.clone();
    }
    if a.status != a.improvement.seen_status {
        if failure(&a.status) {
            fresh.push(a.status.clone());
        }
        a.improvement.seen_status = a.status.clone();
    }
    if fresh.is_empty() {
        return;
    }
    let secrets = crate::feeds_view::typed_secrets(&a.feed_view);
    let home = notes::home();
    let time = chrono::Local::now().format("%H:%M:%S");
    for text in fresh {
        let text = notes::redact(text.trim(), &secrets, home.as_deref());
        let repeated =
            a.improvement.recent.back().is_some_and(|last| {
                last.split_once(' ').map(|(_, rest)| rest) == Some(text.as_str())
            });
        if !text.is_empty() && !repeated {
            a.improvement.recent.push_back(format!("{time} {text}"));
        }
    }
    while a.improvement.recent.len() > KEPT {
        a.improvement.recent.pop_front();
    }
}

fn failure(status: &str) -> bool {
    ["실패", "오류", "못했", "못 했", "수 없", "failed", "error"]
        .iter()
        .any(|word| status.to_lowercase().contains(word))
        && !status.contains("오류 없음")
}

/// Paints the screen's secret fields black once the picture arrives, or
/// opens the dialog without one when it does not come.
fn capture(a: &mut Atlas, ctx: &egui::Context) {
    let Stage::Capturing(capturing) = &mut a.improvement.stage else {
        return;
    };
    capturing.marks.extend(secret_marks(ctx));
    if capturing.words.is_none() {
        capturing.words = Some(painted_words(ctx));
        capturing.controls = controls(ctx);
    }
    let image = ctx.input(|input| {
        input.events.iter().find_map(|event| match event {
            egui::Event::Screenshot {
                user_data, image, ..
            } if is_ours(user_data) => Some(image.clone()),
            _ => None,
        })
    });
    let waited = ctx.input(|input| input.time) - capturing.since;
    if image.is_none() && waited < CAPTURE_WAIT {
        ctx.request_repaint();
        return;
    }
    let Stage::Capturing(capturing) = std::mem::take(&mut a.improvement.stage) else {
        return;
    };
    let Capturing {
        mut draft,
        marks,
        screen,
        words,
        mut controls,
        ..
    } = *capturing;
    draft.image = image.map(|image| {
        let mut image = (*image).clone();
        let scale = image.size[0] as f32 / screen.x.max(1.);
        notes::blackout(&mut image, &marks, scale);
        a.improvement.blacked = (marks.clone(), scale);
        draft.scale = scale;
        Arc::new(image)
    });
    let mut words = words.unwrap_or_default();
    controls.retain(|(rect, _)| !marks.iter().any(|mark| mark.expand(3.).intersects(*rect)));
    words.retain(|(_, rect)| !marks.iter().any(|mark| mark.expand(3.).intersects(*rect)));
    let picture = draft.image.as_ref().map(|image| {
        ctx.load_texture(
            "improvement-note-picture",
            (**image).clone(),
            egui::TextureOptions::LINEAR,
        )
    });
    a.improvement.stage = Stage::Writing(Box::new(Writing {
        draft,
        memo: String::new(),
        focus: true,
        error: None,
        saving: None,
        picture,
        words,
        controls,
        more: false,
        marking: false,
        drawing: None,
        focus_box: None,
        hint: None,
    }));
}

/// The elements that took a press or a drag this frame, in points. Large
/// areas such as a page's background are left out. The second value is true
/// for a button: text that can be selected and fields also take a drag.
fn controls(ctx: &egui::Context) -> Vec<(Rect, bool)> {
    let screen = ctx.screen_rect();
    let found: Vec<(egui::LayerId, Rect, bool)> = ctx.viewport(|viewport| {
        viewport
            .this_pass
            .widgets
            .layers()
            .flat_map(|(layer, widgets)| {
                widgets
                    .iter()
                    .filter(|widget| widget.sense.interactive())
                    .map(|widget| {
                        let button = widget.sense.senses_click() && !widget.sense.senses_drag();
                        (*layer, widget.interact_rect, button)
                    })
            })
            .collect()
    });
    found
        .into_iter()
        .map(|(layer, rect, button)| {
            let rect = ctx
                .layer_transform_to_global(layer)
                .map_or(rect, |transform| transform * rect);
            (rect.intersect(screen), button)
        })
        .filter(|(rect, _)| {
            rect.width() >= 6. && rect.height() >= 6. && rect.area() < screen.area() * 0.3
        })
        .take(4000)
        .collect()
}

/// The element at `pos`: the control its word sits on when that control is
/// about the word's size, else the word itself, else the smallest control.
/// Returns its area, its name for the note and its words.
fn element_at(
    words: &[(String, Rect)],
    controls: &[(Rect, bool)],
    pos: egui::Pos2,
) -> Option<(Rect, String, String)> {
    let smallest =
        |rects: &mut dyn Iterator<Item = Rect>| rects.min_by(|a, b| a.area().total_cmp(&b.area()));
    let word = words
        .iter()
        .filter(|(_, rect)| rect.expand(2.).contains(pos))
        .min_by(|a, b| a.1.area().total_cmp(&b.1.area()));
    if let Some((text, area)) = word {
        // A card or a table row is far larger than the word pressed on it.
        let holder = smallest(
            &mut controls
                .iter()
                .filter(|(_, button)| *button)
                .map(|(rect, _)| *rect)
                .filter(|rect| {
                    rect.expand(1.).contains_rect(*area)
                        && rect.height() <= area.height() + 28.
                        && rect.width() <= area.width() + 90.
                        && (rect.width() > area.width() + 5. || rect.height() > area.height() + 5.)
                }),
        );
        let kind = if holder.is_some() { "버튼" } else { "글자" };
        return Some((
            holder.unwrap_or(*area),
            format!("{kind} ‘{text}’"),
            text.clone(),
        ));
    }
    let area = smallest(
        &mut controls
            .iter()
            .map(|(rect, _)| *rect)
            .filter(|rect| rect.contains(pos)),
    )?;
    let text = words_in(words, area).join(" ");
    let name = if text.is_empty() {
        "글자 없는 버튼이나 칸".to_owned()
    } else {
        format!("누르는 칸 ‘{}’", text.chars().take(40).collect::<String>())
    };
    Some((area, name, text))
}

/// The words painted so far this frame with where they show, in points.
fn painted_words(ctx: &egui::Context) -> Vec<(String, Rect)> {
    let screen = ctx.screen_rect();
    let layers: Vec<_> = ctx.memory(|memory| memory.layer_ids().collect());
    let transforms = layers
        .iter()
        .filter_map(|layer| {
            ctx.layer_transform_to_global(*layer)
                .map(|transform| (*layer, transform))
        })
        .collect();
    let shapes = ctx
        .graphics(|graphics| graphics.clone())
        .drain(&layers, &transforms);
    let mut words = Vec::new();
    for painted in shapes {
        collect_words(
            &painted.shape,
            painted.clip_rect.intersect(screen),
            &mut words,
        );
    }
    words
}

fn collect_words(shape: &egui::Shape, clip: Rect, words: &mut Vec<(String, Rect)>) {
    if words.len() >= 2000 {
        return;
    }
    match shape {
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_words(shape, clip, words);
            }
        }
        egui::Shape::Text(text) => {
            let line = text
                .galley
                .job
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let shown = text.visual_bounding_rect().intersect(clip);
            if !line.is_empty() && shown.is_positive() {
                words.push((line.chars().take(80).collect(), shown));
            }
        }
        _ => {}
    }
}

/// The words whose middle is in `rect`, top to bottom and left to right.
fn words_in(words: &[(String, Rect)], rect: Rect) -> Vec<String> {
    let mut inside: Vec<&(String, Rect)> = words
        .iter()
        .filter(|(_, word)| rect.contains(word.center()))
        .collect();
    inside.sort_by(|a, b| {
        (a.1.top() / 4.)
            .floor()
            .total_cmp(&(b.1.top() / 4.).floor())
            .then(a.1.left().total_cmp(&b.1.left()))
    });
    inside.into_iter().map(|(word, _)| word.clone()).collect()
}

/// Window points shown at `shown`: the boxes drawn over a picture of the
/// window, each with its number on a red tab.
fn paint_marks(
    ui: &egui::Ui,
    shown: Rect,
    window: egui::Vec2,
    marks: &[Mark],
    lit: Option<usize>,
    size: f32,
) {
    let factor = shown.width() / window.x.max(1.);
    let painter = ui.painter().with_clip_rect(shown.expand(size * 2.));
    let font = egui::FontId::proportional(size);
    for (index, mark) in marks.iter().enumerate() {
        let rect = Rect::from_min_max(
            shown.min + mark.rect.min.to_vec2() * factor,
            shown.min + mark.rect.max.to_vec2() * factor,
        );
        let width: f32 = if lit == Some(index) { 3. } else { 2. };
        painter.rect_stroke(
            rect,
            0.,
            egui::Stroke::new(width, notes::RED),
            egui::StrokeKind::Outside,
        );
        tab(&painter, rect, shown, index + 1, &font);
    }
}

/// A red tab with a white number at a box's top left corner, inside the
/// box when there is no room above it.
fn tab(painter: &egui::Painter, rect: Rect, within: Rect, number: usize, font: &egui::FontId) {
    let galley = painter.layout_no_wrap(number.to_string(), font.clone(), egui::Color32::WHITE);
    let size = galley.size() + egui::vec2(8., 2.);
    let top = if rect.top() - size.y - 2. >= within.top() {
        rect.top() - size.y - 2.
    } else {
        rect.top()
    };
    let left = (rect.left() - 2.)
        .min(within.right() - size.x)
        .max(within.left());
    let place = Rect::from_min_size(egui::pos2(left, top), size);
    painter.rect_filled(place, 3., notes::RED);
    painter.galley(
        place.center() - galley.size() * 0.5,
        galley,
        egui::Color32::WHITE,
    );
}

/// A number like the one on a box, in front of its line.
fn badge(ui: &mut egui::Ui, number: usize) {
    let font = egui::FontId::proportional(12.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22., 18.), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3., notes::RED);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        number.to_string(),
        font,
        egui::Color32::WHITE,
    );
}

#[derive(Clone, Default)]
struct Marks {
    pass: u64,
    rects: Vec<Rect>,
}

fn marks_id() -> egui::Id {
    egui::Id::new("improvement-note-secret-marks")
}

/// Marks a field whose value is a password, key or code: a note's picture
/// shows the area black.
pub(crate) fn mark_secret(ui: &egui::Ui, response: &egui::Response) {
    let ctx = ui.ctx();
    let mut rect = response.rect.intersect(ui.clip_rect());
    if !rect.is_positive() {
        return;
    }
    if let Some(transform) = ctx.layer_transform_to_global(ui.layer_id()) {
        rect = transform * rect;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let marks = data.get_temp_mut_or_default::<Marks>(marks_id());
        if marks.pass != pass {
            marks.pass = pass;
            marks.rects.clear();
        }
        marks.rects.push(rect);
    });
}

fn secret_marks(ctx: &egui::Context) -> Vec<Rect> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|data| data.get_temp::<Marks>(marks_id()))
        .filter(|marks| marks.pass == pass)
        .map(|marks| marks.rects)
        .unwrap_or_default()
}

fn dialog(a: &mut Atlas, ctx: &egui::Context) {
    let Stage::Writing(writing) = &mut a.improvement.stage else {
        return;
    };
    let ime = a.desk.ime_preedit;
    if let Some(result) = writing
        .saving
        .as_ref()
        .and_then(|receiver| receiver.try_recv().ok())
    {
        writing.saving = None;
        match result {
            Ok(_) => {
                let open = notes::counts(&a.root).0;
                a.improvement.stage = Stage::Idle;
                a.status = format!("개선 메모를 저장했습니다 · 개선요청 {open}건");
                if let Some(list) = &a.improvement.list {
                    let bin = list.bin;
                    a.improvement.list = Some(List::read(&a.root, bin, None));
                }
                return;
            }
            Err(error) => writing.error = Some(error),
        }
    }
    if writing.marking {
        marking(ctx, writing, ime);
        return;
    }
    let width = (ctx.screen_rect().width() - 48.).clamp(280., 480.);
    // The picture gives way first, so a low window keeps the buttons.
    let lines = (writing.draft.marks.len() as f32 * 26.).min(BOX_LINES);
    let others = 380.
        + lines
        + if writing.more { 124. } else { 0. }
        + if writing.draft.errors.is_empty() {
            0.
        } else {
            44.
        };
    let tall = (ctx.screen_rect().height() - others).clamp(56., 180.);
    let mut save = false;
    let mut cancel = false;
    let mut mark = false;
    let modal_id = egui::Id::new("improvement-note");
    let shown = movable(ctx, modal_id)
        .show(ctx, |ui| {
            ui.set_width(width);
            let top = ui.cursor().top();
            ui.label(theme::headline("개선 메모", 22.));
            ui.weak(format!(
                "{} · {}",
                writing.draft.screen,
                writing.draft.when.format("%H:%M")
            ));
            // The title and the line under it move the dialog, so the
            // screen behind it can be seen while writing.
            let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
            // Grabbing the title takes the focus from the memo; it returns
            // once the dialog is put down, so writing goes on.
            if handle(ui, modal_id, "개선 메모 옮기기", &[rect]) {
                writing.focus = true;
            }
            ui.add_space(8.);
            if let Some(picture) = &writing.picture {
                let size = picture.size_vec2();
                let scale = (width / size.x).min(tall / size.y).min(1.);
                let idle = writing.saving.is_none();
                let shown = ui.add(
                    egui::Image::new((picture.id(), size * scale))
                        .corner_radius(6)
                        .sense(if idle {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        }),
                );
                let window = size / writing.draft.scale.max(0.01);
                paint_marks(ui, shown.rect, window, &writing.draft.marks, None, 10.);
                crate::ui_audit::mark(ui, &shown, "개선 메모 화면", "image");
                let opened = shown
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("눌러서 고칠 곳에 빨간 상자를 그립니다")
                    .clicked();
                ui.add_space(4.);
                let boxes = writing.draft.marks.len();
                ui.horizontal(|ui| {
                    let label = if boxes == 0 {
                        "사진에 표시하기"
                    } else {
                        "표시 고치기"
                    };
                    let button = ui.add_enabled(idle, egui::Button::new(label));
                    crate::ui_audit::mark(ui, &button, label, "button");
                    mark |= opened || button.clicked();
                    ui.weak(if boxes == 0 {
                        "고칠 곳을 눌러 번호를 붙이고 바꿀 점을 고릅니다".to_owned()
                    } else {
                        format!("상자 {boxes}곳")
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("improvement-box-lines")
                    .max_height(BOX_LINES)
                    .min_scrolled_height(BOX_LINES)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                for (index, item) in writing.draft.marks.iter().enumerate() {
                    ui.horizontal(|ui| {
                        badge(ui, index + 1);
                        let wish = item.wish();
                        let text = match (item.ask, wish.is_empty()) {
                            (_, true) => RichText::new("할 일이 비어 있습니다")
                                .color(ui.visuals().warn_fg_color),
                            (Some(ask), false) => {
                                RichText::new(format!("[{}] {wish}", ask.label()))
                            }
                            (None, false) => RichText::new(wish),
                        };
                        ui.add(egui::Label::new(text).truncate());
                    });
                }
                    });
            } else {
                ui.weak("화면을 캡처하지 못해 메모만 저장합니다.");
            }
            ui.add_space(8.);
            let id = ui.make_persistent_id("improvement-memo");
            // Enter is taken before the field sees it; the text it commits
            // with a Korean syllable lands in the field below first.
            let enter = crate::stock_suggest::take_enter(ui, id, ime);
            let field = ui.add(
                theme::field(&mut writing.memo)
                    .id(id)
                    .hint_text("무엇을 고치면 좋을까요? 한 줄로 적어 주세요")
                    .desired_width(width)
                    .interactive(writing.saving.is_none()),
            );
            crate::ui_audit::mark(ui, &field, "improvement-memo", "text");
            if std::mem::take(&mut writing.focus) {
                field.request_focus();
            }
            more_lines(ui, writing, width);
            let ready = has_words(writing) && writing.saving.is_none();
            save |= enter && ready;
            ui.add_space(6.);
            let errors = &writing.draft.errors;
            if errors.is_empty() {
                ui.weak("최근 오류 없음");
            } else {
                ui.weak(format!("최근 오류 {}건을 함께 저장합니다", errors.len()));
                for error in errors.iter().rev().take(2) {
                    ui.add(
                        egui::Label::new(RichText::new(error).small().weak())
                            .truncate(),
                    );
                }
            }
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "비밀번호·인증 키 입력칸은 사진에서 검게 가리고, 글 속의 키는 [가림]으로 바꿔 저장합니다.",
                    )
                    .small()
                    .weak(),
                )
                .wrap(),
            );
            if let Some(error) = &writing.error {
                ui.add_space(4.);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("저장하지 못했습니다. {error}"))
                            .color(ui.visuals().error_fg_color),
                    )
                    .wrap(),
                );
            }
            ui.add_space(10.);
            ui.horizontal(|ui| {
                let button = ui.add_enabled(ready, theme::primary_button(ui, "저장"));
                crate::ui_audit::mark(ui, &button, "개선 메모 저장", "button");
                save |= button.clicked();
                cancel = ui.button("취소").clicked();
                if writing.saving.is_some() {
                    ui.spinner();
                    ui.weak("저장 중…");
                }
            });
            if writing.saving.is_none()
                && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                cancel = true;
            }
        });
    measured(ctx, modal_id, shown.response.rect);
    if cancel && writing.saving.is_none() {
        a.improvement.stage = Stage::Idle;
        a.status = "개선 메모를 취소했습니다".into();
        return;
    }
    if mark && writing.saving.is_none() {
        writing.marking = true;
        writing.hint = None;
        writing.focus_box = None;
        ctx.request_repaint();
        return;
    }
    if save && writing.saving.is_none() && has_words(writing) {
        let mut draft = writing.draft.clone();
        draft.memo = writing.memo.trim().to_owned();
        for item in &mut draft.marks {
            item.words = words_in(&writing.words, item.rect);
        }
        // With only boxes written, the first box's line names the note.
        if draft.memo.is_empty() {
            draft.memo = draft
                .marks
                .iter()
                .map(Mark::wish)
                .find(|wish| !wish.is_empty())
                .unwrap_or_default();
        }
        let root = a.root.clone();
        let (sender, receiver) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = notes::save(&root, &draft).map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            context.request_repaint();
        });
        writing.saving = Some(receiver);
        writing.error = None;
    }
    if writing.saving.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// Height the boxes' lines take in the note before they scroll.
const BOX_LINES: f32 = 104.;

/// The memo or a box's line says what to change.
fn has_words(writing: &Writing) -> bool {
    !writing.memo.trim().is_empty()
        || writing
            .draft
            .marks
            .iter()
            .any(|item| !item.wish().is_empty())
}

/// The optional lines that make a request exact: what is wrong now and what
/// must be true once it is fixed.
fn more_lines(ui: &mut egui::Ui, writing: &mut Writing, width: f32) {
    ui.add_space(4.);
    if !writing.more {
        let button = ui.add(egui::Button::new("＋ 더 구체적으로").frame(false));
        crate::ui_audit::mark(ui, &button, "더 구체적으로", "button");
        if button
            .on_hover_text("지금 불편한 점과, 어떻게 되면 끝난 것인지 적습니다")
            .clicked()
        {
            writing.more = true;
        }
        return;
    }
    let idle = writing.saving.is_none();
    for (label, hint, text) in [
        (
            "지금 불편한 점",
            "예: 목록이 길어 원하는 글을 찾기 어려움",
            &mut writing.draft.problem,
        ),
        (
            "이렇게 되면 완료",
            "예: 테마를 누르면 그 테마 글만 보임",
            &mut writing.draft.goal,
        ),
    ] {
        ui.label(RichText::new(label).small().weak());
        let field = ui.add(
            theme::field(text)
                .hint_text(hint)
                .desired_width(width)
                .interactive(idle),
        );
        crate::ui_audit::mark(ui, &field, label, "text");
    }
}

/// The picture large, to box elements by pressing them or areas by dragging,
/// with the change each box asks for beside it. Esc and 완료 return to the note with the boxes kept.
fn marking(ctx: &egui::Context, writing: &mut Writing, ime: bool) {
    let Some(picture) = writing.picture.clone() else {
        writing.marking = false;
        return;
    };
    let screen = ctx.screen_rect();
    let window = picture.size_vec2() / writing.draft.scale.max(0.01);
    let width = (screen.width() - 64.).max(320.);
    let height = (screen.height() - 64.).max(240.);
    let mut close = false;
    let mut undo = false;
    let mut clear = false;
    let mut remove = None;
    let mut lit = None;
    egui::Modal::new(egui::Id::new("improvement-note-marking")).show(ctx, |ui| {
        ui.set_width(width);
        let top = ui.cursor().top();
        let any = !writing.draft.marks.is_empty();
        ui.horizontal(|ui| {
            ui.label(theme::headline("사진에 표시", 20.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let done = ui.add(theme::primary_button(ui, "완료"));
                crate::ui_audit::mark(ui, &done, "표시 완료", "button");
                close |= done.clicked();
                clear = ui
                    .add_enabled(any, egui::Button::new("모두 지우기"))
                    .clicked();
                undo = ui
                    .add_enabled(any, egui::Button::new("되돌리기"))
                    .on_hover_text("마지막 상자를 지웁니다")
                    .clicked();
            });
        });
        let hint = writing.hint.clone().unwrap_or_else(|| {
            "사진에서 고칠 곳을 누르면 그 자리에 상자가 생깁니다. 넓은 곳은 끌어서 감싸세요. 번호마다 바꿀 종류를 고르고 할 일을 적습니다."
                .to_owned()
        });
        ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
        ui.add_space(8.);
        let column = (width * 0.34).clamp(220., 400.);
        let room = egui::vec2(
            width - column - 16.,
            height - (ui.cursor().top() - top),
        );
        let fit = (room.x / window.x).min(room.y / window.y).clamp(0.05, 1.);
        let size = window * fit;
        ui.horizontal_top(|ui| {
            let (shown, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            egui::Image::new((picture.id(), size))
                .corner_radius(4)
                .paint_at(ui, shown);
            crate::ui_audit::mark(ui, &response, "표시할 사진", "image");
            let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
            let to_window = |pos: egui::Pos2| {
                ((pos.clamp(shown.min, shown.max) - shown.min) / fit).to_pos2()
            };
            // The element under the pointer is outlined before it is pressed.
            let under = response
                .hover_pos()
                .filter(|_| writing.drawing.is_none())
                .and_then(|pos| element_at(&writing.words, &writing.controls, to_window(pos)));
            if let Some((area, ..)) = &under {
                let area = Rect::from_min_max(
                    shown.min + area.min.to_vec2() * fit,
                    shown.min + area.max.to_vec2() * fit,
                );
                ui.painter().rect_stroke(
                    area.expand(2.).intersect(shown),
                    2.,
                    egui::Stroke::new(1.5_f32, notes::RED.gamma_multiply(0.55)),
                    egui::StrokeKind::Outside,
                );
            }
            if response.clicked() {
                match under {
                    None => {
                        writing.hint = Some(
                            "이 자리에는 고를 요소가 없고, 상자로 삼기에는 너무 작습니다. 끌어서 감싸 주세요."
                                .into(),
                        );
                    }
                    Some((area, target, text)) => {
                        let bounds = Rect::from_min_size(egui::Pos2::ZERO, window);
                        let mut mark = Mark::new(area.expand(3.).intersect(bounds));
                        mark.target = target;
                        mark.from = text;
                        writing.add(mark);
                    }
                }
            }
            if response.drag_started() {
                if let Some(origin) = ui.input(|input| input.pointer.press_origin()) {
                    writing.drawing = Some((to_window(origin), to_window(origin)));
                }
            }
            if response.dragged() || response.drag_stopped() {
                let latest = ui.input(|input| input.pointer.latest_pos());
                if let (Some((_, end)), Some(pos)) = (&mut writing.drawing, latest) {
                    *end = to_window(pos);
                }
            }
            if response.drag_stopped() {
                if let Some((from, to)) = writing.drawing.take() {
                    let rect = Rect::from_two_pos(from, to);
                    if rect.width() < 6. || rect.height() < 6. {
                        writing.hint = Some("상자가 너무 작습니다. 조금 더 크게 끌어 주세요.".into());
                    } else {
                        let mut mark = Mark::new(rect);
                        // A box around one short text means that text.
                        if let [word] = words_in(&writing.words, rect).as_slice() {
                            mark.from.clone_from(word);
                        }
                        writing.add(mark);
                    }
                }
            }
            ui.add_space(16.);
            ui.vertical(|ui| {
                ui.set_width(column);
                if writing.draft.marks.is_empty() {
                    page_kit::empty(
                        ui,
                        "아직 상자가 없습니다",
                        "사진에서 고칠 버튼이나 글자를 누르면 1번 상자가 생기고, 여기에 바꿀 점을 고르고 적는 칸이 열립니다.",
                    );
                }
                let focus = writing.focus_box.take();
                let mut next = None;
                egui::ScrollArea::vertical()
                    .max_height(size.y.max(120.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, item) in writing.draft.marks.iter_mut().enumerate() {
                            let row = ui.vertical(|ui| {
                                let line = mark_line(ui, index, item, focus == Some(index), ime);
                                if line.next {
                                    next = Some(index + 1);
                                }
                                if line.remove {
                                    remove = Some(index);
                                }
                            });
                            if row.response.contains_pointer() {
                                lit = Some(index);
                            }
                        }
                    });
                // Enter goes on to the next box's line.
                if let Some(index) = next.filter(|index| *index < writing.draft.marks.len()) {
                    writing.focus_box = Some(index);
                }
            });
            let mut shown_marks = writing.draft.marks.clone();
            if let Some((from, to)) = writing.drawing {
                shown_marks.push(Mark::new(Rect::from_two_pos(from, to)));
            }
            paint_marks(ui, shown, window, &shown_marks, lit, 12.);
        });
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
    });
    if let Some(index) = remove {
        writing.draft.marks.remove(index);
    } else if undo {
        writing.draft.marks.pop();
    } else if clear {
        writing.draft.marks.clear();
    }
    if close {
        writing.marking = false;
        writing.drawing = None;
        writing.focus = true;
    }
    if writing.focus_box.is_some() || writing.drawing.is_some() {
        ctx.request_repaint();
    }
}

impl Writing {
    /// Adds a box and gives its line the keys. An element that is boxed
    /// already is not boxed twice; its line is shown instead.
    fn add(&mut self, mark: Mark) {
        let marks = &mut self.draft.marks;
        if let Some(index) = marks.iter().position(|old| old.rect == mark.rect) {
            self.focus_box = Some(index);
        } else if marks.len() >= notes::MAX_MARKS {
            self.hint = Some(format!(
                "상자는 {}곳까지 그릴 수 있습니다.",
                notes::MAX_MARKS
            ));
            return;
        } else {
            marks.push(mark);
            self.focus_box = Some(marks.len() - 1);
        }
        self.hint = None;
    }
}

#[derive(Default)]
struct Line {
    next: bool,
    remove: bool,
}

/// One box beside the picture: its number and element, the kind of change
/// and the line that says it.
fn mark_line(ui: &mut egui::Ui, index: usize, item: &mut Mark, focus: bool, ime: bool) -> Line {
    let mut line = Line::default();
    let number = index + 1;
    if index > 0 {
        ui.add_space(8.);
    }
    ui.horizontal(|ui| {
        badge(ui, number);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            line.remove = ui
                .small_button("×")
                .on_hover_text(format!("{number}번 상자 지우기"))
                .clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let name = if item.target.is_empty() {
                    "끌어서 그린 상자"
                } else {
                    &item.target
                };
                ui.add(egui::Label::new(RichText::new(name).weak()).truncate());
            });
        });
    });
    let before = item.ask;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
        for ask in Ask::ALL {
            let on = item.ask == Some(ask);
            let chip = ui.add(
                egui::Button::new(RichText::new(ask.label()).size(12.5))
                    .selected(on)
                    .corner_radius(8),
            );
            crate::ui_audit::mark(ui, &chip, &format!("{number}번 {}", ask.label()), "toggle");
            if chip.clicked() {
                item.ask = (!on).then_some(ask);
            }
        }
    });
    let id = egui::Id::new("improvement-mark").with(index);
    let to = id.with("to");
    let words = item.ask == Some(Ask::Text);
    if words {
        for (label, text, own) in [
            ("지금", &mut item.from, id.with("from")),
            ("바꿀 글자", &mut item.to, to),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [62., 20.],
                    egui::Label::new(RichText::new(label).small().weak()),
                );
                let enter = own == to && crate::stock_suggest::take_enter(ui, own, ime);
                let field = ui.add(
                    theme::field(text)
                        .id(own)
                        .desired_width(ui.available_width().max(80.)),
                );
                crate::ui_audit::mark(ui, &field, &format!("{number}번 {label}"), "text");
                if enter {
                    line.next = true;
                    field.surrender_focus();
                }
            });
        }
    }
    let hint = item.ask.map_or_else(
        || format!("{number}번에서 고칠 점"),
        |ask| ask.hint().to_owned(),
    );
    let enter = crate::stock_suggest::take_enter(ui, id, ime);
    let field = ui.add(
        theme::field(&mut item.note)
            .id(id)
            .hint_text(hint)
            .desired_width(ui.available_width().max(80.)),
    );
    crate::ui_audit::mark(ui, &field, &format!("improvement-mark-{number}"), "text");
    if enter {
        line.next = true;
        field.surrender_focus();
    }
    // A new box, or a newly chosen kind, puts the keys where its line goes.
    if focus || (item.ask != before && item.ask.is_some()) {
        let first = if words { to } else { id };
        ui.memory_mut(|memory| memory.request_focus(first));
        if focus {
            field.scroll_to_me(None);
        }
    }
    line
}

fn list(a: &mut Atlas, ctx: &egui::Context) {
    let Some(list) = &mut a.improvement.list else {
        return;
    };
    let writing = !matches!(a.improvement.stage, Stage::Idle);
    let screen = ctx.screen_rect();
    let width = (screen.width() - 48.).clamp(300., 640.);
    let mut action = None;
    let modal_id = egui::Id::new("improvement-notes");
    let sheet = list.bin == Bin::Open
        && list
            .entries
            .as_ref()
            .is_ok_and(|entries| !entries.is_empty());
    let modal = movable(ctx, modal_id).show(ctx, |ui| {
        ui.set_width(width);
        let top = ui.cursor().top();
        let buttons = ui
            .horizontal(|ui| {
                ui.label(theme::headline("개선 메모", 22.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("닫기").clicked() {
                        action = Some(ListAction::Close);
                    }
                    let folder = ui.button("폴더 열기");
                    crate::ui_audit::mark(ui, &folder, "개선 메모 폴더 열기", "button");
                    if folder.clicked() {
                        action = Some(ListAction::Folder);
                    }
                    if !sheet {
                        return folder.rect.left();
                    }
                    let copy = ui.button("지시서 복사").on_hover_text(
                        "개선요청을 번호 붙인 Markdown 한 편으로 복사합니다. 사진은 폴더에서 따로 붙이세요.",
                    );
                    crate::ui_audit::mark(ui, &copy, "지시서 복사", "button");
                    if copy.clicked() {
                        action = Some(ListAction::Sheet);
                    }
                    copy.rect.left()
                })
                .inner
            })
            .inner;
        let title_bottom = ui.cursor().top();
        ui.weak("F12로 남긴 화면과 메모입니다. 처리한 항목은 완료로 옮기세요.");
        // The title row up to the buttons and the line under it move the
        // list.
        let x = ui.max_rect().x_range();
        let gap = ui.spacing().item_spacing.x;
        let title = Rect::from_x_y_ranges(x.min..=buttons - gap, top..=title_bottom);
        let line = Rect::from_x_y_ranges(x, title_bottom..=ui.cursor().top());
        handle(ui, modal_id, "개선 메모 목록 옮기기", &[title, line]);
        ui.add_space(8.);
        let labels = [
            format!("개선요청 {}", list.counts.0),
            format!("완료 {}", list.counts.1),
        ];
        let labels = [labels[0].as_str(), labels[1].as_str()];
        if let Some(index) = page_kit::segmented(ui, &labels, usize::from(list.bin == Bin::Done)) {
            action = Some(ListAction::Switch(if index == 1 {
                Bin::Done
            } else {
                Bin::Open
            }));
        }
        if let Some(message) = &list.message {
            ui.add_space(6.);
            ui.weak(message);
        }
        ui.add_space(8.);
        match &list.entries {
            Err(error) => {
                if page_kit::banner(
                    ui,
                    &format!("목록을 읽지 못했습니다. {error}"),
                    ui.visuals().error_fg_color,
                    "다시 읽기",
                ) {
                    action = Some(ListAction::Reload);
                }
            }
            Ok(entries) if entries.is_empty() => {
                let (title, note) = match list.bin {
                    Bin::Open => (
                        "개선요청이 없습니다",
                        "어느 화면에서든 F12를 누르면 지금 화면과 한 줄 메모를 남깁니다.",
                    ),
                    Bin::Done => (
                        "완료한 메모가 없습니다",
                        "처리한 개선요청을 완료로 옮기면 여기에 모입니다.",
                    ),
                };
                page_kit::empty(ui, title, note);
            }
            Ok(entries) => {
                let height = (screen.height() - 260.).max(160.);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    // Without this one tall row is cut at 64 points.
                    .min_scrolled_height(height.min(360.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, entry) in entries.iter().enumerate() {
                            if index > 0 {
                                page_kit::rule(ui);
                            }
                            if let Some(chosen) = row(ui, entry, list.bin) {
                                action = Some(chosen);
                            }
                        }
                    });
            }
        }
    });
    measured(ctx, modal_id, modal.response.rect);
    if action.is_none() && !writing && modal.should_close() {
        action = Some(ListAction::Close);
    }
    let root = a.root.clone();
    match action {
        None => {}
        Some(ListAction::Close) => a.improvement.list = None,
        Some(ListAction::Switch(bin)) => {
            a.improvement.list = Some(List::read(&root, bin, None));
        }
        Some(ListAction::Reload) => {
            let bin = list.bin;
            a.improvement.list = Some(List::read(&root, bin, None));
        }
        Some(ListAction::Folder) => {
            let opened = notes::ensure_folders(&root).and_then(|folder| notes::open(&folder));
            if let Err(error) = opened {
                list.message = Some(format!("폴더를 열지 못했습니다. {error:#}"));
            }
        }
        Some(ListAction::Sheet) => {
            if let Ok(entries) = &list.entries {
                ctx.copy_text(notes::instructions(list.bin, entries, chrono::Local::now()));
                list.message = Some(format!(
                    "지시서를 복사했습니다 · {} {}건. 사진은 폴더 열기에서 찾아 함께 붙이세요.",
                    list.bin.name(),
                    entries.len()
                ));
            }
        }
        Some(ListAction::One(entry)) => {
            let now = chrono::Local::now();
            ctx.copy_text(notes::instructions(
                list.bin,
                std::slice::from_ref(&*entry),
                now,
            ));
            list.message = Some(format!("‘{}’ 지시서를 복사했습니다", entry.memo));
        }
        Some(ListAction::Picture(path)) => {
            if let Err(error) = notes::open(&path) {
                list.message = Some(format!("사진을 열지 못했습니다. {error:#}"));
            }
        }
        Some(ListAction::Move(folder, to)) => {
            let bin = list.bin;
            let message = match notes::move_note(&root, &folder, to) {
                Ok(_) => format!("{} 옮겼습니다", to.towards()),
                Err(error) => format!("옮기지 못했습니다. {error:#}"),
            };
            a.improvement.list = Some(List::read(&root, bin, Some(message)));
        }
    }
}

enum ListAction {
    Close,
    Folder,
    Sheet,
    Reload,
    Switch(Bin),
    Picture(PathBuf),
    /// Copies the instruction sheet of one note.
    One(Box<Entry>),
    Move(PathBuf, Bin),
}

fn row(ui: &mut egui::Ui, entry: &Entry, bin: Bin) -> Option<ListAction> {
    let mut action = None;
    page_kit::row(ui, |ui| {
        let buttons = 250.;
        ui.allocate_ui_with_layout(
            egui::vec2((ui.available_width() - buttons).max(120.), 0.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.add(egui::Label::new(RichText::new(&entry.memo).strong()).truncate());
                let mut line = vec![entry.screen.clone(), entry.when.clone()];
                line.retain(|part| !part.is_empty());
                line.push(if entry.errors == 0 {
                    "오류 없음".into()
                } else {
                    format!("오류 {}건", entry.errors)
                });
                if entry.marks > 0 {
                    line.push(format!("표시 {}곳", entry.marks));
                }
                line.extend(entry.asks.iter().map(|ask| (*ask).to_owned()));
                if !entry.image {
                    line.push("사진 없음".into());
                }
                ui.add(egui::Label::new(RichText::new(line.join(" · ")).small().weak()).truncate());
                if !entry.goal.is_empty() {
                    let goal = format!("완료 기준: {}", entry.goal);
                    ui.add(egui::Label::new(RichText::new(goal).small()).truncate());
                }
                if entry.blank > 0 {
                    let blank = format!("할 일이 빈 상자 {}곳", entry.blank);
                    let color = ui.visuals().warn_fg_color;
                    ui.label(RichText::new(blank).small().color(color));
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (label, to) = match bin {
                Bin::Open => ("완료로 옮기기", Bin::Done),
                Bin::Done => ("다시 요청으로", Bin::Open),
            };
            let moved = ui.button(label);
            crate::ui_audit::mark(ui, &moved, label, "button");
            if moved.clicked() {
                action = Some(ListAction::Move(entry.folder.clone(), to));
            }
            let copy = ui
                .button("복사")
                .on_hover_text("이 메모 하나만 지시서로 복사합니다");
            crate::ui_audit::mark(ui, &copy, "이 지시서 복사", "button");
            if copy.clicked() {
                action = Some(ListAction::One(Box::new(entry.clone())));
            }
            if entry.image {
                let picture = ui.button("사진 열기");
                crate::ui_audit::mark(ui, &picture, "사진 열기", "button");
                if picture.clicked() {
                    action = Some(ListAction::Picture(entry.shown_path()));
                }
            }
        });
    });
    action
}

/// UI audit: closes the dialog and the list so each scenario starts plain.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reset(a: &mut Atlas) {
    a.improvement.stage = Stage::Idle;
    a.improvement.requested = false;
    a.improvement.list = None;
}

/// UI audit: removes the notes folder, and with `blocked` puts a file where
/// 개선요청 should be so saving and listing fail.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_fixture(a: &mut Atlas, blocked: bool) -> anyhow::Result<()> {
    audit_reset(a);
    let folder = a.root.join(notes::FOLDER);
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    if blocked {
        std::fs::create_dir_all(&folder)?;
        std::fs::write(Bin::Open.dir(&a.root), "검토용: 폴더 자리에 놓인 파일")?;
    }
    Ok(())
}

/// UI audit: the newest note leaves `secret` out of its text and its
/// picture is black where the secret fields were.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_check(a: &Atlas, secret: &str) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let entries = notes::list(&a.root, Bin::Open)?;
    let entry = entries.first().context("저장된 개선 메모가 없습니다.")?;
    let text = std::fs::read_to_string(entry.folder.join("메모.md"))?;
    anyhow::ensure!(!text.contains(secret), "메모.md에 비밀값이 남았습니다.");
    anyhow::ensure!(entry.image, "화면 사진이 저장되지 않았습니다.");
    let (rects, scale) = &a.improvement.blacked;
    anyhow::ensure!(
        rects.len() >= 3,
        "가릴 입력칸이 {}개만 표시됐습니다.",
        rects.len()
    );
    let picture = image::open(entry.image_path())?.to_rgba8();
    for rect in rects {
        let center = rect.center() * *scale;
        let pixel = picture.get_pixel(center.x as u32, center.y as u32).0;
        anyhow::ensure!(pixel == [0, 0, 0, 255], "가린 칸의 사진이 검지 않습니다.");
    }
    // The copy with the box keeps every secret field covered: black, or
    // red where the box's line crosses it.
    anyhow::ensure!(
        entry.marks == 1 && entry.marked && text.contains("## 표시"),
        "표시한 상자가 저장되지 않았습니다."
    );
    let marked = image::open(entry.shown_path())?.to_rgba8();
    let (width, height) = marked.dimensions();
    for rect in rects {
        let inner = rect.shrink(2.);
        for row in 0..5 {
            for column in 0..5 {
                let at = (inner.min
                    + inner.size() * egui::vec2(column as f32 / 4., row as f32 / 4.))
                    * *scale;
                let pixel = marked
                    .get_pixel((at.x as u32).min(width - 1), (at.y as u32).min(height - 1))
                    .0;
                anyhow::ensure!(
                    pixel == [0, 0, 0, 255] || pixel == notes::RED.to_array(),
                    "표시한 사진에서 가린 칸이 드러났습니다."
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App as _;

    #[test]
    fn only_failure_lines_count_as_errors() {
        assert!(failure("저장 실패: 디스크가 가득 찼습니다"));
        assert!(failure("PDF를 열지 못했습니다"));
        assert!(failure("Sync failed"));
        assert!(!failure("개선 메모를 저장했습니다 · 개선요청 2건"));
        assert!(!failure("자동 저장"));
    }

    fn atlas(dir: &std::path::Path, ctx: &egui::Context) -> Atlas {
        crate::theme::install_fonts(ctx);
        let db = crate::database::Database::open(dir).unwrap();
        Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db)
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn f12_saves_the_screen_with_the_secret_field_black_and_no_secret_text() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = atlas(dir.path(), &ctx);
        a.error = Some("로그인 실패: api_hash=0123456789abcdef0123456789abcdef".into());
        let secret = std::cell::Cell::new(Rect::NOTHING);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400., 300.));
        let frame = |a: &mut Atlas, events: Vec<egui::Event>, time: f64| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(screen),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    keys(a, ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(40.);
                        let mut text = "hunter2".to_owned();
                        let field = ui.add(egui::TextEdit::singleline(&mut text));
                        mark_secret(ui, &field);
                        secret.set(field.rect);
                    });
                    finish(a, ctx);
                },
            )
        };
        frame(&mut a, vec![], 0.);
        let asked = frame(&mut a, vec![key(egui::Key::F12)], 0.1);
        assert!(matches!(a.improvement.stage, Stage::Capturing(_)));
        let commands = &asked.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.iter().any(|command| matches!(
            command,
            egui::ViewportCommand::Screenshot(data) if is_ours(data)
        )));
        let screenshot = egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: egui::UserData::new(Capture),
            image: Arc::new(egui::ColorImage::new([800, 600], egui::Color32::WHITE)),
        };
        frame(&mut a, vec![screenshot], 0.2);
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("the dialog opens once the picture arrives");
        };
        assert_eq!(writing.draft.errors.len(), 1);
        assert!(!writing.draft.errors[0].contains("0123456789abcdef"));
        frame(
            &mut a,
            vec![egui::Event::Text("정렬 버튼이 안 보임".into())],
            0.3,
        );
        frame(&mut a, vec![key(egui::Key::Enter)], 0.4);

        for step in 0..200 {
            if matches!(a.improvement.stage, Stage::Idle) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            frame(&mut a, vec![], 0.5 + f64::from(step) * 0.01);
        }
        assert!(matches!(a.improvement.stage, Stage::Idle));
        assert_eq!(a.status, "개선 메모를 저장했습니다 · 개선요청 1건");
        let saved = notes::list(&a.root, Bin::Open).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].memo, "정렬 버튼이 안 보임");
        assert_eq!(saved[0].errors, 1);
        let text = std::fs::read_to_string(saved[0].folder.join("메모.md")).unwrap();
        assert!(!text.contains("0123456789abcdef"), "{text}");
        let picture = image::open(saved[0].image_path()).unwrap().to_rgba8();
        assert_eq!(picture.dimensions(), (800, 600));
        let center = secret.get().center() * 2.;
        assert_eq!(
            picture.get_pixel(center.x as u32, center.y as u32).0,
            [0, 0, 0, 255]
        );
        assert_eq!(picture.get_pixel(4, 4).0, [255, 255, 255, 255]);
        a.on_exit(None);
    }

    /// Where the shapes show the picture with `texture`.
    fn picture_at(output: &egui::FullOutput, texture: egui::TextureId) -> Option<Rect> {
        fn find(shape: &egui::Shape, texture: egui::TextureId) -> Option<Rect> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, texture)),
                shape if shape.texture_id() == texture => Some(shape.visual_bounding_rect()),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|clipped| find(&clipped.shape, texture))
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn boxes_drawn_on_the_picture_save_with_their_lines_and_the_words_inside() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = atlas(dir.path(), &ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 700.));
        let mut time = 0.;
        let mut frame = |a: &mut Atlas, events: Vec<egui::Event>| {
            time += 0.05;
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(screen),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    keys(a, ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.put(
                            Rect::from_min_size(egui::pos2(200., 105.), egui::vec2(90., 20.)),
                            egui::Label::new("정렬 버튼"),
                        );
                        ui.put(
                            Rect::from_min_size(egui::pos2(600., 400.), egui::vec2(90., 20.)),
                            egui::Label::new("상자 밖 글자"),
                        );
                        let mut text = "hunter2".to_owned();
                        let field = ui.put(
                            Rect::from_min_size(egui::pos2(110., 135.), egui::vec2(80., 20.)),
                            egui::TextEdit::singleline(&mut text),
                        );
                        mark_secret(ui, &field);
                    });
                    finish(a, ctx);
                },
            )
        };
        frame(&mut a, vec![]);
        frame(&mut a, vec![key(egui::Key::F12)]);
        let screenshot = egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: egui::UserData::new(Capture),
            image: Arc::new(egui::ColorImage::new([2000, 1400], egui::Color32::WHITE)),
        };
        frame(&mut a, vec![screenshot]);
        let texture = {
            let Stage::Writing(writing) = &a.improvement.stage else {
                panic!("the dialog opens once the picture arrives");
            };
            assert_eq!(writing.draft.scale, 2.);
            let words: Vec<&str> = writing
                .words
                .iter()
                .map(|(word, _)| word.as_str())
                .collect();
            assert!(words.contains(&"정렬 버튼"), "{words:?}");
            assert!(!words.contains(&"hunter2"), "{words:?}");
            writing.picture.as_ref().unwrap().id()
        };
        // The small picture in the note opens the large one.
        let small = picture_at(&frame(&mut a, vec![]), texture).unwrap();
        frame(
            &mut a,
            vec![
                egui::Event::PointerMoved(small.center()),
                button(small.center(), true),
            ],
        );
        frame(&mut a, vec![button(small.center(), false)]);
        // A new window is measured in its first frame and shows in the next.
        frame(&mut a, vec![]);
        let large = picture_at(&frame(&mut a, vec![]), texture).unwrap();
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("the note is still open");
        };
        assert!(writing.marking);
        assert!(large.width() > small.width() * 1.5, "{large:?} {small:?}");
        let fit = large.width() / 1000.;
        let at = |x: f32, y: f32| large.min + egui::vec2(x, y) * fit;
        let drag = |from: egui::Pos2, to: egui::Pos2| {
            vec![
                vec![egui::Event::PointerMoved(from), button(from, true)],
                vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
                vec![egui::Event::PointerMoved(to)],
                vec![button(to, false)],
                vec![],
            ]
        };
        // A slip of a few points draws nothing and says why.
        for events in drag(at(500., 500.), at(502., 501.)) {
            frame(&mut a, events);
        }
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("the note is still open");
        };
        assert!(writing.draft.marks.is_empty());
        assert!(writing
            .hint
            .as_deref()
            .is_some_and(|hint| hint.contains("너무 작습니다")));
        for events in drag(at(100., 100.), at(300., 160.)) {
            frame(&mut a, events);
        }
        frame(&mut a, vec![egui::Event::Text("정렬 버튼을 위로".into())]);
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("the note is still open");
        };
        assert_eq!(writing.draft.marks.len(), 1);
        let rect = writing.draft.marks[0].rect;
        let expected = Rect::from_min_max(egui::pos2(100., 100.), egui::pos2(300., 160.));
        assert!(
            (rect.min - expected.min).length() < 1.5 && (rect.max - expected.max).length() < 1.5,
            "{rect:?}"
        );
        assert_eq!(writing.draft.marks[0].note, "정렬 버튼을 위로");
        // Pressing a word boxes it without drawing, once.
        for _ in 0..2 {
            let word = at(640., 410.);
            frame(
                &mut a,
                vec![egui::Event::PointerMoved(word), button(word, true)],
            );
            frame(&mut a, vec![button(word, false)]);
            frame(&mut a, vec![]);
        }
        let Stage::Writing(writing) = &mut a.improvement.stage else {
            panic!("the note is still open");
        };
        assert_eq!(writing.draft.marks.len(), 2);
        let picked = writing.draft.marks.pop().unwrap();
        assert_eq!(picked.target, "글자 ‘상자 밖 글자’");
        assert_eq!(picked.from, "상자 밖 글자");
        assert!(picked.rect.contains(egui::pos2(640., 410.)), "{picked:?}");
        assert!(picked.rect.height() < 40., "{picked:?}");
        // A second box gets the next number; taken off again, the first
        // stays as it was.
        for events in drag(at(600., 380.), at(720., 440.)) {
            frame(&mut a, events);
        }
        let Stage::Writing(writing) = &mut a.improvement.stage else {
            panic!("the note is still open");
        };
        assert_eq!(writing.draft.marks.len(), 2);
        writing.draft.marks.pop();
        // Esc returns to the note with the box kept; Enter in the empty
        // memo saves under the box's line.
        frame(&mut a, vec![key(egui::Key::Escape)]);
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("Esc closes only the large picture");
        };
        assert!(!writing.marking);
        assert_eq!(writing.draft.marks.len(), 1);
        frame(&mut a, vec![]);
        frame(&mut a, vec![key(egui::Key::Enter)]);
        for _ in 0..200 {
            if matches!(a.improvement.stage, Stage::Idle) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            frame(&mut a, vec![]);
        }
        assert!(matches!(a.improvement.stage, Stage::Idle));
        let saved = notes::list(&a.root, Bin::Open).unwrap();
        assert_eq!(saved[0].memo, "정렬 버튼을 위로");
        assert_eq!((saved[0].marks, saved[0].marked), (1, true));
        let text = std::fs::read_to_string(saved[0].folder.join("메모.md")).unwrap();
        assert!(text.contains("1. 정렬 버튼을 위로\n"), "{text}");
        assert!(text.contains("   - 상자 안 글자: 정렬 버튼\n"), "{text}");
        assert!(!text.contains("hunter2"), "{text}");
        assert!(!text.contains("상자 밖 글자"), "{text}");
        let marked = image::open(saved[0].shown_path()).unwrap().to_rgba8();
        assert_eq!(marked.dimensions(), (2000, 1400));
        assert_eq!(marked.get_pixel(196, 300).0, [230, 40, 40, 255]);
        assert_eq!(marked.get_pixel(400, 260).0, [255, 255, 255, 255]);
        a.on_exit(None);
    }

    #[test]
    fn a_press_picks_the_button_a_word_on_a_row_or_the_smallest_control() {
        let at = |x: f32, y: f32, w: f32, h: f32| {
            Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
        };
        let words = vec![
            ("산업".to_owned(), at(110., 105., 30., 16.)),
            ("넷플릭스 실적".to_owned(), at(20., 210., 120., 18.)),
        ];
        let button = at(100., 100., 50., 26.);
        let row = at(10., 200., 800., 70.);
        let icon = at(780., 220., 20., 20.);
        let controls = [(row, true), (icon, true), (button, true)];
        let pick = |x, y| element_at(&words, &controls, egui::pos2(x, y));
        assert_eq!(
            pick(120., 110.),
            Some((button, "버튼 ‘산업’".into(), "산업".into()))
        );
        assert_eq!(pick(60., 215.).unwrap().1, "글자 ‘넷플릭스 실적’");
        assert_eq!(pick(790., 230.).unwrap().0, icon);
        assert_eq!(pick(400., 240.).unwrap().1, "누르는 칸 ‘넷플릭스 실적’");
        assert_eq!(pick(500., 500.), None);
    }

    #[test]
    fn without_a_picture_the_dialog_still_opens_and_esc_cancels() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = atlas(dir.path(), &ctx);
        let frame = |a: &mut Atlas, events: Vec<egui::Event>, time: f64| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    keys(a, ctx);
                    finish(a, ctx);
                },
            );
        };
        // Taken over the open list: the dialog is the top window and Esc
        // closes it first, then the list.
        show_list(&mut a);
        request(&mut a);
        frame(&mut a, vec![], 0.);
        frame(&mut a, vec![], 1.);
        assert!(matches!(a.improvement.stage, Stage::Capturing(_)));
        frame(&mut a, vec![], 2.5);
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("the dialog opens after the wait");
        };
        assert!(writing.draft.image.is_none());
        frame(&mut a, vec![], 2.55);
        assert_eq!(
            ctx.memory(|memory| memory.top_modal_layer())
                .map(|layer| layer.id),
            Some(egui::Id::new("improvement-note"))
        );
        frame(&mut a, vec![key(egui::Key::Escape)], 2.6);
        assert!(matches!(a.improvement.stage, Stage::Idle));
        assert!(a.improvement.list.is_some());
        assert!(notes::list(&a.root, Bin::Open).unwrap().is_empty());
        frame(&mut a, vec![], 2.7);
        frame(&mut a, vec![key(egui::Key::Escape)], 2.8);
        assert!(a.improvement.list.is_none());
        a.on_exit(None);
    }

    #[test]
    fn the_dialog_moves_by_its_top_and_stays_on_the_screen() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = atlas(dir.path(), &ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 700.));
        let mut time = 0.;
        let mut frame = |a: &mut Atlas, events: Vec<egui::Event>| {
            time += 0.05;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    keys(a, ctx);
                    finish(a, ctx);
                },
            );
            ctx.memory(|memory| memory.area_rect(egui::Id::new("improvement-note")))
        };
        request(&mut a);
        // The dialog opens without a picture once the capture wait is over.
        for _ in 0..100 {
            if matches!(a.improvement.stage, Stage::Writing(_)) {
                break;
            }
            frame(&mut a, vec![]);
        }
        assert!(matches!(a.improvement.stage, Stage::Writing(_)));
        frame(&mut a, vec![]);
        let before = frame(&mut a, vec![]).unwrap();
        assert!(
            (before.center() - screen.center()).length() < 1.,
            "{before:?}"
        );
        let drag = |from: egui::Pos2, by: egui::Vec2| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let to = from + by;
            vec![
                vec![egui::Event::PointerMoved(from), button(from, true)],
                vec![egui::Event::PointerMoved(from + by.normalized() * 10.)],
                vec![egui::Event::PointerMoved(to)],
                vec![button(to, false)],
                vec![],
            ]
        };
        // The title is the handle.
        let title = before.center_top() + egui::vec2(0., 24.);
        let mut after = before;
        for events in drag(title, egui::vec2(-200., -100.)) {
            after = frame(&mut a, events).unwrap();
        }
        let moved = after.center() - before.center();
        assert!(
            (moved - egui::vec2(-200., -100.)).length() < 1.,
            "{moved:?}"
        );
        assert_eq!(after.size(), before.size());
        // Writing goes on in the memo once the dialog is put down.
        frame(&mut a, vec![egui::Event::Text("가".into())]);
        let Stage::Writing(writing) = &a.improvement.stage else {
            panic!("the dialog closed");
        };
        assert_eq!(writing.memo, "가");
        // Pulled far past the corner, it stays whole on the screen.
        let title = after.center_top() + egui::vec2(0., 24.);
        for events in drag(title, egui::vec2(-3000., 3000.)) {
            after = frame(&mut a, events).unwrap();
        }
        assert!(screen.contains_rect(after), "{after:?}");
        assert!((after.left() - screen.left()).abs() < 1., "{after:?}");
        assert!((after.bottom() - screen.bottom()).abs() < 1., "{after:?}");
        assert!(matches!(a.improvement.stage, Stage::Writing(_)));
        a.on_exit(None);
    }

    #[test]
    fn saved_custom_keys_survive_and_the_new_action_gets_f12() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut keys = crate::workspace::default_keys();
        keys.truncate(11);
        keys[0] = "Ctrl+P".into();
        let mut prefs = crate::app::Preferences::default();
        prefs.layout.shortcuts = keys;
        db.set_setting("preferences", &serde_json::to_string(&prefs).unwrap())
            .unwrap();
        drop(db);
        let ctx = egui::Context::default();
        let mut a = atlas(dir.path(), &ctx);
        assert_eq!(a.prefs.layout.shortcuts.len(), 12);
        assert_eq!(a.prefs.layout.shortcuts[0], "Ctrl+P");
        assert_eq!(a.prefs.layout.shortcuts[SHORTCUT], "F12");
        a.on_exit(None);
    }

    #[test]
    fn our_screenshot_is_told_apart_from_the_audit_one() {
        assert!(is_ours(&egui::UserData::new(Capture)));
        assert!(!is_ours(&egui::UserData::default()));
        assert!(!is_ours(&egui::UserData::new(1_u8)));
    }
}

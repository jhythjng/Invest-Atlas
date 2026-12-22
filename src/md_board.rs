//! Markdown 글 보드. 리서치 라이브러리(매크로 · 산업 분석글)와 종목 화면의 연구 탭이 함께 쓰는
//! 목록 · 읽기 · 편집 화면이다. 글은 기존 `documents` 저장소에 그대로 저장되므로 버전 이력,
//! 휴지통, 백업과 전체 검색이 이전과 같이 동작한다. 편집기는 제목 · 날짜 · 태그 · 본문만 다루고,
//! 예전 기록 편집기에서 쓴 다른 항목은 저장할 때 그대로 둔다.

use crate::{
    app::{Atlas, Filter},
    article_topics::{self, Pick},
    domain::{Document, Kind, Summary, Topic},
    library::view::job,
    page_kit, theme,
};
use eframe::egui::{self, Align, Layout, RichText, Sense};
use std::{path::PathBuf, time::Instant};

/// `Database::list_view` page size.
const PAGE: usize = 60;
pub(crate) const MAX_MARKDOWN: usize = 12 * 1024 * 1024;
/// From this width the list and the article sit side by side.
/// How every board starts an article: the one button, Ctrl+V or a dropped file.
pub(crate) const UPLOAD_HINT: (&str, &str) = (
    "새 글을 엽니다 · 화면에서 Ctrl+V로 붙여 넣거나 Markdown 파일을 끌어다 놓아도 됩니다",
    "Opens a new article · or press Ctrl+V on this page, or drop a Markdown file",
);

/// Which board a database result belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Slot {
    Research,
    Stock,
}

/// The records a board lists: one record kind, optionally limited to the
/// records linked to one company.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Scope {
    pub kind: Kind,
    pub stock: Option<String>,
}

impl Scope {
    /// Whether the board's articles carry industries, themes and categories.
    fn topics(&self) -> bool {
        self.kind == Kind::Industry && self.stock.is_none()
    }
}

/// Wording that differs between the boards.
pub(crate) struct Texts {
    pub list: (&'static str, &'static str),
    pub empty: (&'static str, &'static str),
    pub empty_note: (&'static str, &'static str),
}

#[derive(Default)]
pub(crate) struct Board {
    scope: Option<Scope>,
    query: String,
    typed_at: Option<Instant>,
    items: Vec<Summary>,
    more: bool,
    loading: bool,
    request: u64,
    selected: Option<String>,
    article: Option<Document>,
    article_request: u64,
    draft: Option<Draft>,
    pending: Option<Act>,
    error: Option<String>,
    note: Option<String>,
    note_shown: Option<(String, Instant)>,
    stale: bool,
    stale_article: bool,
    hide_preview: bool,
    /// Unsaved drafts of other scopes (another company), kept until the
    /// user comes back to them.
    parked: Vec<(Scope, Draft)>,
    /// Article that opens in the full-screen reader, or in the editor, once
    /// it has loaded.
    read_when_loaded: Option<String>,
    edit_when_loaded: Option<String>,
    /// Ctrl+V on the board (outside a text field) starts or extends a draft.
    paste: crate::writing::clipboard::PasteShortcut,
    /// ＋ 글 올리기 in the page header was pressed this frame.
    add_requested: bool,
    /// The industry, theme or category the list is narrowed to.
    pick: Option<Pick>,
    /// The window that sets an article's topics.
    picker: Option<article_topics::Picker>,
}

impl Board {
    /// Points the board at `scope`. An unsaved draft of the previous scope is
    /// parked and handed back when that scope is shown again.
    fn rescope(self, scope: Scope) -> Self {
        let mut parked = self.parked;
        if let (Some(old), Some(draft)) = (self.scope, self.draft) {
            if draft.dirty() {
                parked.retain(|(s, _)| s != &old);
                parked.push((old, draft));
            }
        }
        let draft = parked
            .iter()
            .position(|(s, _)| s == &scope)
            .map(|i| parked.remove(i).1);
        Self {
            scope: Some(scope),
            draft,
            parked,
            hide_preview: self.hide_preview,
            stale: true,
            ..Self::default()
        }
    }
}

#[derive(Clone)]
struct Draft {
    base: Option<Document>,
    title: String,
    date: String,
    tags: String,
    body: String,
    topics: Vec<Topic>,
    saved: [String; 4],
    saved_topics: Vec<Topic>,
    focus: bool,
    saving: bool,
}

impl Draft {
    fn blank() -> Self {
        let date = chrono::Local::now().format("%Y-%m-%d").to_string();
        Self {
            base: None,
            saved: [String::new(), date.clone(), String::new(), String::new()],
            title: String::new(),
            date,
            tags: String::new(),
            body: String::new(),
            topics: Vec::new(),
            saved_topics: Vec::new(),
            focus: true,
            saving: false,
        }
    }

    fn from(doc: &Document) -> Self {
        Self {
            base: Some(doc.clone()),
            saved: [
                doc.title.clone(),
                doc.date.clone(),
                doc.tags.clone(),
                doc.body.clone(),
            ],
            title: doc.title.clone(),
            date: doc.date.clone(),
            tags: doc.tags.clone(),
            body: doc.body.clone(),
            topics: doc.topics.clone(),
            saved_topics: doc.topics.clone(),
            focus: true,
            saving: false,
        }
    }

    fn dirty(&self) -> bool {
        [&self.title, &self.date, &self.tags, &self.body]
            .into_iter()
            .zip(&self.saved)
            .any(|(now, saved)| now != saved)
            || self.topics != self.saved_topics
    }

    /// Takes in pasted or imported Markdown: fills an empty body or appends
    /// after the existing text, and names an untitled draft after the first
    /// heading (or the file name).
    fn absorb(&mut self, text: &str, name: Option<&str>) {
        let text = normalize(text);
        if text.trim().is_empty() {
            return;
        }
        if self.body.trim().is_empty() {
            self.body = text.clone();
        } else {
            self.body = format!("{}\n\n{}", self.body.trim_end(), text);
        }
        if self.title.trim().is_empty() {
            if let Some(title) = heading_title(&text).or_else(|| name.map(str::to_owned)) {
                self.title = title;
            }
        }
        self.focus = true;
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Search,
    More,
    Select(String),
    Back,
    New,
    Edit,
    /// Text pasted onto the board: fills a new draft or extends the open one.
    Absorb(String),
    File(Option<PathBuf>),
    Save,
    Cancel,
    Discard,
    KeepEditing,
    Delete,
    Copy,
    FullEditor,
    Read,
    ReadItem(String),
    EditItem(String),
    DeleteItem(String, String),
    TogglePreview,
    DismissError,
    DismissNote,
    /// Narrows the list to one topic, or shows every article again.
    Pick(Option<Pick>),
    /// Opens the topic window for an article in the list, the open one or
    /// the draft.
    SetTopics(String, String, Vec<Topic>),
    DraftTopics,
    /// Opens the screen a topic comes from.
    Source(Topic),
}

impl Act {
    /// Acts that would throw away an unsaved draft.
    fn leaves_draft(&self) -> bool {
        matches!(
            self,
            Self::Select(_)
                | Self::Back
                | Self::New
                | Self::Cancel
                | Self::ReadItem(_)
                | Self::EditItem(_)
                | Self::Pick(_)
        )
    }
}

/// Unifies line endings and drops a byte-order mark.
pub(crate) fn normalize(text: &str) -> String {
    text.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// Text of the first ATX heading (`# 제목`), used to name an untitled draft.
pub(crate) fn heading_title(markdown: &str) -> Option<String> {
    let mut fenced = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced || line.len() - trimmed.len() > 3 {
            continue;
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) {
            let rest = &trimmed[level..];
            if rest.is_empty() || !rest.starts_with([' ', '\t']) {
                continue;
            }
            let text = rest.trim().trim_end_matches('#').trim();
            if !text.is_empty() {
                return Some(text.chars().take(200).collect());
            }
        }
    }
    None
}

/// Markdown shown in the reader: the body, then any section that the older
/// record editor filled in, so nothing written before goes out of sight.
pub(crate) fn article_markdown(doc: &Document) -> String {
    let mut out = doc.body.trim_end().to_owned();
    for (heading, value) in structured(doc) {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!("## {heading}\n\n{}", value.trim()));
    }
    out
}

fn structured(doc: &Document) -> Vec<(&'static str, &str)> {
    [
        ("객관적 사실", doc.facts.as_str()),
        ("해석", doc.interpretation.as_str()),
        ("반대 증거", doc.counter.as_str()),
        ("다음 확인", doc.next.as_str()),
        ("출처", doc.sources.as_str()),
    ]
    .into_iter()
    .filter(|(_, value)| !value.trim().is_empty())
    .collect()
}

fn board_mut(a: &mut Atlas, slot: Slot) -> &mut Board {
    match slot {
        Slot::Research => &mut a.research_board,
        Slot::Stock => &mut a.stock_board,
    }
}

/// Opens one record on the board the next time it is shown.
pub(crate) fn select(a: &mut Atlas, slot: Slot, scope: Scope, id: String) {
    let b = board_mut(a, slot);
    if b.scope.as_ref() != Some(&scope) {
        *b = std::mem::take(b).rescope(scope);
    }
    if b.draft.as_ref().is_some_and(Draft::dirty) {
        b.pending = Some(Act::Select(id));
        return;
    }
    b.draft = None;
    open_article(a, slot, id, false);
}

/// Shows the list narrowed to one topic. A draft with unsaved changes stays
/// open and asks first.
pub(crate) fn show_topic(a: &mut Atlas, slot: Slot, scope: Scope, topic: Topic) {
    let b = board_mut(a, slot);
    if b.scope.as_ref() != Some(&scope) {
        *b = std::mem::take(b).rescope(scope);
    }
    b.picker = None;
    let pick = Some(Pick::One(topic));
    if b.draft.as_ref().is_some_and(Draft::dirty) {
        b.pending = Some(Act::Pick(pick));
        return;
    }
    b.query.clear();
    narrow(b, pick);
}

fn narrow(b: &mut Board, pick: Option<Pick>) {
    b.draft = None;
    b.selected = None;
    b.article = None;
    b.pick = pick;
    b.items.clear();
    b.more = false;
    b.stale = true;
}

/// Topics changed under the board (a stock category was renamed).
pub(crate) fn topics_changed(a: &mut Atlas, slot: Slot) {
    a.topic_index.changed();
    let b = board_mut(a, slot);
    let renamed = matches!(&b.pick, Some(Pick::One(topic))
        if topic.source == crate::domain::TopicSource::Category);
    if renamed {
        b.pick = None;
    }
    b.stale = true;
    b.stale_article = b.selected.is_some();
}

/// How long a confirmation such as "저장했습니다" stays on screen.
const NOTE_TIME: std::time::Duration = std::time::Duration::from_secs(5);

/// Hides a confirmation a few seconds after it first appeared.
pub(crate) fn expire_note(
    ctx: &egui::Context,
    note: &mut Option<String>,
    shown: &mut Option<(String, Instant)>,
) {
    match (note.as_ref(), shown.as_ref()) {
        (None, _) => *shown = None,
        (Some(text), Some((seen, at))) if text == seen => {
            if at.elapsed() >= NOTE_TIME {
                *note = None;
                *shown = None;
            } else {
                ctx.request_repaint_after(NOTE_TIME - at.elapsed());
            }
        }
        (Some(text), _) => {
            *shown = Some((text.clone(), Instant::now()));
            ctx.request_repaint_after(NOTE_TIME);
        }
    }
}

/// Starts the board afresh when the user comes to it: the search and old
/// messages are cleared, the selection and any draft stay.
pub(crate) fn enter(a: &mut Atlas, slot: Slot) {
    let b = board_mut(a, slot);
    b.note = None;
    b.error = None;
    b.pending = None;
    b.typed_at = None;
    b.picker = None;
    if !b.query.is_empty() || b.pick.is_some() {
        b.query.clear();
        b.pick = None;
        b.stale = true;
    }
}

/// Returns to the list as ‹ 목록 would, keeping a draft with unsaved changes.
pub(crate) fn close_post(a: &mut Atlas, slot: Slot) {
    let b = board_mut(a, slot);
    if b.draft.as_ref().is_none_or(|d| !d.dirty()) {
        b.draft = None;
        b.selected = None;
        b.article = None;
    }
}

/// Called after records were moved to or restored from the trash.
pub(crate) fn documents_changed(a: &mut Atlas, ids: &[String]) {
    a.topic_index.changed();
    for slot in [Slot::Research, Slot::Stock] {
        let b = board_mut(a, slot);
        if b.scope.is_none() {
            continue;
        }
        if b.selected.as_ref().is_some_and(|id| ids.contains(id)) {
            b.selected = None;
            b.article = None;
        }
        if b.draft
            .as_ref()
            .and_then(|d| d.base.as_ref())
            .is_some_and(|d| ids.contains(&d.id))
        {
            b.draft = None;
        }
        b.stale = true;
    }
}

/// ＋ 글 올리기 for a page header, so a page that has one (the research
/// library) keeps the board's add action with its other page actions. Returns
/// whether it was pressed; pass that to [`request_add`].
pub(crate) fn add_button(ui: &mut egui::Ui, en: bool) -> bool {
    let label = t(en, "＋ 글 올리기", "＋ Add article");
    primary(ui, label, true)
        .on_hover_text(t(en, UPLOAD_HINT.0, UPLOAD_HINT.1))
        .clicked()
}

/// Whether the board in `slot` shows an article or a draft over the whole
/// card (its page then leaves out the page header, as other readers do).
pub(crate) fn post_open(a: &Atlas, slot: Slot, scope: &Scope) -> bool {
    let b = match slot {
        Slot::Research => &a.research_board,
        Slot::Stock => &a.stock_board,
    };
    b.scope.as_ref() == Some(scope) && (b.selected.is_some() || b.draft.is_some())
}

/// Opens a new article on the board in `slot` when it is next shown.
pub(crate) fn request_add(a: &mut Atlas, slot: Slot) {
    board_mut(a, slot).add_requested = true;
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui, slot: Slot, scope: Scope, texts: &Texts) {
    let counts = if scope.topics() {
        article_topics::counts(a)
    } else {
        None
    };
    let mut b = std::mem::take(board_mut(a, slot));
    if b.scope.as_ref() != Some(&scope) {
        b = b.rescope(scope.clone());
    }
    let en = a.prefs.english;
    let mut acts = Vec::new();
    if std::mem::take(&mut b.add_requested) {
        acts.push(Act::New);
    }
    let dropped = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .filter(|p| is_markdown(p))
            .collect::<Vec<_>>()
    });
    for path in dropped {
        acts.push(Act::File(Some(path)));
    }
    let mut paste = std::mem::take(&mut b.paste);
    if let Some(text) = crate::writing::clipboard::page_paste(a, ui.ctx(), &mut paste) {
        acts.push(Act::Absorb(text));
    }
    b.paste = paste;
    draw(
        &mut b,
        ui,
        &mut a.markdown_cache,
        page_kit::Reading::of(&a.prefs.layout),
        en,
        texts,
        counts.as_deref(),
        &mut acts,
    );
    let reload = std::mem::take(&mut b.stale);
    let reload_article = std::mem::take(&mut b.stale_article);
    *board_mut(a, slot) = b;
    if reload {
        load(a, slot, false);
    }
    if reload_article {
        if let Some(id) = board_mut(a, slot).selected.clone() {
            open_article(a, slot, id, true);
        }
    }
    for act in acts {
        apply(a, ui.ctx(), slot, &scope, act);
    }
    follow_up(a, ui.ctx(), slot);
    topic_window(a, ui.ctx(), slot);
}

/// Shows the topic window while it is open and saves what was picked.
fn topic_window(a: &mut Atlas, ctx: &egui::Context, slot: Slot) {
    use article_topics::{For, Outcome};
    let Some(mut picker) = board_mut(a, slot).picker.take() else {
        return;
    };
    match article_topics::window(a, ctx, &mut picker) {
        Outcome::Cancel => return,
        Outcome::Open => {}
        Outcome::Save(For::Draft, topics) => {
            if let Some(draft) = board_mut(a, slot).draft.as_mut() {
                draft.topics = topics;
            }
            return;
        }
        Outcome::Save(For::Article(id), topics) => {
            picker.saving = true;
            picker.error = None;
            job(
                a,
                move |db| Ok(db.set_topics(&id, topics).map_err(|e| e.to_string())),
                move |a, result| topics_saved(a, slot, result),
            );
        }
    }
    board_mut(a, slot).picker = Some(picker);
}

fn topics_saved(a: &mut Atlas, slot: Slot, result: Result<Document, String>) {
    let en = a.prefs.english;
    let b = board_mut(a, slot);
    match result {
        Ok(doc) => {
            b.picker = None;
            b.note = Some(
                t(
                    en,
                    "산업 · 테마를 저장했습니다.",
                    "Saved the industries and themes.",
                )
                .into(),
            );
            // Shown at once; the list is read again behind it.
            if let Some(item) = b.items.iter_mut().find(|item| item.id == doc.id) {
                item.topics.clone_from(&doc.topics);
            }
            if b.article.as_ref().is_some_and(|open| open.id == doc.id) {
                b.article = Some(doc);
            }
            b.stale = true;
        }
        Err(error) => {
            if let Some(picker) = b.picker.as_mut() {
                picker.saving = false;
                picker.error = Some(format!(
                    "{} {error}",
                    t(en, "저장하지 못했습니다:", "Could not save:")
                ));
            }
        }
    }
}

/// Opens the topic window for a saved article. Its text, read in the
/// background, feeds the suggestions.
fn set_topics(a: &mut Atlas, slot: Slot, id: String, title: String, topics: Vec<Topic>) {
    let b = board_mut(a, slot);
    let open = b.article.as_ref().filter(|doc| doc.id == id);
    let body = open.map(article_markdown);
    let waiting = body.is_none();
    b.picker = Some(article_topics::Picker::new(
        article_topics::For::Article(id.clone()),
        title,
        topics,
        body,
    ));
    if waiting {
        job(
            a,
            move |db| Ok(db.document(&id).ok()),
            move |a, doc| {
                let picker = board_mut(a, slot).picker.as_mut();
                if let (Some(picker), Some(doc)) = (picker, doc) {
                    picker.loaded(&doc.id, article_markdown(&doc));
                }
            },
        );
    }
}

pub(crate) fn is_markdown(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|e| {
        ["md", "markdown", "txt"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

fn load(a: &mut Atlas, slot: Slot, append: bool) {
    let b = board_mut(a, slot);
    let Some(scope) = b.scope.clone() else {
        return;
    };
    b.request += 1;
    let request = b.request;
    b.loading = true;
    if !append && scope.topics() {
        a.topic_index.changed();
    }
    let b = board_mut(a, slot);
    let filter = Filter {
        kind: Some(scope.kind),
        stock: scope.stock,
        query: b.query.trim().to_owned(),
        topic: b.pick.clone(),
        offset: if append { b.items.len() } else { 0 },
        ..Filter::default()
    };
    job(
        a,
        move |db| Ok(db.list_view(&filter, None).map_err(|e| e.to_string())),
        move |a, result| {
            let b = board_mut(a, slot);
            if b.request != request {
                return;
            }
            b.loading = false;
            match result {
                Ok(items) => {
                    b.more = items.len() == PAGE;
                    if append {
                        b.items.extend(items);
                    } else {
                        b.items = items;
                    }
                }
                Err(error) => b.error = Some(error),
            }
        },
    );
}

fn open_article(a: &mut Atlas, slot: Slot, id: String, force: bool) {
    let b = board_mut(a, slot);
    b.selected = Some(id.clone());
    if !force && b.article.as_ref().is_some_and(|d| d.id == id) {
        return;
    }
    if b.article.as_ref().is_some_and(|d| d.id != id) {
        b.article = None;
    }
    b.article_request += 1;
    let request = b.article_request;
    job(
        a,
        move |db| Ok(db.document(&id).map_err(|e| e.to_string())),
        move |a, result| {
            let b = board_mut(a, slot);
            if b.article_request != request {
                return;
            }
            match result {
                Ok(doc) if !doc.deleted => b.article = Some(doc),
                Ok(_) => {
                    b.selected = None;
                    b.article = None;
                }
                Err(error) => {
                    b.selected = None;
                    b.error = Some(error);
                }
            }
        },
    );
}

fn apply(a: &mut Atlas, ctx: &egui::Context, slot: Slot, scope: &Scope, act: Act) {
    let en = a.prefs.english;
    let b = board_mut(a, slot);
    if act.leaves_draft() && b.draft.as_ref().is_some_and(Draft::dirty) {
        b.pending = Some(act);
        return;
    }
    match act {
        Act::Search => load(a, slot, false),
        Act::More => load(a, slot, true),
        Act::Select(id) => {
            b.draft = None;
            open_article(a, slot, id, false);
        }
        Act::Back => {
            b.draft = None;
            b.selected = None;
            b.article = None;
        }
        Act::New => {
            let mut draft = Draft::blank();
            // Written while reading one topic, the article joins it.
            if let Some(Pick::One(topic)) = &b.pick {
                draft.topics.push(topic.clone());
                draft.saved_topics.push(topic.clone());
            }
            b.draft = Some(draft);
        }
        Act::Pick(pick) => {
            narrow(b, pick);
        }
        Act::SetTopics(id, title, topics) => set_topics(a, slot, id, title, topics),
        Act::DraftTopics => {
            if let Some(draft) = &b.draft {
                b.picker = Some(article_topics::Picker::new(
                    article_topics::For::Draft,
                    draft.title.clone(),
                    draft.topics.clone(),
                    Some(draft.body.clone()),
                ));
            }
        }
        Act::Source(topic) => article_topics::open_source(a, &topic),
        Act::Edit => {
            if let Some(doc) = &b.article {
                b.draft = Some(Draft::from(doc));
            }
        }
        Act::Absorb(text) => {
            if text.trim().is_empty() {
                b.error = Some(
                    if en {
                        "The clipboard holds no text."
                    } else {
                        "클립보드에 붙여 넣을 글이 없습니다."
                    }
                    .into(),
                );
            } else {
                b.draft.get_or_insert_with(Draft::blank).absorb(&text, None);
            }
        }
        Act::File(path) => {
            let path = path.or_else(|| {
                rfd::FileDialog::new()
                    .add_filter("Markdown", &["md", "markdown", "txt"])
                    .pick_file()
            });
            let Some(path) = path else {
                return;
            };
            match read_markdown(&path) {
                Ok(text) => {
                    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                    b.draft
                        .get_or_insert_with(Draft::blank)
                        .absorb(&text, name.as_deref());
                }
                Err(error) => b.error = Some(error),
            }
        }
        Act::Save => save(a, slot, scope),
        Act::Cancel => {
            b.draft = None;
        }
        Act::Discard => {
            b.draft = None;
            if let Some(next) = b.pending.take() {
                apply(a, ctx, slot, scope, next);
            }
        }
        Act::KeepEditing => {
            b.pending = None;
            b.read_when_loaded = None;
            b.edit_when_loaded = None;
        }
        Act::Delete => {
            if let Some(doc) = b.article.clone() {
                crate::deletion::doc(a, &doc.id, &doc.title, false);
            }
        }
        Act::Copy => {
            if let Some(doc) = &b.article {
                ctx.copy_text(article_markdown(doc));
                b.note = Some(
                    if en {
                        "Copied the Markdown."
                    } else {
                        "Markdown을 복사했습니다."
                    }
                    .into(),
                );
            }
        }
        Act::FullEditor => {
            if let Some(id) = b.article.as_ref().map(|d| d.id.clone()) {
                b.stale = true;
                b.stale_article = true;
                a.open(id);
            }
        }
        Act::Read => read(a, ctx, slot),
        Act::ReadItem(id) => {
            if b.article.as_ref().is_some_and(|d| d.id == id) {
                read(a, ctx, slot);
            } else {
                b.draft = None;
                b.read_when_loaded = Some(id.clone());
                open_article(a, slot, id, false);
            }
        }
        Act::EditItem(id) => {
            b.draft = None;
            b.edit_when_loaded = Some(id.clone());
            open_article(a, slot, id, false);
        }
        Act::DeleteItem(id, title) => crate::deletion::doc(a, &id, &title, false),
        Act::TogglePreview => b.hide_preview = !b.hide_preview,
        Act::DismissError => b.error = None,
        Act::DismissNote => b.note = None,
    }
}

/// Opens the selected article in the full-screen reader.
fn read(a: &mut Atlas, ctx: &egui::Context, slot: Slot) {
    let en = a.prefs.english;
    let Some(doc) = board_mut(a, slot).article.clone() else {
        return;
    };
    let images = crate::writing::preview_images(a, &doc);
    let mut byline: Vec<String> = doc.topics.iter().map(|t| t.name.clone()).collect();
    byline.push(doc.date.clone());
    byline.extend(
        doc.tags
            .split([',', ' '])
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .take(8)
            .map(str::to_owned),
    );
    let opening = crate::md_reader::Opening {
        source: crate::md_reader::Source::Article(slot, doc.id.clone()),
        title: doc.display_title().to_owned(),
        byline: byline
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        overline: doc.kind.label(en).to_owned(),
        text: article_markdown(&doc),
        pdf: None,
        images,
    };
    crate::md_reader::open(a, ctx, opening);
}

/// Starts editing article `id` when it is the open one, for the full-screen
/// reader's Edit.
pub(crate) fn edit(a: &mut Atlas, slot: Slot, id: &str) {
    let b = board_mut(a, slot);
    if b.draft.is_some() {
        return;
    }
    if let Some(doc) = b.article.as_ref().filter(|d| d.id == id) {
        b.draft = Some(Draft::from(doc));
    }
}

/// Runs a read or edit that waited for its article to load.
fn follow_up(a: &mut Atlas, ctx: &egui::Context, slot: Slot) {
    let b = board_mut(a, slot);
    let loaded = b.article.as_ref().map(|d| d.id.clone());
    for edit in [false, true] {
        let waiting = if edit {
            &mut b.edit_when_loaded
        } else {
            &mut b.read_when_loaded
        };
        let Some(id) = waiting.clone() else {
            continue;
        };
        if b.selected.as_deref() != Some(id.as_str()) {
            *waiting = None;
        } else if loaded.as_deref() == Some(id.as_str()) {
            *waiting = None;
            if edit {
                edit_loaded(b);
            } else {
                read(a, ctx, slot);
                return;
            }
        }
    }
}

fn edit_loaded(b: &mut Board) {
    if b.draft.is_none() {
        if let Some(doc) = &b.article {
            b.draft = Some(Draft::from(doc));
        }
    }
}

pub(crate) fn read_markdown(path: &std::path::Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size as usize > MAX_MARKDOWN {
        return Err("Markdown 파일은 12 MiB까지 가져올 수 있습니다.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn save(a: &mut Atlas, slot: Slot, scope: &Scope) {
    let en = a.prefs.english;
    let b = board_mut(a, slot);
    let Some(draft) = b.draft.as_mut() else {
        return;
    };
    if draft.saving {
        return;
    }
    let date = draft.date.trim().to_owned();
    if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err() {
        b.error = Some(
            if en {
                "Enter the date as YYYY-MM-DD."
            } else {
                "날짜는 2026-01-31처럼 연-월-일로 입력하세요."
            }
            .into(),
        );
        return;
    }
    if draft.body.len() > MAX_MARKDOWN {
        b.error = Some("한 글에 Markdown을 12 MiB까지 저장할 수 있습니다.".into());
        return;
    }
    let mut doc = draft.base.clone().unwrap_or_else(|| {
        let mut doc = Document::new(scope.kind);
        doc.stock_ids = scope.stock.iter().cloned().collect();
        doc
    });
    doc.title = if draft.title.trim().is_empty() {
        heading_title(&draft.body).unwrap_or_default()
    } else {
        draft.title.trim().to_owned()
    };
    doc.date = date;
    doc.tags = draft.tags.trim().to_owned();
    doc.topics = draft.topics.clone();
    doc.body = draft.body.clone();
    doc.updated = crate::domain::now();
    let reason = if draft.base.is_some() {
        "Markdown 편집"
    } else {
        "Markdown 새 글"
    };
    draft.saving = true;
    b.error = None;
    job(
        a,
        move |db| {
            Ok(db
                .save_document(&doc, reason)
                .map(|_| doc)
                .map_err(|e| e.to_string()))
        },
        move |a, result| {
            let english = a.prefs.english;
            let b = board_mut(a, slot);
            match result {
                Ok(doc) => {
                    b.draft = None;
                    b.pending = None;
                    b.selected = Some(doc.id.clone());
                    b.article = Some(doc);
                    b.note = Some(
                        if english {
                            "Saved."
                        } else {
                            "저장했습니다."
                        }
                        .into(),
                    );
                    b.stale = true;
                }
                Err(error) => {
                    if let Some(draft) = b.draft.as_mut() {
                        draft.saving = false;
                    }
                    b.error = Some(format!(
                        "{} {error}",
                        if english {
                            "Could not save:"
                        } else {
                            "저장하지 못했습니다:"
                        }
                    ));
                }
            }
        },
    );
}

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

pub(crate) fn button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let response = ui.button(label);
    crate::ui_audit::mark(ui, &response, label, "button");
    response
}

pub(crate) fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(enabled, theme::primary_button(ui, label));
    crate::ui_audit::mark(ui, &response, label, "button");
    response
}

#[allow(clippy::too_many_arguments)]
fn draw(
    b: &mut Board,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    texts: &Texts,
    counts: Option<&article_topics::Counts>,
    acts: &mut Vec<Act>,
) {
    // A company's board has no page header to hold ＋ 글 올리기.
    let own_add = b.scope.as_ref().is_some_and(|s| s.stock.is_some());
    toolbar(b, ui, en, own_add, acts);
    messages(b, ui, en, acts);
    if b.draft.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
        acts.push(Act::Save);
    }
    ui.add_space(10.);
    // An article opens over the whole card with ‹ 목록 to come back, as
    // every other post screen does; the list alone fills the page otherwise.
    if b.draft.is_some() || b.selected.is_some() {
        pane(b, ui, cache, reading, en, acts);
    } else {
        list(b, ui, en, texts, counts, acts);
    }
}

/// The board's own ＋ 글 올리기 (on a page without a header action for it) and
/// the search debounce. The search itself sits in the list panel.
fn toolbar(b: &mut Board, ui: &mut egui::Ui, en: bool, own_add: bool, acts: &mut Vec<Act>) {
    if own_add {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if add_button(ui, en) {
                    acts.push(Act::New);
                }
            });
        });
    }
    if let Some(at) = b.typed_at {
        let wait = std::time::Duration::from_millis(300);
        if at.elapsed() >= wait {
            b.typed_at = None;
            acts.push(Act::Search);
        } else {
            ui.ctx().request_repaint_after(wait - at.elapsed());
        }
    }
}

fn messages(b: &mut Board, ui: &mut egui::Ui, en: bool, acts: &mut Vec<Act>) {
    expire_note(ui.ctx(), &mut b.note, &mut b.note_shown);
    if b.pending.is_some() {
        ui.add_space(8.);
        let tone = ui.visuals().warn_fg_color;
        egui::Frame::new()
            .fill(theme::tint(ui.visuals().window_fill, tone, 0.08))
            .stroke(egui::Stroke::new(
                1_f32,
                theme::tint(ui.visuals().window_stroke.color, tone, 0.35),
            ))
            .corner_radius(9)
            .inner_margin(egui::Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(t(
                        en,
                        "저장하지 않은 변경이 있습니다. 버리고 이동할까요?",
                        "This draft has unsaved changes. Discard them?",
                    ));
                    if button(ui, t(en, "변경 버리기", "Discard changes")).clicked() {
                        acts.push(Act::Discard);
                    }
                    if button(ui, t(en, "계속 편집", "Keep editing")).clicked() {
                        acts.push(Act::KeepEditing);
                    }
                });
            });
    }
    if let Some(error) = &b.error {
        ui.add_space(8.);
        if page_kit::banner(
            ui,
            error,
            ui.visuals().error_fg_color,
            t(en, "닫기", "Dismiss"),
        ) {
            acts.push(Act::DismissError);
        }
    }
    if let Some(note) = &b.note {
        ui.add_space(8.);
        if page_kit::banner(
            ui,
            note,
            ui.visuals().hyperlink_color,
            t(en, "닫기", "Dismiss"),
        ) {
            acts.push(Act::DismissNote);
        }
    }
}

/// From this width the topics stand in a column beside the articles; a
/// narrower list has them in a drop-down beside the search.
const RAIL_FROM: f32 = 860.;
const RAIL: f32 = 220.;

fn list(
    b: &mut Board,
    ui: &mut egui::Ui,
    en: bool,
    texts: &Texts,
    counts: Option<&article_topics::Counts>,
    acts: &mut Vec<Act>,
) {
    let count = page_kit::count(b.items.len(), b.more, en);
    let title = t(en, texts.list.0, texts.list.1);
    let picked = b.pick.clone();
    // The heading says what the list holds: the board, or one topic of it.
    let heading = match &picked {
        Some(pick) => format!("{title} · {}", pick.label(en)),
        None => title.to_owned(),
    };
    let mut asked = None;
    page_kit::list(
        ui,
        &heading,
        Some(&count),
        |ui| {
            let Some(pick) = &picked else { return };
            if button(ui, t(en, "전체 보기", "Show all")).clicked() {
                asked = Some(Act::Pick(None));
            }
            if let Pick::One(topic) = pick {
                let label = match topic.source {
                    crate::domain::TopicSource::Category => {
                        t(en, "종목 목록 열기", "Open the stock list")
                    }
                    _ => t(en, "테마 화면 열기", "Open on Themes"),
                };
                let hint = t(
                    en,
                    "이 분류의 종목과 시세를 봅니다",
                    "The companies in it and their prices",
                );
                if button(ui, label).on_hover_text(hint).clicked() {
                    asked = Some(Act::Source(topic.clone()));
                }
            }
        },
        |ui| {
            let wide = ui.available_width() >= RAIL_FROM;
            let Some(counts) = counts.filter(|counts| wide && counts.total > 0) else {
                list_body(b, ui, title, en, texts, counts, acts);
                return;
            };
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(RAIL, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(RAIL);
                        egui::ScrollArea::vertical()
                            .id_salt("md-board-topics")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                let clicked = article_topics::rail(ui, counts, b.pick.as_ref(), en);
                                if let Some(pick) = clicked {
                                    acts.push(Act::Pick(pick));
                                }
                            });
                    },
                );
                ui.add_space(14.);
                ui.vertical(|ui| list_body(b, ui, title, en, texts, None, acts));
            });
        },
    );
    acts.extend(asked);
}

/// The search and the articles. `counts` is given when the topics have no
/// column of their own.
fn list_body(
    b: &mut Board,
    ui: &mut egui::Ui,
    title: &str,
    en: bool,
    texts: &Texts,
    counts: Option<&article_topics::Counts>,
    acts: &mut Vec<Act>,
) {
    let labelled = b.scope.as_ref().is_some_and(Scope::topics);
    ui.horizontal(|ui| {
        let hint = if labelled {
            t(
                en,
                "제목 · 본문 · 태그 · 산업 · 테마 검색",
                "Search title, text, tags, topics",
            )
        } else {
            t(en, "제목 · 본문 · 태그 검색", "Search title, text, tags")
        };
        let id = egui::Id::new(("md-board-search", title));
        let counts = counts.filter(|counts| counts.total > 0);
        let room = if counts.is_some() { 200. } else { 24. };
        let search = page_kit::search(ui, &mut b.query, hint, id, room);
        crate::ui_audit::mark(ui, &search, "md-board-search", "text_input");
        if search.changed() {
            b.typed_at = Some(Instant::now());
            if b.query.is_empty() {
                b.typed_at = Some(Instant::now() - std::time::Duration::from_secs(1));
            }
        }
        if let Some(counts) = counts {
            let shown = b.pick.as_ref().map_or_else(
                || t(en, "산업 · 테마 전체", "All topics").to_owned(),
                |pick| pick.label(en).to_owned(),
            );
            let combo = egui::ComboBox::from_id_salt("md-board-topic")
                .width(150.)
                .truncate()
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.set_min_width(200.);
                    let clicked = article_topics::rail(ui, counts, b.pick.as_ref(), en);
                    if let Some(pick) = clicked {
                        acts.push(Act::Pick(pick));
                        ui.close_menu();
                    }
                });
            crate::ui_audit::mark(ui, &combo.response, "산업 · 테마 고르기", "combo_box");
        }
        if b.loading {
            ui.spinner();
        }
    });
    ui.add_space(6.);
    if b.items.is_empty() {
        if b.loading {
            ui.spinner();
        } else if !b.query.trim().is_empty() {
            page_kit::list_empty(
                ui,
                t(en, "검색 결과가 없습니다.", "No matching articles."),
                t(en, "다른 검색어로 찾아 보세요.", "Try other words."),
            );
        } else if b.pick.is_some() {
            page_kit::list_empty(
                ui,
                t(en, "이 분류의 글이 없습니다", "No articles here"),
                t(
                    en,
                    "＋ 글 올리기로 쓰면 이 분류가 붙은 새 글이 됩니다.",
                    "An article added now takes this topic.",
                ),
            );
        } else {
            page_kit::list_empty(
                ui,
                t(en, texts.empty.0, texts.empty.1),
                t(en, texts.empty_note.0, texts.empty_note.1),
            );
        }
        return;
    }
    let output = egui::ScrollArea::vertical()
        .id_salt("md-board-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in &b.items {
                let selected = b.selected.as_deref() == Some(item.id.as_str());
                let (response, lead) = row(ui, item, selected, labelled, en);
                if lead {
                    acts.push(set_topics_of(item));
                } else if response.clicked() {
                    acts.push(Act::Select(item.id.clone()));
                }
                if response.double_clicked() {
                    acts.push(Act::ReadItem(item.id.clone()));
                }
                response.context_menu(|ui| row_menu(ui, item, labelled, en, acts));
            }
            if b.more {
                ui.add_space(6.);
                if button(ui, t(en, "더 보기", "Show more")).clicked() {
                    acts.push(Act::More);
                }
            }
        });
    page_kit::settle_scroll(ui.ctx(), &output);
}

fn set_topics_of(item: &Summary) -> Act {
    Act::SetTopics(item.id.clone(), item.title.clone(), item.topics.clone())
}

/// Right-click menu of one article in the list.
fn row_menu(ui: &mut egui::Ui, item: &Summary, labelled: bool, en: bool, acts: &mut Vec<Act>) {
    if ui
        .button(t(en, "전체 화면으로 읽기", "Read full screen"))
        .clicked()
    {
        acts.push(Act::ReadItem(item.id.clone()));
        ui.close_menu();
    }
    if ui.button(t(en, "편집", "Edit")).clicked() {
        acts.push(Act::EditItem(item.id.clone()));
        ui.close_menu();
    }
    if labelled
        && ui
            .button(t(en, "산업 · 테마 지정…", "Set industries and themes…"))
            .clicked()
    {
        acts.push(set_topics_of(item));
        ui.close_menu();
    }
    ui.separator();
    if ui
        .button(t(en, "휴지통으로 이동", "Move to trash"))
        .clicked()
    {
        acts.push(Act::DeleteItem(item.id.clone(), item.title.clone()));
        ui.close_menu();
    }
}

/// One article. With `labelled` its industries and themes stand in a column
/// before it, so they line up down the list; the second value is true when
/// that column was pressed.
fn row(
    ui: &mut egui::Ui,
    item: &Summary,
    selected: bool,
    labelled: bool,
    en: bool,
) -> (egui::Response, bool) {
    let slot = ui.painter().add(egui::Shape::Noop);
    let title = if item.title.trim().is_empty() {
        t(en, "제목 없는 글", "Untitled")
    } else {
        item.title.as_str()
    };
    let inner = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !labelled {
                row_text(ui, item, title);
                return None;
            }
            let width = if ui.available_width() < 640. {
                110.
            } else {
                168.
            };
            ui.horizontal_top(|ui| {
                let lead = ui
                    .allocate_ui_with_layout(
                        egui::vec2(width, 0.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(width);
                            article_topics::lead(ui, &item.topics, width, en);
                        },
                    )
                    .response
                    .rect;
                ui.add_space(6.);
                ui.vertical(|ui| row_text(ui, item, title));
                Some(lead)
            })
            .inner
        });
    let rect = inner.response.rect;
    let response = ui
        .interact(rect, ui.id().with(("md-row", &item.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text_at_pointer(t(
            en,
            "두 번 누르면 전체 화면으로 읽습니다 · 오른쪽 클릭으로 메뉴",
            "Double-click to read full screen · right-click for more",
        ));
    let lead = inner.inner.map(|area| {
        let area = egui::Rect::from_x_y_ranges(area.x_range(), rect.y_range());
        let names: Vec<&str> = item.topics.iter().map(|t| t.name.as_str()).collect();
        let hint = if names.is_empty() {
            t(
                en,
                "눌러서 이 글의 산업 · 테마를 고릅니다",
                "Press to set this article's industries and themes",
            )
            .to_owned()
        } else {
            format!(
                "{}\n{}",
                names.join(" · "),
                t(en, "눌러서 고칩니다", "Press to change")
            )
        };
        let lead = ui
            .interact(area, ui.id().with(("md-lead", &item.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint);
        crate::ui_audit::mark_scrolled(ui, &lead, &format!("산업 · 테마: {title}"), "button");
        lead
    });
    let on_lead = lead.as_ref().is_some_and(egui::Response::hovered);
    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if response.hovered() || on_lead {
        theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045)
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .set(slot, egui::Shape::rect_filled(rect, 8., fill));
    crate::ui_audit::mark_scrolled(ui, &response, title, "list_item");
    (response, lead.is_some_and(|lead| lead.clicked()))
}

/// The title, the date and tags, and the start of the text.
fn row_text(ui: &mut egui::Ui, item: &Summary, title: &str) {
    ui.spacing_mut().item_spacing.y = 3.;
    ui.add(
        egui::Label::new(theme::headline(title, 14.))
            .truncate()
            .selectable(false),
    );
    let mut meta = item.date.clone();
    if !item.tags.trim().is_empty() {
        meta.push_str(" · ");
        meta.push_str(item.tags.trim());
    }
    ui.add(
        egui::Label::new(
            RichText::new(meta)
                .small()
                .color(ui.visuals().weak_text_color()),
        )
        .truncate()
        .selectable(false),
    );
    let excerpt = excerpt(&item.excerpt);
    if !excerpt.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(excerpt)
                    .small()
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
}

/// One line of plain text from the stored excerpt: Markdown markers and
/// line breaks removed.
fn excerpt(raw: &str) -> String {
    raw.lines()
        .map(|line| line.trim().trim_start_matches(['#', '>', '-', '*', ' ']))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn pane(
    b: &mut Board,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    if b.draft.is_some() {
        editor(b, ui, cache, reading, en, acts);
    } else if let Some(doc) = &b.article {
        reader(doc, ui, cache, reading, en, acts);
    } else if b.selected.is_some() {
        if button(ui, t(en, "‹ 목록", "‹ List")).clicked() {
            acts.push(Act::Back);
        }
        ui.spinner();
    } else {
        page_kit::empty(
            ui,
            t(en, "글을 고르세요", "Pick an article"),
            t(
                en,
                "왼쪽 목록에서 글을 열거나 ＋ 글 올리기로 시작하세요. AI가 만든 Markdown은 이 화면에서 Ctrl+V로 붙여 넣거나 파일을 끌어다 놓으면 바로 새 글이 됩니다.",
                "Open an article from the list or add one. Press Ctrl+V on this page or drop a Markdown file to start a new article.",
            ),
        );
    }
}

/// The open article as the app's other reading screens show text: its
/// actions in a bar along the top of the card, then a page-shaped column
/// with the title, its kind, date and tags, and the text at the reading
/// size, line height and width set in 설정 → 편집기.
fn reader(
    doc: &Document,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    crate::reading_tools::card(ui, |ui| {
        let spacing = ui.spacing().item_spacing;
        actions(doc, ui, en, acts);
        let markdown = article_markdown(doc);
        let title = doc.display_title();
        let body = crate::document_viewer::without_duplicate_title(&markdown, title);
        let body = crate::document_viewer::without_leading_details(body);
        let output = egui::ScrollArea::vertical()
            .id_salt(("md-board-article", &doc.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                page_kit::reading_column(ui, reading.column(), |ui| {
                    egui::Frame::new()
                        .inner_margin(page_kit::article_margin())
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = spacing;
                            article(doc, title, body, ui, cache, reading, en, acts);
                        });
                });
            });
        page_kit::settle_scroll(ui.ctx(), &output);
    });
}

/// The reader's bar, the one every post screen has: ‹ 목록 on narrow
/// windows, 편집 and the rest on the left, the reading tools on the right,
/// 삭제 at the end of 더보기.
fn actions(doc: &Document, ui: &mut egui::Ui, en: bool, acts: &mut Vec<Act>) {
    use crate::reading_tools::{Action, Bar};
    let mut bar = Bar::new("md-board");
    bar.back = Some((
        t(en, "‹ 목록", "‹ List"),
        t(en, "목록으로 돌아가기 · Esc", "Back to the list · Esc"),
    ));
    bar.delete = Some(true);
    let mut kinds = vec![Act::Edit, Act::Copy];
    let topics = doc.kind == Kind::Industry;
    bar.actions.push(Action::new(t(en, "편집", "Edit")));
    bar.actions
        .push(Action::new(t(en, "Markdown 복사", "Copy Markdown")).hint(t(
            en,
            "글 전체를 Markdown으로 복사",
            "Copy the article as Markdown",
        )));
    if topics {
        bar.actions
            .push(Action::new(t(en, "산업 · 테마 지정", "Set topics")).hint(t(
                en,
                "글 앞에 붙는 산업 · 테마 · 종목 분류를 고릅니다",
                "Picks the industries, themes and categories of the article",
            )));
        kinds.push(Act::SetTopics(
            doc.id.clone(),
            doc.title.clone(),
            doc.topics.clone(),
        ));
    }
    if !structured(doc).is_empty() {
        bar.actions
            .push(Action::new(t(en, "전체 편집기", "Full editor")));
        kinds.push(Act::FullEditor);
    }
    let picked = crate::reading_tools::bar(ui, acts, bar, |_, _| {}, |_, _| {});
    if picked.back {
        acts.push(Act::Back);
    }
    if let Some(index) = picked.action {
        acts.push(kinds[index].clone());
    }
    if picked.delete {
        acts.push(Act::Delete);
    }
    if picked.fullscreen {
        acts.push(Act::Read);
    }
}

/// Title, the line under it and the text of an article.
#[allow(clippy::too_many_arguments)]
fn article(
    doc: &Document,
    title: &str,
    body: &str,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    let hint = t(
        en,
        "누르면 글을 전체 화면으로 읽습니다 · Esc로 닫기",
        "Read the article full screen · Esc closes",
    );
    let tags: Vec<&str> = doc
        .tags
        .split([',', ' '])
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .take(8)
        .collect();
    let read =
        crate::reading_tools::heading(ui, reading, doc.kind.label(en), title, Some(hint), |ui| {
            for topic in &doc.topics {
                let colors = page_kit::industry_colors(ui.visuals(), &topic.name);
                let pill = article_topics::pill(ui, &topic.name, 260., 13., colors)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(t(
                        en,
                        "이 분류의 글을 모아 봅니다",
                        "Shows the articles on this topic",
                    ));
                if pill.clicked() {
                    acts.push(Act::Pick(Some(Pick::One(topic.clone()))));
                }
            }
            if !doc.date.trim().is_empty() {
                page_kit::meta(ui, &doc.date);
            }
            for tag in tags {
                page_kit::chip(ui, tag);
            }
        });
    if read {
        acts.push(Act::Read);
    }
    if body.trim().is_empty() {
        ui.weak(t(
            en,
            "본문이 비어 있습니다. 편집을 눌러 Markdown을 붙여 넣으세요.",
            "No text yet. Choose Edit and paste Markdown.",
        ));
    } else {
        let (body, charts) = crate::document_viewer::inline_body(ui.ctx(), body);
        if charts && crate::document_viewer::chart_notice(ui, en) {
            acts.push(Act::Read);
        }
        if let Some(target) = crate::knowledge_links::render_reading(ui, cache, &body, reading) {
            crate::knowledge_links::queue_open(ui.ctx(), target);
        }
    }
}

fn editor(
    b: &mut Board,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    let hide_preview = b.hide_preview;
    let labelled = b.scope.as_ref().is_some_and(Scope::topics);
    let Some(draft) = b.draft.as_mut() else {
        return;
    };
    let saving = draft.saving;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if button(ui, t(en, "‹ 목록", "‹ List")).clicked() {
                    acts.push(Act::Back);
                }
                ui.label(theme::headline(
                    if draft.base.is_some() {
                        t(en, "글 편집", "Edit article")
                    } else {
                        t(en, "새 글", "New article")
                    },
                    18.,
                ));
                if draft.dirty() {
                    page_kit::chip(ui, t(en, "저장 안 됨", "Unsaved"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, t(en, "저장", "Save"), !saving).clicked() {
                        acts.push(Act::Save);
                    }
                    if button(ui, t(en, "취소", "Cancel")).clicked() {
                        acts.push(Act::Cancel);
                    }
                    if saving {
                        ui.spinner();
                    }
                });
            });
            ui.add_space(6.);
            ui.add_enabled_ui(!saving, |ui| {
                let gap = ui.spacing().item_spacing.x;
                let width = ui.available_width();
                let narrow = width < 560.;
                // `theme::field` adds a 10 px margin on each side of the text.
                let title_width = if narrow {
                    width - 20.
                } else {
                    (width - 130. - 190. - gap * 2. - 60.).max(180.)
                };
                ui.horizontal_wrapped(|ui| {
                    let title = ui.add(
                        theme::field(&mut draft.title)
                            .desired_width(title_width)
                            .char_limit(300)
                            .hint_text(t(
                                en,
                                "제목 (비우면 첫 # 제목을 씁니다)",
                                "Title (empty uses the first # heading)",
                            )),
                    );
                    crate::ui_audit::mark(ui, &title, "md-board-title", "text_input");
                    ui.add(
                        theme::field(&mut draft.date)
                            .desired_width(130.)
                            .char_limit(10)
                            .hint_text("YYYY-MM-DD"),
                    );
                    ui.add(
                        theme::field(&mut draft.tags)
                            .desired_width(if narrow { width - 20. } else { 190. })
                            .char_limit(300)
                            .hint_text(t(en, "태그 (쉼표로 구분)", "Tags, comma separated")),
                    );
                });
                if labelled {
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        for topic in &draft.topics {
                            let colors = page_kit::industry_colors(ui.visuals(), &topic.name);
                            if article_topics::pill(ui, &topic.name, 220., 13., colors).clicked() {
                                acts.push(Act::DraftTopics);
                            }
                        }
                        let label = t(en, "산업 · 테마 고르기", "Set topics");
                        if button(ui, label).clicked() {
                            acts.push(Act::DraftTopics);
                        }
                        if draft.topics.is_empty() {
                            ui.weak(t(
                                en,
                                "고르면 목록에서 글 앞에 붙고, 분류별로 모아 볼 수 있습니다",
                                "Shown before the article in the list",
                            ));
                        }
                    });
                }
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, t(en, "파일 열기", "Open file")).clicked() {
                        acts.push(Act::File(None));
                    }
                    let preview = if hide_preview {
                        t(en, "미리보기 켜기", "Show preview")
                    } else {
                        t(en, "미리보기 끄기", "Hide preview")
                    };
                    if button(ui, preview).clicked() {
                        acts.push(Act::TogglePreview);
                    }
                    ui.weak(t(
                        en,
                        "Ctrl+V 붙여넣기 · 파일 끌어다 놓기 · Ctrl+S 저장",
                        "Ctrl+V pastes · drop a file · Ctrl+S saves",
                    ));
                });
                if draft.base.as_ref().is_some_and(|d| !structured(d).is_empty()) {
                    ui.weak(t(
                        en,
                        "이전 편집기에서 쓴 사실 · 해석 · 출처 항목은 그대로 보존되고 읽기 화면에 함께 표시됩니다.",
                        "Facts, interpretation and sources written in the older editor are kept and shown in the reader.",
                    ));
                }
                ui.add_space(4.);
                let id = egui::Id::new(("md-board-editor", draft.base.as_ref().map(|d| d.id.clone())));
                let compact = crate::document_viewer::compact_reading(reading);
                crate::document_viewer::editor_panes(
                    ui,
                    id,
                    &mut draft.body,
                    &mut draft.focus,
                    !hide_preview,
                    compact.size,
                    |ui, text| {
                        crate::document_viewer::reading_preview(
                            ui,
                            id.with("preview"),
                            cache,
                            compact,
                            text,
                            t(en, "미리보기", "Preview"),
                        );
                    },
                );
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_heading_names_untitled_drafts() {
        assert_eq!(
            heading_title("요약 없이\n\n# 금리 전망 2027 #\n## 세부").as_deref(),
            Some("금리 전망 2027")
        );
        assert_eq!(
            heading_title("```\n# 코드 안\n```\n### 반도체 업황").as_deref(),
            Some("반도체 업황")
        );
        assert_eq!(heading_title("#해시태그\n    # 들여쓴 코드"), None);
        assert_eq!(heading_title("본문만 있음"), None);
    }

    #[test]
    fn absorb_fills_then_appends() {
        let mut draft = Draft::blank();
        draft.absorb("\u{feff}# 매크로 점검\r\n\r\n본문", None);
        assert_eq!(draft.title, "매크로 점검");
        assert_eq!(draft.body, "# 매크로 점검\n\n본문");
        draft.absorb("추가 문단", Some("file"));
        assert_eq!(draft.body, "# 매크로 점검\n\n본문\n\n추가 문단");
        assert_eq!(draft.title, "매크로 점검");
        assert!(draft.dirty());
        let mut named = Draft::blank();
        named.absorb("본문만", Some("반도체 메모"));
        assert_eq!(named.title, "반도체 메모");
    }

    #[test]
    fn reader_keeps_older_sections() {
        let mut doc = Document::new(Kind::Macro);
        doc.body = "# 본문".into();
        doc.facts = "CPI 3.1%".into();
        doc.sources = "통계청".into();
        let markdown = article_markdown(&doc);
        assert!(markdown.starts_with("# 본문\n\n## 객관적 사실\n\nCPI 3.1%"));
        assert!(markdown.ends_with("## 출처\n\n통계청"));
        let draft = Draft::from(&doc);
        assert!(!draft.dirty());
    }

    #[test]
    fn unsaved_drafts_hold_navigation() {
        assert!(Act::Select("x".into()).leaves_draft());
        assert!(Act::New.leaves_draft());
        assert!(!Act::Save.leaves_draft());
        assert!(!Act::Absorb("x".into()).leaves_draft());
    }
}

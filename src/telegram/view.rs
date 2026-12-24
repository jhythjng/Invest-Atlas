use super::{
    legacy,
    store::{self, Entry, Field, ListKey, Listing, Order, MAX_MARKDOWN, PAGE_SIZE},
};
use crate::{
    app::{Atlas, Command, Page},
    deletion::{self, Stored, Target},
    document_viewer as viewer,
    library::{
        embedded_report::{self, Host, Message},
        rich_report::{self, ReportSource, Session},
    },
    page_kit, theme,
    writing::{
        clipboard::{Paste, PasteShortcut},
        outline::Outline,
        report_list::{self, cell},
    },
};
use anyhow::Result;
use eframe::egui::{self, RichText};
use egui_commonmark::CommonMarkCache;
use rusqlite::Connection;
use std::time::{Duration, Instant};

const PROMPT: &str = "이용 권한이 있는 자료만 종합하여 한국어 투자 리서치를 작성하세요. 중복되는 정보를 합치고 중요한 사실·당사자 주장·해석을 구분하세요. 매크로, 산업, 개별 기업의 변화와 기존 투자 가설에 미치는 영향을 설명하세요. 핵심 투자 시사점, 기회, 위험, 주요 일정, 추가 검증 필요 정보를 정리하세요. 실제 출처와 수치만 보존하고 검증되지 않은 수치를 추정하지 마세요. 첫 번째 # 제목, 분석 기준일(YYYY-MM-DD), 작성자를 명시하고 ## 소제목을 사용하세요. 하나의 복사 가능한 Markdown 코드 블록으로 출력하세요. 내부에 그래프를 넣으면 바깥쪽은 네 개 이상의 백틱을 쓰세요. 기존 ECharts 그래프는 echarts 코드 블록의 선언적 JSON으로 유지하세요. 문자열 formatter는 사용할 수 있으며 JavaScript 함수는 넣지 마세요. 자료에 없는 항목은 생략하세요.";

pub enum Job {
    List(ListKey),
    Open(String),
    Save(Entry),
    Preview(Entry),
    History(String),
}

pub enum Reply {
    Listed(Box<ListReply>),
    Opened(Entry),
    Saved(Entry),
    Preview(Entry),
    History(Vec<crate::report_revisions::Revision>),
}

pub struct ListReply {
    key: ListKey,
    listing: Listing,
}

pub(crate) fn work(conn: &Connection, job: Job) -> Result<Reply> {
    Ok(match job {
        Job::List(key) => {
            let listing = store::listing(conn, &key)?;
            Reply::Listed(Box::new(ListReply { key, listing }))
        }
        Job::Open(id) => Reply::Opened(store::read(conn, &id)?),
        Job::Save(entry) => Reply::Saved(store::save(conn, entry)?),
        Job::Preview(entry) => Reply::Preview(entry),
        Job::History(id) => Reply::History(crate::report_revisions::read(conn, "telegram", &id)?),
    })
}

struct NativeReader {
    outline: Outline,
    interactive: bool,
}

#[derive(Default)]
pub struct State {
    listing: Option<Listing>,
    loaded: Option<ListKey>,
    offset: usize,
    query: String,
    query_edited: Option<Instant>,
    author: Option<String>,
    report: Option<Entry>,
    draft: Option<Draft>,
    preview: Option<Entry>,
    legacy: Option<legacy::Message>,
    cache: CommonMarkCache,
    host: Host,
    edit_preview: viewer::DraftPreview,
    session: Option<Session>,
    native: Option<NativeReader>,
    original: bool,
    paste: PasteShortcut,
    initialized: bool,
    reopening: bool,
    history: Option<viewer::History>,
    split: bool,
    busy: bool,
    pub(crate) saving: bool,
    error: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Draft {
    entry: Entry,
    editing: bool,
    fixed: [bool; 3],
    #[serde(skip)]
    focus_body: bool,
    #[serde(skip)]
    prompt: Option<String>,
}

impl Draft {
    fn new(markdown: String, author: &str) -> Self {
        let mut entry = Entry::new(markdown);
        if entry.date.is_empty() {
            entry.date = store::today();
        }
        if entry.channel.is_empty() {
            entry.channel = author.to_owned();
        }
        Self {
            entry,
            editing: false,
            fixed: [false; 3],
            focus_body: true,
            prompt: None,
        }
    }

    fn infer(&mut self, author: &str) {
        if self.fixed.iter().all(|fixed| *fixed) {
            return;
        }
        let fields = store::metadata(&self.entry.markdown);
        if !self.fixed[0] {
            self.entry.title = fields.title;
        }
        if !self.fixed[1] {
            self.entry.date = if fields.date.is_empty() {
                store::today()
            } else {
                fields.date
            };
        }
        if !self.fixed[2] {
            self.entry.channel = if fields.channel.is_empty() {
                author.to_owned()
            } else {
                fields.channel
            };
        }
    }
}

impl State {
    pub(crate) fn enter(&mut self) {
        self.error.clear();
    }

    fn begin(&mut self, markdown: String, author: &str) {
        if markdown.len() > MAX_MARKDOWN {
            self.error = "한 리포트에 Markdown을 12 MiB까지 저장할 수 있습니다.".into();
            return;
        }
        self.draft = Some(Draft::new(markdown, author));
        self.original = false;
        self.reset_reader();
        self.error.clear();
    }

    fn open(&mut self, report: Entry) {
        self.report = Some(report);
        self.draft = None;
        self.preview = None;
        self.original = false;
        self.reset_reader();
    }

    fn close_reader(&mut self) {
        self.report = None;
        self.original = false;
        self.reset_reader();
    }

    fn reset_reader(&mut self) {
        self.session = None;
        self.edit_preview = Default::default();
        self.native = None;
        self.cache = Default::default();
        self.host.reset();
    }

    fn key(&self, order: Order) -> ListKey {
        ListKey {
            order,
            offset: self.offset,
            query: self.query.trim().to_owned(),
            author: self.author.clone(),
        }
    }
}

fn send(a: &Atlas, s: &mut State, job: Job) {
    s.saving = matches!(job, Job::Save(_));
    s.busy = true;
    s.error.clear();
    a.send(Command::Telegram(job));
}

pub(crate) fn apply(a: &mut Atlas, result: Result<Reply, String>) {
    let s = &mut a.telegram;
    s.busy = false;
    let was_saving = std::mem::take(&mut s.saving);
    let reopening = std::mem::take(&mut s.reopening);
    match result {
        Ok(Reply::Listed(reply)) => {
            let ListReply { key, listing } = *reply;
            if listing.rows.is_empty() && key.offset > 0 {
                s.offset = key.offset.saturating_sub(PAGE_SIZE);
            }
            s.listing = Some(listing);
            s.loaded = Some(key);
        }
        Ok(Reply::Opened(report)) => {
            a.prefs.layout.reader.last_telegram = Some(report.id.clone());
            a.prefs
                .layout
                .reader
                .visit(Page::Telegram, &report.id, &report.title);
            s.open(report);
            a.persist();
        }
        Ok(Reply::Saved(report)) => {
            let author = report.channel.clone();
            a.prefs.layout.reader.last_telegram = Some(report.id.clone());
            a.prefs
                .layout
                .reader
                .visit(Page::Telegram, &report.id, &report.title);
            s.open(report);
            clear_draft(&a.root);
            s.loaded = None;
            if a.prefs.telegram.last_author != author && !author.is_empty() {
                a.prefs.telegram.last_author = author;
            }
            a.persist();
            a.status = "텔레그램 분석 리포트를 저장했습니다.".into();
        }
        Ok(Reply::Preview(report)) => {
            s.preview = Some(report);
            s.reset_reader();
        }
        Ok(Reply::History(versions)) => s.history = Some(viewer::History::new(versions)),
        Err(error) => {
            s.error = error;
            if reopening {
                a.prefs.layout.reader.last_telegram = None;
                a.persist();
            } else {
                s.loaded = Some(s.key(a.prefs.telegram.order));
            }
            if was_saving {
                a.closing = false;
            }
        }
    }
}

pub(crate) fn changed(a: &mut Atlas, ids: &[String], restore: bool) {
    let s = &mut a.telegram;
    s.loaded = None;
    s.listing = None;
    if !restore {
        if s.report.as_ref().is_some_and(|r| ids.contains(&r.id)) {
            s.close_reader();
        }
        a.prefs
            .layout
            .reader
            .open_reports
            .retain(|doc| doc.page != Page::Telegram || !ids.contains(&doc.id));
        a.prefs
            .layout
            .reader
            .recent
            .retain(|doc| doc.page != Page::Telegram || !ids.contains(&doc.id));
        if a.prefs
            .layout
            .reader
            .last_telegram
            .as_ref()
            .is_some_and(|id| ids.contains(id))
        {
            a.prefs.layout.reader.last_telegram = None;
        }
        a.persist();
    }
}

pub(crate) fn open_report(a: &mut Atlas, id: String) {
    if a.telegram.busy || a.telegram.draft.is_some() {
        return;
    }
    a.navigate(Page::Telegram);
    let mut state = std::mem::take(&mut a.telegram);
    state.initialized = true;
    state.query.clone_from(&a.prefs.telegram.query);
    state.author.clone_from(&a.prefs.telegram.author);
    send(a, &mut state, Job::Open(id));
    a.telegram = state;
}

pub(crate) fn open_legacy(a: &mut Atlas, message: legacy::Message) {
    a.telegram.legacy = Some(message);
}

pub(crate) fn poll(a: &mut Atlas, ctx: &egui::Context) {
    let active = a.prefs.page == Page::Telegram && reading(a);
    let mut exit_fullscreen = false;
    let mut changed = false;
    let s = &mut a.telegram;
    for message in s.host.poll(ctx) {
        match message {
            Message::Follow { url } => crate::library::view::follow_report_link(ctx, &url),
            Message::Error { message } => s.host.error = Some(message),
            Message::Search => s.host.find(),
            Message::Outline { visible } => changed |= a.prefs.layout.reader.set_outline(visible),
            Message::Scroll { y } => {
                if let Some(report) = s.report.as_ref().filter(|_| s.draft.is_none()) {
                    changed |= a
                        .prefs
                        .layout
                        .reader
                        .remember(&format!("telegram:{}", report.id), y);
                }
            }
            Message::ExitFullscreen if active => exit_fullscreen = true,
            Message::Zoom { step } if active => {
                changed |= viewer::adjust_size(&mut a.prefs.layout.size, f32::from(step))
            }
            _ => {}
        }
    }
    let export = s
        .session
        .as_ref()
        .and_then(|session| session.exports.try_recv().ok());
    if let Some(message) = &s.legacy {
        let modal = egui::Modal::new(egui::Id::new("archived-telegram-source")).show(ctx, |ui| {
            ui.set_width(
                ui.ctx()
                    .screen_rect()
                    .width()
                    .mul_add(0.7, 0.)
                    .clamp(300., 720.),
            );
            ui.label(crate::theme::headline(
                "이전 버전에서 저장한 텔레그램 출처",
                19.,
            ));
            ui.weak(&message.channel);
            egui::ScrollArea::vertical()
                .max_height(420.)
                .show(ui, |ui| {
                    ui.label(&message.text);
                });
            ui.horizontal_wrapped(|ui| {
                if let Some(url) = &message.source {
                    if ui.small_button("원문 링크 열기").clicked() {
                        crate::library::view::follow_report_link(ctx, url);
                    }
                }
                ui.button("닫기").clicked()
            })
            .inner
        });
        if modal.inner || modal.should_close() {
            s.legacy = None;
        }
    }
    if let Some(export) = export {
        crate::library::view::save_report_export(a, export);
    }
    if changed {
        a.persist();
    }
    if exit_fullscreen {
        if crate::report_fullscreen::active(a) {
            crate::report_fullscreen::exit(a, ctx);
        } else {
            viewer::request_close(ctx);
        }
    }
}

pub(crate) fn sync(a: &mut Atlas, ctx: &egui::Context, frame: &eframe::Frame) {
    let options = viewer::Options::from_atlas(a);
    let s = &mut a.telegram;
    let visible = a.prefs.page == Page::Telegram
        && a.removal.is_none()
        && a.error.is_none()
        && !a.palette
        && !a.desk.quick
        && s.legacy.is_none();
    let url = if s.draft.is_some() && s.preview.is_none() && s.split {
        s.edit_preview.session()
    } else {
        s.session.as_ref()
    }
    .map(|session| format!("{}&telegram=1", session.embedded_url()));
    s.host.sync(ctx, frame, url.as_deref(), !visible, options);
}

fn clipboard() -> Result<String, &'static str> {
    let text = arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .map_err(|_| "클립보드에 붙여넣을 텍스트가 없습니다.")?;
    if text.trim().is_empty() {
        Err("클립보드에 붙여넣을 텍스트가 없습니다.")
    } else if text.len() > MAX_MARKDOWN {
        Err("한 리포트에 Markdown을 12 MiB까지 저장할 수 있습니다.")
    } else {
        Ok(text)
    }
}

pub(crate) fn import_text(a: &mut Atlas, text: String) {
    a.navigate(Page::Telegram);
    a.telegram.initialized = true;
    a.telegram.begin(text, &a.prefs.telegram.last_author);
}

pub(crate) fn editing(a: &Atlas) -> bool {
    a.prefs.page == Page::Telegram && a.telegram.draft.as_ref().is_some_and(|draft| draft.editing)
}

pub(crate) fn reading(a: &Atlas) -> bool {
    a.telegram.report.is_some() && a.telegram.draft.is_none() && !a.telegram.original
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut s = std::mem::take(&mut a.telegram);
    if !s.initialized {
        s.initialized = true;
        s.query.clone_from(&a.prefs.telegram.query);
        s.author.clone_from(&a.prefs.telegram.author);
        s.draft = viewer::draft_read(&draft_path(&a.root));
        if let Some(id) = a
            .prefs
            .layout
            .reader
            .last_telegram
            .clone()
            .filter(|_| s.draft.is_none())
        {
            s.reopening = true;
            send(a, &mut s, Job::Open(id));
        }
    }
    if s.draft.is_some() {
        editor(a, &mut s, ui);
    } else if s.report.is_some() {
        reader(a, &mut s, ui);
    } else {
        let search = ui.make_persistent_id("telegram-search");
        if !s.busy
            && !a.removal_pending
            && a.removal.is_none()
            && a.error.is_none()
            && !a.palette
            && !a.desk.quick
            && !ui.ctx().memory(|m| {
                m.has_focus(search) || m.any_popup_open() || m.top_modal_layer().is_some()
            })
        {
            let text = match ui.ctx().input_mut(|input| s.paste.take(input)) {
                Some(Paste::Text(text)) => Some(Ok(text)),
                Some(Paste::Clipboard) => Some(clipboard()),
                None => None,
            };
            match text {
                Some(Ok(text)) => s.begin(text, &a.prefs.telegram.last_author),
                Some(Err(error)) => s.error = error.into(),
                None => {}
            }
            let dropped = ui.ctx().input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .find(|p| crate::md_board::is_markdown(p))
            });
            if let Some(path) = dropped {
                match crate::md_board::read_markdown(&path) {
                    Ok(text) => s.begin(text, &a.prefs.telegram.last_author),
                    Err(error) => s.error = error,
                }
            }
        } else {
            s.paste.delivered = false;
        }
        if s.draft.is_some() {
            editor(a, &mut s, ui);
        } else {
            home(a, &mut s, ui, search);
        }
    }
    if s.history.as_mut().is_some_and(|history| history.show(ui)) {
        s.history = None;
    }
    a.telegram = s;
}

fn draft_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join("drafts").join("telegram-reader.draft")
}

fn clear_draft(root: &std::path::Path) {
    if let Err(error) = std::fs::remove_file(draft_path(root)) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(%error, "could not remove Telegram editing draft");
        }
    }
}

fn home(a: &mut Atlas, s: &mut State, ui: &mut egui::Ui, search: egui::Id) {
    theme::constrain(ui, report_list::MAX_WIDTH);
    let key = s.key(a.prefs.telegram.order);
    let query_ready = s
        .query_edited
        .is_none_or(|edited| edited.elapsed() >= Duration::from_millis(180));
    if !s.busy && !a.removal_pending && s.loaded.as_ref() != Some(&key) {
        if query_ready {
            send(a, s, Job::List(key));
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(180));
        }
    }
    let english = a.prefs.english;
    let can_create = !s.busy && !a.removal_pending;
    let mut create = false;
    page_kit::header(
        ui,
        if english {
            "INBOX · CHANNEL ANALYSIS"
        } else {
            "수집함 · 채널 분석"
        },
        if english {
            "Telegram analysis"
        } else {
            "텔레그램 분석"
        },
        if english {
            "Add a channel analysis, press Ctrl+V or drop a Markdown file to open the editor; saved reports can be found by author and date."
        } else {
            "＋ 글 올리기, Ctrl+V 붙여넣기나 Markdown 파일 끌어다 놓기로 편집기가 열리고, 저장한 리포트는 작성자·날짜별로 찾을 수 있습니다."
        },
        |ui| {
            create = theme::new_record(
                ui,
                if english {
                    "＋ Add analysis"
                } else {
                    "＋ 글 올리기"
                },
                can_create,
            )
            .clicked();
        },
    );
    if create {
        s.begin(String::new(), &a.prefs.telegram.last_author);
    }
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    if !s.error.is_empty() {
        let tone = ui.visuals().error_fg_color;
        if page_kit::banner(ui, &s.error, tone, "다시 불러오기") {
            s.loaded = None;
        }
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    }
    if s.busy && s.listing.is_none() {
        ui.spinner();
        return;
    }
    if s.listing
        .as_ref()
        .is_some_and(|data| data.authors.is_empty())
    {
        page_kit::empty(
            ui,
            "저장된 리포트가 없습니다",
            "텔레그램에서 받은 분석을 복사해 이 화면에서 Ctrl+V로 붙여넣거나 ＋ 글 올리기를 누르세요. 저장하면 최신 분석과 보관 목록이 여기에 표시됩니다.",
        );
        return;
    }
    if let Some(latest) = s.listing.as_ref().and_then(|data| data.latest.as_ref()) {
        let byline = format!(
            "{}  ·  {}",
            shown_date(&latest.date),
            shown_author(&latest.author)
        );
        // The saved list scrolls inside the page, so a short window keeps
        // only the latest title and leaves the height to the list.
        let sections = if ui.ctx().screen_rect().height() < 700. {
            0
        } else if ui.available_height() < 560. {
            2
        } else {
            4
        };
        let open = page_kit::latest(ui, "최신 분석", &latest.title, &byline, english, |ui| {
            if sections > 0 {
                viewer::summary(ui, latest.sections.iter().take(sections).cloned());
            }
        });
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
        if open && !s.busy {
            let id = latest.id.clone();
            send(a, s, Job::Open(id));
        }
    }
    let count = s.listing.as_ref().map(|data| format!("{}건", data.total));
    page_kit::list(
        ui,
        "저장된 리포트",
        count.as_deref(),
        |_| {},
        |ui| history(a, s, ui, search),
    );
}

fn reader(a: &mut Atlas, s: &mut State, ui: &mut egui::Ui) {
    let Some(entry) = s.report.take() else { return };
    let options = viewer::Options::from_atlas(a);
    let key = format!("telegram:{}", entry.id);
    {
        let mut mode = usize::from(s.original);
        let enabled = !s.busy && !a.removal_pending;
        let actions = viewer::PostActions {
            edit: Some(enabled),
            delete: Some(enabled),
            review: enabled.then_some(crate::decision_workspace::Origin {
                kind: crate::decision_engine::SourceKind::Telegram,
                id: &entry.id,
                title: &entry.title,
                stock: None,
            }),
            full_window: false,
        };
        let result = viewer::premium_toolbar(a, ui, actions, |a, ui| {
            for (value, name) in [(0, "읽기"), (3, "분할 화면"), (1, "원본 Markdown")] {
                if value != mode && ui.button(name).clicked() {
                    mode = value;
                    viewer::close_reader_menu(ui);
                }
            }
            viewer::copy_body(ui, store::body(&entry.markdown));
            viewer::favorite(a, ui, &key);
            if ui
                .add_enabled(!s.busy, egui::Button::new("버전 기록"))
                .clicked()
            {
                send(a, s, Job::History(entry.id.clone()));
                viewer::close_reader_menu(ui);
            }
            if ui.button("Markdown 복사").clicked() {
                ui.ctx().copy_text(entry.markdown.clone());
                viewer::close_reader_menu(ui);
            }
        });
        if result.delete {
            deletion::ask(
                a,
                Target::Stored(Stored::Telegram(vec![entry.id.clone()])),
                entry.title.clone(),
                false,
            );
        }
        if result.edit {
            mode = 2;
        }
        if result.close {
            if let Some(native) = &s.native {
                a.prefs
                    .layout
                    .reader
                    .remember(&key, native.outline.position());
            }
            a.prefs.layout.reader.last_telegram = None;
            a.persist();
            s.close_reader();
            return;
        }
        if mode >= 2 {
            s.split = mode == 3;
            s.draft = Some(Draft {
                entry: entry.clone(),
                editing: true,
                fixed: [true; 3],
                focus_body: true,
                prompt: None,
            });
            s.reset_reader();
        } else {
            s.original = mode == 1;
        }
    }
    if s.draft.is_none() {
        if s.original {
            viewer::heading(ui, &entry.title, "");
            source(ui, &entry, options.fullscreen, options.size);
        } else if let Some(y) = rich(
            s,
            ui,
            &entry,
            options,
            a.prefs.layout.reader.position(&key),
            &a.root,
        ) {
            if a.prefs.layout.reader.remember(&key, y) {
                a.persist();
            }
        }
    }
    s.report = Some(entry);
}

fn source(ui: &mut egui::Ui, entry: &Entry, fullscreen: bool, size: f32) {
    if ui.small_button("Markdown 복사").clicked() {
        ui.ctx().copy_text(entry.markdown.clone());
    }
    let mut raw = entry.markdown.as_str();
    egui::ScrollArea::both()
        .id_salt("telegram-source")
        .max_height(if fullscreen {
            ui.available_height()
        } else {
            420.
        })
        .show(ui, |ui| {
            ui.add(
                crate::theme::area(&mut raw)
                    .code_editor()
                    .font(egui::FontId::monospace(size))
                    .desired_width(f32::INFINITY),
            );
        });
}

fn rich(
    s: &mut State,
    ui: &mut egui::Ui,
    entry: &Entry,
    options: viewer::Options,
    scroll: u32,
    workspace: &std::path::Path,
) -> Option<u32> {
    if embedded_report::available() && s.host.error.is_none() {
        report_session(s, ui, entry, scroll, workspace);
        if s.session.is_some() {
            s.host.reserve(ui);
            return None;
        }
    }

    let fallback = s.native.get_or_insert_with(|| {
        let body = store::body(&entry.markdown);
        NativeReader {
            outline: {
                let body = viewer::without_duplicate_title(body, &entry.title);
                let body = viewer::without_duplicate_byline(body, &entry.date, &entry.channel);
                let mut outline = Outline::new(store::presentation(body));
                outline.restore(scroll);
                outline
            },
            interactive: rich_report::contains_extensions(body),
        }
    });
    if fallback.interactive {
        report_session(s, ui, entry, scroll, workspace);
        if let Some(session) = &s.session {
            if crate::document_viewer::browser_view(ui) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                    "{}&telegram=1",
                    session.url_with_options("view", options)
                )));
            }
        }
    }
    if let Some(error) = &s.host.error {
        ui.weak(error);
    }
    let native = s.native.as_mut()?;
    native.outline.set_overline("텔레그램 분석");
    native.outline.show(
        ui,
        &mut s.cache,
        egui::Id::new(("telegram-reader", &entry.id)),
        options,
        (
            &entry.title,
            &viewer::byline([entry.date.as_str(), entry.channel.as_str()]),
        ),
    )
}

fn report_session(
    s: &mut State,
    ui: &egui::Ui,
    entry: &Entry,
    scroll: u32,
    workspace: &std::path::Path,
) {
    if s.session.is_some() || s.host.error.is_some() {
        return;
    }
    let ctx = ui.ctx().clone();
    let src = ReportSource {
        title: entry.title.clone(),
        byline: [
            entry.date.clone(),
            entry.channel.clone(),
            store::metadata(&entry.markdown).source,
        ],
        text: store::body(&entry.markdown).to_owned(),
        dark: ui.visuals().dark_mode,
        summary: String::new(),
        scroll,
    };
    match rich_report::read_only(src, Vec::new(), move || ctx.request_repaint()) {
        Ok(session) => {
            s.session = Some(session.with_document(workspace, &format!("telegram:{}", entry.id)))
        }
        Err(error) => s.host.error = Some(error.to_string()),
    }
}

fn shown_date(value: &str) -> &str {
    if value.is_empty() {
        "날짜 미상"
    } else {
        value
    }
}

fn shown_author(value: &str) -> &str {
    if value.is_empty() {
        "미지정"
    } else {
        value
    }
}

fn history(a: &mut Atlas, s: &mut State, ui: &mut egui::Ui, search: egui::Id) {
    let Some(data) = s.listing.as_ref() else {
        return;
    };
    let mut open = None;
    let mut remove = None;
    let order = &mut a.prefs.telegram.order;
    let previous = *order;
    let mut restart = false;
    ui.horizontal_wrapped(|ui| {
        if page_kit::search(ui, &mut s.query, "제목 · 작성자 · 본문 검색", search, 160.).changed()
        {
            s.query_edited = Some(Instant::now());
            restart = true;
        }
        let author = s.author.as_deref().map_or("모든 작성자", shown_author);
        egui::ComboBox::from_id_salt("telegram-author-filter")
            .width(132.)
            .selected_text(author)
            .show_ui(ui, |ui| {
                restart |= ui
                    .selectable_value(&mut s.author, None, "모든 작성자")
                    .changed();
                for author in &data.authors {
                    restart |= ui
                        .selectable_value(&mut s.author, Some(author.clone()), shown_author(author))
                        .changed();
                }
            });
        if s.busy {
            ui.spinner();
        }
        if s.offset > 0 || data.rows.len() > PAGE_SIZE {
            if ui
                .add_enabled(s.offset > 0 && !s.busy, egui::Button::new("‹ 이전"))
                .clicked()
            {
                s.offset = s.offset.saturating_sub(PAGE_SIZE);
            }
            if ui
                .add_enabled(
                    data.rows.len() > PAGE_SIZE && !s.busy,
                    egui::Button::new("다음 ›"),
                )
                .clicked()
            {
                s.offset += PAGE_SIZE;
            }
        }
    });
    ui.add_space(5.);

    let gap = ui.spacing().item_spacing.x;
    let [date, title, author, source] = report_list::widths(
        ui.available_width() - 68. - gap * 5.,
        a.prefs.layout.reader.list_title_width,
    );
    page_kit::columns(ui, |ui| {
        for (field, width) in [
            (Field::Date, date),
            (Field::Title, title),
            (Field::Channel, author),
        ] {
            cell(ui, width, |ui| {
                if report_list::sort_header(
                    ui,
                    field_name(field),
                    field == order.field,
                    order.descending,
                )
                .clicked()
                {
                    change_order(order, field);
                }
            });
        }
        cell(ui, source, |ui| {
            report_list::plain_header(ui, report_list::LABELS[3]);
        });
    });
    ui.add_space(2.);

    if data.rows.is_empty() && !s.busy {
        page_kit::list_empty(
            ui,
            "조건에 맞는 리포트가 없습니다.",
            "검색어나 작성자 필터를 바꿔 보세요.",
        );
    }
    if previous != *order {
        a.persist();
        restart = true;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        egui::ScrollArea::vertical()
            .id_salt(("telegram-report-list", s.offset))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, row) in data.rows.iter().take(PAGE_SIZE).enumerate() {
                    if index > 0 {
                        page_kit::rule(ui);
                    }
                    page_kit::row(ui, |ui| {
                        cell(ui, date, |ui| report_list::text(ui, &row.date));
                        cell(ui, title, |ui| {
                            let text = RichText::new(&row.title)
                                .color(ui.visuals().text_color())
                                .strong();
                            let response = ui
                                .add_enabled(
                                    !s.busy && !a.removal_pending,
                                    egui::Button::new(text).frame(false).truncate(),
                                )
                                .on_hover_text(&row.title);
                            crate::ui_audit::mark_scrolled(ui, &response, &row.title, "link");
                            if response.clicked() {
                                open = Some(row.id.clone());
                            }
                        });
                        cell(ui, author, |ui| report_list::text(ui, &row.channel));
                        cell(ui, source, |ui| report_list::text(ui, &row.source));
                        // From the right edge, so the buttons end where the
                        // list does.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.push_id(("delete", &row.id), |ui| {
                                ui.add_enabled_ui(!s.busy && !a.removal_pending, |ui| {
                                    if deletion::post_button(ui, a.prefs.english, Some(&row.title))
                                        .clicked()
                                    {
                                        remove = Some((row.title.clone(), row.id.clone()));
                                    }
                                });
                            });
                            ui.push_id(&row.id, |ui| {
                                viewer::favorite(a, ui, &format!("telegram:{}", row.id))
                            });
                        });
                    });
                }
            });
    });
    if restart {
        s.offset = 0;
        a.prefs.telegram.query.clone_from(&s.query);
        a.prefs.telegram.author.clone_from(&s.author);
        a.persist();
    }
    if let Some(id) = open {
        send(a, s, Job::Open(id));
    } else if let Some((title, id)) = remove {
        deletion::ask(a, Target::Stored(Stored::Telegram(vec![id])), title, false);
    }
}

fn change_order(order: &mut Order, field: Field) {
    order.descending = if order.field == field {
        !order.descending
    } else {
        field == Field::Date
    };
    order.field = field;
}

fn field_name(field: Field) -> &'static str {
    match field {
        Field::Date => "날짜",
        Field::Title => "제목",
        Field::Channel => "작성자",
    }
}

fn editor(a: &mut Atlas, s: &mut State, ui: &mut egui::Ui) {
    let Some(mut draft) = s.draft.take() else {
        return;
    };
    let before = (
        draft.entry.title.clone(),
        draft.entry.date.clone(),
        draft.entry.channel.clone(),
    );
    let mut body_changed = false;
    let mut save = false;
    let mut cancel = false;
    let mut preview = false;
    ui.add_space(6.);
    let preview_shown = s.preview.is_some();
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::headline(
            if draft.editing {
                "분석 리포트 수정"
            } else {
                "분석 리포트 추가"
            },
            25.,
        ));
        let can_save = !s.busy && !draft.entry.markdown.trim().is_empty();
        save = ui
            .add_enabled(can_save, theme::primary_button(ui, "저장"))
            .clicked();
        cancel = ui.add_enabled(!s.busy, egui::Button::new("취소")).clicked();
        if !preview_shown {
            ui.toggle_value(&mut s.split, "분할 화면");
        }
        if ui
            .add_enabled(
                can_save,
                egui::Button::new(if preview_shown {
                    "편집으로 돌아가기"
                } else {
                    "미리보기"
                }),
            )
            .clicked()
        {
            if preview_shown {
                s.preview = None;
                s.reset_reader();
            } else {
                preview = true;
            }
        }
        viewer::display_control(a, ui);
        if s.busy {
            ui.spinner();
        }
    });
    let options = viewer::Options::from_atlas(a);
    let size = options.size;
    if !s.error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &s.error);
    }

    let mut prompt_saved = None;
    let author = a.prefs.telegram.last_author.as_str();
    let prompt = a.prefs.telegram.prompt.as_deref().unwrap_or(PROMPT);
    if let Some(report) = s.preview.take() {
        ui.label(theme::headline(&report.title, 21.));
        ui.weak(format!(
            "{}  ·  {}",
            shown_date(&report.date),
            shown_author(&report.channel)
        ));
        ui.separator();
        rich(s, ui, &report, viewer::Options::from_atlas(a), 0, &a.root);
        s.preview = Some(report);
    } else {
        ui.add_enabled_ui(!s.busy, |ui| {
            let title_width = (ui.available_width() - 358.).clamp(192., 530.);
            ui.horizontal_wrapped(|ui| {
                draft.fixed[0] |= field(ui, "제목", &mut draft.entry.title, title_width).changed();
                draft.fixed[1] |= field(ui, "분석 기준일", &mut draft.entry.date, 105.).changed();
                ui.vertical(|ui| {
                    ui.label("작성자");
                    ui.horizontal(|ui| {
                        draft.fixed[2] |= ui
                            .add(
                                crate::theme::field(&mut draft.entry.channel)
                                    .desired_width(124.)
                                    .char_limit(300),
                            )
                            .changed();
                        egui::ComboBox::from_id_salt("telegram-author-choice")
                            .width(35.)
                            .selected_text("선택")
                            .show_ui(ui, |ui| {
                                for name in ["ChatGPT", "Claude", "Gemini", "Grok", "기타"] {
                                    draft.fixed[2] |= ui
                                        .selectable_value(
                                            &mut draft.entry.channel,
                                            name.into(),
                                            name,
                                        )
                                        .changed();
                                }
                            });
                    });
                });
            });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if ui.button("파일 열기").clicked() {
                    let path = rfd::FileDialog::new()
                        .add_filter("Markdown", &["md", "markdown", "txt"])
                        .pick_file();
                    if let Some(path) = path {
                        match crate::md_board::read_markdown(&path) {
                            Ok(text) => {
                                draft.entry.markdown = text;
                                draft.infer(author);
                                draft.focus_body = true;
                                s.error.clear();
                            }
                            Err(error) => s.error = error,
                        }
                    }
                }
                ui.weak("Ctrl+V 붙여넣기 · Ctrl+S 저장");
                if ui.small_button("분석 프롬프트 복사").clicked() {
                    ui.ctx().copy_text(prompt.to_owned());
                }
                if ui
                    .selectable_label(draft.prompt.is_some(), "프롬프트 수정")
                    .clicked()
                {
                    draft.prompt = if draft.prompt.is_some() {
                        None
                    } else {
                        Some(prompt.to_owned())
                    };
                }
            });
            if let Some(custom) = &mut draft.prompt {
                egui::ScrollArea::vertical()
                    .id_salt("telegram-prompt-scroll")
                    .max_height(105.)
                    .show(ui, |ui| {
                        ui.add(
                            crate::theme::area(custom)
                                .desired_width(f32::INFINITY)
                                .char_limit(15_000),
                        );
                    });
                if ui
                    .add_enabled(
                        !custom.trim().is_empty(),
                        egui::Button::new("프롬프트 저장").small(),
                    )
                    .clicked()
                {
                    prompt_saved = Some(custom.clone());
                    draft.prompt = None;
                }
            }
        });
        ui.separator();
        let response = ui.add_enabled_ui(!s.busy, |ui| {
            viewer::editor_panes(
                ui,
                egui::Id::new("telegram-draft"),
                &mut draft.entry.markdown,
                &mut draft.focus_body,
                s.split,
                size,
                |ui, text| {
                    ui.weak("미리보기");
                    let body = store::body(text);
                    if !s.edit_preview.show(
                        &mut s.host,
                        ui,
                        &a.root,
                        "텔레그램 리포트",
                        body,
                        Vec::new,
                    ) {
                        viewer::native_preview(
                            ui,
                            "telegram-live-preview",
                            &mut s.cache,
                            options,
                            &store::presentation(body),
                        );
                    }
                },
            )
        });
        if response.inner {
            body_changed = true;
            draft.infer(&a.prefs.telegram.last_author);
            s.error.clear();
        }
    }
    if let Some(prompt) = prompt_saved {
        a.prefs.telegram.prompt = Some(prompt);
        a.persist();
    }
    save |= !s.busy
        && !a.desk.reading_settings
        && !draft.entry.markdown.trim().is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
    if cancel {
        clear_draft(&a.root);
        s.preview = None;
        s.reset_reader();
        s.error.clear();
        return;
    }
    let metadata_changed = before.0 != draft.entry.title
        || before.1 != draft.entry.date
        || before.2 != draft.entry.channel;
    if (body_changed
        || metadata_changed
        || (!draft.entry.markdown.is_empty() && !draft_path(&a.root).is_file()))
        && draft.entry.markdown.len() <= MAX_MARKDOWN
    {
        if let Err(error) = viewer::draft_write(&draft_path(&a.root), &draft) {
            s.error = format!("편집 초안을 저장할 수 없습니다. {error}");
        }
    }
    if save || preview {
        draft.infer(&a.prefs.telegram.last_author);
        if draft.entry.markdown.len() > MAX_MARKDOWN {
            s.error = "한 리포트에 Markdown을 12 MiB까지 저장할 수 있습니다.".into();
        } else {
            let entry = draft.entry.clone();
            send(
                a,
                s,
                if save {
                    Job::Save(entry)
                } else {
                    Job::Preview(entry)
                },
            );
        }
    }
    s.draft = Some(draft);
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, width: f32) -> egui::Response {
    ui.vertical(|ui| {
        ui.label(label);
        ui.add(
            crate::theme::field(value)
                .desired_width(width)
                .char_limit(300),
        )
    })
    .inner
}

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_ready(a: &Atlas) -> bool {
    let state = &a.telegram;
    !state.busy && (state.listing.is_some() || state.report.is_some() || state.draft.is_some())
}

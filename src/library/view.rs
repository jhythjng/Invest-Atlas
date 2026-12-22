use super::{analysis::*, embedded_report, reader, rich_report, store::*};
use crate::{
    app::{Atlas, Command, Page},
    database::Database,
    domain::{now, Kind, Stock},
};
use crate::{
    document_viewer as viewer,
    writing::{outline::Outline, reading_size},
};
use anyhow::Result;
use eframe::egui::{self, RichText};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
pub type Apply = Box<dyn FnOnce(&mut Atlas) + Send>;
pub type Job = Box<dyn FnOnce(&mut Database) -> Result<Apply> + Send>;
#[path = "analysis_note.rs"]
mod analysis_note;
#[path = "browse.rs"]
mod browse;
#[path = "connections_ui.rs"]
mod connections_ui;
#[path = "surface.rs"]
mod surface;
#[path = "views.rs"]
mod views;
pub use browse::{open_scope, open_topic, Scope};
pub use views::SavedView;

pub(crate) fn job<T: Send + 'static>(
    a: &Atlas,
    work: impl FnOnce(&mut Database) -> Result<T> + Send + 'static,
    apply: impl FnOnce(&mut Atlas, T) + Send + 'static,
) {
    a.send(Command::Library(Box::new(move |db| {
        let val = work(db)?;
        Ok(Box::new(move |a| apply(a, val)))
    })))
}
pub const SHELVES: &[&str] = &[
    "전체 리포트",
    "미분류 자료",
    "매크로 리서치",
    "산업 리서치",
    "종목 리서치",
    "보유 종목 관련 리포트",
    "관심 종목 관련 리포트",
    "AI 분석 대기",
    "최근 등록",
    "최근 열람",
    "미열람",
    "즐겨찾기",
    "애널리스트",
    "증권사 및 연구기관",
    "사용자 지정 컬렉션",
    "보관함",
];
const PROMPTS: [(&str, &str); 3] = [
    (
        "매크로",
        include_str!("../../docs/research/prompts/macro.md"),
    ),
    (
        "산업",
        include_str!("../../docs/research/prompts/industry.md"),
    ),
    (
        "종목",
        include_str!("../../docs/research/prompts/company.md"),
    ),
];
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub frozen: usize,
    pub positions: BTreeMap<String, (usize, bool)>,
    pub(crate) report_scroll: BTreeMap<String, u32>,
    pub filter: Filter,
    pub mode: usize,
    #[serde(default)]
    pub show_preview: bool,
    pub sort: String,
    pub secondary: String,
    pub desc: bool,
    pub tabs: Vec<(String, String)>,
    pub pins: Vec<String>,
    pub selected: String,
    pub list_width: f32,
    pub focused: bool,
    pub search_name: String,
    pub saved: BTreeMap<String, SavedView>,
    active_view: Option<String>,
    board_group: super::store::BoardGroup,
    pub prompts: BTreeMap<String, String>,
    pub prompt_name: String,
    pub prompt_json: bool,
    pub export_name: String,
    pub columns: Vec<String>,
    pub widths: BTreeMap<String, f32>,
    pub shortcut: BTreeMap<String, String>,
    pub list_scroll: f32,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            frozen: 1,
            positions: Default::default(),
            report_scroll: Default::default(),
            filter: Filter {
                shelf: "전체 리포트".into(),
                ..Default::default()
            },
            mode: 1,
            show_preview: false,
            sort: "".into(),
            secondary: "".into(),
            desc: true,
            tabs: vec![],
            pins: vec![],
            selected: String::new(),
            list_width: 365.,
            focused: false,
            search_name: String::new(),
            saved: Default::default(),
            active_view: None,
            board_group: Default::default(),
            prompts: PROMPTS
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            prompt_name: "종목".into(),
            prompt_json: false,
            export_name: "{published_date}_{companies}{industries}_{institution}_{title}".into(),
            columns: [
                "published_date",
                "title",
                "analysts",
                "institution",
                "target_price",
                "status",
            ]
            .map(String::from)
            .into(),
            widths: Default::default(),
            shortcut: Default::default(),
            list_scroll: 0.,
        }
    }
}

impl Layout {
    pub(crate) fn remove_legacy_trash_views(&mut self) {
        if self.filter.shelf == "휴지통" {
            self.filter.shelf = SHELVES[0].into();
        }
        self.saved.retain(|_, view| !view.is_trash());
        if self
            .active_view
            .as_ref()
            .is_some_and(|id| !self.saved.contains_key(id))
        {
            self.active_view = None;
        }
    }
}
#[derive(Default)]
pub struct Library {
    pub rows: Vec<Row>,
    browse: browse::Browse,
    pub topic_generation: u64,
    board_detail: bool,
    index_highlight: Option<String>,
    open_generation: u64,
    moving_cards: BTreeSet<String>,
    loading: bool,
    list_loading: bool,
    images: Vec<(String, Vec<u8>)>,
    section_target: Option<usize>,
    pub palette_hits: Vec<Row>,
    pub report: Option<Report>,
    pub file: FileInfo,
    pub reader: reader::Reader,
    gen: u64,
    last_filter: Option<Filter>,
    pub dirty: Option<Instant>,
    pub tab: usize,
    pub edit: bool,
    pub review: Option<Review>,
    analysis_editor: Option<analysis_note::Editor>,
    rich_report: Option<rich_report::Session>,
    rich_loading: bool,
    native_report: Option<Outline>,
    embedded: embedded_report::Host,
    deferred: Option<ReportNavigation>,
    pub versions: Vec<(i64, String, String)>,
    history: Option<Report>,
    analysis_versions: Option<Vec<(i64, String, String)>>,
    history_version: Option<i64>,
    history_analysis: bool,
    history_diff: bool,
    pub advanced: bool,
    affiliation: String,
    since: String,
    affiliations: Vec<String>,
    pub weight_order: bool,
    queue: VecDeque<(PathBuf, Option<String>, bool, Option<String>)>,
    preparing: Option<std::sync::mpsc::Receiver<PreparedPdf>>,
    busy: bool,
    pub duplicates: Vec<(String, PathBuf)>,
    pub import_log: Vec<String>,
    pub checked: BTreeSet<String>,
    anchor: usize,
    batch: Option<String>,
    bulk_value: String,
    pub cmp: Vec<Report>,
    pub compare: bool,
    compare_note: String,
    connections: connections_ui::State,
    pub find: String,
    pub quote: String,
    pub comment: String,
    pub thesis: String,
    pub editor_field: BTreeMap<String, String>,
    pub message: String,
    restore_checked: bool,
    drafts: Vec<Report>,
    pub related_key: String,
    pub related: Vec<(String, Row)>,
    pub source_key: String,
    pub sources: Vec<(String, i32, String)>,
    pub entities: BTreeMap<String, Vec<(String, String, String, String)>>,
    manage: bool,
    entity_name: String,
    profile: Profile,
    profile_rows: Vec<Row>,
    profile_id: String,
    profile_kind: String,
    pub stats: Vec<Sample>,
    trend: Trend,
    series: String,
    overlay: String,
    theses: Vec<(String, String)>,
    stats_key: String,
    stats_from: String,
    stats_until: String,
    stats_org: String,
    closed: Vec<(String, String)>,
    pub search_focus: bool,
    pub prompt: bool,
    new_prompt: String,
    pub view_find: bool,
}
struct PreparedPdf {
    path: PathBuf,
    attach: Option<String>,
    separate: bool,
    result: Result<Prepared, String>,
}
pub struct Review {
    pub text: String,
    pub mode: usize,
    pub fields: Vec<(String, String, bool)>,
    pub extracted: bool,
    pub error: String,
}
pub(crate) fn refresh(a: &mut Atlas) {
    a.library.last_filter = None;
    a.library.topic_generation = a.library.topic_generation.wrapping_add(1);
    a.library.related_key.clear();
    a.library.source_key.clear();
    a.library.stats_key.clear();
    a.library.connections.related = None;
}

pub(crate) fn reports_changed(a: &mut Atlas, ids: &[String], restored: bool) {
    if !restored {
        if ids.contains(&a.prefs.library.selected) {
            return_to_index(a);
        }
        a.prefs.library.tabs.retain(|(id, _)| !ids.contains(id));
        a.prefs
            .layout
            .reader
            .open_reports
            .retain(|doc| doc.page != Page::Library || !ids.contains(&doc.id));
        a.prefs
            .layout
            .reader
            .recent
            .retain(|doc| doc.page != Page::Library || !ids.contains(&doc.id));
        a.prefs.library.pins.retain(|id| !ids.contains(id));
        a.library.closed.retain(|(id, _)| !ids.contains(id));
        a.library.rows.retain(|row| !ids.contains(&row.id));
        a.library.checked.retain(|id| !ids.contains(id));
    }
    refresh(a);
}

fn delete_reports(a: &mut Atlas, ids: Vec<String>, title: String) {
    crate::deletion::ask(
        a,
        crate::deletion::Target::Stored(crate::deletion::Stored::ResearchReports(ids)),
        title,
        false,
    );
}
fn drafts(root: &Path) -> PathBuf {
    root.join("research-drafts")
}
fn draft_path(a: &Atlas, r: &Report) -> PathBuf {
    drafts(&a.root).join(format!("{}.json", r.id))
}
fn mark(a: &mut Atlas) {
    a.library.dirty = Some(Instant::now());
    if let Some(r) = &a.library.report {
        if crate::database::validate_id(&r.id).is_err() {
            a.error = Some("리포트 ID 오류".into());
            return;
        }
        let p = draft_path(a, r);
        let result = (|| -> Result<()> {
            std::fs::create_dir_all(drafts(&a.root))?;
            let f = tempfile::NamedTempFile::new_in(drafts(&a.root))?;
            serde_json::to_writer(f.as_file(), r)?;
            f.as_file().sync_data()?;
            f.persist(&p)?;
            Ok(())
        })();
        if let Err(e) = result {
            a.error = Some(e.to_string())
        }
    }
}
pub fn flush(a: &mut Atlas, reason: &str) {
    flush_with(a, reason, |_| {});
}

fn flush_with(
    a: &mut Atlas,
    reason: &str,
    notify: impl FnOnce(Result<(), String>) + Send + 'static,
) {
    if a.library.dirty.take().is_none() {
        notify(Ok(()));
        return;
    }
    let Some(r) = a.library.report.as_mut() else {
        notify(Err("분석 리포트가 닫혔습니다.".into()));
        return;
    };
    let snapshot = r.clone();
    r.revision += 1;
    let reason = reason.to_owned();
    let path = draft_path(a, &snapshot);
    let sid = snapshot.id.clone();
    a.pending += 1;
    job(
        a,
        move |db| {
            let result = save(db, &snapshot, &reason).map_err(|e| e.to_string());
            Ok((result, snapshot))
        },
        move |a, (result, snapshot)| {
            a.pending = a.pending.saturating_sub(1);
            notify(result.clone());
            match result {
                Ok(()) => {
                    if std::fs::read(&path)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Report>(&b).ok())
                        .as_ref()
                        == Some(&snapshot)
                    {
                        let _ = std::fs::remove_file(path);
                    }
                    a.library.message = "저장됨".into();
                    refresh(a);
                    if a.library.report.as_ref().is_some_and(|r| r.id == sid) {
                        reload_versions(a, &sid);
                    }
                }
                Err(e) => {
                    a.closing = false;
                    a.error = Some(e);
                    a.library.drafts.push(snapshot);
                }
            }
        },
    );
}

fn prepare_rich_report(a: &mut Atlas, ctx: &egui::Context) {
    if a.library.rich_report.is_some()
        || a.library.rich_loading
        || a.library.embedded.error.is_some()
    {
        return;
    }
    let Some(report) = a.library.report.as_ref() else {
        return;
    };
    a.library.rich_loading = true;
    let report_id = report.id.clone();
    let generation = a.library.open_generation;
    let ctx = ctx.clone();
    job(
        a,
        {
            let report_id = report_id.clone();
            move |db| Ok(note_images(&db.conn, &report_id).map_err(|error| error.to_string()))
        },
        move |a, images| {
            if a.library.open_generation != generation {
                return;
            }
            a.library.rich_loading = false;
            let Some(report) = a.library.report.as_ref().filter(|r| r.id == report_id) else {
                return;
            };
            let source = rich_report::ReportSource {
                title: report.title(),
                byline: [
                    report.get("published_date"),
                    report.get("analysts"),
                    report.get("institution"),
                ],
                text: report.analysis.clone(),
                dark: ctx.style().visuals.dark_mode,
                summary: report.get("executive_summary"),
                scroll: a
                    .prefs
                    .library
                    .report_scroll
                    .get(&report_id)
                    .copied()
                    .unwrap_or_default(),
            };
            let result = images.and_then(|images| {
                rich_report::start(report_id, source, images, move || ctx.request_repaint())
                    .map_err(|e| e.to_string())
            });
            match result {
                Ok(session) => {
                    a.library.rich_report =
                        Some(session.with_document(&a.root, &format!("library:{}", report.id)))
                }
                Err(error) => a.library.embedded.error = Some(error),
            }
        },
    );
}

fn reset_rich_report(a: &mut Atlas) {
    a.library.rich_report = None;
    a.library.native_report = None;
    a.library.rich_loading = false;
    a.library.embedded.reset();
}

fn report_body(a: &mut Atlas, ui: &mut egui::Ui) {
    let pure = premium_reading(a);
    let has_text = a.library.report.as_ref().is_some_and(|r| {
        !r.analysis.trim().is_empty() || !r.get("executive_summary").trim().is_empty()
    });
    if !crate::report_fullscreen::active(a) && (!pure || !has_text) {
        ui.horizontal(|ui| {
            if crate::theme::primary(ui, "Markdown 붙여넣기").clicked() {
                analysis_note::start(a, true);
            }
            if !a.library.message.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&a.library.message).weak()).truncate());
            }
        });
    }
    let options = viewer::Options::from_atlas(a);
    if embedded_report::available() && a.library.embedded.error.is_none() {
        prepare_rich_report(a, ui.ctx());
        if a.library.rich_loading {
            ui.spinner();
        }
        a.library.embedded.reserve(ui);
        return;
    }
    let Some(report) = a.library.report.as_ref() else {
        return;
    };
    let id = report.id.clone();
    let title = report.title();
    if a.library.native_report.is_none()
        && rich_report::contains_extensions(&report.analysis)
        && a.library.embedded.error.is_none()
    {
        prepare_rich_report(a, ui.ctx());
    }
    if let Some(session) = &a.library.rich_report {
        if viewer::browser_view(ui) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(
                session.url_with_options("view", options),
            ));
        }
    }
    if let Some(error) = &a.library.embedded.error {
        ui.weak(error);
    }
    for (uri, bytes) in std::mem::take(&mut a.library.images) {
        ui.ctx().include_bytes(uri, bytes);
    }
    let report = a.library.report.as_ref().unwrap();
    let byline = report_byline(report);
    let outline = a.library.native_report.get_or_insert_with(|| {
        let text = if report.analysis.trim().is_empty() {
            report.get("executive_summary")
        } else {
            let body = viewer::without_duplicate_title(&report.analysis, &title);
            viewer::without_duplicate_byline(
                body,
                &report.get("published_date"),
                &report.get("analysts"),
            )
            .to_owned()
        };
        let mut outline = Outline::new(viewer::presentation(&text, true));
        outline.restore(*a.prefs.library.report_scroll.get(&id).unwrap_or(&0));
        outline
    });
    outline.set_overline(if a.prefs.english {
        "REPORT ARCHIVE"
    } else {
        "리포트 보관함"
    });
    if let Some(y) = outline.show(
        ui,
        &mut a.markdown_cache,
        egui::Id::new(("library-reader", &id)),
        options,
        if pure { (&title, &byline) } else { ("", "") },
    ) {
        if a.prefs.library.report_scroll.insert(id, y) != Some(y) {
            a.persist();
        }
    }
}

pub(crate) fn sync_embedded(a: &mut Atlas, ctx: &egui::Context, frame: &eframe::Frame) {
    let obstructed = a.prefs.page != Page::Library
        || a.error.is_some()
        || a.restoring
        || a.library.review.is_some()
        || a.library.compare
        || a.library.advanced
        || a.library.manage
        || a.library.prompt
        || a.library.batch.is_some()
        || a.palette
        || a.desk.quick
        || !a.library.duplicates.is_empty()
        || a.stock_editor.is_some()
        || crate::knowledge_links::picker_active(ctx)
        || crate::questionnaire_editor::is_open(ctx);
    let url = a
        .library
        .rich_report
        .as_ref()
        .map(|session| session.embedded_url());
    let options = viewer::Options::from_atlas(a);
    a.library
        .embedded
        .sync(ctx, frame, url.as_deref(), obstructed, options);
}

pub(crate) fn follow_report_link(ctx: &egui::Context, url: &str) {
    if let Some(target) = crate::knowledge_links::Target::parse(url) {
        crate::knowledge_links::queue_open(ctx, target);
        ctx.request_repaint();
    } else if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if !authority.is_empty()
            && !authority.contains(['@', '\\'])
            && !url.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
    }
}

pub(crate) fn poll_embedded(a: &mut Atlas, ctx: &egui::Context) {
    for message in a.library.embedded.poll(ctx) {
        match message {
            embedded_report::Message::Scroll { y } => {
                if analysis_editor_open(a) {
                    continue;
                }
                if let Some(report) = a.library.report.as_ref() {
                    let previous = a.prefs.library.report_scroll.insert(report.id.clone(), y);
                    if previous != Some(y) {
                        a.persist();
                    }
                }
            }
            embedded_report::Message::Follow { url } => {
                follow_report_link(ctx, &url);
            }
            embedded_report::Message::Search => a.library.embedded.find(),
            embedded_report::Message::Outline { visible } => {
                if a.prefs.layout.reader.set_outline(visible) {
                    a.persist();
                }
            }
            embedded_report::Message::Print => a.library.embedded.print(ctx),
            embedded_report::Message::Error { message } => a.library.embedded.error = Some(message),
            embedded_report::Message::ExitFullscreen if a.prefs.page == Page::Library => {
                if crate::report_fullscreen::active(a) {
                    crate::report_fullscreen::exit(a, ctx);
                } else if premium_reading(a) {
                    viewer::request_close(ctx);
                }
            }
            embedded_report::Message::Zoom { step } => {
                if a.prefs.page == Page::Library && premium_reading(a) {
                    viewer::adjust(a, f32::from(step));
                }
            }
            embedded_report::Message::Ready
            | embedded_report::Message::Paste
            | embedded_report::Message::CloseReadingSettings
            | embedded_report::Message::CloseReaderActions
            | embedded_report::Message::ExitFullscreen => {}
            embedded_report::Message::Dirty { value } => a.library.embedded.dirty = value,
        }
    }
    if !a.library.embedded.dirty {
        match a.library.deferred.take() {
            Some(ReportNavigation::Open { id, page, mode }) => open_report(a, id, page, mode),
            Some(ReportNavigation::List) => return_to_index(a),
            Some(ReportNavigation::Close(id)) => close_report(a, &id),
            None => {}
        }
    }
}

enum ReportNavigation {
    Open {
        id: String,
        page: Option<i32>,
        mode: OpenMode,
    },
    List,
    Close(String),
}

fn defer_navigation(a: &mut Atlas, navigation: ReportNavigation) -> bool {
    if !a.library.embedded.dirty {
        return false;
    }
    a.library.deferred = Some(navigation);
    a.library.embedded.save();
    true
}

pub(crate) fn finish_embedded_edit(a: &Atlas) -> bool {
    if a.library.embedded.dirty {
        a.library.embedded.save();
        true
    } else {
        false
    }
}

pub(crate) fn close_embedded(a: &mut Atlas) {
    reset_rich_report(a);
}

fn receive_rich_export(a: &mut Atlas) {
    let export = a
        .library
        .rich_report
        .as_ref()
        .and_then(|session| session.exports.try_recv().ok());
    if let Some(export) = export {
        save_report_export(a, export);
    }
}

pub(crate) fn save_report_export(a: &mut Atlas, export: rich_report::Export) {
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(export.name)
        .add_filter(export.format.to_uppercase(), &[export.format.as_str()])
        .save_file()
    else {
        return;
    };
    job(
        a,
        move |_| {
            use std::io::Write;
            let mut file =
                tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
            file.write_all(&export.bytes)?;
            file.persist(path)?;
            Ok(())
        },
        |a, _| a.status = "리포트 파일을 저장했습니다.".into(),
    );
}

fn receive_rich_edit(a: &mut Atlas) {
    let Some(session) = &a.library.rich_report else {
        return;
    };
    let Ok(edit) = session.edits.try_recv() else {
        return;
    };
    let Some(report) = &mut a.library.report else {
        let _ = edit
            .result
            .send(Err("앱에서 이 리포트를 다시 여세요.".into()));
        return;
    };
    if report.id != session.report_id || report.analysis != edit.before {
        let _ = edit.result.send(Err(
            "앱에서 본문이 바뀌었습니다. 이 초안을 복사한 뒤 리포트를 다시 여세요.".into(),
        ));
        return;
    }
    report.analysis = edit.text;
    a.library.message = "분석 저장 중…".into();
    mark(a);
    flush_with(a, "대화형 리포트 자동 저장", move |result| {
        let _ = edit.result.send(result);
    });
}
fn reload_versions(a: &Atlas, id: &str) {
    let id = id.to_owned();
    job(
        a,
        {
            let id = id.clone();
            move |db| versions(&db.conn, &id)
        },
        move |a, v| {
            if a.library.report.as_ref().is_some_and(|r| r.id == id) {
                a.library.versions = v
            }
        },
    )
}
pub fn open(a: &mut Atlas, id: String, page: Option<i32>) {
    open_report(a, id, page, OpenMode::Default);
}

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reader_position(a: &Atlas) -> Option<u32> {
    a.library
        .native_report
        .as_ref()
        .map(crate::writing::outline::Outline::position)
}

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reader_section(a: &Atlas) -> Option<&str> {
    a.library.native_report.as_ref()?.current_section()
}

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_ready(a: &Atlas) -> bool {
    !a.library.loading
        && !a.library.list_loading
        && (a.library.report.is_some() || a.library.last_filter.is_some())
        && (!reading_pdf(a) || a.library.reader.audit_rendered())
}

pub fn open_pdf(a: &mut Atlas, id: String) {
    open_report(a, id, None, OpenMode::Pdf);
}

pub(crate) fn reopen(a: &mut Atlas, id: String) {
    open_report(a, id, None, OpenMode::Resume);
}

#[derive(Clone, Copy)]
enum OpenMode {
    Default,
    Pdf,
    Resume,
}

const DEFAULT_REPORT_TAB: usize = usize::MAX;

fn open_report(a: &mut Atlas, id: String, page: Option<i32>, mode: OpenMode) {
    if a.library.embedded.dirty
        && defer_navigation(
            a,
            ReportNavigation::Open {
                id: id.clone(),
                page,
                mode,
            },
        )
    {
        return;
    }
    receive_rich_edit(a);
    reset_rich_report(a);
    a.library.embedded.mode = embedded_report::Mode::Read;
    flush(a, "리포트 전환");
    browse::leave_catalog(a);
    a.library.board_detail = true;
    if let Some(r) = &a.library.report {
        a.prefs
            .library
            .positions
            .insert(r.id.clone(), (a.library.tab, a.library.edit));
    }
    let (tab, edit) = match mode {
        _ if page.is_some() => (2, false),
        OpenMode::Pdf => (2, false),
        OpenMode::Resume => a
            .prefs
            .library
            .positions
            .get(&id)
            .copied()
            .unwrap_or((DEFAULT_REPORT_TAB, false)),
        OpenMode::Default => (DEFAULT_REPORT_TAB, false),
    };
    a.library.open_generation = a.library.open_generation.wrapping_add(1);
    let generation = a.library.open_generation;
    a.library.loading = true;
    a.library.tab = tab;
    a.prefs.library.selected = id.clone();
    a.library.report = None;
    a.library.connections.editing = None;
    a.library.history = None;
    a.library.analysis_versions = None;
    a.library.history_version = None;
    a.library.history_analysis = false;
    a.library.history_diff = true;
    a.library.editor_field.clear();
    a.library.reader = Default::default();
    a.library.review = None;
    a.library.analysis_editor = None;
    a.library.message.clear();
    a.library.section_target = None;
    a.library.edit = edit;
    a.library.find.clear();
    a.library.view_find = false;
    job(
        a,
        {
            let id = id.clone();
            move |db| {
                let result = (|| -> Result<_> {
                    db.conn.execute("UPDATE research_reports SET opened=?2,last_page=coalesce(?3,last_page) WHERE id=?1",params![id,now(),page])?;
                    let r = load(&db.conn, &id)?;
                    let mut st=db.conn.prepare("SELECT id,title FROM documents WHERE kind='thesis' AND deleted=0 ORDER BY updated DESC")?;
                    let theses = st
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    Ok((
                        note_images(&db.conn, &id)?,
                        theses,
                        file_info(&db.conn, &r)?,
                        versions(&db.conn, &id)?,
                        r,
                    ))
                })();
                Ok(result.map_err(|e| e.to_string()))
            }
        },
        move |a, result| {
            if a.prefs.library.selected != id || a.library.open_generation != generation {
                return;
            }
            a.library.loading = false;
            let (images, theses, file, v, r) = match result {
                Ok(v) => v,
                Err(e) => {
                    a.prefs.library.selected.clear();
                    a.error = Some(e);
                    return;
                }
            };
            if r.deleted {
                reports_changed(a, std::slice::from_ref(&id), false);
                a.persist();
                return;
            }
            if let Some(tab) = a.prefs.library.tabs.iter_mut().find(|t| t.0 == id) {
                tab.1 = r.title()
            } else {
                a.prefs.library.tabs.push((id, r.title()))
            }
            a.library.images = images;
            a.library.theses = theses;
            a.library.file = file;
            a.library.versions = v;
            a.library.reader.page = r.last_page.max(1);
            if a.library.tab == DEFAULT_REPORT_TAB {
                a.library.tab = 1;
            }
            a.prefs
                .layout
                .reader
                .visit(Page::Library, &r.id, &r.title());
            a.library.report = Some(r);
            a.persist();
        },
    );
}
fn listing_update(a: &mut Atlas) {
    let f = a.prefs.library.filter.clone();
    if a.library.last_filter.as_ref() == Some(&f) {
        return;
    }
    a.library.last_filter = Some(f.clone());
    a.library.list_loading = true;
    a.library.gen += 1;
    let g = a.library.gen;
    job(
        a,
        {
            let f = f.clone();
            move |db| Ok(listing(db, &f).map_err(|error| error.to_string()))
        },
        move |a, result| {
            if a.library.gen == g && a.prefs.library.filter == f {
                a.library.list_loading = false;
                match result {
                    Ok(rows) => {
                        a.library.rows = rows;
                        sort_rows(a);
                    }
                    Err(error) => {
                        a.library.rows.clear();
                        a.error = Some(error);
                    }
                }
                browse::results_changed(a);
            }
        },
    );
}
fn sort_rows(a: &mut Atlas) {
    let p = &a.prefs.library;
    if p.mode == 3 && p.sort.is_empty() {
        a.library
            .rows
            .sort_by_key(|r| std::cmp::Reverse(r.get("published_date")));
        return;
    }
    if p.sort.is_empty() {
        a.library.rows.sort_by(|a, b| {
            if p.desc {
                b.updated.cmp(&a.updated)
            } else {
                a.updated.cmp(&b.updated)
            }
        });
        return;
    }
    let names: BTreeMap<_, _> = a
        .stocks
        .iter()
        .map(|stock| (stock.id.as_str(), stock.name.as_str()))
        .collect();
    a.library.rows.sort_by(|a, b| {
        let cmp = |k: &str| {
            if k == "등록일" {
                return a.created.cmp(&b.created);
            }
            if k == "companies" {
                let name = |row: &Row| {
                    row.stocks
                        .iter()
                        .filter_map(|id| names.get(id.as_str()).copied())
                        .min()
                        .unwrap_or_default()
                };
                return name(a).cmp(name(b));
            }
            let x = a.meta.get(k).and_then(Value::as_f64);
            let y = b.meta.get(k).and_then(Value::as_f64);
            match (x, y) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                _ => a.get(k).cmp(&b.get(k)),
            }
        };
        let c = cmp(&p.sort).then_with(|| cmp(&p.secondary));
        if p.desc {
            c.reverse()
        } else {
            c
        }
    })
}
fn catalog(a: &Atlas) {
    job(
        a,
        |db| {
            let mut st = db.conn.prepare(
                "SELECT kind,id,name,scope,profile FROM research_entities ORDER BY name,scope",
            )?;
            let mut out = BTreeMap::<String, Vec<(String, String, String, String)>>::new();
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                out.entry(r.get(0)?).or_default().push((
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                ));
            }
            Ok(out)
        },
        |a, v| a.library.entities = v,
    )
}
pub fn tick(a: &mut Atlas, ctx: &egui::Context) {
    receive_rich_edit(a);
    receive_rich_export(a);
    if !a.library.restore_checked {
        a.library.restore_checked = true;
        if let Ok(files) = std::fs::read_dir(drafts(&a.root)) {
            for f in files.flatten() {
                if let Some(r) = std::fs::read(f.path())
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Report>(&b).ok())
                {
                    a.library.drafts.push(r)
                }
            }
        }
    }
    if a.library
        .dirty
        .is_some_and(|t| t.elapsed() > Duration::from_millis(700))
        && !a.desk.ime_preedit
    {
        flush(a, "자동 저장")
    }
    let files = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .filter(|p| is_pdf(p))
            .collect::<Vec<_>>()
    });
    if !files.is_empty() && a.material_import.is_none() && !crate::stock_reports::takes_drops(a) {
        a.navigate(Page::Library);
        enqueue(a, files, None);
    }
    process_import(a, ctx);
    if a.prefs.page != Page::Library {
        return;
    }
    if a.library.last_filter.is_none() && a.library.entities.is_empty() {
        catalog(a)
    }
    if !a.library.loading
        && a.library.report.is_none()
        && !a.prefs.library.selected.is_empty()
        && a.library.last_filter.is_none()
    {
        reopen(a, a.prefs.library.selected.clone())
    }
    listing_update(a);
    if !a.desk.ime_preedit && !analysis_editor_open(a) {
        shortcuts(a, ctx)
    }
}

fn process_import(a: &mut Atlas, ctx: &egui::Context) {
    use std::sync::mpsc::{self, TryRecvError};
    if let Some(receiver) = &a.library.preparing {
        let prepared = match receiver.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                a.library.preparing = None;
                a.library
                    .import_log
                    .push("PDF 준비 작업이 중단되었습니다.".into());
                return;
            }
        };
        a.library.preparing = None;
        let PreparedPdf {
            path,
            attach,
            separate,
            result,
        } = prepared;
        let label = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let file = match result {
            Ok(file) => file,
            Err(error) => {
                a.library.import_log.push(format!("{label} · {error}"));
                return;
            }
        };
        a.library.busy = true;
        job(
            a,
            move |db| Ok(import(db, file, attach.as_deref(), separate).map_err(|e| e.to_string())),
            move |a, result| {
                a.library.busy = false;
                match result {
                    Ok(Imported::Created(id)) => {
                        a.library.import_log.push(format!("등록 · {label}"));
                        refresh(a);
                        if a.library.queue.is_empty() && a.prefs.page == Page::Library {
                            open(a, id, None);
                        }
                        if a.prefs.page == Page::Dashboard {
                            a.refresh();
                        }
                    }
                    Ok(Imported::Duplicate(id)) => a.library.duplicates.push((id, path)),
                    Err(error) => a.library.import_log.push(format!("{label} · {error}")),
                }
            },
        );
    }
    if a.library.busy {
        return;
    }
    if let Some((path, attach, separate, original)) = a.library.queue.pop_front() {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        a.library.preparing = Some(receiver);
        std::thread::spawn(move || {
            let result = Prepared::open(&path)
                .map(|mut file| {
                    if let Some(name) = original {
                        file.name = name;
                    }
                    file
                })
                .map_err(|e| e.to_string());
            let _ = sender.send(PreparedPdf {
                path,
                attach,
                separate,
                result,
            });
            ctx.request_repaint();
        });
    }
}

pub(crate) fn unfinished_imports(a: &Atlas) -> usize {
    a.library.queue.len() + usize::from(a.library.preparing.is_some() || a.library.busy)
}
fn shortcuts(a: &mut Atlas, ctx: &egui::Context) {
    use egui::{Key, Modifiers};
    let specs = [
        ("PDF 가져오기", Modifiers::CTRL, Key::O),
        ("전체 검색", Modifiers::CTRL | Modifiers::SHIFT, Key::F),
        ("본문 찾기", Modifiers::CTRL, Key::F),
        ("분석 가져오기", Modifiers::CTRL | Modifiers::SHIFT, Key::V),
        ("저장", Modifiers::CTRL, Key::S),
        ("다음 탭", Modifiers::CTRL, Key::Tab),
        ("탭 닫기", Modifiers::CTRL, Key::W),
        ("탭 복원", Modifiers::CTRL | Modifiers::SHIFT, Key::T),
    ];
    for (name, mods, key) in specs {
        let (mods, key) = a
            .prefs
            .library
            .shortcut
            .get(name)
            .and_then(|s| crate::workspace::parse_key(s))
            .unwrap_or((mods, key));
        let pressed = ctx.input_mut(|input| {
            let mut pressed = false;
            input.events.retain(|event| {
                let matches = matches!(event, egui::Event::Key {
                    key: event_key, pressed: true, modifiers, ..
                } if *event_key == key && modifiers.matches_exact(mods));
                pressed |= matches;
                !matches
            });
            pressed
        });
        if pressed {
            match name {
                "PDF 가져오기" => choose(a, None),
                "전체 검색" => a.library.search_focus = true,
                "본문 찾기" if reading_pdf(a) => a.library.reader.open_search(),
                "본문 찾기" if premium_reading(a) => viewer::request_find(ctx),
                "본문 찾기" if a.library.tab == 1 && a.library.rich_report.is_some() => {
                    a.library.embedded.find()
                }
                "본문 찾기" => a.library.view_find = true,
                "분석 가져오기" => analysis_note::start(a, true),
                "저장" => flush(a, "수동 저장"),
                "다음 탭" => crate::workspace_tabs::cycle(a, false),
                "탭 닫기" => close_tab(a),
                "탭 복원" => {
                    if let Some((id, _)) = a.library.closed.pop() {
                        open(a, id, None)
                    }
                }
                _ => {}
            }
        }
    }
}
fn close_tab(a: &mut Atlas) {
    close_report(a, &a.prefs.library.selected.clone());
}
pub fn close_report(a: &mut Atlas, id: &str) {
    if a.prefs.library.selected == id
        && a.library.embedded.dirty
        && defer_navigation(a, ReportNavigation::Close(id.into()))
    {
        return;
    }
    if a.prefs.library.selected != id || a.prefs.page != Page::Library {
        if !a.prefs.library.pins.iter().any(|pin| pin == id) {
            if let Some(i) = a.prefs.library.tabs.iter().position(|t| t.0 == id) {
                a.library.closed.push(a.prefs.library.tabs.remove(i));
            }
            if a.prefs.library.selected == id {
                a.prefs.library.selected.clear();
                a.library.report = None;
            }
            a.persist();
        }
        return;
    }
    if a.prefs.library.pins.contains(&a.prefs.library.selected) {
        return;
    }
    flush(a, "탭 닫기");
    reset_rich_report(a);
    if let Some(i) = a
        .prefs
        .library
        .tabs
        .iter()
        .position(|t| t.0 == a.prefs.library.selected)
    {
        a.library.closed.push(a.prefs.library.tabs.remove(i));
    }
    a.prefs.library.selected.clear();
    a.library.report = None;
    if let Some((id, _)) = a.prefs.library.tabs.last().cloned() {
        open(a, id, None)
    }
    a.persist();
}
pub(crate) fn is_pdf(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}
pub(crate) fn enqueue(a: &mut Atlas, files: Vec<PathBuf>, attach: Option<String>) {
    for p in files {
        a.library.queue.push_back((p, attach.clone(), false, None));
    }
}
fn choose(a: &mut Atlas, attach: Option<String>) {
    let dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]);
    if attach.is_some() {
        if let Some(p) = dialog.pick_file() {
            enqueue(a, vec![p], attach)
        }
    } else if let Some(p) = dialog.pick_files() {
        enqueue(a, p, None)
    }
}
pub(crate) fn analysis_editor_open(a: &Atlas) -> bool {
    a.prefs.page == Page::Library && a.library.analysis_editor.is_some()
}

fn start_review(a: &mut Atlas) {
    if a.library.report.is_none() {
        return;
    }
    a.library.review = Some(Review {
        text: String::new(),
        mode: 0,
        fields: vec![],
        extracted: false,
        error: String::new(),
    });
}
fn favorite_profiles(a: &mut Atlas, ui: &mut egui::Ui) {
    let favorites = a
        .library
        .entities
        .values()
        .flatten()
        .filter(|e| serde_json::from_str::<Profile>(&e.3).is_ok_and(|p| p.favorite))
        .map(|e| (e.0.clone(), e.1.clone()))
        .collect::<Vec<_>>();
    if !favorites.is_empty() {
        ui.separator();
        ui.label(RichText::new("즐겨찾는 프로필").small().weak());
        for (id, name) in favorites {
            if ui.button(name).clicked() {
                return_to_index(a);
                browse::leave_catalog(a);
                a.prefs.library.active_view = None;
                a.prefs.library.filter = Filter {
                    entity: id,
                    ..Default::default()
                };
                views::reset_index(a);
                a.persist();
                ui.close_menu();
            }
        }
    }
}
pub(crate) fn open_shelf(a: &mut Atlas, shelf: &str) {
    if a.prefs.page != Page::Library {
        a.navigate(Page::Library);
    }
    return_to_index(a);
    set_shelf(a, shelf);
}

fn set_shelf(a: &mut Atlas, s: &str) {
    browse::leave_catalog(a);
    a.prefs.library.active_view = None;
    a.prefs.library.filter = Filter {
        shelf: s.into(),
        ..Default::default()
    };
    views::reset_index(a);
    if matches!(
        s,
        "애널리스트" | "증권사 및 연구기관" | "사용자 지정 컬렉션"
    ) {
        a.library.manage = true;
        a.library.profile_kind = match s {
            "애널리스트" => "analysts",
            "증권사 및 연구기관" => "institution",
            _ => "collections",
        }
        .into();
        catalog(a);
    }
    a.persist();
}
pub(crate) use surface::return_to_index;
pub use surface::show;
fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n).collect::<String>())
    } else {
        s.into()
    }
}
pub(crate) fn reading_pdf(a: &Atlas) -> bool {
    a.prefs.page == Page::Library
        && matches!(a.library.tab, 2 | 4 | 5)
        && a.library
            .report
            .as_ref()
            .is_some_and(|report| report.hash.is_some())
}

pub(crate) fn reading_body(a: &Atlas) -> bool {
    a.library.report.is_some()
        && !a.library.loading
        && !a.library.search_focus
        && (a.prefs.library.mode != views::BOARD_MODE || a.library.board_detail)
        && matches!(a.library.tab, 1..=5)
}

pub(crate) fn reading_markdown(a: &Atlas) -> bool {
    reading_body(a) && a.library.tab != 2
}

pub(crate) fn premium_reading(a: &Atlas) -> bool {
    reading_body(a)
        && a.library.tab == 1
        && a.library.embedded.mode == embedded_report::Mode::Read
        && a.library.analysis_editor.is_none()
}

fn show_report_mode(a: &mut Atlas, ctx: &egui::Context, mode: embedded_report::Mode) {
    a.library.tab = 1;
    a.library.embedded.mode = mode;
    if mode != embedded_report::Mode::Read {
        crate::report_fullscreen::exit(a, ctx);
        if mode == embedded_report::Mode::Split {
            analysis_note::start_split(a);
        } else {
            analysis_note::start(a, false);
        }
    }
}

fn detail(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(report) = a.library.report.as_ref() else {
        return;
    };
    let title = report.title();
    let id = report.id.clone();
    let stock = match report.stocks.as_slice() {
        [stock] => Some(stock.clone()),
        _ => None,
    };
    let has_pdf = report.hash.is_some();
    let metadata = report_byline(report);
    let pure = premium_reading(a);
    if crate::report_fullscreen::active(a) && !pure {
        if a.library.tab != 2 {
            viewer::heading(ui, &title, &metadata);
        }
        detail_body(a, ui, &id);
        return;
    }
    let modes = |a: &mut Atlas, ui: &mut egui::Ui| {
        for (mode, label) in [
            (embedded_report::Mode::Read, "읽기"),
            (embedded_report::Mode::Edit, "편집"),
            (embedded_report::Mode::Split, "분할 화면"),
        ] {
            if pure && mode == embedded_report::Mode::Edit {
                continue;
            }
            if ui
                .selectable_label(a.library.tab == 1 && a.library.embedded.mode == mode, label)
                .clicked()
            {
                show_report_mode(a, ui.ctx(), mode);
                viewer::close_reader_menu(ui);
            }
        }
        if has_pdf
            && ui
                .selectable_value(&mut a.library.tab, 2, "원본 PDF")
                .clicked()
        {
            viewer::close_reader_menu(ui);
        }
    };
    let actions = |a: &mut Atlas, ui: &mut egui::Ui| {
        if pure {
            modes(a, ui);
            ui.separator();
            if let Some(report) = &a.library.report {
                viewer::copy_body(ui, &report.analysis);
            }
            if embedded_report::available() && ui.button("차트 데이터 편집").clicked() {
                a.library.embedded.mode = embedded_report::Mode::Split;
                viewer::close_reader_menu(ui);
            }
        }
        for (tab, name) in [
            (0, "정보"),
            (3, "개인 노트"),
            (7, "관련 문서"),
            (4, "PDF + 분석"),
            (5, "PDF + 메모"),
        ] {
            if (has_pdf || !matches!(tab, 4 | 5))
                && ui.selectable_value(&mut a.library.tab, tab, name).clicked()
            {
                viewer::close_reader_menu(ui);
            }
        }
        if ui.button("버전 기록").clicked() {
            open_history(a, true);
            viewer::close_reader_menu(ui);
        }
        if ui.button("메타데이터 수정 이력").clicked() {
            open_history(a, false);
            viewer::close_reader_menu(ui);
        }
        analysis_note::actions(a, ui);
    };
    let back = if pure {
        let buttons = viewer::PostActions {
            edit: Some(!a.removal_pending),
            delete: Some(!a.removal_pending),
            review: (!a.removal_pending).then_some(crate::decision_workspace::Origin {
                kind: crate::decision_engine::SourceKind::Research,
                id: &id,
                title: &title,
                stock: stock.as_deref(),
            }),
            full_window: false,
        };
        let result = viewer::premium_toolbar(a, ui, buttons, actions);
        if result.edit {
            show_report_mode(a, ui.ctx(), embedded_report::Mode::Edit);
        }
        if result.delete {
            delete_reports(a, vec![id.clone()], title.clone());
        }
        result.close
    } else {
        let result = viewer::toolbar(
            a,
            ui,
            Some(!a.removal_pending),
            |a, ui| {
                modes(a, ui);
                if a.library.tab == 2 && !a.removal_pending {
                    crate::decision_workspace::report_link_button(
                        a,
                        ui,
                        crate::decision_workspace::Origin {
                            kind: crate::decision_engine::SourceKind::Research,
                            id: &id,
                            title: &title,
                            stock: stock.as_deref(),
                        },
                    );
                }
            },
            actions,
        );
        if result.delete {
            delete_reports(a, vec![id.clone()], title.clone());
        }
        result.close
    };
    if back {
        if let Some(outline) = &a.library.native_report {
            a.prefs
                .library
                .report_scroll
                .insert(id.clone(), outline.position());
        }
        return_to_index(a);
        return;
    }
    if !premium_reading(a) {
        viewer::heading(ui, &title, &metadata);
    }
    a.prefs
        .library
        .positions
        .insert(id.clone(), (a.library.tab, a.library.edit));
    detail_body(a, ui, &id);
}

fn report_byline(report: &crate::library::store::Report) -> String {
    let date = report.get("published_date");
    let author = report.get("analysts");
    let source = report.get("institution");
    viewer::byline([date.as_str(), author.as_str(), source.as_str()])
}

fn detail_body(a: &mut Atlas, ui: &mut egui::Ui, id: &str) {
    if a.library.view_find && !reading_pdf(a) && !premium_reading(a) {
        ui.horizontal(|ui| {
            ui.label("본문 찾기");
            let edit = ui.add(crate::theme::field(&mut a.library.find));
            crate::ui_audit::mark(ui, &edit, "본문 검색 입력", "searchbox");
            if ui.small_button("닫기").clicked() {
                a.library.view_find = false;
            }
        });
    }
    match a.library.tab {
        2 => reader::show(a, ui),
        4 | 5 => {
            let personal = a.library.tab == 5;
            if ui.available_width() >= 940. {
                let width = (ui.available_width() * 0.32).clamp(290., 500.);
                egui::SidePanel::right("side-research-notes")
                    .exact_width(width)
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 4)))
                    .show_inside(ui, |ui| {
                        if personal {
                            notes(a, ui, true);
                        } else {
                            report_body(a, ui);
                        }
                    });
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| reader::show(a, ui));
            } else {
                let mut show_notes = true;
                egui::Window::new(if personal {
                    "개인 노트"
                } else {
                    "AI 분석"
                })
                .id(egui::Id::new(("research-reader-notes", id)))
                .default_width(320.)
                .default_height(360.)
                .open(&mut show_notes)
                .show(ui.ctx(), |ui| notes(a, ui, personal));
                if !show_notes {
                    a.library.tab = 2;
                }
                reader::show(a, ui);
            }
        }
        1 => report_body(a, ui),
        3 => notes(a, ui, true),
        6 => history(a, ui),
        7 => connections(a, ui),
        _ => metadata(a, ui),
    }
}
fn metadata(a: &mut Atlas, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("report-meta")
        .show(ui, |ui| {
            connections_ui::show(a, ui);
            if a.library.report.is_none() {
                return;
            }
            ui.add_space(10.);
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::theme::headline("기본 정보", 15.));
                if a.library.report.as_ref().unwrap().hash.is_none()
                    && ui.small_button("PDF 연결").clicked()
                {
                    choose(a, Some(a.prefs.library.selected.clone()))
                }
                ui.menu_button("리포트 작업", |ui| {
                    let r = a.library.report.as_mut().unwrap();
                    changed |= crate::theme::check(ui, &mut r.favorite, "즐겨찾기").changed();
                    changed |= crate::theme::check(ui, &mut r.archived, "보관함").changed();
                    if crate::deletion::button(ui, a.prefs.english, false).clicked() {
                        let ids = vec![r.id.clone()];
                        let title = r.title();
                        delete_reports(a, ids, title);
                        ui.close_menu();
                    }
                });
                ui.weak(&a.library.message);
            });
            let r = a.library.report.as_mut().unwrap();
            for (k, label) in [
                ("title", "리포트 제목"),
                ("institution", "증권사·연구기관"),
                ("published_date", "발행일"),
                ("analysts", "애널리스트"),
                ("source_url", "원본 URL"),
            ] {
                let mut v = r.get(k);
                ui.horizontal(|ui| {
                    ui.add_sized([108., 22.], egui::Label::new(label));
                    if ui
                        .add(crate::theme::field(&mut v).desired_width(ui.available_width()))
                        .changed()
                    {
                        r.meta.insert(k.into(), json!(v));
                        changed = true
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                for (k, label, opts) in [
                    ("report_type", "분류", KINDS),
                    ("status", "처리 상태", STATUS),
                ] {
                    let mut v = r.get(k);
                    egui::ComboBox::from_id_salt(k)
                        .selected_text(format!(
                            "{label} · {}",
                            if v.is_empty() { "미분류" } else { &v }
                        ))
                        .show_ui(ui, |ui| {
                            for &opt in opts {
                                if ui.selectable_value(&mut v, opt.to_string(), opt).changed() {
                                    if k == "status" {
                                        r.archived = opt == "보관됨";
                                    }
                                    r.meta.insert(k.into(), json!(opt));
                                    changed = true
                                }
                            }
                        });
                }
            });
            for (k, label) in [("tags", "태그"), ("collections", "컬렉션")] {
                let mut s = r.get(k);
                ui.horizontal_wrapped(|ui| {
                    ui.label(label);
                    if ui.add(crate::theme::field(&mut s)).changed() {
                        r.meta.insert(k.into(), json!(s));
                        changed = true
                    }
                    ui.menu_button("선택", |ui| {
                        for (_, name, _, _) in a.library.entities.get(k).into_iter().flatten() {
                            if ui.button(name).clicked() {
                                let mut v = list(&r.meta, k);
                                if !v.contains(name) {
                                    v.push(name.clone());
                                    r.meta.insert(k.into(), json!(v));
                                    changed = true
                                }
                                ui.close_menu()
                            }
                        }
                    });
                });
            }
            ui.collapsing("연구 메타데이터 편집", |ui| {
                for &(k, label) in FIELDS.iter().filter(|(k, _)| {
                    !matches!(
                        *k,
                        "title"
                            | "report_type"
                            | "analysts"
                            | "institution"
                            | "published_date"
                            | "status"
                            | "source_url"
                            | "companies"
                            | "industries"
                            | "topics"
                            | "tags"
                            | "collections"
                    )
                }) {
                    ui.push_id(k, |ui| {
                        let text = a
                            .library
                            .editor_field
                            .entry(k.into())
                            .or_insert_with(|| r.meta.get(k).map(editable).unwrap_or_default());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(label);
                            let res = ui.add(crate::theme::field(text));
                            if res.lost_focus()
                                && r.meta.get(k).map(editable).unwrap_or_default() != *text
                            {
                                match parsed(k, text) {
                                    Ok(v) => {
                                        r.meta.insert(k.into(), v);
                                        changed = true
                                    }
                                    Err(e) => a.library.message = e.to_string(),
                                }
                            }
                        });
                    });
                }
            });
            if let Some(p) = target_change(&r.meta) {
                ui.label(format!("목표주가 변경률 {p:+.2}%"));
            }
            ui.separator();
            if !a.library.file.original.is_empty() {
                ui.small(format!(
                    "{} · {} p · {} bytes",
                    a.library.file.original, a.library.file.pages, a.library.file.bytes
                ));
            }
            ui.small(format!(
                "등록 {}   ·   수정 {}",
                crate::domain::local_day(&r.created),
                crate::domain::local_day(&r.updated)
            ));
            if changed {
                mark(a)
            }
        });
}
fn notes(a: &mut Atlas, ui: &mut egui::Ui, personal: bool) {
    for (uri, bytes) in std::mem::take(&mut a.library.images) {
        ui.ctx().include_bytes(uri, bytes);
    }
    if personal {
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut a.library.edit, "원문 편집");
            if a.library.edit && ui.small_button("이미지 추가").clicked() {
                add_note_image_from_dialog(a, true);
            }
            if ui.small_button("찾기").clicked() {
                a.library.view_find = true;
            }
            if ui.small_button("노트 PDF 저장").clicked() {
                export_note_pdf(a, true);
            }
        });
    } else {
        analysis_note::toolbar(a, ui);
    }
    let mut changed = false;
    let options = viewer::Options::from_atlas(a);
    let r = a.library.report.as_mut().unwrap();
    let summary = if personal || !r.analysis.trim().is_empty() {
        String::new()
    } else {
        r.get("executive_summary")
    };
    let body = if personal {
        &mut r.personal
    } else {
        &mut r.analysis
    };
    let size = options.size;
    egui::ScrollArea::vertical()
        .id_salt(("report-note", personal, &r.id))
        .show(ui, |ui| {
            if !a.library.find.is_empty() {
                for (n, line) in body
                    .lines()
                    .enumerate()
                    .filter(|(_, l)| l.to_lowercase().contains(&a.library.find.to_lowercase()))
                    .take(32)
                {
                    ui.colored_label(
                        ui.visuals().hyperlink_color,
                        format!("{}  {}", n + 1, short(line, 90)),
                    );
                }
            }
            if personal && a.library.edit {
                changed = ui
                    .add(
                        crate::theme::area(body)
                            .font(egui::FontId::proportional(size))
                            .desired_width(f32::INFINITY)
                            .desired_rows(24)
                            .hint_text("나의 판단과 다음 확인 사항"),
                    )
                    .changed();
            } else if body.trim().is_empty() {
                if !summary.trim().is_empty() {
                    ui.scope(|ui| {
                        reading_size::apply_premium(ui, size, options.line_height);
                        if let Some(target) = crate::knowledge_links::render(
                            ui,
                            &mut a.markdown_cache,
                            &summary,
                            None,
                        ) {
                            crate::knowledge_links::queue_open(ui.ctx(), target);
                        }
                    });
                    ui.add_space(8.);
                } else if !personal {
                    ui.weak("저장된 AI 분석 요약이 없습니다.");
                }
                if personal && ui.button("개인 노트 작성").clicked() {
                    a.library.edit = true;
                }
            } else {
                let sections = sections_of(body);
                if sections.len() > 1 {
                    ui.collapsing("목차", |ui| {
                        for (i, (heading, _)) in sections.iter().enumerate() {
                            if !heading.is_empty() && ui.link(*heading).clicked() {
                                a.library.section_target = Some(i)
                            }
                        }
                    });
                }
                let mut render = |ui: &mut egui::Ui, content: &str| {
                    ui.scope(|ui| {
                        reading_size::apply_premium(ui, size, options.line_height);
                        if let Some(target) =
                            crate::knowledge_links::render(ui, &mut a.markdown_cache, content, None)
                        {
                            crate::knowledge_links::queue_open(ui.ctx(), target);
                        }
                    });
                };
                for (i, (heading, content)) in sections.iter().enumerate() {
                    if heading.is_empty() {
                        render(ui, content);
                    } else {
                        let jump = a.library.section_target == Some(i);
                        let mut h = egui::CollapsingHeader::new(
                            RichText::new(*heading).strong().size(size + 2.),
                        )
                        .id_salt((&r.id, personal, i))
                        .default_open(true);
                        if jump {
                            h = h.open(Some(true));
                        }
                        let result = h.show(ui, |ui| render(ui, content));
                        if jump {
                            result.header_response.scroll_to_me(Some(egui::Align::Min));
                            a.library.section_target = None;
                        }
                    }
                }
            }
        });
    if changed {
        mark(a)
    }
}
fn add_note_image_from_dialog(a: &mut Atlas, personal: bool) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("이미지", &["png", "jpg", "jpeg"])
        .pick_file()
    else {
        return;
    };
    let target = a.prefs.library.selected.clone();
    let id = target.clone();
    job(
        a,
        move |db| {
            let uri = add_note_image(db, &id, &path)?;
            Ok((uri, note_images(&db.conn, &id)?))
        },
        move |a, (uri, images)| {
            let Some(report) = a
                .library
                .report
                .as_mut()
                .filter(|report| report.id == target)
            else {
                return;
            };
            let body = if personal {
                &mut report.personal
            } else {
                &mut report.analysis
            };
            body.push_str(&format!("\n\n![연구 이미지]({uri})\n"));
            a.library.images = images;
            if !personal {
                reset_rich_report(a);
            }
            mark(a);
        },
    );
}

fn export_note_pdf(a: &mut Atlas, personal: bool) {
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name("analysis.pdf")
        .save_file()
    {
        let report = a.library.report.as_ref().unwrap();
        let body = if personal {
            report.personal.clone()
        } else {
            report.analysis.clone()
        };
        let title = report.title();
        job(
            a,
            move |_| super::note_pdf::export(&path, &title, &body),
            |a, _| a.library.message = "노트 PDF 저장됨".into(),
        );
    }
}

fn open_history(a: &mut Atlas, analysis_only: bool) {
    a.library.tab = 6;
    a.library.history = None;
    a.library.history_version = None;
    a.library.history_analysis = analysis_only;
    a.library.history_diff = !analysis_only;
    if analysis_only {
        a.library.analysis_versions = None;
        let id = a.prefs.library.selected.clone();
        let generation = a.library.open_generation;
        job(
            a,
            {
                let id = id.clone();
                move |db| analysis_versions(&db.conn, &id)
            },
            move |a, versions| {
                if a.prefs.library.selected == id && a.library.open_generation == generation {
                    a.library.analysis_versions = Some(versions);
                }
            },
        );
    }
}

fn history(a: &mut Atlas, ui: &mut egui::Ui) {
    let analysis_only = a.library.history_analysis;
    ui.label(crate::theme::headline(
        if analysis_only {
            "분석 버전 기록"
        } else {
            "리포트 수정 이력"
        },
        18.,
    ));
    let versions = if analysis_only {
        let Some(versions) = &a.library.analysis_versions else {
            ui.spinner();
            return;
        };
        versions
    } else {
        &a.library.versions
    };
    if versions.is_empty() {
        ui.weak("저장된 버전이 없습니다.");
        return;
    }
    let summarize = |(v, date, reason): &(i64, String, String)| {
        format!("#{v}  ·  {}  ·  {reason}", crate::domain::local_time(date))
    };
    let current = versions
        .iter()
        .find(|v| Some(v.0) == a.library.history_version);
    let mut selected = None;
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("report-history-version")
            .selected_text(current.map_or_else(|| "버전 선택".into(), summarize))
            .show_ui(ui, |ui| {
                for item in versions {
                    if ui
                        .selectable_label(
                            Some(item.0) == a.library.history_version,
                            summarize(item),
                        )
                        .clicked()
                    {
                        selected = Some(item.0);
                    }
                }
            });
        if a.library.history.is_some() {
            ui.selectable_value(&mut a.library.history_diff, false, "미리보기");
            ui.selectable_value(&mut a.library.history_diff, true, "현재 분석과 비교");
        }
    });
    if let Some(v) = selected {
        let id = a.prefs.library.selected.clone();
        let generation = a.library.open_generation;
        a.library.history_version = Some(v);
        a.library.history = None;
        job(
            a,
            move |db| old(&db.conn, &id, v),
            move |a, report| {
                if a.prefs.library.selected == report.id
                    && a.library.open_generation == generation
                    && a.library.history_version == Some(v)
                {
                    a.library.history = Some(report);
                }
            },
        );
    }
    let Some(version) = a.library.history.as_ref() else {
        if a.library.history_version.is_none() {
            ui.weak("버전을 선택하면 본문을 미리보거나 현재 분석과 비교할 수 있습니다.");
        }
        return;
    };
    let current = a.library.report.as_ref().unwrap();
    let mut restore = false;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !version.analysis.trim().is_empty(),
                egui::Button::new("Markdown 복사"),
            )
            .clicked()
        {
            ui.ctx().copy_text(version.analysis.clone());
        }
        let label = if analysis_only {
            "이 분석 본문 복원"
        } else {
            "리포트 전체 복원"
        };
        restore = ui
            .add_enabled(
                !analysis_only || current.analysis != version.analysis,
                egui::Button::new(label),
            )
            .clicked();
    });
    ui.separator();
    if restore {
        let restored = version.clone();
        if analysis_only {
            analysis_note::save_body(a, restored.analysis, "분석 본문 복원");
        } else {
            let mut restored = restored;
            restored.revision = current.revision;
            a.library.report = Some(restored);
            a.library.editor_field.clear();
            reset_rich_report(a);
            mark(a);
            flush(a, "버전 복원");
        }
        a.library.history = None;
        a.library.history_version = None;
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt((
            "report-history-body",
            a.library.history_version,
            a.library.history_diff,
        ))
        .show(ui, |ui| {
            if !analysis_only {
                ui.weak(format!("이전 제목 · {}", version.title()));
            }
            if a.library.history_diff {
                for line in similar::TextDiff::from_lines(&version.analysis, &current.analysis)
                    .iter_all_changes()
                    .take(500)
                {
                    ui.label(format!("{} {}", line.tag(), line.value().trim_end()));
                }
            } else if version.analysis.trim().is_empty() {
                ui.weak("이 버전에 저장된 분석 본문이 없습니다.");
            } else if let Some(target) =
                crate::knowledge_links::render(ui, &mut a.markdown_cache, &version.analysis, None)
            {
                crate::knowledge_links::queue_open(ui.ctx(), target);
            }
        });
}
fn connections(a: &mut Atlas, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("report-research-connections")
        .show(ui, |ui| {
            connections_ui::show(a, ui);
            ui.add_space(10.);
            connections_ui::related(a, ui);
            ui.add_space(10.);
            ui.separator();
            let Some(r) = a.library.report.as_ref() else {
                return;
            };
            let id = r.id.clone();
            ui.label(crate::theme::headline("원문 인용과 투자 기록", 15.));
            ui.label(format!(
                "원본 페이지 {} · {}",
                if r.hash.is_some() {
                    a.library.reader.page
                } else {
                    0
                },
                r.get("institution")
            ));
            crate::knowledge_links::backlinks(
                a,
                ui,
                &crate::knowledge_links::Target::Report(id.clone()),
            );
            ui.label("원문 주장 또는 인용문");
            ui.add(crate::theme::area(&mut a.library.quote));
            ui.label("나의 해석");
            ui.add(crate::theme::area(&mut a.library.comment));
            ui.horizontal_wrapped(|ui| {
                ui.label("연결할 투자 가설");
                egui::ComboBox::from_id_salt("cite-thesis")
                    .selected_text(if a.library.thesis.is_empty() {
                        "새 가설"
                    } else {
                        "기존 가설"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut a.library.thesis, String::new(), "새 가설");
                        for (id, title) in &a.library.theses {
                            ui.selectable_value(&mut a.library.thesis, id.clone(), title);
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                for (role, kind) in [
                    ("기업 연구 노트", Kind::Note),
                    ("가설 근거", Kind::Thesis),
                    ("반대 증거", Kind::Thesis),
                    ("실적 전망", Kind::Review),
                    ("목표주가 기록", Kind::Note),
                    ("추적 지표", Kind::Note),
                    ("검토 일정", Kind::Event),
                    ("투자 일기", Kind::Journal),
                ] {
                    if ui.button(role).clicked() {
                        let page = if a.library.file.pages > 0 {
                            a.library.reader.page.max(1)
                        } else {
                            0
                        };
                        let quote = if a.library.quote.is_empty() {
                            let k = match role {
                                "목표주가 기록" => "target_price",
                                "추적 지표" => "monitoring_items",
                                "실적 전망" => "financial_estimates",
                                _ => "executive_summary",
                            };
                            a.library.report.as_ref().unwrap().get(k)
                        } else {
                            a.library.quote.clone()
                        };
                        let comment = a.library.comment.clone();
                        let existing = (kind == Kind::Thesis && !a.library.thesis.is_empty())
                            .then(|| a.library.thesis.clone());
                        let id = id.clone();
                        flush(a, "연구 연결 전 저장");
                        job(
                            a,
                            move |db| {
                                cite(
                                    db,
                                    &id,
                                    existing,
                                    kind,
                                    Citation {
                                        page,
                                        quote: &quote,
                                        comment: &comment,
                                        role,
                                    },
                                )
                            },
                            move |a, d| {
                                a.library.message = format!("{role}에 원문 연결됨");
                                crate::workspace::open_doc(a, d, kind);
                            },
                        );
                    }
                }
            });
        });
}
pub fn sources(a: &mut Atlas, ui: &mut egui::Ui, doc: &str) {
    if a.library.source_key != doc {
        a.library.source_key = doc.into();
        a.library.sources.clear();
        let id = doc.to_owned();
        let key = id.clone();
        job(
            a,
            move |db| {
                let mut s=db.conn.prepare("SELECT report,page,json_extract(meta,'$.title') FROM research_citations c JOIN research_reports r ON r.id=c.report WHERE doc=? ORDER BY page")?;
                let rows = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            },
            move |a, v| {
                if a.library.source_key == key {
                    a.library.sources = v
                }
            },
        )
    }
    ui.horizontal_wrapped(|ui| {
        for (id, p, title) in a.library.sources.clone() {
            if ui.link(format!("원문 · {title}  p.{p}")).clicked() {
                a.navigate(Page::Library);
                open(a, id, (p > 0).then_some(p));
            }
        }
    });
}
pub fn related(a: &mut Atlas, ui: &mut egui::Ui, shelf: &str, stock: Option<&Stock>) {
    let industry = stock
        .map(|stock| crate::research_context::company_industry_scope(a, ui, stock))
        .unwrap_or_default();
    let key = format!(
        "{shelf}-{}-{industry}",
        stock.map(|s| s.id.as_str()).unwrap_or("")
    );
    if a.library.related_key != key {
        a.library.related_key = key.clone();
        a.library.related.clear();
        let f = Filter {
            shelf: shelf.into(),
            stock: stock.map(|s| s.id.clone()).unwrap_or_default(),
            ..Default::default()
        };
        let industry = industry.clone();
        let company = stock.is_some();
        let portfolio = shelf == "보유 종목 관련 리포트";
        job(
            a,
            move |db| {
                let mut rows = listing(db, &f)?
                    .into_iter()
                    .map(|r| ("직접 연결".into(), r))
                    .collect::<Vec<_>>();
                let mut linked = rows
                    .iter()
                    .map(|(_, row)| row.id.clone())
                    .collect::<BTreeSet<_>>();
                if company && !industry.is_empty() {
                    let f = Filter {
                        industry_scope: industry,
                        ..Default::default()
                    };
                    let mut macro_rows = Vec::new();
                    for r in listing(db, &f)? {
                        if !linked.insert(r.id.clone()) {
                            continue;
                        }
                        if r.get("report_type") == "매크로" {
                            macro_rows.push(("관련 매크로".into(), r));
                        } else {
                            rows.push(("관련 산업".into(), r))
                        }
                    }
                    rows.extend(macro_rows);
                }
                if portfolio {
                    let facets = topic_catalog(&db.conn, TopicKind::Industry)?;
                    let sectors = db
                        .stocks()?
                        .into_iter()
                        .filter(|s| s.holding && !s.deleted && !s.industry.trim().is_empty())
                        .map(|s| crate::research_context::best_industry_scope(&s.industry, &facets))
                        .collect::<BTreeSet<_>>();
                    for r in listing(
                        db,
                        &Filter {
                            shelf: "산업 리서치".into(),
                            ..Default::default()
                        },
                    )? {
                        if TopicKind::Industry.names(&r.meta).iter().any(|name| {
                            sectors
                                .iter()
                                .any(|sector| TopicKind::Industry.matches_scope(name, sector))
                        }) && linked.insert(r.id.clone())
                        {
                            rows.push(("보유 산업".into(), r))
                        }
                    }
                }
                Ok(rows)
            },
            move |a, v| {
                if a.library.related_key == key {
                    a.library.related = v
                }
            },
        );
    }
    let company = stock.is_some();
    let draw = |a: &mut Atlas, ui: &mut egui::Ui| {
        if a.library.related.is_empty() {
            ui.weak("연결된 리포트가 없습니다.");
        }
        if shelf == "보유 종목 관련 리포트" {
            crate::theme::check(ui, &mut a.library.weight_order, "보유 비중 높은 종목부터");
        }
        let mut rows = a.library.related.iter().collect::<Vec<_>>();
        if shelf == "보유 종목 관련 리포트" && a.library.weight_order {
            let weight = |r: &Row| {
                r.stocks
                    .iter()
                    .filter_map(|id| crate::portfolio_overview::recorded_weight(a, id))
                    .fold(0.0_f64, f64::max)
            };
            rows.sort_by(|(_, x), (_, y)| weight(y).total_cmp(&weight(x)));
        }
        let visible = rows.into_iter().take(100).cloned().collect::<Vec<_>>();
        let mut group = String::new();
        for (kind, r) in visible {
            if company && group != kind {
                group.clone_from(&kind);
                ui.add_space(6.);
                ui.strong(match kind.as_str() {
                    "직접 연결" => a.t("종목 직접 연결", "Directly linked"),
                    "관련 산업" => a.t("관련 산업", "Related industry"),
                    _ => a.t("관련 매크로", "Related macro"),
                });
            }
            ui.horizontal_wrapped(|ui| {
                if !company {
                    ui.small(&kind);
                }
                if ui.link(r.get("title")).clicked() {
                    let scope = match (stock, kind.as_str()) {
                        (Some(stock), "직접 연결") => Scope::Company(stock.id.clone()),
                        (Some(_), "관련 산업") => Scope::Industry(industry.clone()),
                        (Some(_), "관련 매크로") => Scope::IndustryMacro(industry.clone()),
                        _ => Scope::Library,
                    };
                    open_scope(a, scope);
                    open(a, r.id.clone(), None);
                }
                if r.counter {
                    ui.colored_label(ui.visuals().warn_fg_color, "가설 반대 증거");
                }
                if r.opened.is_empty() && !r.get("importance").is_empty() {
                    ui.small(format!("미열람 · 중요도 {}", r.get("importance")));
                }
                if !r.get("estimate_direction").is_empty() {
                    ui.small(format!("추정 {}", r.get("estimate_direction")));
                }
                ui.weak(format!(
                    "{}  {}  {}  {}",
                    r.get("institution"),
                    r.get("published_date"),
                    r.get("status"),
                    target_change(&r.meta)
                        .map(|v| format!("목표 {v:+.1}%"))
                        .unwrap_or_default()
                ));
            });
        }
    };
    if company {
        draw(a, ui);
        if let Some(s) = stock.filter(|_| a.prefs.page != Page::Library) {
            stats(a, ui, s);
        }
    } else {
        egui::CollapsingHeader::new(format!("리서치 업데이트 · {}건", a.library.related.len()))
            .default_open(true)
            .show(ui, |ui| draw(a, ui));
    }
}
fn stats(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock) {
    ui.separator();
    ui.strong("등록 리포트 표본 컨센서스");
    ui.horizontal_wrapped(|ui| {
        for (t, v) in [
            ("발행 시작", &mut a.library.stats_from),
            ("발행 종료", &mut a.library.stats_until),
            ("기관(쉼표)", &mut a.library.stats_org),
        ] {
            ui.add(crate::theme::field(v).hint_text(t).desired_width(125.));
        }
    });
    let (id, from, until, org) = (
        s.id.clone(),
        a.library.stats_from.clone(),
        a.library.stats_until.clone(),
        a.library.stats_org.clone(),
    );
    let key = format!("{id}|{from}|{until}|{org}");
    if a.library.stats_key != key {
        a.library.stats_key = key.clone();
        job(
            a,
            move |db| {
                Ok((
                    consensus(db, &id, &from, &until, &org)?,
                    trends(db, &id, &from, &until, &org)?,
                ))
            },
            move |a, (v, trend)| {
                if a.library.stats_key == key {
                    a.library.stats = v;
                    a.library.trend = trend
                }
            },
        );
    }
    if a.library.stats.is_empty() {
        ui.weak("비교할 수 있는 기간·단위·통화·회계기준의 추정치가 없습니다.");
    }
    if !a.library.trend.series.is_empty() {
        egui::ComboBox::from_id_salt("research-trends")
            .selected_text(if a.library.series.is_empty() {
                "추세 선택"
            } else {
                &a.library.series
            })
            .show_ui(ui, |ui| {
                for name in a.library.trend.series.keys() {
                    ui.selectable_value(&mut a.library.series, name.clone(), name);
                }
            });
        if let Some(v) = a.library.trend.series.get(&a.library.series) {
            ui.small(format!(
                "{} ~ {} · {}개 관측",
                v[0].1,
                v[v.len() - 1].1,
                v.len()
            ));
            let mut sets = vec![(a.library.series.clone(), v.clone())];
            if let Some(dim) = a.library.trend.compatible.get(&a.library.series) {
                let choices = a
                    .library
                    .trend
                    .compatible
                    .iter()
                    .filter(|(name, d)| {
                        *d == dim
                            && *name != &a.library.series
                            && a.library.trend.series.contains_key(*name)
                    })
                    .map(|(n, _)| n.clone())
                    .collect::<Vec<_>>();
                if !choices.contains(&a.library.overlay) {
                    a.library.overlay.clear()
                }
                if !choices.is_empty() {
                    egui::ComboBox::from_id_salt("compatible-overlay")
                        .selected_text(if a.library.overlay.is_empty() {
                            "같은 단위 계열 비교"
                        } else {
                            &a.library.overlay
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut a.library.overlay, String::new(), "단일 계열");
                            for n in choices {
                                ui.selectable_value(&mut a.library.overlay, n.clone(), n);
                            }
                        });
                    if let Some(other) = a.library.trend.series.get(&a.library.overlay) {
                        sets.push((a.library.overlay.clone(), other.clone()));
                    }
                }
            }
            trend_chart(a, ui, &sets);
        }
        for (op, n) in &a.library.trend.counts {
            ui.small(format!("{op} · {n}건"));
        }
        for text in &a.library.trend.statistics {
            ui.small(text);
        }
    }
    for sample in a.library.stats.clone() {
        if let Some((id, date, v)) = a.library.trend.personal.get(&sample.key).cloned() {
            ui.horizontal(|ui| {
                if ui.link(format!("나의 추정 {v:.2} · {date}")).clicked() {
                    if let Some(id) = id.strip_prefix("doc:") {
                        crate::workspace::open_doc(a, id.to_owned(), Kind::Review)
                    }
                }
                ui.label(format!("표본 평균과의 차이 {:+.2}", v - sample.mean));
            });
        }
        if let Some(p) = sample.change {
            ui.small(format!("공통 기관 표본의 직전 추정 대비 {p:+.2}%"));
        }
        ui.label(sample.key);
        ui.small(format!(
            "기관 {}   평균 {:.2}   중앙 {:.2}   범위 {:.2}–{:.2}   표준편차 {:.2}   분산 {:.2}",
            sample.n,
            sample.mean,
            sample.median,
            sample.min,
            sample.max,
            sample.variance.sqrt(),
            sample.variance
        ));
        chart(a, ui, &sample.points);
    }
}
type ResearchSeries = (String, Vec<(String, String, f64)>);
fn trend_chart(a: &mut Atlas, ui: &mut egui::Ui, series: &[ResearchSeries]) {
    struct Point {
        source: String,
        date: String,
        x: f64,
        y: f64,
    }
    let sets = series
        .iter()
        .map(|(label, points)| {
            (
                label,
                points
                    .iter()
                    .filter_map(|(id, date, v)| {
                        let day = date.parse::<chrono::NaiveDate>().ok()?;
                        Some(Point {
                            source: id.clone(),
                            date: date.clone(),
                            x: day
                                .signed_duration_since(chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?)
                                .num_days() as f64,
                            y: *v,
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    let mut xlo = f64::INFINITY;
    let mut xhi = f64::NEG_INFINITY;
    let mut ylo = f64::INFINITY;
    let mut yhi = f64::NEG_INFINITY;
    for (_, points) in &sets {
        for p in points {
            xlo = xlo.min(p.x);
            xhi = xhi.max(p.x);
            ylo = ylo.min(p.y);
            yhi = yhi.max(p.y);
        }
    }
    if !xlo.is_finite() {
        return;
    }
    let colors = [
        ui.visuals().hyperlink_color,
        egui::Color32::from_rgb(39, 161, 146),
    ];
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().clamp(150., 840.), 144.),
        egui::Sense::click(),
    );
    let plot = rect.shrink2(egui::vec2(38., 15.));
    let neutral = ui.visuals().weak_text_color();
    for (n, v) in [(0., ylo), (1., yhi)] {
        let y = plot.bottom() - plot.height() * n;
        ui.painter().hline(
            plot.x_range(),
            y,
            egui::Stroke::new(1.0_f32, ui.visuals().window_stroke.color),
        );
        ui.painter().text(
            egui::pos2(plot.left() - 4., y),
            egui::Align2::RIGHT_CENTER,
            format!("{v:.1}"),
            egui::FontId::proportional(10.),
            neutral,
        );
    }
    let mut hit = None;
    for (i, (label, points)) in sets.iter().enumerate() {
        let color = colors[i % colors.len()];
        let mut prev = None;
        for p in points {
            let pos = egui::pos2(
                plot.left() + plot.width() * ((p.x - xlo) / (xhi - xlo).max(1.)) as f32,
                plot.bottom()
                    - plot.height()
                        * if yhi == ylo {
                            0.5
                        } else {
                            ((p.y - ylo) / (yhi - ylo)) as f32
                        },
            );
            if let Some(last) = prev {
                ui.painter()
                    .line_segment([last, pos], egui::Stroke::new(1.6_f32, color));
            }
            ui.painter().circle_filled(pos, 3.5, color);
            prev = Some(pos);
            if resp
                .hover_pos()
                .is_some_and(|mouse| mouse.distance(pos) < 12.)
            {
                hit = Some((
                    p.source.clone(),
                    format!("{} · {} · {:.2}", label, p.date, p.y),
                ));
            }
        }
        ui.colored_label(color, *label);
    }
    if let Some((id, label)) = hit {
        let click = resp.clicked();
        resp.on_hover_text(label);
        if click {
            if let Some(doc) = id.strip_prefix("doc:") {
                crate::workspace::open_doc(a, doc.to_string(), Kind::Review)
            } else {
                a.navigate(Page::Library);
                open(a, id, None);
            }
        }
    }
}
fn chart(a: &mut Atlas, ui: &mut egui::Ui, pts: &[(String, f64)]) {
    if pts.is_empty() {
        return;
    }
    let (rect, res) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(700.), 80.),
        egui::Sense::click(),
    );
    let color = ui.visuals().hyperlink_color;
    let min = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let max = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let mut prev = None;
    for (i, (id, v)) in pts.iter().enumerate() {
        let x = rect.left() + 8. + (rect.width() - 16.) * i as f32 / (pts.len() - 1).max(1) as f32;
        let y = rect.bottom()
            - 10.
            - (rect.height() - 20.)
                * if max == min {
                    0.5
                } else {
                    ((v - min) / (max - min)) as f32
                };
        let p = egui::pos2(x, y);
        if let Some(last) = prev {
            ui.painter()
                .line_segment([last, p], egui::Stroke::new(1.5_f32, color));
        }
        ui.painter().circle_filled(p, 4., color);
        prev = Some(p);
        if res.clicked()
            && res
                .interact_pointer_pos()
                .is_some_and(|pos| pos.distance(p) < 15.)
        {
            a.navigate(Page::Library);
            if let Some(doc) = id.strip_prefix("doc:") {
                crate::workspace::open_doc(a, doc.to_owned(), Kind::Review)
            } else {
                open(a, id.clone(), None);
            }
        }
    }
}
fn windows(a: &mut Atlas, ctx: &egui::Context) {
    review_window(a, ctx);
    advanced(a, ctx);
    batch(a, ctx);
    compare(a, ctx);
    manage(a, ctx);
    prompts(a, ctx);
}
fn review_window(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut rv) = a.library.review.take() else {
        return;
    };
    let mut visible = true;
    let mut done = false;
    egui::Window::new("AI 분석 가져오기 검토")
        .open(&mut visible)
        .default_size([750., 570.])
        .vscroll(true)
        .show(ctx, |ui| {
            ui.label("붙여넣은 원문");
            if ui
                .add(
                    crate::theme::area(&mut rv.text)
                        .desired_rows(8)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                rv.extracted = false;
                rv.fields.clear()
            }
            ui.horizontal_wrapped(|ui| {
                for (i, s) in ["새 분석 버전", "기존 분석에 추가", "분석 교체"]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut rv.mode, i, *s);
                }
                if ui.button("항목 추출·미리보기").clicked() {
                    rv.text = standardize_paste(&rv.text);
                    match extract(&rv.text) {
                        Ok(m) => {
                            rv.fields = m
                                .into_iter()
                                .map(|(k, v)| (k, editable(&v), true))
                                .collect();
                            rv.error.clear();
                            rv.extracted = true
                        }
                        Err(e) => rv.error = e.to_string(),
                    }
                }
            });
            if rv.extracted {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong("기존 값 → 제안 값");
                    if ui.small_button("전체 선택").clicked() {
                        for f in &mut rv.fields {
                            f.2 = true
                        }
                    }
                    if ui.small_button("전체 해제").clicked() {
                        for f in &mut rv.fields {
                            f.2 = false
                        }
                    }
                });
                for (k, s, enabled) in &mut rv.fields {
                    ui.push_id(k.as_str(), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            crate::theme::check(ui, enabled, field_name(k));
                            let old = a
                                .library
                                .report
                                .as_ref()
                                .map(|r| r.get(k))
                                .unwrap_or_default();
                            ui.weak(if old.is_empty() {
                                "신규".into()
                            } else {
                                short(&old, 48)
                            });
                            ui.label("→");
                            ui.add(crate::theme::field(s));
                        });
                        if k == "companies" {
                            if let Ok(v) = parsed(k, s) {
                                for name in list(&BTreeMap::from([(k.clone(), v)]), k) {
                                    if let Some(stock) = resolve(&a.stocks, &name) {
                                        ui.small(format!(
                                            "기존 기업 · {} ({})",
                                            stock.name, stock.ticker
                                        ));
                                    } else {
                                        ui.small(format!("미확인 기업 · {name} · 연결 보류"));
                                    }
                                }
                            }
                        }
                        if k == "industries" {
                            if let Ok(v) = parsed(k, s) {
                                for name in list(&BTreeMap::from([(k.clone(), v)]), k) {
                                    let exists = a
                                        .library
                                        .entities
                                        .get(k)
                                        .into_iter()
                                        .flatten()
                                        .any(|e| e.1 == name);
                                    ui.small(format!(
                                        "{} · {name}",
                                        if exists {
                                            "기존 산업"
                                        } else {
                                            "승인 시 새 산업"
                                        }
                                    ));
                                }
                            }
                        }
                    });
                }
                if ui.button("선택 항목 승인 및 분석 저장").clicked() {
                    let changes = rv
                        .fields
                        .iter()
                        .filter(|f| f.2)
                        .map(|(k, s, _)| Ok((k.clone(), parsed(k, s)?)))
                        .collect::<Result<Meta>>();
                    match changes {
                        Err(e) => rv.error = e.to_string(),
                        Ok(m) => {
                            if let Some(r) = a.library.report.as_mut() {
                                r.stocks.extend(
                                    list(&m, "companies").iter().filter_map(|n| {
                                        resolve(&a.stocks, n).map(|s| s.id.clone())
                                    }),
                                );
                                r.stocks.sort();
                                r.stocks.dedup();
                                r.meta.extend(m);
                                let body = if rv.text.trim_start().starts_with(['{', '`'])
                                    && extract(&rv.text).is_ok()
                                    && rv.text.contains("\"schema_version\"")
                                {
                                    r.meta.insert("structured_source".into(), json!(rv.text));
                                    readable_json(&rv.text).unwrap_or_else(|_| rv.text.clone())
                                } else {
                                    rv.text.clone()
                                };
                                if rv.mode == 1 && !r.analysis.is_empty() {
                                    r.analysis.push_str("\n\n---\n\n");
                                    r.analysis.push_str(&body)
                                } else {
                                    r.analysis = body
                                }
                                if rv.fields.iter().all(|f| f.0 != "status" || !f.2) {
                                    r.meta.insert("status".into(), json!("분석 완료"));
                                }
                                mark(a);
                                flush(a, ["새 분석 버전", "분석 추가", "분석 교체"][rv.mode]);
                                reset_rich_report(a);
                                a.library.embedded.mode = embedded_report::Mode::Read;
                                a.library.editor_field.clear();
                                a.library.tab = 1;
                                a.library.edit = false;
                                catalog(a);
                                done = true
                            }
                        }
                    }
                }
            }
            if !rv.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &rv.error);
            }
            if ui.button("취소").clicked() {
                done = true
            }
        });
    if visible && !done {
        a.library.review = Some(rv)
    }
}
fn advanced(a: &mut Atlas, ctx: &egui::Context) {
    if !a.library.advanced {
        return;
    }
    let mut visible = true;
    egui::Window::new("검색 조건 및 목록 설정")
        .open(&mut visible)
        .vscroll(true)
        .show(ctx, |ui| {
            let p = &mut a.prefs.library;
            let f = &mut p.filter;
            ui.add(
                egui::DragValue::new(&mut f.recent_days)
                    .range(0..=3650)
                    .prefix("최근 발행 일수 (0 = 전체) "),
            );
            crate::theme::check(ui, &mut f.counter, "가설 반대 증거로 연결된 리포트");
            egui::Grid::new("advanced-filters")
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, s) in [
                        ("발행 시작", &mut f.from),
                        ("발행 종료", &mut f.until),
                        ("등록 시작", &mut f.added_from),
                        ("등록 종료", &mut f.added_until),
                        ("산업", &mut f.industry),
                        ("증권사", &mut f.institution),
                        ("애널리스트", &mut f.analyst),
                        ("의견", &mut f.opinion),
                        ("목표 변경 (상향/하향)", &mut f.target),
                        ("실적 변경 방향", &mut f.direction),
                        ("중요도", &mut f.importance),
                        ("태그", &mut f.tag),
                        ("컬렉션", &mut f.collection),
                    ] {
                        ui.label(label);
                        ui.add(crate::theme::field(s));
                        ui.end_row();
                    }
                });
            egui::ComboBox::from_id_salt("filter-company")
                .selected_text(
                    a.stocks
                        .iter()
                        .find(|s| s.id == f.stock)
                        .map(|s| s.name.as_str())
                        .unwrap_or("모든 기업"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.stock, String::new(), "모든 기업");
                    for s in a.stocks.iter().filter(|s| !s.deleted) {
                        ui.selectable_value(&mut f.stock, s.id.clone(), &s.name);
                    }
                });
            ui.horizontal(|ui| {
                crate::theme::check(ui, &mut f.holding, "보유 종목");
                crate::theme::check(ui, &mut f.favorite, "즐겨찾기");
                crate::theme::check(ui, &mut f.pending, "미분석");
            });
            ui.collapsing("열 표시 · 너비 · 순서", |ui| {
                ui.add(
                    egui::DragValue::new(&mut p.frozen)
                        .range(0..=p.columns.len())
                        .prefix("왼쪽 고정 열 "),
                );
                for &(k, n) in FIELDS {
                    ui.horizontal(|ui| {
                        let mut on = p.columns.iter().any(|s| s == k);
                        if crate::theme::check(ui, &mut on, n).changed() {
                            p.columns.retain(|v| v != k);
                            if on {
                                p.columns.push(k.into())
                            }
                        }
                        if on {
                            ui.add(
                                egui::DragValue::new(p.widths.entry(k.into()).or_insert(95.))
                                    .range(50.0..=450.),
                            );
                            if ui.small_button("앞으로").clicked() {
                                let i = p.columns.iter().position(|s| s == k).unwrap();
                                if i > 0 {
                                    p.columns.swap(i - 1, i)
                                }
                            }
                        }
                    });
                }
            });
            ui.horizontal(|ui| {
                for (i, key) in [&mut p.sort, &mut p.secondary].into_iter().enumerate() {
                    egui::ComboBox::from_id_salt(("sort", i))
                        .selected_text(if key.is_empty() {
                            "기본 정렬"
                        } else {
                            field_name(key)
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(key, String::new(), "기본 정렬");
                            for &(k, label) in FIELDS {
                                ui.selectable_value(key, k.into(), label);
                            }
                        });
                }
                crate::theme::check(ui, &mut p.desc, "내림차순");
            });
            ui.collapsing("리포트 단축키", |ui| {
                for (name, default) in [
                    ("PDF 가져오기", "Ctrl+O"),
                    ("전체 검색", "Ctrl+Shift+F"),
                    ("본문 찾기", "Ctrl+F"),
                    ("분석 가져오기", "Ctrl+Shift+V"),
                    ("저장", "Ctrl+S"),
                    ("다음 탭", "Ctrl+Tab"),
                    ("탭 닫기", "Ctrl+W"),
                    ("탭 복원", "Ctrl+Shift+T"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        let s = p.shortcut.entry(name.into()).or_insert(default.into());
                        ui.add(crate::theme::field(s));
                        if crate::workspace::parse_key(s).is_none() {
                            ui.weak("키 조합 확인");
                        }
                    });
                }
            });
            ui.label("내보낼 PDF 이름 규칙");
            ui.add(crate::theme::field(&mut p.export_name));
            if ui.button("설정 저장").clicked() {
                sort_rows(a);
                a.persist();
            }
        });
    a.library.advanced = visible;
}
fn batch(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut op) = a.library.batch.take() else {
        return;
    };
    let mut visible = true;
    let mut done = false;
    egui::Window::new("선택한 리포트 작업")
        .open(&mut visible)
        .show(ctx, |ui| {
            ui.label(format!("대상 리포트 {}건", a.library.checked.len()));
            egui::ComboBox::from_id_salt("batch-op")
                .selected_text(&op)
                .show_ui(ui, |ui| {
                    for s in [
                        "태그 추가",
                        "태그 제거",
                        "분류 변경",
                        "산업 연결",
                        "매크로 주제 연결",
                        "기업 연결",
                        "컬렉션 추가",
                        "중요도 변경",
                        "보관",
                        "삭제",
                        "보관 해제",
                        "비교",
                        "묶음 내보내기",
                        "중복 검사",
                    ] {
                        ui.selectable_value(&mut op, s.into(), s);
                    }
                });
            ui.add(crate::theme::field(&mut a.library.bulk_value));
            if ui.button("대상 확인 및 실행").clicked() {
                flush(a, "일괄 작업 전 저장");
                let ids = a.library.checked.iter().cloned().collect::<Vec<_>>();
                let value = a.library.bulk_value.trim().to_owned();
                let name = op.clone();
                match op.as_str() {
                    "삭제" => {
                        if !ids.is_empty() {
                            let title = format!("선택한 리포트 {}건", ids.len());
                            delete_reports(a, ids, title);
                        }
                    }
                    "비교" => {
                        if ids.len() < 2 {
                            a.library.message = "리포트를 두 개 이상 선택하세요.".into()
                        } else {
                            job(
                                a,
                                move |db| {
                                    ids.iter()
                                        .map(|id| load(&db.conn, id))
                                        .collect::<Result<Vec<_>>>()
                                },
                                |a, v| {
                                    let mut ids =
                                        v.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
                                    ids.sort();
                                    let key = format!("comparison:{}", ids.join(","));
                                    a.library.cmp = v;
                                    a.library.compare = true;
                                    a.library.compare_note.clear();
                                    job(
                                        a,
                                        move |db| db.setting(&key),
                                        |a, v| a.library.compare_note = v.unwrap_or_default(),
                                    );
                                },
                            );
                        }
                    }
                    "묶음 내보내기" => {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            let pattern = a.prefs.library.export_name.clone();
                            job(
                                a,
                                move |db| export(db, &ids, &dir, &pattern),
                                |a, _| a.library.message = "리포트 묶음 내보내기 완료".into(),
                            );
                        }
                    }
                    "중복 검사" => job(
                        a,
                        move |db| {
                            let mut seen = BTreeSet::new();
                            let mut n = 0;
                            for id in ids {
                                if let Some(h) = load(&db.conn, &id)?.hash {
                                    if !seen.insert(h) {
                                        n += 1
                                    }
                                }
                            }
                            Ok(n)
                        },
                        |a, n| a.library.message = format!("동일 PDF를 공유하는 추가 리포트 {n}건"),
                    ),
                    _ => job(
                        a,
                        move |db| bulk(db, &ids, &name, &value),
                        |a, _| {
                            refresh(a);
                            catalog(a);
                            let id = a.prefs.library.selected.clone();
                            if !id.is_empty() {
                                open(a, id, None)
                            }
                        },
                    ),
                }
                done = true;
            }
        });
    if !done && visible {
        a.library.batch = Some(op)
    }
}
fn compare(a: &mut Atlas, ctx: &egui::Context) {
    if !a.library.compare {
        return;
    }
    let mut visible = true;
    egui::Window::new("리포트 비교")
        .open(&mut visible)
        .default_size([850., 570.])
        .vscroll(true)
        .hscroll(true)
        .show(ctx, |ui| {
            egui::Grid::new("compare-reports")
                .striped(true)
                .show(ui, |ui| {
                    for &(k, n) in FIELDS {
                        if a.library.cmp.iter().all(|r| r.get(k).is_empty()) {
                            continue;
                        }
                        ui.strong(n);
                        for r in &a.library.cmp {
                            ui.add_sized([220., 20.], egui::Label::new(r.get(k)).wrap());
                        }
                        ui.end_row();
                    }
                });
            let mut reports = a.library.cmp.clone();
            reports.sort_by_key(|r| r.get("published_date"));
            for pair in reports.windows(2) {
                ui.collapsing(
                    format!("변경점 · {} → {}", pair[0].title(), pair[1].title()),
                    |ui| {
                        for k in [
                            "key_arguments",
                            "assumptions",
                            "risks",
                            "investment_opinion",
                            "withdrawal",
                        ] {
                            let before =
                                list(&pair[0].meta, k).into_iter().collect::<BTreeSet<_>>();
                            let after = list(&pair[1].meta, k).into_iter().collect::<BTreeSet<_>>();
                            for add in after.difference(&before) {
                                ui.label(format!("+ {} · {add}", field_name(k)));
                            }
                            for removed in before.difference(&after) {
                                ui.label(format!("− {} · {removed}", field_name(k)));
                            }
                        }
                    },
                );
            }
            let mut target = BTreeMap::<String, Vec<(String, f64)>>::new();
            for r in &reports {
                let c = r.get("currency");
                if !c.is_empty() {
                    if let Some(n) = r.meta.get("target_price").and_then(Value::as_f64) {
                        target.entry(c).or_default().push((r.id.clone(), n));
                    }
                }
            }
            for (c, points) in target {
                ui.label(format!("목표주가 · {c}"));
                chart(a, ui, &points);
            }
            ui.label("내 비교 노트 · 외부 분석 붙여넣기");
            ui.add(crate::theme::area(&mut a.library.compare_note));
            if ui.button("비교 노트를 선택 리포트에 연결").clicked()
                && !a.library.compare_note.trim().is_empty()
            {
                let note = a.library.compare_note.clone();
                let mut ids = a
                    .library
                    .cmp
                    .iter()
                    .map(|r| r.id.clone())
                    .collect::<Vec<_>>();
                ids.sort();
                job(
                    a,
                    move |db| {
                        let key = format!("comparison:{}", ids.join(","));
                        db.set_setting(&key, &note)
                    },
                    |a, _| a.library.message = "비교 노트 저장됨".into(),
                );
            }
        });
    a.library.compare = visible;
}
fn prompts(a: &mut Atlas, ctx: &egui::Context) {
    if !a.library.prompt {
        return;
    }
    let mut visible = true;
    egui::Window::new("외부 AI 분석 요청 템플릿")
        .open(&mut visible)
        .show(ctx, |ui| {
            let p = &mut a.prefs.library;
            egui::ComboBox::from_id_salt("template-kind")
                .selected_text(&p.prompt_name)
                .show_ui(ui, |ui| {
                    for k in p.prompts.keys() {
                        ui.selectable_value(&mut p.prompt_name, k.clone(), k);
                    }
                });
            if let Some(s) = p.prompts.get_mut(&p.prompt_name) {
                ui.add(crate::theme::area(s).desired_rows(14).desired_width(540.));
            }
            crate::theme::check(ui, &mut p.prompt_json, "구조화된 JSON 스키마 포함");
            ui.horizontal(|ui| {
                ui.add(crate::theme::field(&mut a.library.new_prompt));
                if ui.button("템플릿 추가").clicked() && !a.library.new_prompt.trim().is_empty()
                {
                    p.prompt_name = a.library.new_prompt.trim().into();
                    p.prompts.entry(p.prompt_name.clone()).or_default();
                }
            });
            if ui.button("선택한 프롬프트 복사").clicked() {
                let p = &a.prefs.library;
                let mut s = p.prompts.get(&p.prompt_name).cloned().unwrap_or_default();
                s.push_str(if p.prompt_json {
                    include_str!("../../docs/research/schema.json")
                } else {
                    "\nMarkdown으로 작성하세요."
                });
                ctx.copy_text(s);
                a.persist();
            }
        });
    a.library.prompt = visible;
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Profile {
    country: String,
    coverage: String,
    rating: String,
    note: String,
    favorite: bool,
}
fn manage(a: &mut Atlas, ctx: &egui::Context) {
    if !a.library.manage {
        return;
    }
    let mut visible = true;
    egui::Window::new("분류 및 연구 프로필").open(&mut visible).vscroll(true).default_size([585.,490.]).show(ctx,|ui|{
 let old_kind=a.library.profile_kind.clone();
 egui::ComboBox::from_id_salt("entity-kind").selected_text(field_name(&old_kind)).show_ui(ui,|ui|{
 for k in ["analysts","institution","industries","topics","tags","collections"]{ui.selectable_value(&mut a.library.profile_kind,k.to_string(),field_name(k));}
 });
 if a.library.profile_kind!=old_kind{a.library.profile_id.clear();a.library.entity_name.clear();a.library.profile=Default::default();a.library.profile_rows.clear();}
 let mut choice=None;
 egui::ScrollArea::vertical().id_salt("profile-index").max_height(170.).show(ui,|ui|{
 for(id,name,scope,profile)in a.library.entities.get(&a.library.profile_kind).into_iter().flatten(){
 if ui.selectable_label(a.library.profile_id==*id,format!("{name}   {scope}")).clicked(){choice=Some((id.clone(),name.clone(),profile.clone()));}
 }
 });
 if let Some((id,name,text))=choice{a.library.profile_id=id.clone();a.library.entity_name=name;a.library.profile=serde_json::from_str(&text).unwrap_or_else(|_|Profile{note:text,..Default::default()});a.library.profile_rows.clear();a.library.affiliations.clear();
 let filter=Filter{entity:id.clone(),..Default::default()};job(a,move|db|Ok((listing(db,&filter)?,strings(&db.conn,"SELECT institution||'  '||since FROM research_affiliations WHERE analyst=? ORDER BY since",&id)?)),|a,(rows,history)|{a.library.profile_rows=rows;a.library.affiliations=history;});}
 ui.separator();
 ui.label("이름 · 산업 계층은 / 로 구분");ui.add(crate::theme::field(&mut a.library.entity_name));
 if matches!(a.library.profile_kind.as_str(),"institution"|"analysts"){
 let p=&mut a.library.profile;
 for(l,s)in [("국가",&mut p.country),("담당 산업·기업",&mut p.coverage),("사용자 평가",&mut p.rating)]{ui.horizontal(|ui|{ui.label(l);ui.add(crate::theme::field(s));});}
 crate::theme::check(ui, &mut p.favorite,"프로필 즐겨찾기");ui.label("개인 메모");ui.add(crate::theme::area(&mut p.note));
 }
 ui.horizontal_wrapped(|ui|{
 if ui.button("새 항목").clicked(){a.library.profile_id.clear();a.library.entity_name.clear();a.library.profile=Default::default();a.library.profile_rows.clear();a.library.affiliations.clear();}
 if ui.button("저장 · 같은 이름으로 병합").clicked()&&!a.library.entity_name.trim().is_empty(){
 let(k,id,n,p)=(a.library.profile_kind.clone(),a.library.profile_id.clone(),a.library.entity_name.trim().to_string(),a.library.profile.clone());
 job(a,move|db|rename_entity(db,&id,&k,&n,&serde_json::to_string(&p)?),|a,_|{catalog(a);refresh(a);a.library.message="분류 및 프로필 저장됨".into();});}
 if !a.library.profile_id.is_empty()&&ui.button("연결 리포트 목록").clicked(){a.prefs.library.filter=Filter{entity:a.library.profile_id.clone(),..Default::default()};a.library.manage=false;}
 });
 if a.library.profile_kind=="analysts"&&!a.library.profile_id.is_empty(){ui.separator();ui.strong("소속 변경 이력");for s in &a.library.affiliations{ui.small(s);}
 ui.horizontal_wrapped(|ui|{ui.add(crate::theme::field(&mut a.library.affiliation).hint_text("새 소속 기관명").desired_width(130.));ui.add(crate::theme::field(&mut a.library.since).hint_text("YYYY-MM-DD").desired_width(110.));
 if ui.button("소속 추가").clicked(){let(id,org,date)=(a.library.profile_id.clone(),a.library.affiliation.trim().to_string(),a.library.since.clone());
 job(a,move|db|{anyhow::ensure!(!org.is_empty(),"소속 기관명이 필요합니다.");chrono::NaiveDate::parse_from_str(&date,"%Y-%m-%d")?;db.conn.execute("INSERT OR IGNORE INTO research_affiliations VALUES(?,?,?)",params![id,org,date])?;strings(&db.conn,"SELECT institution||'  '||since FROM research_affiliations WHERE analyst=? ORDER BY since",&id)},|a,v|a.library.affiliations=v);}});}
 if !a.library.profile_rows.is_empty(){ui.separator();ui.strong("발행 리포트와 전망 이력");let mut open_id=None;
 for r in &a.library.profile_rows{ui.horizontal_wrapped(|ui|{ui.weak(r.get("published_date"));if ui.link(r.get("title")).clicked(){open_id=Some(r.id.clone())}ui.small([r.get("institution"),r.get("analysts"),r.get("investment_opinion"),r.get("target_price"),r.get("estimate_direction")].into_iter().filter(|v|!v.is_empty()).collect::<Vec<_>>().join(" · "));});}
 if let Some(id)=open_id{open(a,id,None);a.library.manage=false;}
 }
 });
    a.library.manage &= visible;
}
pub fn from_attachment(a: &mut Atlas, file: &crate::domain::Attachment) {
    if crate::database::validate_id(&file.stored_name).is_ok() {
        a.library.queue.push_back((
            a.root.join("attachments").join(&file.stored_name),
            None,
            false,
            Some(file.name.clone()),
        ));
        a.navigate(Page::Library);
    }
}

pub(crate) fn palette_search(a: &mut Atlas) {
    a.library.palette_hits.clear();
    let query = a.palette_query.trim().to_owned();
    if query.is_empty() {
        return;
    }
    let gen = a.desk.generation;
    job(
        a,
        move |db| {
            Ok(listing(
                db,
                &Filter {
                    query,
                    ..Default::default()
                },
            )?
            .into_iter()
            .take(16)
            .collect::<Vec<_>>())
        },
        move |a, v| {
            if a.desk.generation == gen {
                a.library.palette_hits = v
            }
        },
    );
}

fn sections_of(body: &str) -> Vec<(&str, &str)> {
    let mut out = vec![];
    let mut heading = "";
    let mut start = 0;
    let mut offset = 0;
    let mut code = false;
    for line in body.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            code = !code;
        } else if !code && t.starts_with('#') && t.trim_start_matches('#').starts_with(' ') {
            if offset > start || !heading.is_empty() {
                out.push((heading, &body[start..offset]));
            }
            heading = t.trim_start_matches('#').trim();
            start = offset + line.len();
        }
        offset += line.len();
    }
    if start < body.len() || !heading.is_empty() {
        out.push((heading, &body[start..]));
    }
    out
}

fn table(a: &mut Atlas, ui: &mut egui::Ui) {
    let pdf_column = a.library.rows.iter().any(|row| row.has_pdf);
    let delete_left = if pdf_column { 116. } else { 28. };
    let leading_width = delete_left + 37.;
    if a.prefs.library.columns
        == [
            "published_date",
            "title",
            "institution",
            "target_price",
            "status",
        ]
    {
        a.prefs.library.columns.insert(2, "analysts".into());
    }
    let columns = a.prefs.library.columns.clone();
    let widths = columns
        .iter()
        .map(|k| *a.prefs.library.widths.get(k).unwrap_or(&110.))
        .collect::<Vec<_>>();
    let height = 28.;
    let pinned = a.prefs.library.frozen.min(columns.len());
    let fixed = leading_width + widths[..pinned].iter().sum::<f32>();
    let total = leading_width + widths.iter().sum::<f32>();
    let scroll = egui::ScrollArea::both()
        .id_salt("research-table")
        .auto_shrink([false, false])
        .vertical_scroll_offset(a.prefs.library.list_scroll)
        .show_viewport(ui, |ui, v| {
            let origin = ui.min_rect().min;
            let n = a.library.rows.len();
            ui.set_min_size(egui::vec2(total, height * (n + 1) as f32));
            let x = origin.x + v.left();
            let y = origin.y + v.top();
            let clip = ui.clip_rect();
            let start = (v.top() / height).floor().max(0.) as usize;
            let end = ((v.bottom() / height).ceil() as usize).min(n);
            for i in start..end {
                let top = origin.y + height * (i + 1) as f32;
                let r = &a.library.rows[i];
                let id = r.id.clone();
                let selected = a.prefs.library.selected == id;
                let bg = if selected {
                    ui.visuals().selection.bg_fill
                } else if i % 2 == 0 {
                    ui.visuals().faint_bg_color
                } else {
                    ui.visuals().panel_fill
                };
                let row_rect =
                    egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(v.width(), height));
                ui.painter().rect_filled(row_rect, 0., bg);
                let mut left = leading_width;
                for (j, k) in columns.iter().enumerate() {
                    let w = widths[j];
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(
                            if j < pinned {
                                x + left
                            } else {
                                origin.x + left
                            },
                            top,
                        ),
                        egui::vec2(w, height),
                    );
                    let c = if j < pinned {
                        clip.intersect(cell)
                    } else {
                        clip.intersect(cell).intersect(egui::Rect::from_min_max(
                            egui::pos2(x + fixed, y + height),
                            clip.max,
                        ))
                    };
                    if c.is_positive() {
                        let value = if k == "target_change" {
                            target_change(&r.meta)
                                .map(|v| format!("{v:+.1}%"))
                                .unwrap_or_default()
                        } else if k == "institution" {
                            r.source()
                        } else {
                            r.get(k)
                        };
                        let value = if matches!(
                            k.as_str(),
                            "published_date" | "analysts" | "institution"
                        ) {
                            crate::writing::report_list::display(&value)
                        } else {
                            &value
                        };
                        ui.painter().with_clip_rect(c).text(
                            cell.left_center() + egui::vec2(4., 0.),
                            egui::Align2::LEFT_CENTER,
                            value,
                            egui::FontId::proportional(13.),
                            ui.visuals().text_color(),
                        );
                    }
                    left += w;
                }
                let cell = egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(26., height));
                let has_pdf = r.has_pdf;
                let title = r.get("title");
                let mut on = a.library.checked.contains(&id);
                if ui
                    .put(cell, crate::theme::Check::new(&mut on, ""))
                    .changed()
                {
                    if ui.input(|i| i.modifiers.shift) {
                        for n in i.min(a.library.anchor)
                            ..=i.max(a.library.anchor).min(a.library.rows.len() - 1)
                        {
                            a.library.checked.insert(a.library.rows[n].id.clone());
                        }
                    } else if on {
                        a.library.checked.insert(id.clone());
                    } else {
                        a.library.checked.remove(&id);
                    }
                    a.library.anchor = i;
                }
                let pdf_clicked = has_pdf
                    && top >= y + height
                    && ui
                        .push_id(("table-pdf", &id), |ui| {
                            ui.put(
                                egui::Rect::from_min_size(
                                    egui::pos2(x + 30., top + 2.),
                                    egui::vec2(80., height - 4.),
                                ),
                                egui::Button::new("PDF 열기")
                                    .small()
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            )
                            .clicked()
                        })
                        .inner;
                let mut hit = row_rect;
                hit.min.x += leading_width;
                hit.min.y = hit.min.y.max(y + height);
                let delete = top >= y + height
                    && ui
                        .push_id(("table-delete", &id), |ui| {
                            crate::deletion::icon_at(
                                ui,
                                egui::Rect::from_min_size(
                                    egui::pos2(x + delete_left, top + 2.),
                                    egui::vec2(29., height - 4.),
                                ),
                                a.t("리포트 삭제", "Delete report"),
                            )
                            .clicked()
                        })
                        .inner;
                if delete {
                    delete_reports(a, vec![id], title);
                } else if pdf_clicked {
                    open_pdf(a, id);
                } else if hit.is_positive()
                    && ui
                        .interact(hit, ui.id().with(("report-table", i)), egui::Sense::click())
                        .clicked()
                {
                    open(a, id, None)
                }
            }
            let mut left = leading_width;
            let header = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(v.width(), height));
            ui.painter()
                .rect_filled(header, 0., ui.visuals().window_fill);
            for (j, k) in columns.iter().enumerate() {
                let rect = egui::Rect::from_min_size(
                    egui::pos2(
                        if j < pinned {
                            x + left
                        } else {
                            origin.x + left
                        },
                        y,
                    ),
                    egui::vec2(widths[j], height),
                );
                let c = if j < pinned {
                    clip.intersect(rect)
                } else {
                    clip.intersect(rect)
                        .intersect(egui::Rect::from_min_max(egui::pos2(x + fixed, y), clip.max))
                };
                if c.is_positive() {
                    ui.painter().with_clip_rect(c).text(
                        rect.left_center() + egui::vec2(4., 0.),
                        egui::Align2::LEFT_CENTER,
                        match k.as_str() {
                            "published_date" => "날짜",
                            "analysts" => "작성자",
                            "institution" => "출처",
                            _ => field_name(k),
                        },
                        egui::FontId::proportional(13.),
                        ui.visuals().strong_text_color(),
                    );
                    if ui
                        .interact(c, ui.id().with(("table-column", k)), egui::Sense::click())
                        .clicked()
                    {
                        if a.prefs.library.sort == *k {
                            a.prefs.library.desc = !a.prefs.library.desc
                        } else {
                            a.prefs.library.sort = k.clone()
                        }
                        sort_rows(a)
                    }
                }
                left += widths[j];
            }
        });
    a.prefs.library.list_scroll = scroll.state.offset.y;
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use eframe::App;

    #[test]
    fn browser_markdown_saves_through_the_active_report_and_creates_history() {
        use std::io::{Read, Write};
        use std::net::TcpStream;

        let temp = tempfile::tempdir().unwrap();
        let mut db = Database::open(temp.path()).unwrap();
        let mut report = Report::new();
        report.personal = "개인 노트".into();
        save(&mut db, &report, "초기").unwrap();
        report = load(&db.conn, &report.id).unwrap();
        let id = report.id.clone();
        let mut app = Atlas::new(
            &eframe::CreationContext::_new_kittest(egui::Context::default()),
            db,
        );
        let session = rich_report::start(
            id.clone(),
            rich_report::ReportSource {
                title: report.title(),
                byline: [
                    report.get("published_date"),
                    report.get("analysts"),
                    report.get("institution"),
                ],
                text: report.analysis.clone(),
                dark: false,
                summary: String::new(),
                scroll: 0,
            },
            vec![],
            || {},
        )
        .unwrap();
        let url = session.url("edit");
        app.library.report = Some(report);
        app.library.rich_report = Some(session);
        let text = "# 손익 분석\r\n\r\n\x60\x60\x60echarts\r\n{\"series\": {\"type\":\"bar\", \"data\":[3,4]}}\r\n\x60\x60\x60\r\n";
        assert!(rich_report::contains_extensions(text));
        let send = std::thread::spawn(move || {
            let (authority, path) = url
                .strip_prefix("http://")
                .unwrap()
                .split_once('/')
                .unwrap();
            let prefix = path.split('?').next().unwrap();
            let mut stream = TcpStream::connect(authority).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let body = json!({"revision": 0, "text": text}).to_string();
            write!(stream, "POST /{prefix}state HTTP/1.1\r\nHost: {authority}\r\nOrigin: http://{authority}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        });
        let start = Instant::now();
        while !send.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(10));
            receive_rich_edit(&mut app);
            app.poll();
            std::thread::sleep(Duration::from_millis(3));
        }
        let response = send.join().unwrap();
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        let db = Database::open(temp.path()).unwrap();
        let saved = load(&db.conn, &id).unwrap();
        assert_eq!(saved.analysis, text);
        assert_eq!(saved.personal, "개인 노트");
        let version = analysis_versions(&db.conn, &id).unwrap().remove(0);
        assert_eq!(version.2, "대화형 리포트 자동 저장");
        assert_eq!(old(&db.conn, &id, version.0).unwrap().analysis, text);
        app.on_exit(None);
    }

    #[test]
    fn interrupted_analysis_edit_recovers() {
        const MARKER: &str = "ATLAS_RESEARCH_RECOVERY_FIXTURE";
        if let Ok(dir) = std::env::var(MARKER) {
            let root = Path::new(&dir);
            let mut db = Database::open(root).unwrap();
            let r = Report::new();
            save(&mut db, &r, "초기").unwrap();
            let mut app = Atlas::new(
                &eframe::CreationContext::_new_kittest(egui::Context::default()),
                db,
            );
            let mut draft = r;
            draft.revision = 1;
            draft.analysis = "종료 직전의 한국어 분석".into();
            app.library.report = Some(draft);
            mark(&mut app);
            std::fs::write(root.join("ready"), "1").unwrap();
            loop {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "library::view::recovery_tests::interrupted_analysis_edit_recovers",
                "--nocapture",
            ])
            .env(MARKER, temp.path())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !temp.path().join("ready").exists() {
            assert!(start.elapsed() < Duration::from_secs(12));
            std::thread::sleep(Duration::from_millis(20));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        let ctx = egui::Context::default();
        let mut a = Atlas::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Database::open(temp.path()).unwrap(),
        );
        a.navigate(Page::Library);
        let _ = ctx.run(Default::default(), |ctx| tick(&mut a, ctx));
        let r = a.library.drafts.pop().unwrap();
        assert_eq!(r.analysis, "종료 직전의 한국어 분석");
        let id = r.id.clone();
        a.library.report = Some(r);
        mark(&mut a);
        flush(&mut a, "복구");
        while a.pending != 0 {
            a.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        a.on_exit(None);
        let db = Database::open(temp.path()).unwrap();
        assert_eq!(
            load(&db.conn, &id).unwrap().analysis,
            "종료 직전의 한국어 분석"
        );
    }
}

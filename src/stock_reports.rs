//! 종목 화면의 리포트 탭: 리포트 PDF를 올리고, 그 PDF를 AI로 분석한 Markdown을 붙여 넣어 함께
//! 관리한다. 저장은 기존 리포트 저장소(`research_reports`, PDF 원본은 `attachments/<sha256>`)를
//! 그대로 쓰므로 버전, 휴지통, 백업, 검색이 이전과 같다. 리서치 라이브러리 화면으로 이동하지
//! 않고 이 탭 안에서 끝난다.

use crate::{
    app::{Atlas, Page},
    library::{
        store::{self, Imported, Report},
        view::job,
    },
    md_board::{button, heading_title, normalize, primary, read_markdown},
    page_kit, theme,
};
use eframe::egui::{self, vec2, Align, Layout, RichText, Sense};
use serde_json::json;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

const WIDE: f32 = 820.;
const LIST_WIDTH: f32 = 300.;
/// Company tab that shows this view.
pub(crate) const TAB: usize = 7;
const DEFAULT_PROMPT: &str = include_str!("../docs/research/prompts/company.md");

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub id: String,
    pub title: String,
    pub date: String,
    pub institution: String,
    pub pdf: bool,
    pub analysed: bool,
    /// Attachment hash of the PDF, so the list can open it directly.
    pub hash: Option<String>,
}

#[derive(Default)]
pub(crate) struct State {
    stock: Option<String>,
    items: Vec<Item>,
    loading: bool,
    request: u64,
    selected: Option<String>,
    report: Option<Report>,
    report_request: u64,
    draft: Option<Draft>,
    info: Option<Info>,
    queue: VecDeque<Upload>,
    preparing: Option<(String, Receiver<Prepared>)>,
    importing: Option<String>,
    error: Option<String>,
    note: Option<String>,
    note_shown: Option<(String, std::time::Instant)>,
    stale: bool,
    wide: bool,
    hide_preview: bool,
    /// Filter typed above the report list.
    query: String,
    /// Report whose analysis opens in the full-screen reader once loaded.
    read_when_loaded: Option<String>,
    /// Ctrl+V on the tab (outside a text field) starts or fills an analysis.
    paste: crate::writing::clipboard::PasteShortcut,
}

struct Upload {
    stock: String,
    path: PathBuf,
    attach: Option<String>,
}

/// A PDF read and indexed off the UI thread, with the upload it came from.
type Prepared = (Upload, Result<store::Prepared, String>);

/// Unsaved analysis Markdown. `report` is `None` for a new report that has
/// no PDF yet.
#[derive(Clone)]
struct Draft {
    report: Option<String>,
    text: String,
    original: String,
    focus: bool,
    saving: bool,
}

impl Draft {
    fn dirty(&self) -> bool {
        self.text != self.original
    }

    fn absorb(&mut self, text: &str) {
        let text = normalize(text);
        if text.trim().is_empty() {
            return;
        }
        if self.text.trim().is_empty() {
            self.text = text;
        } else {
            self.text = format!("{}\n\n{}", self.text.trim_end(), text);
        }
        self.focus = true;
    }
}

/// Report details being edited.
#[derive(Clone)]
struct Info {
    title: String,
    date: String,
    institution: String,
    saving: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Attach,
    New,
    Select(String),
    Back,
    Edit,
    /// Text pasted or dropped onto the tab: extends the open draft, fills the
    /// selected report's empty analysis, or starts a new report.
    Absorb(String),
    File,
    Save,
    Cancel,
    OpenPdf,
    CopyPrompt,
    CopyMarkdown,
    EditInfo,
    SaveInfo,
    CancelInfo,
    Delete,
    Read,
    ReadItem(String),
    OpenItemPdf(String),
    DeleteItem(String, String),
    TogglePreview,
    DismissError,
    DismissNote,
}

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

/// True while the company reports tab is on screen, so dropped PDFs land
/// here instead of the report archive.
pub(crate) fn takes_drops(a: &Atlas) -> bool {
    matches!(a.prefs.page, Page::Stocks(_))
        && a.active_stock.is_some()
        && a.editor.is_none()
        && a.desk.tab == TAB
}

/// Clears old messages when a company page opens.
pub(crate) fn enter(a: &mut Atlas) {
    a.stock_reports.note = None;
    a.stock_reports.error = None;
}

/// Opens one report of `stock` on the reports tab.
pub(crate) fn select(a: &mut Atlas, stock: &str, id: String) {
    let s = &mut a.stock_reports;
    if s.stock.as_deref() != Some(stock) {
        let hide_preview = s.hide_preview;
        let queue = std::mem::take(&mut s.queue);
        let preparing = s.preparing.take();
        let importing = s.importing.take();
        *s = State {
            stock: Some(stock.to_owned()),
            hide_preview,
            queue,
            preparing,
            importing,
            stale: true,
            ..State::default()
        };
    }
    if s.draft.as_ref().is_some_and(Draft::dirty) {
        return;
    }
    s.draft = None;
    s.info = None;
    open_report(a, id, false);
}

/// Reads the company's report list again, after a report was stored
/// elsewhere.
pub(crate) fn reload(a: &mut Atlas) {
    a.stock_reports.stale = true;
}

/// Called after reports were moved to or restored from the trash.
pub(crate) fn changed(a: &mut Atlas, ids: &[String]) {
    crate::broker_reports_save::changed(a);
    let s = &mut a.stock_reports;
    if s.selected.as_ref().is_some_and(|id| ids.contains(id)) {
        s.selected = None;
        s.report = None;
        s.draft = None;
        s.info = None;
    }
    s.stale = true;
}

/// Moves queued PDFs through preparation (off the UI thread) and import.
pub(crate) fn tick(a: &mut Atlas, ctx: &egui::Context) {
    let s = &mut a.stock_reports;
    if let Some((_, receiver)) = &s.preparing {
        match receiver.try_recv() {
            Ok((upload, result)) => {
                s.preparing = None;
                finish(a, upload, result);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                s.preparing = None;
                s.error = Some("PDF 준비 작업이 중단되었습니다.".into());
            }
        }
        return;
    }
    if s.importing.is_some() {
        return;
    }
    let Some(upload) = s.queue.pop_front() else {
        return;
    };
    let name = file_name(&upload.path);
    let (sender, receiver) = mpsc::channel();
    let repaint = ctx.clone();
    std::thread::spawn(move || {
        let result = store::Prepared::open(&upload.path).map_err(|e| e.to_string());
        let _ = sender.send((upload, result));
        repaint.request_repaint();
    });
    s.preparing = Some((name, receiver));
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn finish(a: &mut Atlas, upload: Upload, result: Result<store::Prepared, String>) {
    let name = file_name(&upload.path);
    let file = match result {
        Ok(file) => file,
        Err(error) => {
            a.stock_reports.error = Some(format!("{name} · {error}"));
            return;
        }
    };
    a.stock_reports.importing = Some(name.clone());
    let Upload { stock, attach, .. } = upload;
    job(
        a,
        move |db| {
            Ok((|| -> anyhow::Result<(String, bool)> {
                let (id, duplicate) = match store::import(db, file, attach.as_deref(), false)? {
                    Imported::Created(id) => (id, false),
                    Imported::Duplicate(id) => (id, true),
                };
                let mut r = store::load(&db.conn, &id)?;
                let mut changed = false;
                if !r.stocks.contains(&stock) {
                    r.stocks.push(stock.clone());
                    changed = true;
                }
                if matches!(r.get("report_type").as_str(), "" | "미분류") {
                    r.meta.insert("report_type".into(), json!("종목"));
                    changed = true;
                }
                if r.deleted {
                    r.deleted = false;
                    changed = true;
                }
                if changed {
                    store::save(db, &r, "종목 리포트 연결")?;
                }
                Ok((id, duplicate))
            })()
            .map_err(|e| e.to_string()))
        },
        move |a, result| {
            let en = a.prefs.english;
            let s = &mut a.stock_reports;
            s.importing = None;
            match result {
                Ok((id, duplicate)) => {
                    s.note = Some(if duplicate {
                        format!(
                            "{name} · {}",
                            t(
                                en,
                                "이미 등록된 PDF라 기존 리포트를 이 종목에 연결했습니다.",
                                "Already stored; linked the existing report to this company.",
                            )
                        )
                    } else {
                        format!("{name} · {}", t(en, "등록했습니다.", "Added."))
                    });
                    s.stale = true;
                    if s.queue.is_empty() && s.draft.as_ref().is_none_or(|d| !d.dirty()) {
                        s.draft = None;
                        s.info = None;
                        open_report(a, id, true);
                    } else if s.selected.as_deref() == Some(id.as_str()) {
                        open_report(a, id, true);
                    }
                }
                Err(error) => s.error = Some(format!("{name} · {error}")),
            }
        },
    );
}

fn load(a: &mut Atlas) {
    let s = &mut a.stock_reports;
    let Some(stock) = s.stock.clone() else {
        return;
    };
    s.request += 1;
    let request = s.request;
    s.loading = true;
    job(
        a,
        move |db| Ok(list(&db.conn, &stock).map_err(|e| e.to_string())),
        move |a, result| {
            let s = &mut a.stock_reports;
            if s.request != request {
                return;
            }
            s.loading = false;
            match result {
                Ok(items) => {
                    s.items = items;
                    let first = (s.wide && s.selected.is_none() && s.draft.is_none())
                        .then(|| s.items.first().map(|item| item.id.clone()))
                        .flatten();
                    if let Some(id) = first {
                        open_report(a, id, false);
                    }
                }
                Err(error) => s.error = Some(error),
            }
        },
    );
}

/// Reports linked to `stock`, newest publication first.
pub(crate) fn list(conn: &rusqlite::Connection, stock: &str) -> anyhow::Result<Vec<Item>> {
    let mut statement = conn.prepare(
        "SELECT r.id, r.hash, r.meta, length(trim(r.analysis))>0
         FROM research_reports r JOIN research_companies c ON c.report=r.id
         WHERE c.stock=?1 AND r.deleted=0
         ORDER BY coalesce(json_extract(r.meta,'$.published_date'),'') DESC, r.updated DESC, r.id
         LIMIT 500",
    )?;
    let rows = statement.query_map([stock], |row| {
        let meta: String = row.get(2)?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            meta,
            row.get::<_, bool>(3)?,
        ))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (id, hash, meta, analysed) = row?;
        let meta: serde_json::Value = serde_json::from_str(&meta).unwrap_or_default();
        let text = |key: &str| {
            meta.get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_owned()
        };
        items.push(Item {
            id,
            title: text("title"),
            date: text("published_date"),
            institution: text("institution"),
            pdf: hash.is_some(),
            analysed,
            hash,
        });
    }
    Ok(items)
}

fn open_report(a: &mut Atlas, id: String, force: bool) {
    let s = &mut a.stock_reports;
    s.selected = Some(id.clone());
    if !force && s.report.as_ref().is_some_and(|r| r.id == id) {
        return;
    }
    if s.report.as_ref().is_some_and(|r| r.id != id) {
        s.report = None;
        s.info = None;
    }
    s.report_request += 1;
    let request = s.report_request;
    job(
        a,
        move |db| Ok(store::load(&db.conn, &id).map_err(|e| e.to_string())),
        move |a, result| {
            let s = &mut a.stock_reports;
            if s.report_request != request {
                return;
            }
            match result {
                Ok(report) if !report.deleted => s.report = Some(report),
                Ok(_) => {
                    s.selected = None;
                    s.report = None;
                }
                Err(error) => {
                    s.selected = None;
                    s.error = Some(error);
                }
            }
        },
    );
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui, stock: &crate::domain::Stock) {
    let s = &mut a.stock_reports;
    if s.stock.as_deref() != Some(stock.id.as_str()) {
        let keep_preview = s.hide_preview;
        let queue = std::mem::take(&mut s.queue);
        let preparing = s.preparing.take();
        let importing = s.importing.take();
        *s = State {
            stock: Some(stock.id.clone()),
            hide_preview: keep_preview,
            queue,
            preparing,
            importing,
            stale: true,
            ..State::default()
        };
    }
    let en = a.prefs.english;
    let dropped = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect::<Vec<_>>()
    });
    let mut acts = Vec::new();
    let mut state = std::mem::take(&mut a.stock_reports);
    for path in dropped {
        if crate::library::view::is_pdf(&path) {
            state.queue.push_back(Upload {
                stock: stock.id.clone(),
                path,
                attach: None,
            });
        } else if crate::md_board::is_markdown(&path) {
            match read_markdown(&path) {
                Ok(text) => acts.push(Act::Absorb(text)),
                Err(error) => state.error = Some(error),
            }
        }
    }
    if state.info.is_none() {
        if let Some(text) = crate::writing::clipboard::page_paste(a, ui.ctx(), &mut state.paste) {
            acts.push(Act::Absorb(text));
        }
    }
    draw(
        &mut state,
        ui,
        &mut a.markdown_cache,
        page_kit::Reading::of(&a.prefs.layout),
        en,
        &mut acts,
    );
    let reload = std::mem::take(&mut state.stale);
    a.stock_reports = state;
    if reload {
        load(a);
    }
    for act in acts {
        apply(a, ui.ctx(), stock, act);
    }
    let s = &mut a.stock_reports;
    if let Some(id) = s.read_when_loaded.clone() {
        if s.selected.as_deref() != Some(id.as_str()) {
            s.read_when_loaded = None;
        } else if s.report.as_ref().is_some_and(|r| r.id == id) {
            s.read_when_loaded = None;
            read(a, ui.ctx());
        }
    }
}

fn apply(a: &mut Atlas, ctx: &egui::Context, stock: &crate::domain::Stock, act: Act) {
    let en = a.prefs.english;
    let s = &mut a.stock_reports;
    let leaves = matches!(
        act,
        Act::Select(_) | Act::Back | Act::New | Act::Cancel | Act::ReadItem(_)
    );
    if leaves && s.draft.as_ref().is_some_and(Draft::dirty) && act != Act::Cancel {
        s.error = Some(
            t(
                en,
                "저장하지 않은 분석 Markdown이 있습니다. 저장하거나 취소한 뒤 이동하세요.",
                "The analysis has unsaved changes. Save or cancel first.",
            )
            .into(),
        );
        return;
    }
    match act {
        Act::Attach => {
            let attach = s.report.as_ref().map(|r| r.id.clone());
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .pick_file()
            {
                s.queue.push_back(Upload {
                    stock: stock.id.clone(),
                    path,
                    attach,
                });
            }
        }
        Act::New => {
            s.selected = None;
            s.report = None;
            s.info = None;
            s.draft = Some(Draft {
                report: None,
                text: String::new(),
                original: String::new(),
                focus: true,
                saving: false,
            });
        }
        Act::Select(id) => {
            s.draft = None;
            open_report(a, id, false);
        }
        Act::Back => {
            s.draft = None;
            s.info = None;
            s.selected = None;
            s.report = None;
        }
        Act::Edit => {
            if let Some(r) = &s.report {
                s.draft = Some(Draft {
                    report: Some(r.id.clone()),
                    text: r.analysis.clone(),
                    original: r.analysis.clone(),
                    focus: true,
                    saving: false,
                });
            }
        }
        Act::Absorb(text) => {
            if text.trim().is_empty() {
                s.error = Some(
                    t(
                        en,
                        "클립보드에 붙여 넣을 글이 없습니다.",
                        "The clipboard holds no text.",
                    )
                    .into(),
                );
            } else {
                // Paste lands in the empty spot on screen: the open draft, the
                // selected report's missing analysis, or else a new report.
                let fills_selected = s
                    .report
                    .as_ref()
                    .is_some_and(|r| r.analysis.trim().is_empty());
                if s.draft.is_none() && !fills_selected {
                    s.selected = None;
                    s.report = None;
                    s.info = None;
                }
                draft_for(s).absorb(&text);
            }
        }
        Act::File => {
            // A new report also takes broker PDFs; an existing one only its
            // analysis Markdown (its PDF has its own button).
            let new = s.draft.as_ref().is_some_and(|d| d.report.is_none());
            let files = if new {
                rfd::FileDialog::new()
                    .add_filter("PDF, Markdown", &["pdf", "md", "markdown", "txt"])
                    .pick_files()
                    .unwrap_or_default()
            } else {
                rfd::FileDialog::new()
                    .add_filter("Markdown", &["md", "markdown", "txt"])
                    .pick_file()
                    .into_iter()
                    .collect()
            };
            let mut queued = false;
            for path in files {
                if crate::library::view::is_pdf(&path) {
                    s.queue.push_back(Upload {
                        stock: stock.id.clone(),
                        path,
                        attach: None,
                    });
                    queued = true;
                } else {
                    match read_markdown(&path) {
                        Ok(text) => draft_for(s).absorb(&text),
                        Err(error) => s.error = Some(error),
                    }
                }
            }
            if queued && s.draft.as_ref().is_some_and(|d| d.text.trim().is_empty()) {
                s.draft = None;
            }
        }
        Act::Save => save(a, stock),
        Act::Cancel => s.draft = None,
        Act::OpenPdf => {
            if let Some(hash) = s.report.as_ref().and_then(|r| r.hash.clone()) {
                if let Err(error) = crate::library::reader::external(&a.root, &hash) {
                    a.stock_reports.error = Some(error.to_string());
                }
            }
        }
        Act::CopyPrompt => {
            let prompt = a
                .prefs
                .library
                .prompts
                .get("종목")
                .filter(|p| !p.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| DEFAULT_PROMPT.to_owned());
            ctx.copy_text(prompt);
            a.stock_reports.note = Some(
                t(
                    en,
                    "종목 리포트 분석 프롬프트를 복사했습니다. PDF와 함께 AI에 붙여 넣고, 받은 Markdown을 이 화면에 붙여 넣으세요.",
                    "Copied the company report prompt. Give it to your AI with the PDF, then paste the Markdown back here.",
                )
                .into(),
            );
        }
        Act::CopyMarkdown => {
            if let Some(r) = &s.report {
                ctx.copy_text(r.analysis.clone());
                s.note = Some(t(en, "Markdown을 복사했습니다.", "Copied the Markdown.").into());
            }
        }
        Act::EditInfo => {
            if let Some(r) = &s.report {
                s.info = Some(Info {
                    title: r.title(),
                    date: r.get("published_date"),
                    institution: r.get("institution"),
                    saving: false,
                });
            }
        }
        Act::SaveInfo => save_info(a),
        Act::CancelInfo => s.info = None,
        Act::Delete => {
            if let Some(r) = s.report.clone() {
                crate::deletion::ask(
                    a,
                    crate::deletion::Target::Stored(crate::deletion::Stored::ResearchReports(
                        vec![r.id.clone()],
                    )),
                    r.title(),
                    false,
                );
            }
        }
        Act::Read => read(a, ctx),
        Act::ReadItem(id) => {
            if s.report.as_ref().is_some_and(|r| r.id == id) {
                read(a, ctx);
            } else {
                s.draft = None;
                s.read_when_loaded = Some(id.clone());
                open_report(a, id, false);
            }
        }
        Act::OpenItemPdf(id) => {
            let hash = s
                .items
                .iter()
                .find(|item| item.id == id)
                .and_then(|item| item.hash.clone());
            if let Some(hash) = hash {
                if let Err(error) = crate::library::reader::external(&a.root, &hash) {
                    a.stock_reports.error = Some(error.to_string());
                }
            }
        }
        Act::DeleteItem(id, title) => {
            crate::deletion::ask(
                a,
                crate::deletion::Target::Stored(crate::deletion::Stored::ResearchReports(vec![id])),
                title,
                false,
            );
        }
        Act::TogglePreview => s.hide_preview = !s.hide_preview,
        Act::DismissError => s.error = None,
        Act::DismissNote => s.note = None,
    }
}

/// Opens the selected report's analysis in the full-screen reader.
fn read(a: &mut Atlas, ctx: &egui::Context) {
    let en = a.prefs.english;
    let s = &mut a.stock_reports;
    let Some(report) = s.report.as_ref() else {
        return;
    };
    if report.analysis.trim().is_empty() {
        s.error = Some(
            t(
                en,
                "아직 AI 분석이 없습니다. 분석 넣기로 먼저 분석을 넣으세요.",
                "No analysis yet. Paste one first.",
            )
            .into(),
        );
        return;
    }
    let opening = crate::md_reader::Opening {
        source: crate::md_reader::Source::Report(report.id.clone()),
        title: report.title(),
        byline: byline(report),
        overline: t(a.prefs.english, "리포트 · AI 분석", "Report · AI analysis").to_owned(),
        text: report.analysis.clone(),
        pdf: report.hash.clone(),
        images: Vec::new(),
    };
    crate::md_reader::open(a, ctx, opening);
}

/// Publication date, institution and analysts of a report, joined.
fn byline(report: &Report) -> String {
    [
        report.get("published_date"),
        report.get("institution"),
        report.get("analysts"),
    ]
    .into_iter()
    .filter(|v| !v.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// Starts editing the analysis of report `id` when it is the open one, for
/// the full-screen reader's Edit.
pub(crate) fn edit_analysis(a: &mut Atlas, id: &str) {
    let s = &mut a.stock_reports;
    let Some(report) = s.report.as_ref().filter(|r| r.id == id) else {
        return;
    };
    if s.draft.is_none() {
        s.info = None;
        s.draft = Some(Draft {
            report: Some(report.id.clone()),
            text: report.analysis.clone(),
            original: report.analysis.clone(),
            focus: true,
            saving: false,
        });
    }
}

/// The open analysis draft, or a new one for the selected report (or a new
/// Markdown-only report when nothing is selected).
fn draft_for(s: &mut State) -> &mut Draft {
    if s.draft.is_none() {
        let (report, text) = match &s.report {
            Some(r) => (Some(r.id.clone()), r.analysis.clone()),
            None => (None, String::new()),
        };
        s.draft = Some(Draft {
            report,
            original: text.clone(),
            text,
            focus: true,
            saving: false,
        });
    }
    s.draft.as_mut().expect("draft was just created")
}

fn save(a: &mut Atlas, stock: &crate::domain::Stock) {
    let s = &mut a.stock_reports;
    let Some(draft) = s.draft.as_mut() else {
        return;
    };
    if draft.saving {
        return;
    }
    if draft.text.len() > crate::md_board::MAX_MARKDOWN {
        s.error = Some("한 리포트에 Markdown을 12 MiB까지 저장할 수 있습니다.".into());
        return;
    }
    draft.saving = true;
    let id = draft.report.clone();
    let text = draft.text.clone();
    let expected = s
        .report
        .as_ref()
        .filter(|r| Some(&r.id) == id.as_ref())
        .map(|r| r.revision);
    let stock = stock.id.clone();
    job(
        a,
        move |db| {
            Ok((|| -> anyhow::Result<Report> {
                let mut r = match &id {
                    Some(id) => {
                        let r = store::load(&db.conn, id)?;
                        anyhow::ensure!(
                            expected.is_none_or(|revision| revision == r.revision),
                            "다른 화면에서 이 리포트가 바뀌었습니다. 붙여 넣은 글을 복사해 두고 리포트를 다시 여세요."
                        );
                        r
                    }
                    None => {
                        let mut r = Report::new();
                        r.stocks = vec![stock];
                        r.meta.insert("report_type".into(), json!("종목"));
                        r
                    }
                };
                r.analysis = text.clone();
                if matches!(r.title().trim(), "" | "새 리포트") {
                    if let Some(title) = heading_title(&text) {
                        r.meta.insert("title".into(), json!(title));
                    }
                }
                let status = if text.trim().is_empty() {
                    "AI 분석 대기"
                } else {
                    "분석 완료"
                };
                r.meta.insert("status".into(), json!(status));
                store::save(db, &r, "AI 분석 Markdown")?;
                store::load(&db.conn, &r.id)
            })()
            .map_err(|e| e.to_string()))
        },
        move |a, result| {
            let en = a.prefs.english;
            let s = &mut a.stock_reports;
            match result {
                Ok(report) => {
                    s.draft = None;
                    s.selected = Some(report.id.clone());
                    s.report = Some(report);
                    s.note = Some(t(en, "저장했습니다.", "Saved.").into());
                    s.stale = true;
                }
                Err(error) => {
                    if let Some(draft) = s.draft.as_mut() {
                        draft.saving = false;
                    }
                    s.error = Some(format!(
                        "{} {error}",
                        t(en, "저장하지 못했습니다:", "Could not save:")
                    ));
                }
            }
        },
    );
}

fn save_info(a: &mut Atlas) {
    let en = a.prefs.english;
    let s = &mut a.stock_reports;
    let (Some(info), Some(report)) = (s.info.as_mut(), s.report.as_ref()) else {
        return;
    };
    if info.saving {
        return;
    }
    let title = info.title.trim().to_owned();
    let date = info.date.trim().to_owned();
    if title.is_empty() {
        s.error = Some(t(en, "리포트 제목을 입력하세요.", "Enter a report title.").into());
        return;
    }
    if !date.is_empty() && chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err() {
        s.error = Some(
            t(
                en,
                "발행일은 2026-01-31처럼 연-월-일로 입력하세요.",
                "Enter the publication date as YYYY-MM-DD.",
            )
            .into(),
        );
        return;
    }
    info.saving = true;
    let institution = info.institution.trim().to_owned();
    let id = report.id.clone();
    let expected = report.revision;
    job(
        a,
        move |db| {
            Ok((|| -> anyhow::Result<Report> {
                let mut r = store::load(&db.conn, &id)?;
                anyhow::ensure!(
                    r.revision == expected,
                    "다른 화면에서 이 리포트가 바뀌었습니다. 리포트를 다시 연 뒤 고치세요."
                );
                r.meta.insert("title".into(), json!(title));
                for (key, value) in [("published_date", date), ("institution", institution)] {
                    if value.is_empty() {
                        r.meta.remove(key);
                    } else {
                        r.meta.insert(key.into(), json!(value));
                    }
                }
                store::save(db, &r, "리포트 정보 수정")?;
                store::load(&db.conn, &r.id)
            })()
            .map_err(|e| e.to_string()))
        },
        move |a, result| {
            let en = a.prefs.english;
            let s = &mut a.stock_reports;
            match result {
                Ok(report) => {
                    s.info = None;
                    s.report = Some(report);
                    s.note = Some(t(en, "저장했습니다.", "Saved.").into());
                    s.stale = true;
                }
                Err(error) => {
                    if let Some(info) = s.info.as_mut() {
                        info.saving = false;
                    }
                    s.error = Some(error);
                }
            }
        },
    );
}

fn draw(
    s: &mut State,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    s.wide = ui.available_width() >= WIDE;
    ui.horizontal_wrapped(|ui| {
        let label = t(en, "＋ 리포트 올리기", "＋ Add report");
        let add = primary(ui, label, true);
        crate::ui_audit::mark(ui, &add, label, "button");
        if add.clicked() {
            acts.push(Act::New);
        }
        ui.weak(t(
            en,
            "PDF · Markdown 파일을 끌어다 놓거나 Ctrl+V로 분석 글을 붙여 넣어도 됩니다.",
            "Or drop PDF and Markdown files here, or press Ctrl+V to paste an analysis.",
        ));
    });
    let pending = s.queue.len();
    let working = s
        .preparing
        .as_ref()
        .map(|(name, _)| name.clone())
        .or_else(|| s.importing.clone());
    if let Some(name) = working {
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.spinner();
            let rest = if pending > 0 {
                format!(" · {} {pending}", t(en, "대기", "queued"))
            } else {
                String::new()
            };
            ui.label(format!(
                "{} · {name}{rest}",
                t(en, "PDF 등록 중", "Adding PDF")
            ));
        });
    }
    crate::md_board::expire_note(ui.ctx(), &mut s.note, &mut s.note_shown);
    if let Some(error) = &s.error {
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
    if let Some(note) = &s.note {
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
    if s.draft.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
        acts.push(Act::Save);
    }
    ui.add_space(10.);
    let height = ui.available_height().max(260.);
    let detail = s.draft.is_some() || s.selected.is_some();
    if s.wide {
        ui.horizontal_top(|ui| {
            let layout = Layout::top_down(Align::Min);
            ui.allocate_ui_with_layout(vec2(LIST_WIDTH, height), layout, |ui| {
                ui.set_width(LIST_WIDTH);
                list_panel(s, ui, en, acts);
            });
            ui.add_space(page_kit::GAP * 0.5);
            let width = ui.available_width();
            ui.allocate_ui_with_layout(vec2(width, height), layout, |ui| {
                ui.set_width(width);
                pane(s, ui, cache, reading, en, acts);
            });
        });
    } else if detail {
        pane(s, ui, cache, reading, en, acts);
    } else {
        list_panel(s, ui, en, acts);
    }
}

/// Reports whose title, institution or date contain every word of `query`.
fn matching<'a>(items: &'a [Item], query: &str) -> Vec<&'a Item> {
    let words = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    items
        .iter()
        .filter(|item| {
            let haystack =
                format!("{} {} {}", item.title, item.institution, item.date).to_lowercase();
            words.iter().all(|word| haystack.contains(word))
        })
        .collect()
}

fn list_panel(s: &mut State, ui: &mut egui::Ui, en: bool, acts: &mut Vec<Act>) {
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(12, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let shown = matching(&s.items, &s.query);
            let count = if s.query.trim().is_empty() {
                s.items.len().to_string()
            } else {
                format!("{} / {}", shown.len(), s.items.len())
            };
            ui.horizontal(|ui| {
                ui.label(theme::headline(t(en, "리포트", "Reports"), 16.));
                page_kit::chip(ui, &count);
                if s.loading {
                    ui.spinner();
                }
            });
            ui.add_space(6.);
            if !s.items.is_empty() {
                search_row(s, ui, en);
                ui.add_space(6.);
            }
            let shown = matching(&s.items, &s.query);
            if !s.items.is_empty() && shown.is_empty() {
                ui.weak(t(en, "검색 결과가 없습니다.", "No matching reports."));
                return;
            }
            if s.items.is_empty() {
                if !s.loading {
                    ui.label(theme::headline(
                        t(en, "아직 리포트가 없습니다", "No reports yet"),
                        15.,
                    ));
                    ui.add(
                        egui::Label::new(
                            RichText::new(t(
                                en,
                                "＋ 리포트 올리기로 증권사 PDF나 AI로 분석한 Markdown을 올리세요. PDF 없이 Markdown만 남길 수도 있습니다.",
                                "Add a broker report PDF or the AI analysis as Markdown. A Markdown-only report works too.",
                            ))
                            .color(ui.visuals().weak_text_color()),
                        )
                        .wrap(),
                    );
                }
                return;
            }
            let output = egui::ScrollArea::vertical()
                .id_salt("stock-report-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for item in shown {
                        let selected = s.selected.as_deref() == Some(item.id.as_str());
                        let response = row(ui, item, selected, en);
                        if response.clicked() {
                            acts.push(Act::Select(item.id.clone()));
                        }
                        if response.double_clicked() {
                            if item.pdf {
                                acts.push(Act::OpenItemPdf(item.id.clone()));
                            } else if item.analysed {
                                acts.push(Act::ReadItem(item.id.clone()));
                            }
                        }
                        response.context_menu(|ui| row_menu(ui, item, en, acts));
                    }
                });
            page_kit::settle_scroll(ui.ctx(), &output);
        });
}

/// Report list filter: the clear button sits right and keeps its width, the
/// field takes the rest of the row.
fn search_row(s: &mut State, ui: &mut egui::Ui, en: bool) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !s.query.is_empty() && button(ui, t(en, "지우기", "Clear")).clicked() {
                s.query.clear();
            }
            let hint = t(
                en,
                "제목 · 증권사 · 날짜 검색",
                "Search title, broker, date",
            );
            let search = ui.add(
                theme::field(&mut s.query)
                    .desired_width(ui.available_width().max(80.))
                    .hint_text(hint),
            );
            crate::ui_audit::mark(ui, &search, "stock-report-search", "text_input");
        });
    });
}

/// Right-click menu of one report in the list.
fn row_menu(ui: &mut egui::Ui, item: &Item, en: bool, acts: &mut Vec<Act>) {
    if item.pdf && ui.button(t(en, "PDF 열기", "Open PDF")).clicked() {
        acts.push(Act::OpenItemPdf(item.id.clone()));
        ui.close_menu();
    }
    if item.analysed
        && ui
            .button(t(
                en,
                "AI 분석 전체 화면으로 읽기",
                "Read analysis full screen",
            ))
            .clicked()
    {
        acts.push(Act::ReadItem(item.id.clone()));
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

fn row(ui: &mut egui::Ui, item: &Item, selected: bool, en: bool) -> egui::Response {
    let slot = ui.painter().add(egui::Shape::Noop);
    let title = if item.title.is_empty() {
        t(en, "제목 없는 리포트", "Untitled report")
    } else {
        item.title.as_str()
    };
    let inner = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.;
            ui.add(
                egui::Label::new(theme::headline(title, 14.))
                    .truncate()
                    .selectable(false),
            );
            let meta = [item.date.as_str(), item.institution.as_str()]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                if item.pdf {
                    badge(ui, "PDF", ui.visuals().hyperlink_color);
                }
                if item.analysed {
                    badge(
                        ui,
                        "Markdown",
                        theme::kind_colors(crate::domain::Kind::Thesis, ui.visuals().dark_mode).1,
                    );
                } else {
                    badge(
                        ui,
                        t(en, "분석 대기", "No analysis"),
                        ui.visuals().weak_text_color(),
                    );
                }
                if !meta.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(meta)
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        )
                        .truncate()
                        .selectable(false),
                    );
                }
            });
        });
    let rect = inner.response.rect;
    let hint = if item.pdf {
        t(
            en,
            "두 번 누르면 PDF가 열립니다 · 오른쪽 클릭으로 메뉴",
            "Double-click to open the PDF · right-click for more",
        )
    } else {
        t(
            en,
            "두 번 누르면 분석을 전체 화면으로 읽습니다 · 오른쪽 클릭으로 메뉴",
            "Double-click to read the analysis · right-click for more",
        )
    };
    let response = ui
        .interact(
            rect,
            ui.id().with(("stock-report-row", &item.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text_at_pointer(hint);
    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if response.hovered() {
        theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045)
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .set(slot, egui::Shape::rect_filled(rect, 8., fill));
    crate::ui_audit::mark_scrolled(ui, &response, title, "list_item");
    response
}

fn badge(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1_f32, color.gamma_multiply(0.6)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(color));
        });
}

fn pane(
    s: &mut State,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    let wide = s.wide;
    if s.draft.as_ref().is_some_and(|d| d.report.is_none()) {
        theme::panel(ui)
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !wide && button(ui, t(en, "‹ 리포트 목록", "‹ Reports")).clicked() {
                    acts.push(Act::Back);
                }
                ui.label(theme::headline(t(en, "새 리포트", "New report"), 18.));
                ui.add(
                    egui::Label::new(
                        RichText::new(t(
                            en,
                            "분석 글을 붙여 넣거나(Ctrl+V) 직접 쓰세요. 첫 # 제목이 리포트 제목이 됩니다. 증권사 PDF는 파일 열기로 고르면 바로 등록되고, Markdown만 저장한 리포트에도 나중에 PDF를 첨부할 수 있습니다.",
                            "Paste (Ctrl+V) or write the analysis; the first # heading becomes the title. Pick a broker PDF with Open file to add it right away, or attach one after saving.",
                        ))
                        .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(6.);
                editor(s, ui, cache, reading, en, acts);
            });
        return;
    }
    let Some(report) = s.report.clone() else {
        if s.selected.is_some() {
            if !wide && button(ui, t(en, "‹ 리포트 목록", "‹ Reports")).clicked() {
                acts.push(Act::Back);
            }
            ui.spinner();
        } else {
            page_kit::empty(
                ui,
                t(en, "리포트를 고르세요", "Pick a report"),
                t(
                    en,
                    "왼쪽 목록에서 리포트를 열거나 ＋ 리포트 올리기로 시작하세요.",
                    "Open a report from the list or add one.",
                ),
            );
        }
        return;
    };
    let editing = s
        .draft
        .as_ref()
        .is_some_and(|d| d.report.as_deref() == Some(report.id.as_str()));
    crate::reading_tools::card(ui, |ui| {
        let spacing = ui.spacing().item_spacing;
        report_actions(s, &report, wide, editing, ui, en, acts);
        if editing {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = spacing;
                    ui.add(egui::Label::new(theme::headline(report.title(), 18.)).truncate());
                    ui.add_space(6.);
                    editor(s, ui, cache, reading, en, acts);
                });
            return;
        }
        let output = egui::ScrollArea::vertical()
            .id_salt(("stock-report-analysis", &report.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                page_kit::reading_column(ui, reading.column(), |ui| {
                    egui::Frame::new()
                        .inner_margin(page_kit::article_margin())
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = spacing;
                            if let Some(info) = s.info.as_mut() {
                                info_form(info, ui, en, acts);
                                ui.add_space(26.);
                            } else {
                                report_head(&report, ui, reading, en, acts);
                            }
                            analysis(&report, ui, cache, reading, en, acts);
                        });
                });
            });
        page_kit::settle_scroll(ui.ctx(), &output);
    });
}

/// The bar along the top of a report, the one every post screen has:
/// ‹ 리포트 목록 on narrow windows, the PDF first (the main action), the
/// analysis actions, the reading tools on the right, 삭제 in 더보기.
fn report_actions(
    s: &State,
    report: &Report,
    wide: bool,
    editing: bool,
    ui: &mut egui::Ui,
    en: bool,
    acts: &mut Vec<Act>,
) {
    use crate::reading_tools::{Action, Bar};
    let readable = !report.analysis.trim().is_empty();
    let mut bar = Bar::new("stock-report");
    if !wide {
        bar.back = Some((
            t(en, "‹ 리포트 목록", "‹ Reports"),
            t(en, "리포트 목록으로 · Esc", "Back to the reports · Esc"),
        ));
    }
    bar.delete = Some(!editing);
    bar.tools = readable && !editing;
    let mut kinds = Vec::new();
    if report.hash.is_some() {
        bar.actions.push(
            Action::new(t(en, "PDF 열기", "Open PDF"))
                .hint(t(en, "기본 PDF 앱에서 엽니다", "Opens in your PDF app"))
                .main(),
        );
        kinds.push(Act::OpenPdf);
    } else {
        bar.actions
            .push(Action::new(t(en, "PDF 첨부", "Attach PDF")));
        kinds.push(Act::Attach);
    }
    if !editing {
        bar.actions.push(Action::new(if readable {
            t(en, "분석 편집", "Edit analysis")
        } else {
            t(en, "분석 넣기", "Add analysis")
        }));
        kinds.push(Act::Edit);
    }
    if readable && !editing {
        bar.actions
            .push(Action::new(t(en, "Markdown 복사", "Copy Markdown")));
        kinds.push(Act::CopyMarkdown);
    }
    if s.info.is_none() && !editing {
        bar.actions
            .push(Action::new(t(en, "정보 수정", "Edit details")));
        kinds.push(Act::EditInfo);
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

/// The report's head, as every post's: its title (a link to its PDF when
/// it has one), the line of details under it and a hairline.
fn report_head(
    report: &Report,
    ui: &mut egui::Ui,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    let title = report.title();
    let hint = report.hash.is_some().then(|| {
        t(
            en,
            "누르면 PDF가 기본 PDF 앱에서 열립니다",
            "Opens the PDF in your PDF app",
        )
    });
    let meta = byline(report);
    let clicked = crate::reading_tools::heading(
        ui,
        reading,
        t(en, "리포트 · AI 분석", "Report · AI analysis"),
        &title,
        hint,
        |ui| {
            if report.hash.is_some() {
                badge(ui, "PDF", ui.visuals().hyperlink_color);
            } else {
                badge(
                    ui,
                    t(en, "PDF 없음", "No PDF"),
                    ui.visuals().weak_text_color(),
                );
            }
            if !meta.is_empty() {
                page_kit::meta(ui, &meta);
            }
        },
    );
    if clicked {
        acts.push(Act::OpenPdf);
    }
}

/// The AI analysis under a report: its heading with the reading actions,
/// then the text, or the way to add one.
fn analysis(
    report: &Report,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    let readable = !report.analysis.trim().is_empty();
    if !readable {
        ui.label(
            theme::overline(ui, t(en, "AI 분석", "AI analysis"))
                .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(8.);
    }
    if !readable {
        ui.add(
            egui::Label::new(
                RichText::new(t(
                    en,
                    "AI로 정리한 분석 Markdown을 넣으세요. 이 화면에서 Ctrl+V로 바로 붙여 넣어도 됩니다.",
                    "Add the analysis Markdown your AI wrote, or press Ctrl+V on this page to paste it.",
                ))
                .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            let label = t(en, "분석 넣기", "Add analysis");
            let add = primary(ui, label, true);
            crate::ui_audit::mark(ui, &add, label, "button");
            if add.clicked() {
                acts.push(Act::Edit);
            }
            if button(ui, t(en, "AI 프롬프트 복사", "Copy AI prompt"))
                .on_hover_text(t(
                    en,
                    "PDF와 함께 AI에 줄 분석 요청문을 복사합니다",
                    "Copies the request to give your AI with the PDF",
                ))
                .clicked()
            {
                acts.push(Act::CopyPrompt);
            }
        });
        return;
    }
    let body = crate::document_viewer::without_duplicate_title(&report.analysis, &report.title());
    let body = crate::document_viewer::without_leading_details(body);
    let (body, charts) = crate::document_viewer::inline_body(ui.ctx(), body);
    if charts && crate::document_viewer::chart_notice(ui, en) {
        acts.push(Act::Read);
    }
    if let Some(target) = crate::knowledge_links::render_reading(ui, cache, &body, reading) {
        crate::knowledge_links::queue_open(ui.ctx(), target);
    }
}

fn info_form(info: &mut Info, ui: &mut egui::Ui, en: bool, acts: &mut Vec<Act>) {
    ui.add_enabled_ui(!info.saving, |ui| {
        let width = ui.available_width();
        ui.label(t(en, "제목", "Title"));
        ui.add(
            theme::field(&mut info.title)
                .desired_width(width)
                .char_limit(300),
        );
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.label(t(en, "발행일", "Published"));
                ui.add(
                    theme::field(&mut info.date)
                        .desired_width(130.)
                        .char_limit(10)
                        .hint_text("YYYY-MM-DD"),
                );
            });
            ui.vertical(|ui| {
                ui.label(t(en, "증권사 · 기관", "Institution"));
                ui.add(
                    theme::field(&mut info.institution)
                        .desired_width(220.)
                        .char_limit(120),
                );
            });
        });
        ui.horizontal(|ui| {
            if primary(ui, t(en, "정보 저장", "Save details"), !info.saving).clicked() {
                acts.push(Act::SaveInfo);
            }
            if button(ui, t(en, "취소", "Cancel")).clicked() {
                acts.push(Act::CancelInfo);
            }
            if info.saving {
                ui.spinner();
            }
        });
    });
}

fn editor(
    s: &mut State,
    ui: &mut egui::Ui,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: page_kit::Reading,
    en: bool,
    acts: &mut Vec<Act>,
) {
    let hide_preview = s.hide_preview;
    let Some(draft) = s.draft.as_mut() else {
        return;
    };
    let saving = draft.saving;
    ui.horizontal_wrapped(|ui| {
        if button(ui, t(en, "파일 열기", "Open file")).clicked() {
            acts.push(Act::File);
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
            "Ctrl+V 붙여넣기 · Ctrl+S 저장",
            "Ctrl+V pastes · Ctrl+S saves",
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
    ui.add_space(4.);
    let id = egui::Id::new(("stock-report-editor", draft.report.clone()));
    let compact = crate::document_viewer::compact_reading(reading);
    ui.add_enabled_ui(!saving, |ui| {
        crate::document_viewer::editor_panes(
            ui,
            id,
            &mut draft.text,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database::Database, domain::Stock};

    #[test]
    fn lists_only_live_reports_linked_to_the_company() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock = Stock {
            name: "가온소재".into(),
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let mut older = Report::new();
        older.stocks = vec![stock.id.clone()];
        older.meta.insert("title".into(), json!("1분기 점검"));
        older
            .meta
            .insert("published_date".into(), json!("2026-03-02"));
        store::save(&mut db, &older, "테스트")?;
        let mut newer = Report::new();
        newer.stocks = vec![stock.id.clone()];
        newer.meta.insert("title".into(), json!("2분기 점검"));
        newer
            .meta
            .insert("published_date".into(), json!("2026-06-02"));
        newer.meta.insert("institution".into(), json!("가온증권"));
        newer.analysis = "# 요약\n\n수요 회복".into();
        store::save(&mut db, &newer, "테스트")?;
        let mut trashed = Report::new();
        trashed.stocks = vec![stock.id.clone()];
        trashed.deleted = true;
        store::save(&mut db, &trashed, "테스트")?;
        store::save(&mut db, &Report::new(), "테스트")?;

        let items = list(&db.conn, &stock.id)?;
        assert_eq!(
            items
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            ["2분기 점검", "1분기 점검"]
        );
        assert_eq!(items[0].institution, "가온증권");
        assert!(items[0].analysed && !items[0].pdf);
        assert!(!items[1].analysed);
        Ok(())
    }

    #[test]
    fn pasted_analysis_appends_after_existing_text() {
        let mut draft = Draft {
            report: None,
            text: String::new(),
            original: String::new(),
            focus: false,
            saving: false,
        };
        draft.absorb("\u{feff}# 요약\r\n본문");
        assert_eq!(draft.text, "# 요약\n본문");
        draft.absorb("추가");
        assert_eq!(draft.text, "# 요약\n본문\n\n추가");
        assert!(draft.dirty() && draft.focus);
    }
}

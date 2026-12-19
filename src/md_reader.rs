//! 종목 리포트의 AI 분석과 연구 · 리서치 Markdown 글을 화면 전체로 읽는 리더.
//! 문서 리더의 도구 막대(목차, 본문 찾기, 글자 크기, 표시 설정)와 목차 리더를 그대로 쓰고
//! 사이드바와 상단 막대를 숨긴다. 실사용 빌드에서는 창도 전체 화면으로 바꾸며, Esc나
//! ‹ 목록으로 닫으면 원래 창과 화면으로 돌아간다. 읽던 위치는 문서 리더와 같은 곳에 남는다.

use crate::{
    app::Atlas,
    document_viewer as viewer,
    library::{embedded_report, rich_report},
    md_board::Slot,
    writing::outline::Outline,
};
use eframe::egui;

/// What the reader shows: a report's analysis or a board article.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    Report(String),
    Article(Slot, String),
    /// Text with nothing to edit here (a feed post, a filing, a report
    /// summary, a letter), under the key of its reading position.
    Text(String),
}

impl Source {
    /// Key of the remembered reading position.
    fn key(&self) -> String {
        match self {
            Self::Report(id) => format!("stock-report:{id}"),
            Self::Article(_, id) => format!("record:{id}"),
            Self::Text(key) => format!("text:{key}"),
        }
    }
}

pub(crate) struct Reading {
    pub(crate) source: Source,
    title: String,
    byline: String,
    /// The kind of text over its title (매크로 분석, 증권사 리포트 …).
    overline: String,
    text: String,
    pdf: Option<String>,
    outline: Option<Outline>,
    error: Option<String>,
    /// Whether opening the reader put the window into full screen.
    fullscreen: bool,
    /// Images the text shows, for the web reader.
    images: Vec<(String, Vec<u8>)>,
    /// Charts, diagrams or formulas in the text: it is read in the web reader
    /// that draws them (embedded on Windows, in the browser elsewhere).
    extensions: bool,
    session: Option<rich_report::Session>,
    host: embedded_report::Host,
}

/// Contents of a reader about to open.
pub(crate) struct Opening {
    pub source: Source,
    pub title: String,
    pub byline: String,
    /// The kind of text over its title, as the post screen it came from
    /// shows it.
    pub overline: String,
    pub text: String,
    /// Attachment hash of the report PDF, if any.
    pub pdf: Option<String>,
    /// Images the text refers to, as `(uri, bytes)`.
    pub images: Vec<(String, Vec<u8>)>,
}

pub(crate) fn open(a: &mut Atlas, ctx: &egui::Context, opening: Opening) {
    // The audit captures fixed window sizes, so only real builds change the
    // window itself.
    let fullscreen = !cfg!(feature = "ui-audit") && !crate::report_fullscreen::active(a);
    let Opening {
        source,
        title,
        byline,
        overline,
        text,
        pdf,
        images,
    } = opening;
    let extensions = rich_report::contains_extensions(&text);
    a.md_reader = Some(Reading {
        source,
        title,
        byline,
        overline,
        text,
        pdf,
        outline: None,
        error: None,
        fullscreen,
        images,
        extensions,
        session: None,
        host: Default::default(),
    });
    if fullscreen {
        crate::report_fullscreen::enter(a, ctx);
    }
    ctx.request_repaint();
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(mut reading) = a.md_reader.take() else {
        return;
    };
    // Leaving full screen (Esc or the menu) leaves the reader too.
    if reading.fullscreen && !crate::report_fullscreen::active(a) {
        return;
    }
    let mut copy = false;
    let mut pdf = false;
    let has_pdf = reading.pdf.is_some();
    let actions = viewer::PostActions {
        edit: (!matches!(reading.source, Source::Text(_))).then_some(true),
        full_window: true,
        ..Default::default()
    };
    let result = viewer::premium_toolbar(a, ui, actions, |a, ui| {
        if has_pdf && ui.button(a.t("PDF 열기", "Open PDF")).clicked() {
            pdf = true;
            viewer::close_reader_menu(ui);
        }
        if ui.button(a.t("Markdown 복사", "Copy Markdown")).clicked() {
            copy = true;
            viewer::close_reader_menu(ui);
        }
    });
    if result.close {
        return;
    }
    if result.edit {
        crate::report_fullscreen::exit(a, ui.ctx());
        match reading.source {
            Source::Report(id) => crate::stock_reports::edit_analysis(a, &id),
            Source::Article(slot, id) => crate::md_board::edit(a, slot, &id),
            Source::Text(_) => {}
        }
        return;
    }
    if copy {
        ui.ctx().copy_text(reading.text.clone());
    }
    if pdf {
        if let Some(hash) = &reading.pdf {
            reading.error = crate::library::reader::external(&a.root, hash)
                .err()
                .map(|error| error.to_string());
        }
    }
    if let Some(error) = &reading.error {
        let dismiss = a.t("닫기", "Dismiss");
        if crate::page_kit::banner(ui, error, ui.visuals().error_fg_color, dismiss) {
            reading.error = None;
        }
        ui.add_space(6.);
    }
    let key = reading.source.key();
    let options = viewer::Options::from_atlas(a);
    let start = a.prefs.layout.reader.position(&key);
    if reading.extensions && reading.host.error.is_none() {
        if reading.session.is_none() {
            let report = rich_report::ReportSource {
                title: reading.title.clone(),
                byline: [reading.byline.clone(), String::new(), String::new()],
                text: reading.text.clone(),
                dark: ui.visuals().dark_mode,
                summary: String::new(),
                scroll: start,
            };
            let ctx = ui.ctx().clone();
            match rich_report::read_only(report, reading.images.clone(), move || {
                ctx.request_repaint()
            }) {
                Ok(session) => reading.session = Some(session.with_document(&a.root, &key)),
                Err(error) => reading.host.error = Some(error.to_string()),
            }
        }
        if let Some(session) = &reading.session {
            if embedded_report::available() {
                reading.host.reserve(ui);
                a.md_reader = Some(reading);
                return;
            }
            if viewer::browser_view(ui) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(
                    session.url_with_options("view", options),
                ));
            }
        }
    }
    if let Some(error) = &reading.host.error {
        ui.weak(error);
    }
    let outline = reading.outline.get_or_insert_with(|| {
        for (uri, bytes) in &reading.images {
            ui.ctx().include_bytes(uri.clone(), bytes.clone());
        }
        let body = viewer::without_duplicate_title(&reading.text, &reading.title);
        let mut outline = Outline::new(viewer::presentation(body, true));
        outline.restore(start);
        outline
    });
    outline.set_overline(&reading.overline);
    if let Some(y) = outline.show(
        ui,
        &mut a.markdown_cache,
        egui::Id::new(("md-reader", &key)),
        options,
        (&reading.title, &reading.byline),
    ) {
        if a.prefs.layout.reader.remember(&key, y) {
            a.persist();
        }
    }
    a.md_reader = Some(reading);
}

/// Places the web reader over the space the reader kept, and handles what it
/// reports (reading position, links, zoom, leaving).
pub(crate) fn sync(a: &mut Atlas, ctx: &egui::Context, frame: &eframe::Frame) {
    use embedded_report::Message;
    let options = viewer::Options::from_atlas(a);
    let obstructed = a.removal.is_some() || a.error.is_some();
    let Some(reading) = &mut a.md_reader else {
        return;
    };
    let url = reading
        .session
        .as_ref()
        .map(rich_report::Session::embedded_url);
    reading
        .host
        .sync(ctx, frame, url.as_deref(), obstructed, options);
    let key = reading.source.key();
    let mut changed = false;
    let mut close = false;
    for message in reading.host.poll(ctx) {
        match message {
            Message::Scroll { y } => changed |= a.prefs.layout.reader.remember(&key, y),
            Message::Outline { visible } => changed |= a.prefs.layout.reader.set_outline(visible),
            Message::Error { message } => reading.host.error = Some(message),
            Message::Follow { url } => crate::library::view::follow_report_link(ctx, &url),
            Message::ExitFullscreen => close = true,
            Message::Zoom { step } => {
                changed |= viewer::adjust_size(&mut a.prefs.layout.size, f32::from(step))
            }
            _ => {}
        }
    }
    let export = reading
        .session
        .as_ref()
        .and_then(|session| session.exports.try_recv().ok());
    if let Some(export) = export {
        crate::library::view::save_report_export(a, export);
    }
    if close {
        viewer::request_close(ctx);
    }
    if changed {
        a.persist();
    }
}

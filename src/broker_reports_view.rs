//! 증권사 리포트 화면: 종목 화면의 **증권사 리포트** 탭과 리서치 라이브러리의
//! **증권사 리포트**(NAVER 게시판을 한 줄에서 고르는 시장 전체 리포트). 목록 행,
//! 앱 안 리포트 보기(투자의견 · 목표주가 · 요약), 저장 버튼과 저장 결과 안내를 두 곳이
//! 함께 쓴다.
use crate::{
    app::{Atlas, Page},
    broker_reports::{self, Category, Listing, Report, Source},
    broker_reports_save::{self, Saved, Status},
    domain::Stock,
    page_kit, theme,
    themes::State,
};
use chrono::{Datelike, NaiveDate, Utc};
use eframe::egui::{self, RichText};

/// Room the save button keeps at the right of a row.
const BUTTON_ROOM: f32 = 132.;
/// A row's title, and the company or industry before it.
const TITLE_SIZE: f32 = 15.5;

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

/// The research library's 증권사 리포트: which board, the filter and the
/// report open.
#[derive(Default)]
pub(crate) struct Chapter {
    /// One of NAVER's boards, or all of them when `None`.
    pub board: Option<Category>,
    pub query: String,
    pub reading: Option<Report>,
}

fn today() -> NaiveDate {
    Utc::now()
        .with_timezone(&crate::quotes::seoul())
        .date_naive()
}

/// A report's day as a list says it: today, yesterday, a date.
pub(crate) fn day(en: bool, date: NaiveDate) -> String {
    let today = today();
    if date == today {
        t(en, "오늘", "Today").to_owned()
    } else if today.pred_opt() == Some(date) {
        t(en, "어제", "Yesterday").to_owned()
    } else if date.year() == today.year() {
        date.format(if en { "%b %-d" } else { "%-m월 %-d일" })
            .to_string()
    } else {
        date.format("%Y.%m.%d").to_string()
    }
}

fn long_day(en: bool, date: NaiveDate) -> String {
    date.format(if en {
        "%b %-d, %Y"
    } else {
        "%Y년 %-m월 %-d일"
    })
    .to_string()
}

fn won(en: bool, value: u64) -> String {
    if en {
        format!("₩{}", crate::quotes::grouped(value))
    } else {
        format!("{}원", crate::quotes::grouped(value))
    }
}

/// What a row or the reader asks for.
enum Act {
    Open(Report),
    Save(Report),
    OpenSaved(Saved),
    More,
}

fn button(ui: &mut egui::Ui, label: &str, small: bool) -> egui::Response {
    if small {
        ui.small_button(label)
    } else {
        ui.button(label)
    }
}

/// The save button in its three states. `label` names where it goes; rows
/// use the small size, the reader the size of its other buttons.
fn save_button(
    ui: &mut egui::Ui,
    report: &Report,
    status: &Status,
    (label, hint): (&str, &str),
    en: bool,
    small: bool,
) -> Option<Act> {
    match status {
        Status::Unsaved => {
            let response = button(ui, label, small).on_hover_text(hint);
            crate::ui_audit::mark_scrolled(
                ui,
                &response,
                &format!("{} {label}", report.title),
                "button",
            );
            response.clicked().then(|| Act::Save(report.clone()))
        }
        Status::Saving => {
            ui.weak(t(en, "저장 중…", "Saving…"));
            ui.spinner();
            None
        }
        Status::Saved(saved) => {
            let label = t(en, "✓ 저장됨", "✓ Saved");
            let response = button(ui, label, small).on_hover_text(t(
                en,
                "저장한 리포트를 엽니다",
                "Open the saved report",
            ));
            crate::ui_audit::mark_scrolled(
                ui,
                &response,
                &format!("{} {label}", report.title),
                "button",
            );
            response.clicked().then(|| Act::OpenSaved(saved.clone()))
        }
    }
}

/// One report: its title opens it in the app, the meta line says who and
/// when, and the button on the right saves it. A `lead` (the company or the
/// industry) stands before the title in the accent colour.
fn row(
    ui: &mut egui::Ui,
    report: &Report,
    lead: &str,
    meta: &str,
    status: &Status,
    save: (&str, &str),
    en: bool,
) -> Option<Act> {
    let mut act = None;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.add_space(8.);
            ui.horizontal_top(|ui| {
                let text_width = (ui.available_width() - BUTTON_ROOM).max(160.);
                ui.allocate_ui_with_layout(
                    egui::vec2(text_width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(text_width);
                        let title = ui
                            .add(
                                egui::Label::new(title_job(ui, lead, &report.title))
                                    .wrap()
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(t(
                                en,
                                "투자의견 · 목표주가와 요약을 봅니다",
                                "See the rating, target and summary",
                            ));
                        if title.hovered() {
                            let rect = title.rect;
                            ui.painter().hline(
                                rect.x_range(),
                                rect.bottom() - 1.,
                                egui::Stroke::new(1.5_f32, ui.visuals().hyperlink_color),
                            );
                        }
                        crate::ui_audit::mark_scrolled(ui, &title, &report.title, "button");
                        if title.clicked() {
                            act = Some(Act::Open(report.clone()));
                        }
                        ui.label(
                            RichText::new(meta)
                                .size(12.5)
                                .color(ui.visuals().weak_text_color()),
                        );
                        if !report.preview.is_empty() {
                            let mut job = egui::text::LayoutJob::simple(
                                report.preview.clone(),
                                egui::FontId::proportional(13.),
                                ui.visuals().text_color(),
                                text_width,
                            );
                            job.wrap.max_rows = 2;
                            ui.label(job);
                        }
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if let Some(chosen) = save_button(ui, report, status, save, en, true) {
                        act = Some(chosen);
                    }
                });
            });
            ui.add_space(8.);
            page_kit::rule(ui);
        },
    );
    act
}

/// A row's title, after its lead when there is one: both in the title face,
/// the lead in the accent colour so the company or industry reads first.
fn title_job(ui: &egui::Ui, lead: &str, title: &str) -> egui::text::LayoutJob {
    let font = theme::title_font(TITLE_SIZE);
    let mut job = egui::text::LayoutJob::default();
    let mut leading_space = 0.;
    if !lead.is_empty() {
        // A real space keeps the words apart when the text is read out.
        job.append(
            &format!("{lead} "),
            0.,
            egui::TextFormat::simple(font.clone(), ui.visuals().hyperlink_color),
        );
        leading_space = TITLE_SIZE * 0.35;
    }
    job.append(
        title,
        leading_space,
        egui::TextFormat::simple(font, ui.visuals().text_color()),
    );
    job
}

/// The last save's outcome, with a way to open what was stored.
pub(crate) fn notice(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(notice) = a.broker_saves.notice.clone() else {
        return;
    };
    let en = a.prefs.english;
    let tone = if notice.failed {
        ui.visuals().warn_fg_color
    } else {
        ui.visuals().hyperlink_color
    };
    let close = t(en, "닫기", "Close");
    let open = t(en, "열기", "Open");
    let buttons: &[&str] = if notice.open.is_some() {
        &[close, open]
    } else {
        &[close]
    };
    match page_kit::banner_with(ui, &notice.text, tone, buttons) {
        Some(0) => a.broker_saves.notice = None,
        Some(_) => {
            a.broker_saves.notice = None;
            if let Some(saved) = notice.open {
                broker_reports_save::open(a, &saved);
            }
        }
        None => {}
    }
    ui.add_space(8.);
}

/// A quiet card while nothing has been received yet. True on Try again.
pub(crate) fn waiting(ui: &mut egui::Ui, en: bool, failed: bool) -> bool {
    let mut retry = false;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(24, 22))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if failed {
                ui.label(theme::headline(
                    t(en, "리포트를 받지 못했습니다", "Could not load the reports"),
                    19.,
                ));
                ui.add_space(2.);
                ui.add(
                    egui::Label::new(
                        RichText::new(t(
                            en,
                            "인터넷 연결을 확인하세요. 1분 뒤 저절로 다시 받고, 다시 시도를 누르면 바로 받습니다.",
                            "Check the connection. It tries again in a minute, or now with Try again.",
                        ))
                        .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(8.);
                let label = t(en, "다시 시도", "Try again");
                let response = ui.button(label);
                crate::ui_audit::mark_scrolled(ui, &response, label, "button");
                retry = response.clicked();
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::headline(
                        t(en, "리포트를 받는 중입니다…", "Loading the reports…"),
                        17.,
                    ));
                });
            }
        });
    retry
}

fn coverage(ui: &mut egui::Ui, en: bool) {
    ui.add_space(6.);
    ui.add(
        egui::Label::new(
            RichText::new(t(
                en,
                "NAVER 증권에 올라온 리포트만 보입니다. 일부 증권사는 리포트를 올리지 않습니다.",
                "Only reports posted to NAVER Finance appear; some brokers do not post theirs.",
            ))
            .size(12.)
            .color(ui.visuals().weak_text_color()),
        )
        .wrap(),
    );
}

fn more_button(ui: &mut egui::Ui, en: bool, loading: bool) -> bool {
    let mut clicked = false;
    ui.add_space(8.);
    ui.horizontal(|ui| {
        let label = t(en, "더 보기", "More");
        let response = ui
            .add_enabled(!loading, egui::Button::new(label))
            .on_hover_text(t(
                en,
                "더 지난 리포트를 한 쪽 더 받습니다.",
                "Read one more page of older reports.",
            ));
        crate::ui_audit::mark_scrolled(ui, &response, label, "button");
        clicked = response.clicked();
        if loading {
            ui.spinner();
        }
    });
    clicked
}

/// The rating line of a company report: rating, target, price of the day
/// and how far apart they are.
fn facts(ui: &mut egui::Ui, detail: &broker_reports::Detail, en: bool) -> bool {
    let mut parts: Vec<(&str, String)> = Vec::new();
    if !detail.opinion.is_empty() {
        parts.push((t(en, "투자의견", "Rating"), detail.opinion.clone()));
    }
    if let Some(target) = detail.target {
        parts.push((t(en, "목표주가", "Target"), won(en, target)));
    }
    if let Some(price) = detail.price {
        parts.push((t(en, "작성일 주가", "Price that day"), won(en, price)));
    }
    if let Some(upside) = detail.upside() {
        parts.push((t(en, "상승 여력", "Upside"), format!("{upside:+.1}%")));
    }
    if parts.is_empty() {
        return false;
    }
    ui.horizontal_wrapped(|ui| {
        for (index, (label, value)) in parts.into_iter().enumerate() {
            if index > 0 {
                ui.add_space(14.);
            }
            ui.label(
                RichText::new(label)
                    .size(12.5)
                    .color(ui.visuals().weak_text_color()),
            );
            ui.label(theme::headline(&value, 15.));
        }
    });
    true
}

/// What the reader asks for.
enum ReaderAct {
    Back,
    Act(Act),
    Company,
}

/// One report in the app: its rating, the broker's summary, its PDF and
/// the save button. `company` adds a way to its company page. It reads as
/// a page: one column of the reading width in the middle of the room,
/// scrolled as a whole.
fn reader(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    report: &Report,
    back_label: &str,
    meta: &str,
    save: (&str, &str),
    company: bool,
) -> Option<ReaderAct> {
    let en = a.prefs.english;
    let reading = page_kit::Reading::of(&a.prefs.layout);
    let detail = a.research.detail(report.category, report.id);
    let status = broker_reports_save::status(a, report);
    let (mut retry, mut full) = (false, false);
    let readable = detail
        .data
        .as_ref()
        .is_some_and(|d| !summary_text(&report.title, &d.summary).trim().is_empty());
    let pdf = detail.data.as_ref().and_then(|d| d.pdf.clone());
    let output = crate::reading_tools::card(ui, |ui| {
        use crate::reading_tools::{Action, Bar};
        // The bar every post screen has: the PDF is the main action.
        let mut bar = Bar::new("broker-report");
        bar.back = Some((
            back_label,
            t(en, "목록으로 돌아갑니다 (Esc)", "Back to the list (Esc)"),
        ));
        bar.tools = readable;
        let mut kinds: Vec<Option<ReaderAct>> = Vec::new();
        if pdf.is_some() {
            bar.actions.push(
                Action::new(t(en, "PDF 열기", "Open PDF"))
                    .hint(t(
                        en,
                        "브라우저에서 NAVER의 PDF를 엽니다",
                        "Open NAVER's PDF in the browser",
                    ))
                    .main(),
            );
            kinds.push(None);
        }
        let (label, hint) = save;
        match &status {
            broker_reports_save::Status::Unsaved => {
                bar.actions.push(
                    Action::new(label)
                        .hint(hint)
                        .mark(format!("{} {label}", report.title)),
                );
                kinds.push(Some(ReaderAct::Act(Act::Save(report.clone()))));
            }
            broker_reports_save::Status::Saving => {
                bar.actions
                    .push(Action::new(t(en, "저장 중…", "Saving…")).enabled(false));
                kinds.push(None);
            }
            broker_reports_save::Status::Saved(saved) => {
                let label = t(en, "✓ 저장됨", "✓ Saved");
                bar.actions.push(
                    Action::new(label)
                        .hint(t(en, "저장한 리포트를 엽니다", "Open the saved report"))
                        .mark(format!("{} {label}", report.title)),
                );
                kinds.push(Some(ReaderAct::Act(Act::OpenSaved(saved.clone()))));
            }
        }
        if company {
            bar.actions.push(
                Action::new(t(en, "종목 화면 열기", "Open company page")).hint(t(
                    en,
                    "이 종목의 종목 화면을 엽니다. 앱에 없는 종목은 어느 목록에도 없는 종목으로 만듭니다.",
                    "Open the company's page; a company not in the app is added on no list.",
                )),
            );
            kinds.push(Some(ReaderAct::Company));
        }
        let picked = crate::reading_tools::bar(ui, &mut (), bar, |_, _| {}, |_, _| {});
        full = picked.fullscreen;
        if picked.back {
            return Some(ReaderAct::Back);
        }
        let mut act = None;
        if let Some(index) = picked.action {
            match kinds.swap_remove(index) {
                Some(chosen) => act = Some(chosen),
                None => {
                    if let Some(url) = &pdf {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
            }
        }
        let spacing = ui.spacing().item_spacing;
        let output = egui::ScrollArea::vertical()
            .id_salt(("broker-report", report.category, report.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                page_kit::reading_column(ui, reading.column(), |ui| {
                    egui::Frame::new()
                        .inner_margin(page_kit::article_margin())
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = spacing;
                            crate::reading_tools::heading(
                                ui,
                                reading,
                                t(en, "증권사 리포트", "Broker report"),
                                &report.title,
                                None,
                                |ui| page_kit::meta(ui, meta),
                            );
                            let Some(data) = &detail.data else {
                                if detail.failed {
                                    ui.label(theme::headline(
                                        t(en, "리포트를 받지 못했습니다", "Could not load the report"),
                                        19.,
                                    ));
                                    ui.add_space(2.);
                                    ui.weak(t(
                                        en,
                                        "인터넷 연결을 확인하고 다시 시도하세요.",
                                        "Check the connection and try again.",
                                    ));
                                    ui.add_space(8.);
                                    let label = t(en, "다시 시도", "Try again");
                                    let response = ui.button(label);
                                    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
                                    retry = response.clicked();
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(theme::headline(
                                            t(en, "리포트를 받는 중입니다…", "Loading the report…"),
                                            17.,
                                        ));
                                    });
                                }
                                return;
                            };
                            if facts(ui, data, en) {
                                ui.add_space(18.);
                            }
                            let summary = summary_text(&report.title, &data.summary);
                            if summary.trim().is_empty() {
                                ui.weak(t(
                                    en,
                                    "NAVER에 요약이 없습니다. 내용은 PDF로 보세요.",
                                    "NAVER has no summary; see the PDF.",
                                ));
                            } else {
                                page_kit::prose(ui, reading, summary);
                            }
                            ui.add_space(22.);
                            page_kit::meta(
                                ui,
                                t(
                                    en,
                                    "증권사가 NAVER 증권에 올린 요약입니다. 전체 내용은 PDF에 있습니다.",
                                    "The broker's summary as posted to NAVER Finance. The PDF has the full report.",
                                ),
                            );
                        });
                });
            });
        page_kit::settle_scroll(ui.ctx(), &output);
        act
    });
    if retry {
        a.research.refresh();
    }
    if full {
        if let Some(detail) = &detail.data {
            let opening = crate::md_reader::Opening {
                source: crate::md_reader::Source::Text(format!(
                    "broker:{:?}:{}",
                    report.category, report.id
                )),
                title: report.title.clone(),
                byline: meta.to_owned(),
                overline: t(a.prefs.english, "증권사 리포트", "Broker report").to_owned(),
                text: crate::reading_tools::plain_markdown(summary_text(
                    &report.title,
                    &detail.summary,
                )),
                pdf: None,
                images: Vec::new(),
            };
            crate::md_reader::open(a, ui.ctx(), opening);
        }
    }
    output
}

/// The broker's summary without a first line that only repeats the title
/// above it, as NAVER's usually opens.
fn summary_text<'a>(title: &str, summary: &'a str) -> &'a str {
    let squeezed = |text: &str| text.split_whitespace().collect::<String>();
    let title = squeezed(title);
    let summary = summary.trim_start();
    let (first, rest) = summary.split_once('\n').unwrap_or((summary, ""));
    if !title.is_empty() && squeezed(first) == title {
        rest
    } else {
        summary
    }
}

// ---------------------------------------------------------------------------
// Company page: the 증권사 리포트 tab

fn company_save(en: bool) -> (&'static str, &'static str) {
    (
        t(en, "리포트 탭에 저장", "Save to Reports"),
        t(
            en,
            "PDF를 받아 이 종목의 리포트 탭에 저장합니다. 증권사 · 작성일 · 투자의견 · 목표주가가 함께 들어갑니다.",
            "Downloads the PDF to this company's Reports tab with the broker, date, rating and target.",
        ),
    )
}

/// The reports of one company, newest first.
pub(crate) fn company_list(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    s: &Stock,
    list: &Listing,
    state: &State<Listing>,
) {
    let en = a.prefs.english;
    let mut act = None;
    let statuses: Vec<Status> = list
        .items
        .iter()
        .map(|report| broker_reports_save::status(a, report))
        .collect();
    egui::ScrollArea::vertical()
        .id_salt(("stock-reports-naver", &s.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (report, status) in list.items.iter().zip(&statuses) {
                let meta = format!("{} · {}", report.broker, day(en, report.date));
                if let Some(chosen) = row(ui, report, "", &meta, status, company_save(en), en) {
                    act = Some(chosen);
                }
            }
            if (list.more || state.loading) && more_button(ui, en, state.loading) {
                act = Some(Act::More);
            }
            coverage(ui, en);
            ui.add_space(12.);
        });
    match act {
        Some(Act::Open(report)) => a.news_view.report = Some(report),
        Some(Act::Save(report)) => broker_reports_save::save(a, report, Some(s.id.clone())),
        Some(Act::OpenSaved(saved)) => broker_reports_save::open(a, &saved),
        Some(Act::More) => a.research.more(&list.source),
        None => {}
    }
}

/// One of the company's reports, opened from the list.
pub(crate) fn company_reader(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock, report: &Report) {
    let en = a.prefs.english;
    notice(a, ui);
    let meta = format!("{} · {}", report.broker, long_day(en, report.date));
    let back = t(en, "‹ 리포트 목록", "‹ Reports");
    match reader(a, ui, report, back, &meta, company_save(en), false) {
        Some(ReaderAct::Back) => a.news_view.report = None,
        Some(ReaderAct::Act(Act::Save(report))) => {
            broker_reports_save::save(a, report, Some(s.id.clone()));
        }
        Some(ReaderAct::Act(Act::OpenSaved(saved))) => broker_reports_save::open(a, &saved),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Research library: 증권사 리포트

fn chapter_save(en: bool, report: &Report) -> (&'static str, &'static str) {
    match report.category {
        Category::Company => (
            t(en, "리포트 탭에 저장", "Save to Reports"),
            t(
                en,
                "PDF를 받아 이 종목의 리포트 탭에 저장합니다. 앱에 없는 종목은 어느 목록에도 없는 종목으로 만듭니다.",
                "Downloads the PDF to the company's Reports tab; a company not in the app is added on no list.",
            ),
        ),
        _ => (
            t(en, "보관함에 저장", "Save to archive"),
            t(
                en,
                "PDF를 받아 리포트 보관함에 저장합니다. 증권사 · 작성일 · 분류가 함께 들어갑니다.",
                "Downloads the PDF to the report archive with the broker, date and type.",
            ),
        ),
    }
}

/// What stands before a chapter row's title: the company of a company
/// report, the industry of an industry report.
fn chapter_lead(report: &Report) -> &str {
    match report.category {
        Category::Company => &report.name,
        Category::Industry => &report.sector,
        _ => "",
    }
}

/// What a chapter row says under its title: the board, unless the lead
/// already says what the report is about, and the broker.
fn chapter_meta(en: bool, report: &Report) -> String {
    match report.category {
        Category::Company | Category::Industry => report.broker.clone(),
        other => format!("{} · {}", other.label(en), report.broker),
    }
}

/// Reports whose title, broker, company or industry hold every word.
fn matches(report: &Report, words: &[String], en: bool) -> bool {
    if words.is_empty() {
        return true;
    }
    let text = format!(
        "{} {} {} {} {} {}",
        report.title,
        report.broker,
        report.name,
        report.code,
        report.sector,
        report.category.label(en)
    )
    .to_lowercase();
    words.iter().all(|word| text.contains(word.as_str()))
}

/// Esc closes a report open in the chapter. Typing in a box, an open menu
/// or a dialog keeps it.
pub(crate) fn keys(a: &mut Atlas, ctx: &egui::Context) {
    if a.broker_view.reading.is_none()
        // An open 읽기 설정 or 더보기 takes Esc first.
        || a.desk.reading_settings
        || crate::document_viewer::reader_actions_open(ctx)
        || a.prefs.page != Page::Research
        || !a.prefs.layout.research_reports
        || a.active_stock.is_some()
        || a.editor.is_some()
        || a.palette
        || a.desk.quick
        || a.desk.ime_preedit
        || ctx.wants_keyboard_input()
        || ctx.memory(|memory| memory.any_popup_open())
    {
        return;
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        a.broker_view.reading = None;
    }
}

/// The research library's 증권사 리포트: the whole market's reports, one
/// row of NAVER's boards above the list.
pub(crate) fn chapter(a: &mut Atlas, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    if let Some(report) = a.broker_view.reading.clone() {
        notice(a, ui);
        let mut meta = format!("{} · {}", report.broker, long_day(en, report.date));
        let lead = match report.category {
            Category::Company if !report.name.is_empty() => {
                format!("{} ({})", report.name, report.code)
            }
            Category::Company => report.code.clone(),
            Category::Industry => report.sector.clone(),
            other => other.label(en).to_owned(),
        };
        if !lead.is_empty() {
            meta = format!("{lead} · {meta}");
        }
        // The same ‹ 목록 as the library's and the inbox's other readers.
        let back = t(en, "‹ 목록", "‹ List");
        let company = report.category == Category::Company;
        let save = chapter_save(en, &report);
        match reader(a, ui, &report, back, &meta, save, company) {
            Some(ReaderAct::Back) => a.broker_view.reading = None,
            Some(ReaderAct::Act(Act::Save(report))) => broker_reports_save::save(a, report, None),
            Some(ReaderAct::Act(Act::OpenSaved(saved))) => broker_reports_save::open(a, &saved),
            Some(ReaderAct::Company) => {
                let message = crate::themes_view::opened_message(en, &report.name);
                let id = broker_reports_save::company(a, &report.code, &report.name, message);
                crate::workspace::open_stock(a, &id);
            }
            _ => {}
        }
        return;
    }
    // Every board is read for its count; the list shows the one picked, or
    // all of them newest first.
    let board = a.broker_view.board;
    let sources: Vec<Source> = Category::BOARDS
        .iter()
        .map(|c| Source::Market(*c))
        .collect();
    let states: Vec<State<Listing>> = sources.iter().map(|s| a.research.list(s)).collect();
    let shown: Vec<usize> = (0..sources.len())
        .filter(|&i| board.is_none_or(|board| Category::BOARDS[i] == board))
        .collect();
    let loading = shown.iter().any(|&i| states[i].loading);
    let fetched = shown
        .iter()
        .filter_map(|&i| states[i].data.as_ref().map(|l| l.fetched))
        .max();
    let count = |i: usize| states[i].data.as_ref().map_or(0, |l| l.items.len());
    let mut refresh = false;
    ui.horizontal_wrapped(|ui| {
        let total = (0..sources.len()).map(count).sum();
        if page_kit::tab_pill(ui, t(en, "전체", "All"), total, board.is_none()).clicked() {
            a.broker_view.board = None;
        }
        for (i, category) in Category::BOARDS.iter().enumerate() {
            let on = board == Some(*category);
            if page_kit::tab_pill(ui, category.label(en), count(i), on).clicked() {
                a.broker_view.board = Some(*category);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = t(en, "새로고침", "Refresh");
            let response = ui
                .add_enabled(!loading, egui::Button::new(label))
                .on_hover_text(t(
                    en,
                    "NAVER 증권에서 지금 다시 받습니다. 이 화면을 보는 동안 10분이 지난 목록은 저절로 다시 받습니다.",
                    "Read from NAVER now. While this page is open, lists are read again once ten minutes old.",
                ));
            crate::ui_audit::mark_scrolled(ui, &response, label, "button");
            refresh = response.clicked();
            if loading {
                ui.spinner();
            } else if let Some(fetched) = fetched {
                let at = fetched
                    .with_timezone(&crate::quotes::seoul())
                    .format("%H:%M")
                    .to_string();
                ui.weak(if en {
                    format!("Read {at}")
                } else {
                    format!("{at} 받음")
                });
            }
        });
    });
    ui.add_space(8.);
    let search = ui.add(
        egui::TextEdit::singleline(&mut a.broker_view.query)
            .hint_text(t(
                en,
                "제목 · 증권사 · 종목 · 업종으로 찾기",
                "Find by title, broker, company or industry",
            ))
            .desired_width(ui.available_width().min(420.)),
    );
    crate::ui_audit::mark_scrolled(ui, &search, "broker-search", "textbox");
    ui.add_space(8.);
    notice(a, ui);
    let any_data = shown.iter().any(|&i| states[i].data.is_some());
    if !any_data {
        let failed = shown.iter().all(|&i| states[i].failed);
        if waiting(ui, en, failed) {
            refresh = true;
        }
        if refresh {
            a.research.refresh();
        }
        return;
    }
    let stale = shown
        .iter()
        .filter(|&&i| states[i].failed)
        .filter_map(|&i| states[i].data.as_ref().map(|l| l.fetched))
        .min();
    if let Some(fetched) = stale {
        let at = fetched
            .with_timezone(&crate::quotes::seoul())
            .format("%m-%d %H:%M")
            .to_string();
        let text = if en {
            format!("Could not refresh · showing the list from {at}")
        } else {
            format!("새로 받지 못했습니다 · {at}에 받은 목록입니다")
        };
        if page_kit::banner(
            ui,
            &text,
            ui.visuals().warn_fg_color,
            t(en, "다시 시도", "Try again"),
        ) {
            refresh = true;
        }
        ui.add_space(8.);
    }
    let words: Vec<String> = a
        .broker_view
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut items: Vec<Report> = shown
        .iter()
        .filter_map(|&i| states[i].data.as_ref())
        .flat_map(|list| list.items.iter().cloned())
        .filter(|report| matches(report, &words, en))
        .collect();
    broker_reports::sort(&mut items);
    let more = shown
        .iter()
        .any(|&i| states[i].data.as_ref().is_some_and(|l| l.more));
    let statuses: Vec<Status> = items
        .iter()
        .map(|report| broker_reports_save::status(a, report))
        .collect();
    let mut act = None;
    egui::ScrollArea::vertical()
        .id_salt(("broker-chapter", board))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if items.is_empty() {
                if words.is_empty() {
                    page_kit::empty(
                        ui,
                        t(en, "올라온 리포트가 없습니다", "No reports yet"),
                        t(
                            en,
                            "NAVER 증권에 이 분야의 리포트가 아직 없습니다. 새로고침으로 다시 확인할 수 있습니다.",
                            "NAVER lists no reports here yet. Refresh checks again.",
                        ),
                    );
                } else {
                    page_kit::empty(
                        ui,
                        t(en, "찾는 리포트가 없습니다", "No matching reports"),
                        t(
                            en,
                            "받은 리포트에서만 찾습니다. 다른 말로 찾거나 더 보기로 지난 리포트를 받아 보세요.",
                            "Only reports received so far are searched. Try other words or More.",
                        ),
                    );
                }
            }
            let mut last_day = None;
            for (report, status) in items.iter().zip(&statuses) {
                if last_day != Some(report.date) {
                    ui.add_space(if last_day.is_none() { 8. } else { 22. });
                    last_day = Some(report.date);
                    ui.label(
                        theme::headline(day(en, report.date), 17.)
                            .color(ui.visuals().strong_text_color()),
                    );
                    ui.add_space(6.);
                    page_kit::rule(ui);
                }
                let meta = chapter_meta(en, report);
                let save = chapter_save(en, report);
                let lead = chapter_lead(report);
                if let Some(chosen) = row(ui, report, lead, &meta, status, save, en) {
                    act = Some(chosen);
                }
            }
            if (more || loading) && more_button(ui, en, loading) {
                act = Some(Act::More);
            }
            coverage(ui, en);
            ui.add_space(12.);
        });
    match act {
        Some(Act::Open(report)) => a.broker_view.reading = Some(report),
        Some(Act::Save(report)) => broker_reports_save::save(a, report, None),
        Some(Act::OpenSaved(saved)) => broker_reports_save::open(a, &saved),
        Some(Act::More) => {
            for &i in &shown {
                if states[i].data.as_ref().is_some_and(|l| l.more) {
                    a.research.more(&sources[i]);
                }
            }
        }
        None => {}
    }
    if refresh {
        a.research.refresh();
    }
}

/// Puts invented reports in place for the screen audit: each domestic
/// company's own list and the market's boards.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reset(a: &mut Atlas, failure: Option<bool>) {
    let now = Utc::now();
    let mut lists = Vec::new();
    let mut market = Vec::new();
    for stock in a.stocks.iter().filter(|s| !s.deleted) {
        if let Some(code) = crate::stock_news_view::code_of(stock) {
            let mut sample = broker_reports::sample(&code, &stock.name, now);
            market = sample.split_off(1);
            lists.extend(sample);
        }
    }
    if market.is_empty() {
        market = broker_reports::sample("900020", "새솔정밀", now).split_off(1);
    }
    lists.extend(market);
    a.research.install(lists);
    if let Some(keep) = failure {
        for category in Category::BOARDS {
            a.research.install_failure(&Source::Market(category), keep);
        }
    }
    a.broker_view = Chapter::default();
    a.broker_saves.notice = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_read_as_today_yesterday_this_year_or_a_full_date() {
        let today = today();
        assert_eq!(day(false, today), "오늘");
        assert_eq!(day(true, today.pred_opt().unwrap()), "Yesterday");
        let earlier = NaiveDate::from_ymd_opt(today.year() - 1, 3, 4).unwrap();
        assert_eq!(day(false, earlier), format!("{}.03.04", today.year() - 1));
        assert_eq!(won(false, 48_000), "48,000원");
    }

    fn chapter_texts(ctx: &egui::Context, a: &mut Atlas) -> Vec<String> {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 1400.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| chapter(a, ui));
            },
        );
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn rows_lead_with_the_company_or_industry_and_days_head_in_the_title_face() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        a.research
            .install(broker_reports::sample("900010", "가온소재", Utc::now()).split_off(1));
        let mut accent = egui::Color32::TRANSPARENT;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 1400.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    accent = ui.visuals().hyperlink_color;
                    chapter(&mut a, ui);
                });
            },
        );
        let galleys: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.clone()),
                _ => None,
            })
            .collect();
        let semibold = egui::FontFamily::Name("studio-semibold".into());
        for (lead, title) in [
            ("반도체", "가상 반도체 업황: 재고 조정의 끝"),
            ("가상전자", "가상전자, 메모리 가격 반등의 첫 신호"),
        ] {
            let galley = galleys
                .iter()
                .find(|g| g.text() == format!("{lead} {title}"))
                .unwrap_or_else(|| panic!("{lead} {title}"));
            let sections = &galley.job.sections;
            assert_eq!(sections.len(), 2);
            assert_eq!(sections[0].format.color, accent);
            assert_eq!(sections[0].format.font_id.size, TITLE_SIZE);
            assert_eq!(sections[0].format.font_id.family, semibold);
            assert_ne!(sections[1].format.color, accent);
            assert!(sections[1].leading_space > 0.);
        }
        let plain = galleys
            .iter()
            .find(|g| g.text() == "가상 11월 물가: 근원 압력은 여전")
            .unwrap();
        assert_eq!(plain.job.sections.len(), 1);
        let today = galleys.iter().find(|g| g.text() == "오늘").unwrap();
        let font = &today.job.sections[0].format.font_id;
        assert_eq!(font.size, 17.);
        assert_eq!(font.family, semibold);
    }

    #[test]
    fn the_chapter_shows_the_market_reports_by_board_and_filter() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown.iter().any(|t| t == "리포트를 받는 중입니다…"));
        a.research
            .install(broker_reports::sample("900010", "가온소재", Utc::now()).split_off(1));
        // One row of NAVER's boards, all of them at first, newest first.
        let shown = chapter_texts(&ctx, &mut a);
        for label in [
            "전체10",
            "시황1",
            "투자전략1",
            "경제분석1",
            "채권분석1",
            "산업분석2",
            "종목분석4",
        ] {
            assert!(shown.iter().any(|t| t == label), "{label} {shown:?}");
        }
        assert!(!shown.iter().any(|t| t.starts_with("매크로")), "{shown:?}");
        for title in [
            "가상 11월 물가: 근원 압력은 여전",
            "가상 채권 데일리",
            "반도체 가상 반도체 업황: 재고 조정의 끝",
            "가상전자 가상전자, 메모리 가격 반등의 첫 신호",
        ] {
            assert!(shown.iter().any(|t| t == title), "{title}");
        }
        assert!(shown.iter().any(|t| t == "보관함에 저장"));
        assert!(shown.iter().any(|t| t == "리포트 탭에 저장"));
        a.broker_view.board = Some(Category::Debenture);
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown.iter().any(|t| t == "가상 채권 데일리"));
        assert!(!shown
            .iter()
            .any(|t| t == "가상 11월 물가: 근원 압력은 여전"));
        a.broker_view.board = Some(Category::Industry);
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown
            .iter()
            .any(|t| t == "반도체 가상 반도체 업황: 재고 조정의 끝"));
        assert!(shown.iter().any(|t| t == "가상증권"));
        assert!(!shown.iter().any(|t| t == "가상 채권 데일리"));
        a.broker_view.board = Some(Category::Company);
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown
            .iter()
            .any(|t| t == "가상전자 가상전자, 메모리 가격 반등의 첫 신호"));
        assert!(shown.iter().any(|t| t == "리포트 탭에 저장"));
        assert!(shown.iter().any(|t| t == "더 보기"));
        a.broker_view.query = "없는 검색어".into();
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown.iter().any(|t| t == "찾는 리포트가 없습니다"));
        a.broker_view.query.clear();
        let report = a
            .research
            .list(&Source::Market(Category::Company))
            .data
            .unwrap()
            .items[0]
            .clone();
        a.broker_view.reading = Some(report);
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown.iter().any(|t| t == "종목 화면 열기"));
        assert!(shown.iter().any(|t| t == "목표주가"));
        assert!(shown
            .iter()
            .any(|t| t.starts_with("가상전자 (900030) · 모의증권 · ")));
        // A failed refresh keeps the earlier list under a warning.
        a.broker_view.reading = None;
        a.research
            .install_failure(&Source::Market(Category::Company), true);
        let shown = chapter_texts(&ctx, &mut a);
        assert!(shown
            .iter()
            .any(|t| t.starts_with("새로 받지 못했습니다 · ")));
        assert!(shown
            .iter()
            .any(|t| t == "가상전자 가상전자, 메모리 가격 반등의 첫 신호"));
    }

    #[test]
    fn a_summary_leaves_out_a_first_line_that_repeats_the_title() {
        let title = "FcRn으로  류마티스를 누르다";
        assert_eq!(
            summary_text(title, "FcRn으로 류마티스를 누르다\n\n첫 줄\n둘째 줄"),
            "\n첫 줄\n둘째 줄"
        );
        assert_eq!(
            summary_text(title, "다른 첫 줄\n둘째 줄"),
            "다른 첫 줄\n둘째 줄"
        );
        assert_eq!(summary_text(title, "FcRn으로 류마티스를 누르다"), "");
        assert_eq!(summary_text("", "\n첫 줄"), "첫 줄");
    }

    #[test]
    fn a_report_reads_in_a_centred_column_at_the_reading_size() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        a.research
            .install(broker_reports::sample("900010", "가온소재", Utc::now()).split_off(1));
        let report = a
            .research
            .list(&Source::Market(Category::Company))
            .data
            .unwrap()
            .items[0]
            .clone();
        a.broker_view.reading = Some(report.clone());
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1900., 1100.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| chapter(&mut a, ui));
            },
        );
        let shown: Vec<(String, egui::Rect, f32)> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                    text.galley.job.sections[0].format.font_id.size,
                )),
                _ => None,
            })
            .collect();
        let find = |wanted: &str| {
            shown
                .iter()
                .find(|(text, ..)| text == wanted)
                .unwrap_or_else(|| panic!("{wanted}: {shown:?}"))
                .clone()
        };
        let reading = page_kit::Reading::of(&a.prefs.layout);
        // The summary opens with the title; it shows once, as the heading.
        assert_eq!(
            shown
                .iter()
                .filter(|(text, ..)| *text == report.title)
                .count(),
            1
        );
        let title = find(&report.title);
        assert_eq!(title.2, reading.display());
        let first = find("화면 점검용 가상 요약입니다. 실제 증권사의 리포트나 의견이 아닙니다.");
        let second = find("둘째 문단은 줄바꿈이 그대로 보이는지 확인합니다.");
        assert_eq!((first.2, second.2), (reading.size, reading.size));
        assert!(second.1.top() > first.1.bottom(), "paragraphs apart");
        // One column of the reading width in the middle of the 1900 room,
        // the title and the text inside the article's padding.
        let left = 950. - reading.column() / 2.;
        assert!(
            (title.1.left() - left - f32::from(page_kit::READING_PAD)).abs() < 2.,
            "{} {left}",
            title.1.left()
        );
        assert!(first.1.left() >= left + f32::from(page_kit::READING_PAD) - 1.);
        assert!(first.1.right() <= left + reading.column());
    }

    #[test]
    fn the_filter_needs_every_word_in_title_broker_company_or_industry() {
        let sample = broker_reports::sample("900010", "가온소재", Utc::now());
        let company = &sample[0].items[0];
        let industry = &sample[2].items[0];
        let words = |q: &str| {
            q.split_whitespace()
                .map(str::to_lowercase)
                .collect::<Vec<_>>()
        };
        assert!(matches(company, &words("가온 가상증권"), false));
        assert!(matches(company, &words("900010"), false));
        assert!(!matches(company, &words("가온 반도체"), false));
        assert!(matches(industry, &words("반도체"), false));
        assert!(matches(industry, &words("산업분석"), false));
        assert_eq!(chapter_lead(company), "가온소재");
        assert_eq!(chapter_meta(false, company), "가상증권");
        assert_eq!(chapter_lead(industry), "반도체");
        assert_eq!(chapter_meta(false, industry), "가상증권");
        let economy = &sample[3].items[0];
        assert_eq!(chapter_lead(economy), "");
        assert_eq!(chapter_meta(false, economy), "경제분석 · 모의증권");
    }
}

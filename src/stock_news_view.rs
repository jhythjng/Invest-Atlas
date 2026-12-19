//! 종목 화면의 **뉴스**, **공시**, **증권사 리포트** 탭과 개요 탭의 세 카드.
//!
//! 뉴스 제목은 NAVER 뉴스 원문을 브라우저로 열고, 공시 제목은 본문을 앱 안에서
//! 연다. **근거로 남기기**는 제목, 출처, 날짜, 링크(공시는 받은 본문)를 담은 연구
//! 노트를 만든다. 외부로 보내는 것은 종목 코드와 쪽 번호, 공시 번호뿐이다.
//! 증권사 리포트 탭은 NAVER 증권에 올라온 증권사 리포트를 보여 주고, 앱 안에서
//! 투자의견 · 목표주가와 요약을 연 뒤 PDF를 리포트 탭에 저장한다.
use crate::{
    app::Atlas,
    broker_reports::{Report, Source},
    broker_reports_view,
    domain::{Kind, Stock},
    page_kit,
    stock_news::{Item, List, Part},
    theme,
    themes::State,
};
use chrono::{DateTime, Datelike, Utc};
use eframe::egui::{self, RichText};

/// The company page tabs of news, filings and brokers' reports.
pub(crate) const NEWS_TAB: usize = 12;
pub(crate) const FILINGS_TAB: usize = 13;
pub(crate) const REPORTS_TAB: usize = 14;

/// Whether a company page tab is one of these.
pub(crate) fn owns(tab: usize) -> bool {
    matches!(tab, NEWS_TAB | FILINGS_TAB | REPORTS_TAB)
}
/// Items each overview card shows.
const CARD_NEWS: usize = 5;
const CARD_FILINGS: usize = 5;
const CARD_REPORTS: usize = 5;
/// Filing text copied into a research note.
const NOTE_CHARS: usize = 6_000;

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

#[derive(Default)]
pub(crate) struct View {
    /// Only news whose title has the company's name.
    named: bool,
    /// The filing open in the reader, as (code, filing number).
    reading: Option<(String, String)>,
    notice: Option<String>,
    /// The report open in the reader.
    pub report: Option<Report>,
}

/// Esc closes an open filing or report. Typing in a box, an open menu or a
/// dialog keeps it.
pub(crate) fn keys(a: &mut Atlas, ctx: &egui::Context) {
    let open = match a.desk.tab {
        FILINGS_TAB => a.news_view.reading.is_some(),
        REPORTS_TAB => a.news_view.report.is_some(),
        _ => false,
    };
    if !open
        // An open 읽기 설정 or 더보기 takes Esc first.
        || a.desk.reading_settings
        || crate::document_viewer::reader_actions_open(ctx)
        || a.editor.is_some()
        || !matches!(a.prefs.page, crate::app::Page::Stocks(_))
        || a.active_stock.is_none()
        || a.palette
        || a.desk.quick
        || a.desk.ime_preedit
        || ctx.wants_keyboard_input()
        || ctx.memory(|memory| memory.any_popup_open())
    {
        return;
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        if a.desk.tab == REPORTS_TAB {
            a.news_view.report = None;
        } else {
            a.news_view.reading = None;
        }
    }
}

/// The code NAVER knows the company by, if it is a domestic listing.
pub(crate) fn code_of(s: &Stock) -> Option<String> {
    let code = s.ticker.trim().to_ascii_uppercase();
    (crate::stock_suggest::domestic(s) && crate::stock_news::supported(&code)).then_some(code)
}

fn when(en: bool, at: DateTime<Utc>) -> String {
    let local = at.with_timezone(&crate::quotes::seoul());
    let now = Utc::now().with_timezone(&crate::quotes::seoul());
    let today = now.date_naive();
    let day = local.date_naive();
    let format = match (day == today, day.year() == today.year(), en) {
        (true, _, false) => "오늘 %H:%M",
        (true, _, true) => "Today %H:%M",
        (false, true, false) => "%-m월 %-d일 %H:%M",
        (false, true, true) => "%b %-d %H:%M",
        (false, false, _) => "%Y.%m.%d",
    };
    local.format(format).to_string()
}

fn squeezed(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

/// Whether a title names the company.
fn names(title: &str, company: &str) -> bool {
    let company = squeezed(company);
    !company.is_empty() && squeezed(title).contains(&company)
}

/// Makes a research note on the company from an article or filing.
fn keep(a: &mut Atlas, s: &Stock, part: Part, item: &Item, body: Option<&str>) {
    let en = a.prefs.english;
    let at = item
        .published
        .with_timezone(&crate::quotes::seoul())
        .format("%Y-%m-%d %H:%M")
        .to_string();
    let mut text = String::new();
    let source = match part {
        Part::News => {
            if !item.summary.is_empty() {
                text.push_str(&format!("> {}\n\n", item.summary));
            }
            text.push_str(&format!(
                "- {}: {} · {at}\n- {}: {}\n",
                t(en, "출처", "Source"),
                item.source,
                t(en, "원문", "Article"),
                item.url
            ));
            format!("NAVER 증권 뉴스 · {} · {at} · {}", item.source, item.url)
        }
        Part::Filings => {
            text.push_str(&format!(
                "- {}: {} · {at} · NAVER 증권\n",
                t(en, "공시", "Filing"),
                item.source
            ));
            if let Some(body) = body {
                let cut = body.char_indices().nth(NOTE_CHARS).map(|(at, _)| at);
                text.push_str(&format!("\n## {}\n\n", t(en, "공시 내용", "Filing text")));
                text.push_str(&body[..cut.unwrap_or(body.len())]);
                if cut.is_some() {
                    text.push_str(t(en, "\n\n…(이하 생략)", "\n\n… (cut)"));
                }
                text.push('\n');
            }
            format!(
                "NAVER 증권 공시 · {} · {at} · {} {}",
                item.source,
                t(en, "공시 번호", "filing no."),
                item.id
            )
        }
    };
    a.new_document_for(Kind::Note, Some(s.id.clone()));
    if let Some(doc) = &mut a.editor {
        doc.title = item.title.clone();
        doc.body = text;
        doc.sources = source;
    }
}

/// A stale-list strip with the time of the list shown. True on Try again.
fn stale(ui: &mut egui::Ui, en: bool, fetched: DateTime<Utc>) -> bool {
    let text = if en {
        format!(
            "Could not refresh · showing the list from {}",
            when(en, fetched)
        )
    } else {
        format!(
            "새로 받지 못했습니다 · {}에 받은 목록입니다",
            when(en, fetched)
        )
    };
    let retry = page_kit::banner(
        ui,
        &text,
        ui.visuals().warn_fg_color,
        t(en, "다시 시도", "Try again"),
    );
    ui.add_space(8.);
    retry
}

/// The news, filings or brokers' reports tab of a company page, as
/// `a.desk.tab` says.
pub(crate) fn tab(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock) {
    let en = a.prefs.english;
    let shows = a.desk.tab;
    let Some(code) = code_of(s) else {
        page_kit::empty(
            ui,
            match shows {
                FILINGS_TAB => t(
                    en,
                    "해외 종목 공시는 아직 받지 않습니다",
                    "Filings for foreign listings are not available yet",
                ),
                REPORTS_TAB => t(
                    en,
                    "해외 종목 리포트는 아직 받지 않습니다",
                    "Reports for foreign listings are not available yet",
                ),
                _ => t(
                    en,
                    "해외 종목 뉴스는 아직 받지 않습니다",
                    "News for foreign listings is not available yet",
                ),
            },
            t(
                en,
                "코스피 · 코스닥 · 코넥스 종목(6자리 코드)의 NAVER 증권 뉴스, 공시, 증권사 리포트를 보여 줍니다. 종목 정보에서 국가나 거래소가 국내로, 코드가 6자리로 적혀 있는지 확인하세요.",
                "Shows NAVER news, filings and brokers' reports for KOSPI, KOSDAQ and KONEX stocks with six-character codes. Check the country, exchange and code in the company details.",
            ),
        );
        return;
    };
    match shows {
        REPORTS_TAB => reports_tab(a, ui, s, &code),
        FILINGS_TAB => list_tab(a, ui, s, &code, Part::Filings),
        _ => list_tab(a, ui, s, &code, Part::News),
    }
}

/// The row above a list: what it holds and how many, then Refresh and the
/// time it was read. The news list adds its name filter. True on Refresh.
fn toolbar(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    label: &str,
    count: Option<usize>,
    (loading, fetched): (bool, Option<DateTime<Utc>>),
    filter: bool,
) -> bool {
    let en = a.prefs.english;
    let mut refresh = false;
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        let title = match (count, en) {
            (Some(count), false) => format!("{label} {count}건"),
            (Some(count), true) => format!("{label} {count}"),
            (None, _) => label.to_owned(),
        };
        ui.label(theme::headline(&title, 16.));
        if filter {
            ui.add_space(12.);
            let label = t(en, "제목에 종목명 있는 것만", "Name in the title only");
            let check = ui
                .checkbox(&mut a.news_view.named, label)
                .on_hover_text(t(
                    en,
                    "시장 전체를 다룬 기사처럼 이 종목이 잠깐 언급된 기사를 뺍니다.",
                    "Leaves out articles that only mention the company in passing.",
                ));
            crate::ui_audit::mark_scrolled(ui, &check, label, "checkbox");
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = t(en, "새로고침", "Refresh");
            let response = ui
                .add_enabled(!loading, egui::Button::new(label))
                .on_hover_text(t(
                    en,
                    "NAVER 증권에서 지금 다시 받습니다. 종목 화면을 열면 10분이 지난 목록은 저절로 다시 받습니다.",
                    "Read from NAVER now. Opening the page reads a list again once it is ten minutes old.",
                ));
            crate::ui_audit::mark_scrolled(ui, &response, label, "button");
            refresh = response.clicked();
            if loading {
                ui.spinner();
            } else if let Some(fetched) = fetched {
                ui.weak(if en {
                    format!("Read {}", when(en, fetched))
                } else {
                    format!("{} 받음", when(en, fetched))
                });
            }
        });
    });
    ui.add_space(8.);
    refresh
}

/// The 뉴스 or 공시 tab: the list, or the filing open in the reader.
fn list_tab(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock, code: &str, part: Part) {
    let en = a.prefs.english;
    if part == Part::Filings {
        if let Some((reading, id)) = a.news_view.reading.clone() {
            if reading == code {
                filing_reader(a, ui, s, code, &id);
                return;
            }
            a.news_view.reading = None;
        }
    }
    let state = a.news.list(code, part);
    let mut refresh = toolbar(
        a,
        ui,
        part.label(en),
        state.data.as_ref().map(|list| list.items.len()),
        (state.loading, state.data.as_ref().map(|list| list.fetched)),
        part == Part::News,
    );
    if let Some(notice) = a.news_view.notice.clone() {
        if page_kit::banner(
            ui,
            &notice,
            ui.visuals().hyperlink_color,
            t(en, "닫기", "Close"),
        ) {
            a.news_view.notice = None;
        }
        ui.add_space(8.);
    }
    let Some(list) = state.data.clone() else {
        if waiting(ui, en, state.failed, part) {
            refresh = true;
        }
        if refresh {
            a.news.refresh();
        }
        return;
    };
    if state.failed && stale(ui, en, list.fetched) {
        refresh = true;
    }
    if list.items.is_empty() {
        page_kit::empty(
            ui,
            match part {
                Part::News => t(en, "최근 뉴스가 없습니다", "No recent news"),
                Part::Filings => t(en, "최근 공시가 없습니다", "No recent filings"),
            },
            t(
                en,
                "NAVER 증권에 이 종목의 글이 없습니다. 새로고침으로 다시 확인할 수 있습니다.",
                "NAVER lists nothing for this company. Refresh checks again.",
            ),
        );
    } else {
        rows(a, ui, s, code, &list, &state);
    }
    if refresh {
        a.news.refresh();
    }
}

/// The 증권사 리포트 tab: the list, or the report open in the reader.
fn reports_tab(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock, code: &str) {
    let en = a.prefs.english;
    if let Some(report) = a.news_view.report.clone() {
        if report.code == code {
            broker_reports_view::company_reader(a, ui, s, &report);
            return;
        }
        a.news_view.report = None;
    }
    let state = a.research.list(&Source::Stock(code.to_owned()));
    let refresh = toolbar(
        a,
        ui,
        t(en, "리포트", "Reports"),
        state.data.as_ref().map(|list| list.items.len()),
        (state.loading, state.data.as_ref().map(|list| list.fetched)),
        false,
    );
    reports_part(a, ui, s, &state, refresh);
}

/// The company's reports as NAVER lists them.
fn reports_part(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    s: &Stock,
    state: &State<crate::broker_reports::Listing>,
    mut refresh: bool,
) {
    let en = a.prefs.english;
    broker_reports_view::notice(a, ui);
    match state.data.clone() {
        None => {
            if broker_reports_view::waiting(ui, en, state.failed) {
                refresh = true;
            }
        }
        Some(list) => {
            if state.failed && stale(ui, en, list.fetched) {
                refresh = true;
            }
            if list.items.is_empty() {
                page_kit::empty(
                    ui,
                    t(
                        en,
                        "NAVER 증권에 올라온 리포트가 없습니다",
                        "NAVER Finance lists no reports",
                    ),
                    t(
                        en,
                        "모든 증권사가 NAVER 증권에 리포트를 올리지는 않습니다. 새로고침으로 다시 확인할 수 있습니다.",
                        "Not every broker posts to NAVER Finance. Refresh checks again.",
                    ),
                );
            } else {
                broker_reports_view::company_list(a, ui, s, &list, state);
            }
        }
    }
    if refresh {
        a.research.refresh();
    }
}

/// A quiet card while nothing has been received yet. True on Try again.
fn waiting(ui: &mut egui::Ui, en: bool, failed: bool, part: Part) -> bool {
    let mut retry = false;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(24, 22))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if failed {
                ui.label(theme::headline(
                    match part {
                        Part::News => t(en, "뉴스를 받지 못했습니다", "Could not load the news"),
                        Part::Filings => {
                            t(en, "공시를 받지 못했습니다", "Could not load the filings")
                        }
                    },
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
                        match part {
                            Part::News => t(en, "뉴스를 받는 중입니다…", "Loading the news…"),
                            Part::Filings => {
                                t(en, "공시를 받는 중입니다…", "Loading the filings…")
                            }
                        },
                        17.,
                    ));
                });
            }
        });
    retry
}

enum Act {
    Open(usize),
    Keep(usize),
    More,
}

fn rows(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock, code: &str, list: &List, state: &State<List>) {
    let en = a.prefs.english;
    let part = list.part;
    let filtered = part == Part::News && a.news_view.named;
    let shown: Vec<usize> = (0..list.items.len())
        .filter(|&i| !filtered || names(&list.items[i].title, &s.name))
        .collect();
    let mut act = None;
    egui::ScrollArea::vertical()
        .id_salt(("stock-news", code, part as usize))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if shown.is_empty() {
                page_kit::empty(
                    ui,
                    &if en {
                        format!("No headline names {}", s.name)
                    } else {
                        format!("제목에 ‘{}’이(가) 들어간 뉴스가 없습니다", s.name)
                    },
                    &if en {
                        format!("Clear the filter to see all {} articles.", list.items.len())
                    } else {
                        format!(
                            "필터를 끄면 받은 뉴스 {}건을 모두 봅니다.",
                            list.items.len()
                        )
                    },
                );
            }
            for &index in &shown {
                let item = &list.items[index];
                if let Some(chosen) = row(ui, part, item, en) {
                    act = Some(match chosen {
                        true => Act::Keep(index),
                        false => Act::Open(index),
                    });
                }
            }
            if list.more || state.loading {
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    let label = t(en, "더 보기", "More");
                    let response = ui
                        .add_enabled(!state.loading, egui::Button::new(label))
                        .on_hover_text(t(
                            en,
                            "더 지난 글을 한 쪽 더 받습니다.",
                            "Read one more page of older items.",
                        ));
                    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
                    if response.clicked() {
                        act = Some(Act::More);
                    }
                    if state.loading {
                        ui.spinner();
                    }
                });
            }
            ui.add_space(12.);
        });
    match act {
        Some(Act::Open(index)) => {
            let item = &list.items[index];
            match part {
                Part::News => ui.ctx().open_url(egui::OpenUrl::new_tab(&item.url)),
                Part::Filings => {
                    a.news_view.reading = Some((code.to_owned(), item.id.clone()));
                }
            }
        }
        Some(Act::Keep(index)) => {
            let body = match part {
                Part::Filings => a.news.body(code, &list.items[index].id).data,
                Part::News => None,
            };
            keep(
                a,
                s,
                part,
                &list.items[index],
                body.as_deref().map(String::as_str),
            );
        }
        Some(Act::More) => a.news.more(code, part),
        None => {}
    }
}

/// One article or filing. `Some(false)` opens it, `Some(true)` keeps it.
fn row(ui: &mut egui::Ui, part: Part, item: &Item, en: bool) -> Option<bool> {
    let mut chosen = None;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.add_space(8.);
            ui.horizontal_top(|ui| {
                let button = 116.;
                let text_width = (ui.available_width() - button).max(160.);
                ui.allocate_ui_with_layout(
                    egui::vec2(text_width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(text_width);
                        let hint = match part {
                            Part::News => t(
                                en,
                                "브라우저에서 기사를 엽니다",
                                "Open the article in the browser",
                            ),
                            Part::Filings => t(en, "공시 본문을 엽니다", "Open the filing"),
                        };
                        let title = ui
                            .add(
                                egui::Label::new(theme::headline(&item.title, 15.5))
                                    .wrap()
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(if part == Part::News {
                                format!("{hint}\n{}", item.url)
                            } else {
                                hint.to_owned()
                            });
                        if title.hovered() {
                            let rect = title.rect;
                            ui.painter().hline(
                                rect.x_range(),
                                rect.bottom() - 1.,
                                egui::Stroke::new(1.5_f32, ui.visuals().hyperlink_color),
                            );
                        }
                        crate::ui_audit::mark_scrolled(ui, &title, &item.title, "button");
                        if title.clicked() {
                            chosen = Some(false);
                        }
                        let meta = if item.source.is_empty() {
                            when(en, item.published)
                        } else {
                            format!("{} · {}", item.source, when(en, item.published))
                        };
                        ui.label(
                            RichText::new(meta)
                                .size(12.5)
                                .color(ui.visuals().weak_text_color()),
                        );
                        if !item.summary.is_empty() {
                            let mut job = egui::text::LayoutJob::simple(
                                item.summary.clone(),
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
                    let label = t(en, "근거로 남기기", "Keep as note");
                    let response = ui.small_button(label).on_hover_text(match part {
                        Part::News => t(
                            en,
                            "제목, 언론사, 날짜, 링크를 담은 연구 노트를 만듭니다",
                            "Makes a research note with the title, press, date and link",
                        ),
                        Part::Filings => t(
                            en,
                            "제목, 날짜와 받은 공시 본문을 담은 연구 노트를 만듭니다",
                            "Makes a research note with the title, date and the filing text",
                        ),
                    });
                    crate::ui_audit::mark_scrolled(
                        ui,
                        &response,
                        &format!("{} {label}", item.title),
                        "button",
                    );
                    if response.clicked() {
                        chosen = Some(true);
                    }
                });
            });
            ui.add_space(8.);
            page_kit::rule(ui);
        },
    );
    chosen
}

/// One filing's text, read from NAVER when opened.
fn filing_reader(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock, code: &str, id: &str) {
    let en = a.prefs.english;
    let reading = page_kit::Reading::of(&a.prefs.layout);
    let list = a.news.list(code, Part::Filings).data;
    let item = list
        .as_ref()
        .and_then(|l| l.items.iter().find(|i| i.id == id))
        .cloned();
    let body = a.news.body(code, id);
    let (mut back, mut kept, mut retry, mut full) = (false, false, false, false);
    crate::reading_tools::card(ui, |ui| {
        use crate::reading_tools::{Action, Bar};
        // The bar every post screen has.
        let mut bar = Bar::new("filing");
        bar.back = Some((
            t(en, "‹ 공시 목록", "‹ Filings"),
            t(
                en,
                "공시 목록으로 돌아갑니다 (Esc)",
                "Back to the filings (Esc)",
            ),
        ));
        bar.tools = body.data.is_some();
        if body.data.is_some() {
            bar.actions
                .push(Action::new(t(en, "근거로 남기기", "Keep as note")).hint(t(
                    en,
                    "제목, 날짜와 받은 공시 본문을 담은 연구 노트를 만듭니다",
                    "Makes a research note with the title, date and the filing text",
                )));
        }
        let picked = crate::reading_tools::bar(ui, &mut (), bar, |_, _| {}, |_, _| {});
        back = picked.back;
        kept = picked.action.is_some();
        full = picked.fullscreen;
        let spacing = ui.spacing().item_spacing;
        // One column of the reading width in the middle, scrolled as a whole.
        let output = egui::ScrollArea::vertical()
            .id_salt(("filing-text", code, id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                page_kit::reading_column(ui, reading.column(), |ui| {
                    egui::Frame::new()
                        .inner_margin(page_kit::article_margin())
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = spacing;
                            if let Some(item) = &item {
                                crate::reading_tools::heading(
                                    ui,
                                    reading,
                                    t(en, "공시", "Filing"),
                                    &item.title,
                                    None,
                                    |ui| {
                                        page_kit::meta(
                                            ui,
                                            &format!("{} · {}", item.source, when(en, item.published)),
                                        )
                                    },
                                );
                            }
                            let Some(text) = &body.data else {
                                if body.failed {
                                    ui.label(theme::headline(
                                        t(en, "공시 본문을 받지 못했습니다", "Could not load the filing"),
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
                                            t(en, "공시 본문을 받는 중입니다…", "Loading the filing…"),
                                            17.,
                                        ));
                                    });
                                }
                                return;
                            };
                            page_kit::prose(ui, reading, text);
                            ui.add_space(22.);
                            page_kit::meta(
                                ui,
                                t(
                                    en,
                                    "NAVER 증권이 제공하는 공시 본문을 글자로 옮긴 것입니다. 표는 한 줄에 칸을 · 로 나누어 보여 줍니다.",
                                    "Text of the filing as NAVER provides it. Table cells are separated by dots.",
                                ),
                            );
                        });
                });
            });
        page_kit::settle_scroll(ui.ctx(), &output);
    });
    if back {
        a.news_view.reading = None;
    } else if kept {
        if let (Some(item), Some(text)) = (&item, &body.data) {
            keep(a, s, Part::Filings, item, Some(text));
        }
    }
    if retry {
        a.news.refresh();
    }
    if full {
        if let (Some(item), Some(text)) = (&item, &body.data) {
            let opening = crate::md_reader::Opening {
                source: crate::md_reader::Source::Text(format!("filing:{code}:{id}")),
                title: item.title.clone(),
                byline: format!("{} · {}", item.source, when(en, item.published)),
                overline: t(en, "공시", "Filing").to_owned(),
                text: crate::reading_tools::plain_markdown(text),
                pdf: None,
                images: Vec::new(),
            };
            crate::md_reader::open(a, ui.ctx(), opening);
        }
    }
}

/// The overview cards of a domestic company: the latest news, filings and
/// brokers' reports, each in its own card with a link to its tab.
pub(crate) fn cards(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock) {
    let Some(code) = code_of(s) else {
        return;
    };
    let en = a.prefs.english;
    let mut open = None;
    let mut reading = None;
    let mut report = None;
    for part in Part::ALL {
        let state = a.news.list(&code, part);
        let (tab, limit, link) = match part {
            Part::News => (
                NEWS_TAB,
                CARD_NEWS,
                t(en, "뉴스 탭에서 모두 보기 →", "See all in the News tab →"),
            ),
            Part::Filings => (
                FILINGS_TAB,
                CARD_FILINGS,
                t(
                    en,
                    "공시 탭에서 모두 보기 →",
                    "See all in the Filings tab →",
                ),
            ),
        };
        let status = (
            state.loading,
            state.failed,
            state.data.as_ref().map(|l| l.fetched),
        );
        let all = card(ui, en, part.label(en), status, link, |ui| {
            match &state.data {
                Some(list) if !list.items.is_empty() => {
                    for item in list.items.iter().take(limit) {
                        let hover = match part {
                            Part::News => format!("{}\n{}", item.title, item.source),
                            Part::Filings => item.title.clone(),
                        };
                        if card_row(ui, &item.title, &when(en, item.published), hover).clicked() {
                            match part {
                                Part::News => ui.ctx().open_url(egui::OpenUrl::new_tab(&item.url)),
                                Part::Filings => reading = Some(item.id.clone()),
                            }
                        }
                    }
                }
                Some(_) => {
                    ui.weak(match part {
                        Part::News => t(en, "최근 뉴스가 없습니다", "No recent news"),
                        Part::Filings => t(en, "최근 공시가 없습니다", "No recent filings"),
                    });
                }
                None => card_waiting(ui, en, state.failed),
            }
        });
        if all {
            open = Some(tab);
        }
        ui.add_space(8.);
    }
    let reports = a.research.list(&Source::Stock(code.clone()));
    let status = (
        reports.loading,
        reports.failed,
        reports.data.as_ref().map(|l| l.fetched),
    );
    let link = t(
        en,
        "증권사 리포트 탭에서 모두 보기 →",
        "See all in the Broker reports tab →",
    );
    let title = t(en, "증권사 리포트", "Broker reports");
    let all = card(ui, en, title, status, link, |ui| match &reports.data {
        Some(list) if !list.items.is_empty() => {
            for item in list.items.iter().take(CARD_REPORTS) {
                // Broker and day sit where the news times do.
                let meta = format!(
                    "{} · {}",
                    item.broker,
                    broker_reports_view::day(en, item.date)
                );
                let hover = format!(
                    "{}\n{}",
                    item.title,
                    t(
                        en,
                        "투자의견 · 목표주가와 요약을 봅니다",
                        "See the rating, target and summary",
                    )
                );
                if card_row(ui, &item.title, &meta, hover).clicked() {
                    report = Some(item.clone());
                }
            }
        }
        Some(_) => {
            ui.weak(t(
                en,
                "NAVER 증권에 올라온 리포트가 없습니다",
                "NAVER Finance lists no reports",
            ));
        }
        None => card_waiting(ui, en, reports.failed),
    });
    if all {
        open = Some(REPORTS_TAB);
    }
    // A link to a tab shows its list, closing a filing or report left open.
    match open {
        Some(FILINGS_TAB) => a.news_view.reading = None,
        Some(REPORTS_TAB) => a.news_view.report = None,
        _ => {}
    }
    if let Some(id) = reading {
        a.news_view.reading = Some((code.clone(), id));
        open = Some(FILINGS_TAB);
    }
    if let Some(report) = report {
        a.news_view.report = Some(report);
        open = Some(REPORTS_TAB);
    }
    if let Some(tab) = open {
        crate::research_view::select_company_tab(a, tab);
    }
}

/// One overview card: its title with the time of the list, the rows, and a
/// link to its tab. True when the link was clicked.
fn card(
    ui: &mut egui::Ui,
    en: bool,
    title: &str,
    (loading, failed, fetched): (bool, bool, Option<DateTime<Utc>>),
    link: &str,
    rows: impl FnOnce(&mut egui::Ui),
) -> bool {
    theme::panel(ui)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::headline(title, 19.));
                if loading {
                    ui.spinner();
                } else if let Some(fetched) = fetched {
                    let text = match (failed, en) {
                        (true, false) => format!("새로 받지 못함 · {} 목록", when(en, fetched)),
                        (true, true) => format!("Not refreshed · list from {}", when(en, fetched)),
                        (false, false) => format!("{} 받음", when(en, fetched)),
                        (false, true) => format!("Read {}", when(en, fetched)),
                    };
                    ui.weak(text);
                }
            });
            ui.add_space(4.);
            rows(ui);
            ui.add_space(4.);
            let response = ui.link(link);
            crate::ui_audit::mark_scrolled(ui, &response, link, "button");
            response.clicked()
        })
        .inner
}

/// A card row: the title on the left and `meta` at the right edge, so the
/// times line up whatever their width.
fn card_row(ui: &mut egui::Ui, title: &str, meta: &str, hover: String) -> egui::Response {
    let row = egui::Layout::right_to_left(egui::Align::Center);
    let size = egui::vec2(ui.available_width(), 18.);
    let response = ui
        .allocate_ui_with_layout(size, row, |ui| {
            ui.weak(meta);
            ui.add_space(12.);
            let left = egui::Layout::left_to_right(egui::Align::Center);
            ui.with_layout(left, |ui| {
                ui.add(
                    egui::Label::new(title)
                        .truncate()
                        .sense(egui::Sense::click()),
                )
            })
            .inner
        })
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hover);
    crate::ui_audit::mark_scrolled(ui, &response, title, "button");
    response
}

fn card_waiting(ui: &mut egui::Ui, en: bool, failed: bool) {
    ui.weak(if failed {
        t(en, "받지 못했습니다", "Could not load")
    } else {
        t(en, "받는 중…", "Loading…")
    });
}

/// Puts invented news and filings in place for the screen audit.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reset(a: &mut Atlas, failure: Option<bool>) {
    let mut lists = Vec::new();
    for stock in a.stocks.iter().filter(|s| !s.deleted) {
        if let Some(code) = code_of(stock) {
            lists.extend(crate::stock_news::sample(&code, &stock.name, Utc::now()));
        }
    }
    let codes: Vec<String> = lists.iter().map(|l| l.code.clone()).collect();
    a.news.install(lists);
    broker_reports_view::audit_reset(a, None);
    for code in codes {
        a.news
            .install_body(&code, "900000", crate::stock_news::SAMPLE_BODY);
        if let Some(keep) = failure {
            a.news.install_failure(&code, Part::News, keep);
        }
    }
    a.news_view = View::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_filter_ignores_spaces_and_case() {
        assert!(names("[특징주] 가상 기업, 신고가", "가상기업"));
        assert!(names("NAVER 클라우드 성장", "naver"));
        assert!(!names("코스피 마감 시황", "가상기업"));
        assert!(!names("아무 제목", " "));
    }

    fn headless() -> (tempfile::TempDir, egui::Context, Atlas, Stock) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let stock = Stock {
            name: "가상기업".into(),
            ticker: "900010".into(),
            exchange: "KOSDAQ".into(),
            ..Stock::default()
        };
        a.stocks.push(stock.clone());
        a.news
            .install(crate::stock_news::sample("900010", "가상기업", Utc::now()));
        a.desk.tab = NEWS_TAB;
        (dir, ctx, a, stock)
    }

    fn texts(ctx: &egui::Context, a: &mut Atlas, s: &Stock) -> Vec<String> {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 900.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| tab(a, ui, s));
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
    fn the_news_and_filings_tabs_each_list_their_own_items() {
        let (_dir, ctx, mut a, s) = headless();
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "뉴스 4건"), "{shown:?}");
        assert!(shown
            .iter()
            .any(|t| t == "가상 로봇 부품주 일제히 강세…수요 회복 기대"));
        // Filings and reports have tabs of their own.
        assert!(!shown
            .iter()
            .any(|t| t == "가상기업 단일판매ㆍ공급계약체결(가상)"));
        assert!(!shown.iter().any(|t| t.starts_with("리포트")));
        assert!(shown.iter().any(|t| t.starts_with("가상일보 · ")));
        assert!(shown.iter().any(|t| t == "더 보기"));
        a.news_view.named = true;
        let shown = texts(&ctx, &mut a, &s);
        assert!(!shown.iter().any(|t| t.contains("가상 로봇 부품주")));
        assert!(shown
            .iter()
            .any(|t| t == "[가상 특징주] 가상기업 장중 신고가"));
        a.desk.tab = FILINGS_TAB;
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "공시 3건"), "{shown:?}");
        assert!(shown
            .iter()
            .any(|t| t == "가상기업 단일판매ㆍ공급계약체결(가상)"));
        assert!(!shown.iter().any(|t| t == "더 보기"));
        assert!(!shown.iter().any(|t| t.contains("[가상 특징주]")));
        // The name filter belongs to the news tab.
        assert!(!shown.iter().any(|t| t == "제목에 종목명 있는 것만"));
        // An open filing shows its text in place of the list.
        a.news
            .install_body("900010", "900000", crate::stock_news::SAMPLE_BODY);
        a.news_view.reading = Some(("900010".into(), "900000".into()));
        let shown = texts(&ctx, &mut a, &s);
        // Each line of the filing is a paragraph of its own.
        for line in [
            "1. 판매ㆍ공급계약 내용 · 가상 협동로봇용 감속기",
            "2. 계약금액 · 12,000,000,000원",
            "화면 점검용 가상 공시입니다. 실제 회사나 계약이 아닙니다.",
        ] {
            assert!(shown.iter().any(|t| t == line), "{line}: {shown:?}");
        }
        assert!(shown.iter().any(|t| t == "‹ 공시 목록"));
        // The news tab still shows its list; Esc there leaves the filing.
        a.desk.tab = NEWS_TAB;
        let shown = texts(&ctx, &mut a, &s);
        assert!(!shown.iter().any(|t| t == "‹ 공시 목록"));
        assert!(a.news_view.reading.is_some());
    }

    /// Where each text of the overview cards was painted.
    fn card_texts(ctx: &egui::Context, a: &mut Atlas, s: &Stock) -> Vec<(String, egui::Rect)> {
        card_frame(ctx, a, s, Vec::new())
    }

    /// One frame of the overview cards with the given input.
    fn card_frame(
        ctx: &egui::Context,
        a: &mut Atlas,
        s: &Stock,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640., 600.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| cards(a, ui, s));
            },
        );
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_card_lines_up_times_on_the_right_and_titles_on_the_left() {
        let (_dir, ctx, mut a, s) = headless();
        let now = Utc::now();
        let mut lists = crate::stock_news::sample("900010", "가상기업", now);
        // Times of every width: today, earlier this year or last, years ago.
        let ages = [0, 40, 800, 3, 0];
        for (item, days) in lists
            .iter_mut()
            .flat_map(|list| list.items.iter_mut().take(3))
            .zip(ages)
        {
            item.published = now - chrono::Duration::days(days);
        }
        let times: Vec<String> = lists
            .iter()
            .flat_map(|list| {
                let limit = match list.part {
                    Part::News => CARD_NEWS,
                    Part::Filings => CARD_FILINGS,
                };
                list.items.iter().take(limit)
            })
            .map(|item| when(false, item.published))
            .collect();
        let titles: Vec<String> = lists
            .iter()
            .flat_map(|list| list.items.iter().take(2))
            .map(|item| item.title.clone())
            .collect();
        a.news.install(lists);
        card_texts(&ctx, &mut a, &s);
        let shown = card_texts(&ctx, &mut a, &s);
        let edges = |wanted: &[String], edge: fn(&egui::Rect) -> f32| -> Vec<f32> {
            shown
                .iter()
                .filter(|(text, _)| wanted.contains(text))
                .map(|(_, rect)| edge(rect))
                .collect()
        };
        let rights = edges(&times, |rect| rect.right());
        assert_eq!(rights.len(), times.len(), "{shown:?}");
        assert!(
            rights.iter().all(|x| (x - rights[0]).abs() < 0.5),
            "{rights:?}"
        );
        assert!(rights[0] <= 640.);
        let lefts = edges(&titles, |rect| rect.left());
        assert_eq!(lefts.len(), titles.len(), "{shown:?}");
        assert!(
            lefts.iter().all(|x| (x - lefts[0]).abs() < 0.5),
            "{lefts:?}"
        );
    }

    /// Clicks a painted text of the overview cards.
    fn click_card(ctx: &egui::Context, a: &mut Atlas, s: &Stock, at: egui::Pos2) {
        card_frame(ctx, a, s, vec![egui::Event::PointerMoved(at)]);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        card_frame(ctx, a, s, vec![button(true)]);
        card_frame(ctx, a, s, vec![button(false)]);
    }

    #[test]
    fn news_filings_and_reports_each_have_a_card_and_a_tab() {
        let (_dir, ctx, mut a, s) = headless();
        let now = Utc::now();
        let research = crate::broker_reports::sample("900010", "가상기업", now);
        let reports = research[0].items.clone();
        a.research.install(research);
        card_texts(&ctx, &mut a, &s);
        let shown = card_texts(&ctx, &mut a, &s);
        let find = |text: &str| shown.iter().find(|(t, _)| t == text).map(|(_, r)| *r);
        // Three cards in order, each with its title and its own link.
        let cards = [
            ("뉴스", "뉴스 탭에서 모두 보기 →"),
            ("공시", "공시 탭에서 모두 보기 →"),
            ("증권사 리포트", "증권사 리포트 탭에서 모두 보기 →"),
        ];
        let mut above = 0.;
        for (title, link) in cards {
            let title = find(title).unwrap_or_else(|| panic!("{title}: {shown:?}"));
            let link = find(link).unwrap_or_else(|| panic!("{link}: {shown:?}"));
            assert!(above < title.top() && title.bottom() < link.top());
            above = link.bottom();
        }
        let news = &a.news.list("900010", Part::News).data.unwrap().items;
        let filings = &a.news.list("900010", Part::Filings).data.unwrap().items;
        let between = |text: &str, from: &str, to: &str| {
            let at = find(text).unwrap().center().y;
            find(from).unwrap().bottom() < at && at < find(to).unwrap().top()
        };
        assert!(between(&news[0].title, "뉴스", "뉴스 탭에서 모두 보기 →"));
        assert!(between(
            &filings[0].title,
            "공시",
            "공시 탭에서 모두 보기 →"
        ));
        assert!(between(
            &reports[0].title,
            "증권사 리포트",
            "증권사 리포트 탭에서 모두 보기 →"
        ));
        // Up to five: all three of the sample.
        assert!(find(&reports[1].title).is_some());
        assert!(find(&reports[2].title).is_some(), "three of up to five");
        // Broker and day end where the news times end.
        let day = format!(
            "{} · {}",
            reports[0].broker,
            broker_reports_view::day(false, reports[0].date)
        );
        let time = find(&when(false, news[0].published)).unwrap();
        assert!((find(&day).unwrap().right() - time.right()).abs() < 0.5);
        // A filing title opens it in the 공시 tab.
        click_card(&ctx, &mut a, &s, find(&filings[0].title).unwrap().center());
        assert_eq!(a.desk.tab, FILINGS_TAB);
        let open = Some(("900010".to_owned(), filings[0].id.clone()));
        assert_eq!(a.news_view.reading, open);
        // A report title opens it in the 증권사 리포트 tab; the filing stays
        // open in its own tab.
        click_card(&ctx, &mut a, &s, find(&reports[1].title).unwrap().center());
        assert_eq!(a.desk.tab, REPORTS_TAB);
        assert_eq!(a.news_view.report.as_ref(), Some(&reports[1]));
        assert_eq!(a.news_view.reading, open);
        let shown_tab = texts(&ctx, &mut a, &s);
        assert!(shown_tab.iter().any(|t| t == &reports[1].title));
        assert!(shown_tab.iter().any(|t| t == "목표주가"));
        assert!(!shown_tab.iter().any(|t| t == "‹ 공시 목록"));
        // A card's link shows its tab's list, closing what was left open.
        click_card(
            &ctx,
            &mut a,
            &s,
            find("공시 탭에서 모두 보기 →").unwrap().center(),
        );
        assert_eq!(a.desk.tab, FILINGS_TAB);
        assert_eq!(a.news_view.reading, None);
        let link = find("증권사 리포트 탭에서 모두 보기 →").unwrap().center();
        click_card(&ctx, &mut a, &s, link);
        assert_eq!(a.desk.tab, REPORTS_TAB);
        assert!(a.news_view.report.is_none());
        let shown_tab = texts(&ctx, &mut a, &s);
        assert!(shown_tab.iter().any(|t| t == "리포트 3건"), "{shown_tab:?}");
        click_card(
            &ctx,
            &mut a,
            &s,
            find("뉴스 탭에서 모두 보기 →").unwrap().center(),
        );
        assert_eq!(a.desk.tab, NEWS_TAB);
        // A company with no reports on NAVER says so.
        a.research.install(vec![crate::broker_reports::Listing {
            items: Vec::new(),
            ..crate::broker_reports::sample("900010", "가상기업", now).remove(0)
        }]);
        let shown = card_texts(&ctx, &mut a, &s);
        assert!(shown
            .iter()
            .any(|(t, _)| t == "NAVER 증권에 올라온 리포트가 없습니다"));
    }

    #[test]
    fn a_foreign_company_or_a_failed_first_read_explains_itself() {
        let (_dir, ctx, mut a, s) = headless();
        let foreign = Stock {
            name: "Example Inc".into(),
            ticker: "AAPL".into(),
            exchange: "NASDAQ".into(),
            country: "US".into(),
            ..Stock::default()
        };
        let shown = texts(&ctx, &mut a, &foreign);
        assert!(shown
            .iter()
            .any(|t| t == "해외 종목 뉴스는 아직 받지 않습니다"));
        a.desk.tab = REPORTS_TAB;
        let shown = texts(&ctx, &mut a, &foreign);
        assert!(shown
            .iter()
            .any(|t| t == "해외 종목 리포트는 아직 받지 않습니다"));
        a.desk.tab = NEWS_TAB;
        a.news.install_failure("900010", Part::News, false);
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "뉴스를 받지 못했습니다"));
        assert!(shown.iter().any(|t| t == "다시 시도"));
        a.news
            .install(crate::stock_news::sample("900010", "가상기업", Utc::now()));
        a.news.install_failure("900010", Part::News, true);
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown
            .iter()
            .any(|t| t.starts_with("새로 받지 못했습니다 · ")));
        assert!(shown
            .iter()
            .any(|t| t == "[가상 특징주] 가상기업 장중 신고가"));
    }

    #[test]
    fn keeping_an_article_or_filing_makes_a_note_on_the_company() {
        let (_dir, _ctx, mut a, s) = headless();
        let lists = crate::stock_news::sample("900010", "가상기업", Utc::now());
        let article = &lists[0].items[0];
        keep(&mut a, &s, Part::News, article, None);
        let doc = a.editor.clone().unwrap();
        assert_eq!(doc.kind, Kind::Note);
        assert_eq!(doc.title, article.title);
        assert_eq!(doc.stock_ids, vec![s.id.clone()]);
        assert!(doc.body.contains(&article.url) && doc.body.contains("가상경제"));
        assert!(doc.body.starts_with("> 화면 점검용"));
        assert!(doc.sources.starts_with("NAVER 증권 뉴스 · 가상경제 · "));
        let filing = &lists[1].items[0];
        let long = format!(
            "{}\n{}",
            crate::stock_news::SAMPLE_BODY,
            "가".repeat(NOTE_CHARS)
        );
        keep(&mut a, &s, Part::Filings, filing, Some(&long));
        let doc = a.editor.clone().unwrap();
        assert_eq!(doc.title, filing.title);
        assert!(doc.body.contains("## 공시 내용") && doc.body.contains("계약금액"));
        assert!(doc.body.trim_end().ends_with("…(이하 생략)"));
        assert!(doc.sources.contains("공시 번호 900000"));
    }

    #[test]
    fn the_reports_tab_lists_the_company_reports_and_opens_one() {
        let (_dir, ctx, mut a, s) = headless();
        a.research.install(crate::broker_reports::sample(
            "900010",
            "가상기업",
            Utc::now(),
        ));
        a.desk.tab = REPORTS_TAB;
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "리포트 3건"), "{shown:?}");
        assert!(shown
            .iter()
            .any(|t| t == "가상기업, 가상 수주가 이끄는 이익 개선"));
        assert!(shown.iter().any(|t| t.starts_with("가상증권 · ")));
        assert!(shown.iter().any(|t| t == "리포트 탭에 저장"));
        assert!(shown
            .iter()
            .any(|t| t.starts_with("NAVER 증권에 올라온 리포트만")));
        // The news filter and the news belong to the news tab.
        assert!(!shown.iter().any(|t| t == "제목에 종목명 있는 것만"));
        assert!(!shown.iter().any(|t| t.contains("[가상 특징주]")));
        let report = a
            .research
            .list(&Source::Stock("900010".into()))
            .data
            .unwrap()
            .items[0]
            .clone();
        a.news_view.report = Some(report);
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "‹ 리포트 목록"));
        assert!(shown.iter().any(|t| t == "목표주가"));
        assert!(shown.iter().any(|t| t == "48,000원"));
        assert!(shown.iter().any(|t| t == "+31.5%"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "PDF 열기"));
        // A report of another company is not shown on this one.
        let mut other = a.news_view.report.clone().unwrap();
        other.code = "900099".into();
        a.news_view.report = Some(other);
        let shown = texts(&ctx, &mut a, &s);
        assert!(a.news_view.report.is_none());
        assert!(shown.iter().any(|t| t == "리포트 탭에 저장"));
        // Nothing yet, then a failed first read.
        a.research.install(Vec::new());
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "리포트를 받는 중입니다…"));
        a.research
            .install_failure(&Source::Stock("900010".into()), false);
        let shown = texts(&ctx, &mut a, &s);
        assert!(shown.iter().any(|t| t == "리포트를 받지 못했습니다"));
    }

    #[test]
    fn esc_closes_only_what_the_tab_shows() {
        let (_dir, ctx, mut a, s) = headless();
        a.prefs.page = crate::app::Page::Stocks(false);
        a.active_stock = Some(s.id.clone());
        let report =
            crate::broker_reports::sample("900010", "가상기업", Utc::now())[0].items[0].clone();
        a.news_view.reading = Some(("900010".into(), "900000".into()));
        a.news_view.report = Some(report);
        let esc = |ctx: &egui::Context, a: &mut Atlas| {
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| keys(a, ctx),
            );
        };
        // The news tab has nothing open of its own.
        esc(&ctx, &mut a);
        assert!(a.news_view.reading.is_some() && a.news_view.report.is_some());
        a.desk.tab = REPORTS_TAB;
        esc(&ctx, &mut a);
        assert!(a.news_view.reading.is_some() && a.news_view.report.is_none());
        a.desk.tab = FILINGS_TAB;
        esc(&ctx, &mut a);
        assert!(a.news_view.reading.is_none());
    }

    #[test]
    fn times_read_as_today_this_year_or_a_date() {
        let now = Utc::now();
        assert!(when(false, now).starts_with("오늘 "));
        assert!(when(true, now).starts_with("Today "));
        let old = now - chrono::Duration::days(800);
        assert_eq!(when(false, old).len(), "2024.01.01".len());
    }
}

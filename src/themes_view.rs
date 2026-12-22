//! 테마 화면. 첫 화면은 테마(또는 업종)마다 오늘 평균 등락률을 색 타일로 늘어놓고,
//! 타일을 누르면 그 묶음에 든 종목 표가 열린다. **전체 종목**은 코스피·코스닥 전
//! 종목 표다. 표의 종목을 누르면 종목 화면이 열린다(저장하지 않은 종목은 어느
//! 목록에도 없는 종목으로 저장한다). 시세는 `themes::Book`이 받아 둔다.
use crate::{
    app::{Atlas, Command, Page},
    market_pulse::signed,
    page_kit, quotes, theme,
    themes::{Board, Detail, Group, Industries, Member, Overview, State},
};
use chrono::{DateTime, Utc};
use eframe::egui::{self, pos2, vec2, Align2, FontId, Rect, RichText, Sense, Stroke};
use std::collections::HashMap;

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

/// Order of the tiles on the first screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Order {
    #[default]
    Strong,
    Weak,
    Size,
    Name,
}

impl Order {
    const ALL: [Self; 4] = [Self::Strong, Self::Weak, Self::Size, Self::Name];

    fn label(self, en: bool) -> &'static str {
        match self {
            Self::Strong => t(en, "많이 오른 순", "Biggest gain"),
            Self::Weak => t(en, "많이 내린 순", "Biggest loss"),
            Self::Size => t(en, "종목 많은 순", "Most companies"),
            Self::Name => t(en, "이름순", "Name"),
        }
    }
}

/// Sort column of a group's company table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Column {
    Name,
    /// The whole market's industry column.
    Industry,
    Price,
    #[default]
    Rate,
    Value,
    Cap,
}

pub(crate) struct View {
    board: Board,
    /// The group whose companies are on screen.
    open: Option<(Board, u32)>,
    order: Order,
    query: String,
    /// Sort column and direction of a group's table and of the whole market's.
    sort: (Column, bool),
    market_sort: (Column, bool),
    notice: Option<String>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            board: Board::Theme,
            open: None,
            order: Order::Strong,
            query: String::new(),
            sort: (Column::Rate, true),
            market_sort: (Column::Cap, true),
            notice: None,
        }
    }
}

impl View {
    /// Back to the tiles from a group.
    pub(crate) fn back(&mut self) {
        self.open = None;
        self.notice = None;
    }
}

/// Opens one group from another screen. A name no list knows any more is put
/// in the search box, so the reader sees what was looked for.
pub(crate) fn open_group(a: &mut Atlas, board: Board, name: &str, no: Option<u32>) {
    a.navigate(Page::Themes);
    let known = a
        .themes
        .list(board)
        .data
        .and_then(|list| list.groups.iter().find(|g| g.name == name).map(|g| g.no));
    a.themes_view.board = board;
    a.themes_view.notice = None;
    match known.or(no) {
        Some(no) => a.themes_view.open = Some((board, no)),
        None => {
            a.themes_view.open = None;
            a.themes_view.query = name.to_owned();
        }
    }
}

/// The board or the open group, for the name of the screen in a note.
pub(crate) fn place(a: &Atlas) -> String {
    let view = &a.themes_view;
    let board = |board: Board| match board {
        Board::Theme => "테마",
        Board::Industry => "업종",
        Board::Market => "전체 종목",
    };
    match view.open {
        Some((of, no)) => match a.themes.group_name(of, no) {
            Some(name) => format!("{} · {name}", board(of)),
            None => board(of).to_owned(),
        },
        None => board(view.board).to_owned(),
    }
}

/// The user's own industry and theme articles on the group shown, or a way
/// to start one.
fn articles(a: &mut Atlas, ui: &mut egui::Ui, board: Board, no: u32, name: &str) {
    use crate::domain::{Topic, TopicSource};
    let source = match board {
        Board::Theme => TopicSource::Theme,
        Board::Industry => TopicSource::Industry,
        Board::Market => return,
    };
    let en = a.prefs.english;
    let topic = Topic {
        source,
        name: name.to_owned(),
        no: Some(no),
    };
    let count = crate::article_topics::counts(a).map_or(0, |counts| counts.of(&topic));
    let (label, hint) = if count > 0 {
        (
            if en {
                format!("My articles {count}")
            } else {
                format!("내 분석글 {count}건")
            },
            t(
                en,
                "리서치 라이브러리에서 이 분류의 글만 모아 봅니다",
                "Shows your articles on this group in the research library",
            ),
        )
    } else {
        (
            t(en, "＋ 분석글 올리기", "＋ Add article").to_owned(),
            t(
                en,
                "이 분류를 붙인 새 글을 리서치 라이브러리에서 씁니다",
                "Starts an article on this group in the research library",
            ),
        )
    };
    let button = ui.button(&label).on_hover_text(hint);
    crate::ui_audit::mark(ui, &button, &label, "button");
    if button.clicked() {
        crate::research_library::open_topic(a, topic, count == 0);
    }
    ui.add_space(10.);
}

fn on_page(a: &Atlas) -> bool {
    a.prefs.page == Page::Themes && a.active_stock.is_none()
}

/// Esc goes back from a group to the tiles. Typing in a box, an open menu or
/// a dialog keeps it.
pub(crate) fn keys(a: &mut Atlas, ctx: &egui::Context) {
    if !on_page(a)
        || a.themes_view.open.is_none()
        || a.palette
        || a.desk.quick
        || a.desk.ime_preedit
        || ctx.wants_keyboard_input()
        || ctx.memory(|memory| memory.any_popup_open())
    {
        return;
    }
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        a.themes_view.back();
    }
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    match a.themes_view.open {
        Some((board, no)) => detail(a, ui, board, no),
        None => overview(a, ui),
    }
}

/// What the back button of a company page opened from here says: the group
/// or the tab it was opened from.
pub(crate) fn back_label(a: &Atlas) -> String {
    let en = a.prefs.english;
    let name = match a.themes_view.open {
        Some((board, no)) => a
            .themes
            .group_name(board, no)
            .unwrap_or_else(|| board.label(en).to_owned()),
        None => a.themes_view.board.label(en).to_owned(),
    };
    format!("‹ {name}")
}

/// Why NAVER puts a company in the themes read so far, as (theme, reason);
/// on a page opened from a theme, that theme comes first.
pub(crate) fn notes(a: &Atlas, ticker: &str) -> Vec<(String, String)> {
    let ticker = ticker.trim();
    if ticker.is_empty() {
        return Vec::new();
    }
    let from = a
        .themes_view
        .open
        .filter(|_| a.desk.company_origin == Some(Page::Themes));
    a.themes.reasons(ticker, from)
}

fn when(en: bool, fetched: DateTime<Utc>) -> String {
    let local = fetched.with_timezone(&quotes::seoul());
    let today = Utc::now().with_timezone(&quotes::seoul()).date_naive();
    match (local.date_naive() == today, en) {
        (true, false) => local.format("오늘 %H:%M").to_string(),
        (true, true) => local.format("Today %H:%M").to_string(),
        (false, false) => local.format("%-m월 %-d일 %H:%M").to_string(),
        (false, true) => local.format("%b %-d %H:%M").to_string(),
    }
}

fn percent(rate: f64) -> String {
    if rate == 0. {
        "0.00%".into()
    } else {
        format!("{}%", signed(rate, 2))
    }
}

/// Groups matching the search, in the chosen order.
fn arrange<'g>(groups: &'g [Group], query: &str, order: Order) -> Vec<&'g Group> {
    let needle: String = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let mut shown: Vec<&Group> = groups
        .iter()
        .filter(|group| {
            needle.is_empty()
                || group
                    .name
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .flat_map(char::to_lowercase)
                    .collect::<String>()
                    .contains(&needle)
        })
        .collect();
    match order {
        Order::Strong => shown.sort_by(|a, b| b.rate.total_cmp(&a.rate)),
        Order::Weak => shown.sort_by(|a, b| a.rate.total_cmp(&b.rate)),
        Order::Size => shown.sort_by(|a, b| b.total.cmp(&a.total).then(b.rate.total_cmp(&a.rate))),
        Order::Name => shown.sort_by(|a, b| a.name.cmp(&b.name)),
    }
    shown
}

/// Rising, flat and falling shares of a group as a thin bar on a track.
fn breadth(ui: &egui::Ui, rect: Rect, rise: u32, steady: u32, fall: u32, local: bool) {
    let painter = ui.painter();
    painter.rect_filled(rect, 1.5, ui.visuals().extreme_bg_color);
    let total = (rise + steady + fall) as f32;
    if total <= 0. {
        return;
    }
    let mut left = rect.left();
    for (count, color) in [
        (rise, quotes::change_color(ui, 1., local)),
        (steady, ui.visuals().weak_text_color().gamma_multiply(0.6)),
        (fall, quotes::change_color(ui, -1., local)),
    ] {
        let width = rect.width() * count as f32 / total;
        if width > 0. {
            let part = Rect::from_x_y_ranges(left..=left + width, rect.y_range());
            painter.rect_filled(part, 1.5, color);
            left += width;
        }
    }
}

fn tile(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    group: &Group,
    en: bool,
    local: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let rate = percent(group.rate);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} {rate}", group.name),
        )
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals().clone();
    let base = visuals.faint_bg_color;
    let strength = (group.rate.abs() / 5.).clamp(0., 1.) as f32;
    let fill = if group.rate == 0. {
        base
    } else {
        theme::tint(
            base,
            quotes::change_color(ui, group.rate, local),
            0.12 + 0.6 * strength,
        )
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 8., fill);
    if response.has_focus() {
        painter.rect_stroke(rect, 8., visuals.selection.stroke, egui::StrokeKind::Inside);
    } else if response.hovered() {
        painter.rect_stroke(
            rect,
            8.,
            Stroke::new(1.5_f32, visuals.strong_text_color().gamma_multiply(0.55)),
            egui::StrokeKind::Inside,
        );
    }
    let ink = if strength > 0.45 {
        theme::ink_on(fill)
    } else {
        visuals.text_color()
    };
    let name_area = Rect::from_min_max(
        rect.min + vec2(10., 8.),
        pos2(rect.right() - 10., rect.top() + 26.),
    );
    theme::single_line(
        ui,
        name_area,
        group.name.clone(),
        theme::title_font(13.),
        ink,
    );
    painter.text(
        pos2(rect.left() + 10., rect.bottom() - 13.),
        Align2::LEFT_BOTTOM,
        &rate,
        theme::title_font(18.),
        ink,
    );
    painter.text(
        pos2(rect.right() - 10., rect.bottom() - 15.),
        Align2::RIGHT_BOTTOM,
        if en {
            format!("{}", group.total)
        } else {
            format!("{}종목", group.total)
        },
        FontId::proportional(11.5),
        ink.gamma_multiply(0.8),
    );
    let bar = Rect::from_min_max(
        pos2(rect.left() + 10., rect.bottom() - 9.),
        pos2(rect.right() - 10., rect.bottom() - 6.),
    );
    breadth(ui, bar, group.rise, group.steady, group.fall, local);
    crate::ui_audit::mark_scrolled(ui, &response, &group.name, "button");
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if en {
            format!(
                "{}\nAverage {rate} · up {} · flat {} · down {} · {} companies",
                group.name, group.rise, group.steady, group.fall, group.total
            )
        } else {
            format!(
                "{}\n평균 {rate} · 상승 {} · 보합 {} · 하락 {} · {}종목",
                group.name, group.rise, group.steady, group.fall, group.total
            )
        })
}

/// A quiet card while nothing has been received yet.
fn waiting(ui: &mut egui::Ui, en: bool, failed: bool, what: &str) -> bool {
    let mut retry = false;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(24, 22))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if failed {
                ui.label(theme::headline(
                    if en {
                        format!("Could not load {what}")
                    } else {
                        format!("{what} 시세를 받지 못했습니다")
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
                crate::ui_audit::mark(ui, &response, label, "button");
                retry = response.clicked();
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::headline(
                        if en {
                            format!("Loading {what}…")
                        } else {
                            format!("{what} 시세를 받는 중입니다…")
                        },
                        17.,
                    ));
                });
            }
        });
    retry
}

fn refresh_button(ui: &mut egui::Ui, en: bool, loading: bool, slow: bool) -> bool {
    let label = t(en, "새로고침", "Refresh");
    let response = ui
        .add_enabled(!loading, egui::Button::new(label))
        .on_hover_text(if slow {
            t(
                en,
                "NAVER 증권에서 지금 시세를 다시 받습니다. 전체 종목은 장중에는 10분, 장 마감 뒤에는 1시간마다 저절로 받습니다.",
                "Read prices from NAVER now. The whole market also refreshes every 10 minutes while it trades, hourly otherwise.",
            )
        } else {
            t(
                en,
                "NAVER 증권에서 지금 시세를 다시 받습니다. 장중에는 2분, 장 마감 뒤에는 30분마다 저절로 받습니다.",
                "Read prices from NAVER now. They also refresh every 2 minutes while the market trades, 30 minutes otherwise.",
            )
        });
    crate::ui_audit::mark(ui, &response, label, "button");
    if loading {
        ui.spinner();
    }
    response.clicked()
}

fn overview(a: &mut Atlas, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    let local = a.prefs.layout.local_colors;
    let board = a.themes_view.board;
    let market = board == Board::Market;
    let (state, everything) = if market {
        (None, Some(a.themes.market()))
    } else {
        (Some(a.themes.list(board)), None)
    };
    let loading = state.as_ref().map_or_else(
        || everything.as_ref().is_some_and(|s| s.loading),
        |s| s.loading,
    );
    let counts = Board::TABS.map(|b| a.themes.count(b));
    let mut refresh = false;
    page_kit::header(
        ui,
        t(en, "테마", "Themes"),
        if market {
            t(en, "전체 종목", "All stocks")
        } else {
            t(en, "테마별 등락률", "Moves by theme")
        },
        match board {
            Board::Theme => t(
                en,
                "코스피·코스닥 종목을 NAVER 증권 테마로 묶어 오늘 평균 등락률을 색으로 보여 줍니다. 진할수록 많이 움직였고, 타일을 누르면 속한 종목이, 종목을 누르면 종목 화면이 나옵니다.",
                "KOSPI and KOSDAQ companies grouped into NAVER themes, coloured by today's average move. Deeper means a bigger move; open a tile for its companies and a company for its page.",
            ),
            Board::Industry => t(
                en,
                "코스피·코스닥 전 종목을 업종으로 나눴습니다. 테마에 들지 않은 종목도 업종에서 찾을 수 있습니다.",
                "Every KOSPI and KOSDAQ company by industry, including those in no theme.",
            ),
            Board::Market => t(
                en,
                "코스피·코스닥 상장 종목 전체입니다(ETF·ETN 제외). 종목을 누르면 종목 화면이 열려 종목 정보와 리서치를 등록할 수 있고, + 관심으로 관심 종목에 담습니다.",
                "Every KOSPI and KOSDAQ stock, funds left out. Open one for its page to keep details and research; + Watch puts it on the watchlist.",
            ),
        },
        |ui| refresh = refresh_button(ui, en, loading, market),
    );
    ui.add_space(12.);
    ui.horizontal_wrapped(|ui| {
        let labels = Board::TABS.map(|b| match counts[b as usize] {
            Some(count) => format!("{} {}", b.label(en), quotes::grouped(count as u64)),
            None => b.label(en).to_owned(),
        });
        let items = labels.each_ref().map(String::as_str);
        if let Some(index) = page_kit::segmented(ui, &items, board as usize) {
            a.themes_view.board = Board::TABS[index];
        }
        ui.add_space(8.);
        let hint = if market {
            t(
                en,
                "종목명 · 코드 · 업종으로 찾기",
                "Find by name, code or industry",
            )
        } else {
            t(en, "이름으로 찾기", "Find by name")
        };
        let field = ui.add(
            theme::field(&mut a.themes_view.query)
                .hint_text(hint)
                .desired_width(if market { 220. } else { 180. }),
        );
        crate::ui_audit::mark(ui, &field, hint, "text_input");
        if !market {
            let order = a.themes_view.order;
            let combo = egui::ComboBox::from_id_salt("themes-order")
                .selected_text(order.label(en))
                .show_ui(ui, |ui| {
                    for choice in Order::ALL {
                        ui.selectable_value(&mut a.themes_view.order, choice, choice.label(en));
                    }
                });
            crate::ui_audit::mark(ui, &combo.response, order.label(en), "combo_box");
        }
    });
    ui.add_space(10.);
    if let Some(state) = everything {
        whole_market(a, ui, state, en, local, refresh);
        return;
    }
    let Some(state) = state else { return };
    let what = board.label(en);
    let Some(list) = state.data else {
        if waiting(ui, en, state.failed, what) {
            a.themes.refresh();
        }
        if refresh {
            a.themes.refresh();
        }
        return;
    };
    if state.failed {
        let text = if en {
            format!(
                "Could not refresh · showing prices from {}",
                when(en, list.fetched)
            )
        } else {
            format!(
                "새로 받지 못했습니다 · {}에 받은 시세입니다",
                when(en, list.fetched)
            )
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
    if let Some(no) = summary(ui, &list, en, local) {
        a.themes_view.open = Some((board, no));
    }
    ui.add_space(10.);
    let shown = arrange(&list.groups, &a.themes_view.query, a.themes_view.order);
    if shown.is_empty() {
        page_kit::empty(
            ui,
            &if en {
                format!(
                    "No {} match “{}”",
                    what.to_lowercase(),
                    a.themes_view.query.trim()
                )
            } else {
                format!(
                    "{what} 중 ‘{}’이(가) 들어간 이름이 없습니다",
                    a.themes_view.query.trim()
                )
            },
            t(en, "다른 낱말로 찾아 보세요.", "Try another word."),
        );
    } else if let Some(no) = grid(ui, &shown, board, en, local) {
        a.themes_view.open = Some((board, no));
    }
    if refresh {
        a.themes.refresh();
    }
}

/// Market state, time and how many groups rose or fell, with the leaders.
/// Returns a group to open when a leader is clicked.
fn summary(ui: &mut egui::Ui, list: &Overview, en: bool, local: bool) -> Option<u32> {
    let mut open = None;
    let rise = list.groups.iter().filter(|g| g.rate > 0.).count();
    let fall = list.groups.iter().filter(|g| g.rate < 0.).count();
    let steady = list.groups.len() - rise - fall;
    let strongest = list.groups.iter().max_by(|a, b| a.rate.total_cmp(&b.rate));
    let weakest = list.groups.iter().min_by(|a, b| a.rate.total_cmp(&b.rate));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        page_kit::chip(
            ui,
            if list.open {
                t(en, "장중", "Market open")
            } else {
                t(en, "장 마감", "Market closed")
            },
        );
        ui.label(
            RichText::new(if en {
                format!("{} · NAVER", when(en, list.fetched))
            } else {
                format!("{} 기준 · NAVER 증권", when(en, list.fetched))
            })
            .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(6.);
        for (text, count, sign) in [
            (t(en, "상승", "Up"), rise, 1.),
            (t(en, "보합", "Flat"), steady, 0.),
            (t(en, "하락", "Down"), fall, -1.),
        ] {
            ui.label(
                RichText::new(format!("{text} {count}"))
                    .strong()
                    .color(quotes::change_color(ui, sign, local)),
            );
        }
        let (bar, _) = ui.allocate_exact_size(vec2(120., 14.), Sense::hover());
        let bar = Rect::from_center_size(bar.center(), vec2(bar.width(), 5.));
        breadth(ui, bar, rise as u32, steady as u32, fall as u32, local);
        for (label, group) in [
            (t(en, "가장 강한", "Strongest"), strongest),
            (t(en, "가장 약한", "Weakest"), weakest),
        ] {
            let Some(group) = group else { continue };
            // One widget, so the label and the name wrap to the next line together.
            let text = format!("{} {}", group.name, percent(group.rate));
            let font = egui::TextStyle::Body.resolve(ui.style());
            let mut job = egui::text::LayoutJob::default();
            job.append(
                label,
                0.,
                egui::TextFormat::simple(font.clone(), ui.visuals().weak_text_color()),
            );
            job.append(
                &text,
                5.,
                egui::TextFormat::simple(font, quotes::change_color(ui, group.rate, local)),
            );
            let response = ui.add(
                egui::Button::new(job)
                    .frame(false)
                    .wrap_mode(egui::TextWrapMode::Extend),
            );
            crate::ui_audit::mark(ui, &response, &text, "button");
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                open = Some(group.no);
            }
        }
    });
    open
}

/// Tiles in rows, scrolled. Returns the group the user opened.
fn grid(ui: &mut egui::Ui, groups: &[&Group], board: Board, en: bool, local: bool) -> Option<u32> {
    const GAP: f32 = 6.;
    const HEIGHT: f32 = 70.;
    let width = ui.available_width();
    let columns = ((width + GAP) / (150. + GAP)).floor().max(2.) as usize;
    let cell = vec2(
        (width - GAP * (columns - 1) as f32) / columns as f32,
        HEIGHT,
    );
    let rows = groups.len().div_ceil(columns);
    let mut open = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        egui::ScrollArea::vertical()
            .id_salt(("themes-grid", board as usize))
            .auto_shrink([false, false])
            .show_rows(ui, HEIGHT, rows, |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        let start = row * columns;
                        for group in &groups[start..(start + columns).min(groups.len())] {
                            if tile(ui, cell, group, en, local).clicked() {
                                open = Some(group.no);
                            }
                        }
                    });
                }
            });
    });
    open
}

// ---------------------------------------------------------------------------
// One group

fn amount(en: bool, value: Option<u64>) -> String {
    let Some(value) = value else {
        return "—".into();
    };
    let value = value as f64;
    if en {
        if value >= 1e12 {
            format!("{:.1}T", value / 1e12)
        } else {
            format!("{:.1}B", value / 1e9)
        }
    } else if value >= 1e12 {
        format!("{:.1}조", value / 1e12)
    } else if value >= 1e10 {
        format!("{}억", quotes::grouped((value / 1e8).round() as u64))
    } else {
        format!("{:.1}억", value / 1e8)
    }
}

fn sort_members(
    members: &mut [&Member],
    column: Column,
    descending: bool,
    industries: Option<&Industries>,
) {
    let key = |member: &Member| -> Option<f64> {
        match column {
            Column::Name | Column::Industry => None,
            Column::Price => member.price.map(|v| v as f64),
            Column::Rate => member.rate,
            Column::Value => member.value.map(|v| v as f64),
            Column::Cap => member.cap.map(|v| v as f64),
        }
    };
    members.sort_by(|a, b| {
        if column == Column::Name {
            let order = a.name.cmp(&b.name);
            return if descending { order.reverse() } else { order };
        }
        if column == Column::Industry {
            let industry = |m: &Member| industries.and_then(|i| i.of(&m.code));
            // Companies without an industry go last either way.
            let order = match (industry(a), industry(b)) {
                (Some(x), Some(y)) if descending => y.cmp(x),
                (Some(x), Some(y)) => x.cmp(y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            return order.then_with(|| a.name.cmp(&b.name));
        }
        // Missing values go last either way.
        let order = match (key(a), key(b)) {
            (Some(x), Some(y)) => {
                let order = x.total_cmp(&y);
                if descending {
                    order.reverse()
                } else {
                    order
                }
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        order.then_with(|| a.name.cmp(&b.name))
    });
}

/// A number column of the company table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Price,
    Change,
    Rate,
    Value,
    Cap,
}

impl Cell {
    fn caption(self, en: bool) -> &'static str {
        match self {
            Self::Price => t(en, "현재가", "Price"),
            Self::Change => t(en, "전일 대비", "Change"),
            Self::Rate => t(en, "등락률", "Move"),
            Self::Value => t(en, "거래대금", "Traded"),
            Self::Cap => t(en, "시가총액", "Market cap"),
        }
    }

    /// The sort this caption picks; the change in won follows the rate.
    fn sort(self) -> Option<Column> {
        match self {
            Self::Price => Some(Column::Price),
            Self::Change => None,
            Self::Rate => Some(Column::Rate),
            Self::Value => Some(Column::Value),
            Self::Cap => Some(Column::Cap),
        }
    }
}

/// The narrowest industry column; NAVER's longest industry names are about
/// a dozen letters and are cut with an ellipsis below that.
const INDUSTRY: f32 = 120.;

/// Column layout of the company table for the pane width. Themes,
/// industries and the whole market share it, so a company column is as wide
/// on every board.
struct Layout {
    name: f32,
    /// The whole market's industry column, when there is room for it beside
    /// a company column as wide as on the other boards.
    industry: Option<f32>,
    market: f32,
    price: f32,
    change: Option<f32>,
    rate: f32,
    value: Option<f32>,
    cap: Option<f32>,
    action: f32,
}

impl Layout {
    fn new(width: f32, industries: bool) -> Self {
        let wide = width >= 780.;
        let middle = width >= 600.;
        let market = 60.;
        let price = 86.;
        let change = middle.then_some(86.);
        let rate = 78.;
        let value = wide.then_some(84.);
        let cap = wide.then_some(84.);
        let action = 84.;
        let numbers =
            market + price + change.unwrap_or(0.) + rate + value.unwrap_or(0.) + cap.unwrap_or(0.);
        // Names get about a quarter of a wide table; a narrow one gives them
        // all it can spare.
        let target = (width * 0.28).clamp(220., 360.);
        // The industry column only takes what the names would not use, so
        // the company column stays as wide as on the other boards.
        let industry =
            (industries && width - numbers - action - target >= INDUSTRY).then_some(INDUSTRY);
        let spread = numbers + industry.unwrap_or(0.);
        let fixed = spread + action;
        let name = (width - fixed).min(target).max(120.);
        // What is left widens the industry, market and number columns alike.
        let grow = 1. + (width - fixed - name).max(0.) / spread;
        Self {
            name,
            industry: industry.map(|w| w * grow),
            market: market * grow,
            price: price * grow,
            change: change.map(|w| w * grow),
            rate: rate * grow,
            value: value.map(|w| w * grow),
            cap: cap.map(|w| w * grow),
            action,
        }
    }

    /// The number columns shown, with their widths, after name and market.
    fn numbers(&self) -> Vec<(Cell, f32)> {
        [
            (Cell::Price, Some(self.price)),
            (Cell::Change, self.change),
            (Cell::Rate, Some(self.rate)),
            (Cell::Value, self.value),
            (Cell::Cap, self.cap),
        ]
        .into_iter()
        .filter_map(|(cell, width)| Some((cell, width?)))
        .collect()
    }
}

/// What a row asked for, by its index in the group's members.
enum RowAction {
    Open(usize),
    Add(usize),
}

fn detail(a: &mut Atlas, ui: &mut egui::Ui, board: Board, no: u32) {
    let en = a.prefs.english;
    let local = a.prefs.layout.local_colors;
    let state = a.themes.detail(board, no);
    let group = state
        .data
        .as_ref()
        .map(|d| d.group.clone())
        .or_else(|| a.themes.known_group(board, no));
    let back_label = match (board, en) {
        (Board::Theme, false) => "‹ 테마 목록",
        (Board::Theme, true) => "‹ All themes",
        (Board::Industry, false) => "‹ 업종 목록",
        (Board::Industry, true) => "‹ All industries",
        (Board::Market, false) => "‹ 전체 종목",
        (Board::Market, true) => "‹ All stocks",
    };
    let back = ui
        .add(egui::Button::new(back_label).frame(false))
        .on_hover_text(t(en, "목록으로 돌아갑니다 (Esc)", "Back to the list (Esc)"));
    crate::ui_audit::mark(ui, &back, back_label, "button");
    if back.clicked() {
        a.themes_view.back();
        return;
    }
    ui.add_space(4.);
    let mut refresh = false;
    let about = state
        .data
        .as_ref()
        .map(|d| d.about.clone())
        .unwrap_or_default();
    let name = group
        .as_ref()
        .map_or_else(|| board.label(en).to_owned(), |g| g.name.clone());
    page_kit::header(ui, board.label(en), &name, &about, |ui| {
        refresh = refresh_button(ui, en, state.loading, false);
    });
    ui.add_space(10.);
    if let Some(group) = &group {
        group_line(ui, group, state.data.as_deref(), en, local);
        articles(a, ui, board, no, &group.name);
    }
    if let Some(notice) = a.themes_view.notice.clone() {
        if page_kit::banner(
            ui,
            &notice,
            ui.visuals().hyperlink_color,
            t(en, "닫기", "Close"),
        ) {
            a.themes_view.notice = None;
        }
        ui.add_space(8.);
    }
    let Some(data) = state.data else {
        let what = t(en, "종목", "company");
        if waiting(ui, en, state.failed, what) || refresh {
            a.themes.refresh();
        }
        return;
    };
    if state.failed && stale_banner(ui, en, data.fetched) {
        refresh = true;
    }
    if data.members.is_empty() {
        page_kit::empty(
            ui,
            t(en, "속한 종목이 없습니다", "No companies"),
            t(
                en,
                "NAVER 증권이 이 묶음에 종목을 넣지 않았습니다. 업종 보기에서 찾아 보세요.",
                "NAVER lists no companies here. Try the industry view.",
            ),
        );
    } else if let Some(action) = table(a, ui, &data, en, local, "") {
        act(a, &data, action);
    }
    if refresh {
        a.themes.refresh();
    }
}

/// The whole-market tab: every KOSPI and KOSDAQ stock in one table.
fn whole_market(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    state: State<Detail>,
    en: bool,
    local: bool,
    mut refresh: bool,
) {
    let Some(data) = state.data else {
        if waiting(ui, en, state.failed, t(en, "전체 종목", "all stocks")) || refresh {
            a.themes.refresh();
        }
        return;
    };
    if state.failed && stale_banner(ui, en, data.fetched) {
        refresh = true;
    }
    group_line(ui, &data.group, Some(&data), en, local);
    if let Some(notice) = a.themes_view.notice.clone() {
        if page_kit::banner(
            ui,
            &notice,
            ui.visuals().hyperlink_color,
            t(en, "닫기", "Close"),
        ) {
            a.themes_view.notice = None;
        }
        ui.add_space(8.);
    }
    let query = a.themes_view.query.clone();
    if let Some(action) = table(a, ui, &data, en, local, &query) {
        act(a, &data, action);
    }
    if refresh {
        a.themes.refresh();
    }
}

/// "Could not refresh" over prices from an earlier read. True on Try again.
fn stale_banner(ui: &mut egui::Ui, en: bool, fetched: DateTime<Utc>) -> bool {
    let text = if en {
        format!(
            "Could not refresh · showing prices from {}",
            when(en, fetched)
        )
    } else {
        format!(
            "새로 받지 못했습니다 · {}에 받은 시세입니다",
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

fn act(a: &mut Atlas, data: &Detail, action: RowAction) {
    match action {
        RowAction::Open(index) => open_member(a, &data.members[index]),
        RowAction::Add(index) => add(a, &data.members[index]),
    }
}

/// The group's average move, how many rose or fell, and when it was read.
fn group_line(ui: &mut egui::Ui, group: &Group, data: Option<&Detail>, en: bool, local: bool) {
    {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            ui.label(
                theme::headline(percent(group.rate), 24.)
                    .color(quotes::change_color(ui, group.rate, local)),
            )
            .on_hover_text(t(
                en,
                "속한 종목의 오늘 평균 등락률",
                "Today's average move of its companies",
            ));
            for (text, count, sign) in [
                (t(en, "상승", "Up"), group.rise, 1.),
                (t(en, "보합", "Flat"), group.steady, 0.),
                (t(en, "하락", "Down"), group.fall, -1.),
            ] {
                ui.label(
                    RichText::new(format!("{text} {count}"))
                        .strong()
                        .color(quotes::change_color(ui, sign, local)),
                );
            }
            let (bar, _) = ui.allocate_exact_size(vec2(120., 14.), Sense::hover());
            let bar = Rect::from_center_size(bar.center(), vec2(bar.width(), 5.));
            breadth(ui, bar, group.rise, group.steady, group.fall, local);
            if let Some(data) = data {
                ui.label(
                    RichText::new(if en {
                        format!(
                            "{} companies · {} · NAVER",
                            data.members.len(),
                            when(en, data.fetched)
                        )
                    } else {
                        format!(
                            "{}종목 · {} 기준 · NAVER 증권",
                            data.members.len(),
                            when(en, data.fetched)
                        )
                    })
                    .color(ui.visuals().weak_text_color()),
                );
            }
        });
        ui.add_space(10.);
    }
}

/// The KRX directory entry for a company, or one made from NAVER's row.
fn listing(a: &mut Atlas, member: &Member) -> crate::kind_catalog::Listing {
    listing_for(a, &member.code, &member.name, member.market.exchange())
}

/// The KRX directory entry for `code`, or one made from what NAVER said.
pub(crate) fn listing_for(
    a: &mut Atlas,
    code: &str,
    name: &str,
    exchange: &str,
) -> crate::kind_catalog::Listing {
    let catalog = a
        .kind_catalog
        .get_or_insert_with(|| crate::kind_catalog::Catalog::open(&a.root));
    catalog
        .listings
        .iter()
        .find(|listing| listing.ticker.eq_ignore_ascii_case(code))
        .cloned()
        .unwrap_or_else(|| crate::kind_catalog::Listing {
            name: name.into(),
            ticker: code.into(),
            exchange: exchange.into(),
            industry: String::new(),
        })
}

/// Saves a new company on no list from its listing and returns its id. It
/// is in memory at once so a page can open; the reload after saving brings
/// the stored copy back.
pub(crate) fn unlisted_company(
    a: &mut Atlas,
    listing: &crate::kind_catalog::Listing,
    message: String,
) -> String {
    let mut stock = crate::domain::Stock {
        unlisted: true,
        ..crate::domain::Stock::default()
    };
    listing.fill(&mut stock);
    let id = stock.id.clone();
    a.stocks.push(stock.clone());
    a.send(Command::Stock(Box::new(stock), message));
    id
}

fn add(a: &mut Atlas, member: &Member) {
    let listing = listing(a, member);
    if let Some((message, _)) = crate::market_watchlist::add_listings(a, false, &[listing], "") {
        a.themes_view.notice = Some(message);
    }
}

/// Opens the company's page: the saved company, or a new one on no list,
/// so its details and research can be kept without the watchlist.
fn open_member(a: &mut Atlas, member: &Member) {
    let id = match crate::stock_suggest::saved_listing(&a.stocks, &member.code) {
        Some(stock) => stock.id.clone(),
        None => {
            let listing = listing(a, member);
            let message = opened_message(a.prefs.english, &listing.name);
            unlisted_company(a, &listing, message)
        }
    };
    a.themes_view.notice = None;
    crate::workspace::open_stock(a, &id);
}

/// What the status line says when a company page opens for a company on no
/// list.
pub(crate) fn opened_message(en: bool, name: &str) -> String {
    if en {
        format!("Opened {name} · + Watch puts it on the watchlist")
    } else {
        format!("{name} 종목 화면을 열었습니다 · 관심 종목에는 + 관심으로 담습니다")
    }
}

fn caption(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    right: bool,
    sorted: Option<bool>,
) -> egui::Response {
    let response = ui.allocate_rect(rect, Sense::click());
    let arrow = match sorted {
        Some(true) => " ▼",
        Some(false) => " ▲",
        None => "",
    };
    let label = format!("{text}{arrow}");
    let ink = if sorted.is_some() || response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let (anchor, at) = if right {
        (Align2::RIGHT_CENTER, rect.right_center() - vec2(4., 0.))
    } else {
        (Align2::LEFT_CENTER, rect.left_center())
    };
    ui.painter()
        .text(at, anchor, &label, theme::title_font(12.5), ink);
    crate::ui_audit::mark(ui, &response, &label, "button");
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Whether `member` matches the search: name or industry without spaces,
/// or code.
fn matches(member: &Member, industry: Option<&str>, needle: &str) -> bool {
    let squeezed = |text: &str| {
        text.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase()
    };
    needle.is_empty()
        || member.code.to_lowercase().contains(needle)
        || squeezed(&member.name).contains(needle)
        || industry.is_some_and(|name| squeezed(name).contains(needle))
}

/// The company table, narrowed to `query`. Returns what a row asked for.
fn table(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    data: &Detail,
    en: bool,
    local: bool,
    query: &str,
) -> Option<RowAction> {
    const ROW: f32 = 46.;
    let market = data.board == Board::Market;
    // Only the whole market lists companies from every industry.
    let industries = if market { a.themes.industries() } else { None };
    let industries = industries.as_deref();
    let industry_of = |m: &Member| industries.and_then(|i| i.of(&m.code));
    let needle: String = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    let mut members: Vec<&Member> = data
        .members
        .iter()
        .filter(|m| matches(m, industry_of(m), &needle))
        .collect();
    if members.is_empty() {
        page_kit::empty(
            ui,
            &if en {
                format!("No stock matches “{}”", query.trim())
            } else {
                format!("‘{}’이(가) 들어간 종목이 없습니다", query.trim())
            },
            if market {
                t(
                    en,
                    "종목명 일부, 6자리 코드나 업종으로 찾아 보세요.",
                    "Try part of the name, the six-character code or an industry.",
                )
            } else {
                t(
                    en,
                    "종목명 일부나 6자리 코드로 찾아 보세요.",
                    "Try part of the name or the six-character code.",
                )
            },
        );
        return None;
    }
    let view = &mut a.themes_view;
    let sort = if market {
        &mut view.market_sort
    } else {
        &mut view.sort
    };
    sort_members(&mut members, sort.0, sort.1, industries);
    let width = ui.available_width();
    // Room on the right for the scroll bar, which floats over the rows.
    let layout = Layout::new(width - 14., market);
    let mut action = None;
    // Captions.
    let (band, _) = ui.allocate_exact_size(vec2(width, 28.), Sense::hover());
    ui.painter()
        .rect_filled(band, 6., ui.visuals().faint_bg_color);
    let mut x = band.left() + 8.;
    let mut clicked = None;
    let current = *sort;
    let sorted = |column: Column| (current.0 == column).then_some(current.1);
    let name_rect = Rect::from_min_size(pos2(x, band.top()), vec2(layout.name - 8., band.height()));
    if caption(
        ui,
        name_rect,
        t(en, "종목", "Company"),
        false,
        sorted(Column::Name),
    )
    .clicked()
    {
        clicked = Some(Column::Name);
    }
    x += layout.name - 8.;
    if let Some(w) = layout.industry {
        let rect = Rect::from_min_size(pos2(x, band.top()), vec2(w - 8., band.height()));
        if caption(
            ui,
            rect,
            t(en, "업종", "Industry"),
            false,
            sorted(Column::Industry),
        )
        .clicked()
        {
            clicked = Some(Column::Industry);
        }
        x += w;
    }
    let market_rect = Rect::from_min_size(pos2(x, band.top()), vec2(layout.market, band.height()));
    ui.painter().text(
        market_rect.left_center(),
        Align2::LEFT_CENTER,
        t(en, "시장", "Market"),
        theme::title_font(12.5),
        ui.visuals().weak_text_color(),
    );
    x += layout.market;
    for (cell, w) in layout.numbers() {
        let rect = Rect::from_min_size(pos2(x, band.top()), vec2(w, band.height()));
        x += w;
        let Some(column) = cell.sort() else {
            ui.painter().text(
                rect.right_center() - vec2(4., 0.),
                Align2::RIGHT_CENTER,
                cell.caption(en),
                theme::title_font(12.5),
                ui.visuals().weak_text_color(),
            );
            continue;
        };
        if caption(ui, rect, cell.caption(en), true, sorted(column)).clicked() {
            clicked = Some(column);
        }
    }
    if let Some(column) = clicked {
        if sort.0 == column {
            sort.1 = !sort.1;
        } else {
            *sort = (column, column != Column::Name);
        }
    }
    ui.add_space(2.);
    // Which codes are on the watchlist, looked up per visible row.
    let mut watched: HashMap<String, bool> = HashMap::new();
    for stock in a
        .stocks
        .iter()
        .filter(|s| !s.deleted && crate::stock_suggest::domestic(s))
    {
        *watched
            .entry(stock.ticker.trim().to_ascii_uppercase())
            .or_default() |= crate::stock_category::on_list(stock, false);
    }
    let index_of = |member: &Member| {
        data.members
            .iter()
            .position(|m| std::ptr::eq(m, member))
            .unwrap_or_default()
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        egui::ScrollArea::vertical()
            .id_salt(("theme-members", data.board as usize, data.group.no))
            .auto_shrink([false, false])
            .show_rows(ui, ROW, members.len(), |ui, range| {
                for i in range {
                    let member = members[i];
                    let watching = watched.get(&member.code).copied().unwrap_or(false);
                    let industry = market.then(|| industry_of(member).unwrap_or("—"));
                    if let Some(add) = row(ui, &layout, member, industry, watching, en, local) {
                        let index = index_of(member);
                        action = Some(if add {
                            RowAction::Add(index)
                        } else {
                            RowAction::Open(index)
                        });
                    }
                }
            });
    });
    action
}

/// One company row. Clicking the row opens the company's page; the button
/// puts it on the watchlist. Returns `Some(true)` to add, `Some(false)` to
/// open.
fn row(
    ui: &mut egui::Ui,
    layout: &Layout,
    member: &Member,
    industry: Option<&str>,
    watching: bool,
    en: bool,
    local: bool,
) -> Option<bool> {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 46.), Sense::click());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let visuals = ui.visuals().clone();
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            6.,
            theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045),
        );
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1_f32, visuals.window_stroke.color.gamma_multiply(0.6)),
    );
    let mut x = rect.left() + 8.;
    let name_area = Rect::from_min_max(
        pos2(x, rect.top() + 6.),
        pos2(x + layout.name - 20., rect.top() + 24.),
    );
    theme::single_line(
        ui,
        name_area,
        member.name.clone(),
        theme::title_font(14.),
        visuals.strong_text_color(),
    );
    // Only the code, as on the industry board; why the company is in the
    // theme shows on hover and on its page. The whole market adds the
    // industry here when its column does not fit.
    let code_area = Rect::from_min_max(
        pos2(x, rect.top() + 26.),
        pos2(x + layout.name - 20., rect.bottom() - 4.),
    );
    let code_line = match industry {
        Some(industry) if layout.industry.is_none() && industry != "—" => {
            format!("{} · {industry}", member.code)
        }
        _ => member.code.clone(),
    };
    theme::single_line(
        ui,
        code_area,
        code_line,
        FontId::proportional(12.),
        visuals.weak_text_color(),
    );
    x += layout.name - 8.;
    if let (Some(w), Some(industry)) = (layout.industry, industry) {
        let area = Rect::from_min_max(
            pos2(x, rect.center().y - 9.),
            pos2(x + w - 12., rect.center().y + 9.),
        );
        theme::single_line(
            ui,
            area,
            industry.to_owned(),
            FontId::proportional(12.5),
            visuals.text_color(),
        );
        x += w;
    }
    ui.painter().text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        member.market.label(en),
        FontId::proportional(12.5),
        visuals.weak_text_color(),
    );
    x += layout.market;
    let color = |value: f64| quotes::change_color(ui, value, local);
    let move_color = color(member.rate.unwrap_or(0.));
    for (cell, w) in layout.numbers() {
        let at = pos2(x + w - 4., rect.center().y);
        x += w;
        let (text, ink, font) = match cell {
            Cell::Price => (
                member.price.map_or("—".into(), quotes::grouped),
                visuals.strong_text_color(),
                theme::title_font(14.),
            ),
            Cell::Change => (
                member.change.map_or("—".into(), |c| {
                    let sign = match c.signum() {
                        1 => "+",
                        -1 => "−",
                        _ => "",
                    };
                    format!("{sign}{}", quotes::grouped(c.unsigned_abs()))
                }),
                move_color,
                FontId::proportional(13.),
            ),
            Cell::Rate => (
                member.rate.map_or("—".into(), percent),
                move_color,
                theme::title_font(14.),
            ),
            Cell::Value => (
                amount(en, member.value),
                visuals.text_color(),
                FontId::proportional(13.),
            ),
            Cell::Cap => (
                amount(en, member.cap),
                visuals.text_color(),
                FontId::proportional(13.),
            ),
        };
        ui.painter().text(at, Align2::RIGHT_CENTER, text, font, ink);
    }
    let button_rect = Rect::from_center_size(
        pos2(x + layout.action / 2. + 4., rect.center().y),
        vec2(layout.action - 12., 26.),
    );
    let mut add = false;
    if watching {
        // Already there; the row still opens the page.
        ui.painter().text(
            button_rect.center(),
            Align2::CENTER_CENTER,
            t(en, "✓ 관심", "✓ Watching"),
            FontId::proportional(12.5),
            visuals.hyperlink_color,
        );
    } else {
        let label = t(en, "+ 관심", "+ Watch");
        let button = ui
            .put(button_rect, egui::Button::new(label))
            .on_hover_text(t(en, "관심 종목에 담습니다", "Put on the watchlist"));
        crate::ui_audit::mark_scrolled(ui, &button, &format!("{} {label}", member.name), "button");
        add = button.clicked();
    }
    // `put` leaves the cursor under the button; the next row starts under this one.
    ui.advance_cursor_after_rect(rect);
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(egui::Id::new(("theme-row", &member.code)), button_rect);
        d.insert_temp(egui::Id::new(("theme-row-rect", &member.code)), rect);
    });
    crate::ui_audit::mark_scrolled(ui, &response, &member.name, "button");
    let hint = t(
        en,
        "누르면 종목 화면이 열립니다",
        "Click for the company's page",
    );
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text({
            let mut text = member.name.clone();
            for extra in [industry.filter(|i| *i != "—"), Some(member.reason.as_str())]
                .into_iter()
                .flatten()
                .filter(|e| !e.is_empty())
            {
                text.push('\n');
                text.push_str(extra);
            }
            format!("{text}\n{hint}")
        });
    if add {
        Some(true)
    } else {
        response.clicked().then_some(false)
    }
}

// ---------------------------------------------------------------------------
// Screen audit

/// Puts the invented themes in place. `failure` marks the theme list as
/// failed to refresh, keeping (`Some(true)`) or dropping its prices.
#[cfg(feature = "ui-audit")]
pub(crate) fn audit_reset(a: &mut Atlas, open: bool, failure: Option<bool>) {
    let (lists, details) = crate::themes::sample(Utc::now());
    let first = details[0].group.no;
    a.themes.install(lists, details);
    a.themes
        .install_industries(Some(crate::themes::sample_industries(Utc::now())));
    if let Some(keep) = failure {
        a.themes.install_failure(Board::Theme, keep);
    }
    a.themes_view = View {
        open: open.then_some((Board::Theme, first)),
        ..View::default()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(no: u32, name: &str, rate: f64, total: u32) -> Group {
        Group {
            no,
            name: name.into(),
            rate,
            total,
            ..Group::default()
        }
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
    fn a_theme_lists_rows_one_under_another_adds_to_the_watchlist_and_esc_goes_back() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let (lists, details) = crate::themes::sample(Utc::now());
        let no = details[0].group.no;
        let codes: Vec<String> = details[0].members.iter().map(|m| m.code.clone()).collect();
        a.themes.install(lists, details);
        a.prefs.page = Page::Themes;
        a.themes_view.open = Some((Board::Theme, no));
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 1400.));
        let frame = |a: &mut Atlas, events: Vec<egui::Event>, time: f64| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(screen),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    keys(a, ctx);
                    egui::CentralPanel::default().show(ctx, |ui| show(a, ui));
                },
            );
        };
        frame(&mut a, vec![], 0.);
        frame(&mut a, vec![], 0.1);
        let button = |code: &str| {
            ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("theme-row", code))))
                .expect("row drawn")
        };
        let mut tops: Vec<f32> = codes.iter().map(|code| button(code).top()).collect();
        tops.sort_by(f32::total_cmp);
        for pair in tops.windows(2) {
            assert!((pair[1] - pair[0] - 46.).abs() < 0.5, "{tops:?}");
        }
        // The biggest gain heads the table; add it.
        let first = button("900010");
        assert!((first.top() - tops[0]).abs() < 0.5);
        let at = first.center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut a, vec![egui::Event::PointerMoved(at)], 0.2);
        frame(&mut a, vec![press(true)], 0.3);
        frame(&mut a, vec![press(false)], 0.35);
        let added = a
            .stocks
            .iter()
            .find(|s| s.ticker == "900010")
            .expect("added");
        assert!(!added.holding && !added.deleted && !added.unlisted);
        assert!(crate::stock_category::on_list(added, false));
        assert_eq!(
            (added.name.as_str(), added.exchange.as_str()),
            ("한빛로보틱스", "KOSDAQ")
        );
        assert!(
            a.active_stock.is_none(),
            "the button does not open the page"
        );
        assert!(a
            .themes_view
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("한빛로보틱스")));
        frame(&mut a, vec![key(egui::Key::Escape)], 0.5);
        assert!(a.themes_view.open.is_none());
        assert!(a.themes_view.notice.is_none());
    }

    fn headless() -> (tempfile::TempDir, egui::Context, Atlas) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let (lists, details) = crate::themes::sample(Utc::now());
        a.themes.install(lists, details);
        a.prefs.page = Page::Themes;
        (dir, ctx, a)
    }

    fn run(ctx: &egui::Context, a: &mut Atlas, events: Vec<egui::Event>, time: f64) {
        let _ = frame(ctx, a, events, time);
    }

    fn frame(
        ctx: &egui::Context,
        a: &mut Atlas,
        events: Vec<egui::Event>,
        time: f64,
    ) -> egui::FullOutput {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 1400.));
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(screen),
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                keys(a, ctx);
                egui::CentralPanel::default().show(ctx, |ui| show(a, ui));
            },
        )
    }

    /// Draws the screen and clicks at `at`, returning the time after.
    fn click(ctx: &egui::Context, a: &mut Atlas, at: egui::Pos2, time: f64) -> f64 {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(ctx, a, vec![egui::Event::PointerMoved(at)], time);
        run(ctx, a, vec![press(true)], time + 0.1);
        run(ctx, a, vec![press(false)], time + 0.15);
        run(ctx, a, vec![], time + 0.3);
        time + 0.4
    }

    fn row_rect(ctx: &egui::Context, code: &str) -> Option<Rect> {
        ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("theme-row-rect", code))))
    }

    fn saved<'a>(a: &'a Atlas, code: &str) -> Vec<&'a crate::domain::Stock> {
        a.stocks
            .iter()
            .filter(|s| s.ticker == code && !s.deleted)
            .collect()
    }

    #[test]
    fn a_company_row_opens_its_page_on_no_list_and_the_watchlist_only_adds_it() {
        use crate::stock_category::{leave_list, on_list};
        let (_dir, ctx, mut a) = headless();
        a.themes_view.open = Some((Board::Theme, 900));
        run(&ctx, &mut a, vec![], 0.);
        // A row reads name and code, as on the industry board; the reason is
        // left for the hover and the company's page.
        let texts: Vec<String> = frame(&ctx, &mut a, vec![], 0.1)
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "900020"));
        assert!(
            !texts.iter().any(|t| t.contains("연습용 편입 사유")),
            "{texts:?}"
        );
        // Clicking the name opens the company's page at once, on no list.
        let name = |ctx: &egui::Context| {
            let rect = row_rect(ctx, "900020").expect("row drawn");
            pos2(rect.left() + 40., rect.center().y)
        };
        let mut time = click(&ctx, &mut a, name(&ctx), 0.2);
        let opened = saved(&a, "900020");
        assert_eq!(opened.len(), 1);
        let stock = opened[0].clone();
        assert!(stock.unlisted && !on_list(&stock, false) && !on_list(&stock, true));
        assert_eq!(stock.name, "새솔정밀");
        assert_eq!(a.active_stock.as_deref(), Some(stock.id.as_str()));
        assert_eq!(a.prefs.page, Page::Stocks(false));
        assert_eq!(a.desk.company_origin, Some(Page::Themes));
        assert_eq!(back_label(&a), "‹ 가상 로봇 부품");
        // The page carries why the company is in the theme it came from.
        assert_eq!(
            notes(&a, &stock.ticker),
            [(
                "가상 로봇 부품".to_owned(),
                "가상 설명: 새솔정밀의 연습용 편입 사유".to_owned()
            )]
        );
        // Back on the theme, the same row opens the same page, not a copy.
        a.navigate(Page::Themes);
        assert!(a.active_stock.is_none() && a.themes_view.open.is_some());
        time = click(&ctx, &mut a, name(&ctx), time);
        assert_eq!(saved(&a, "900020").len(), 1);
        assert_eq!(a.active_stock.as_deref(), Some(stock.id.as_str()));
        // + 관심 only puts the same company on the watchlist.
        a.navigate(Page::Themes);
        let button = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(("theme-row", "900020"))))
            .expect("button drawn");
        click(&ctx, &mut a, button.center(), time);
        let listed = saved(&a, "900020");
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].unlisted && on_list(listed[0], false));
        assert!(a.active_stock.is_none());
        // Off the watchlist again, the listing and its page stay.
        let (undo, trash) = leave_list(&mut a, std::slice::from_ref(&stock.id), false);
        assert!(trash.is_empty() && undo.is_some());
        let kept = saved(&a, "900020");
        assert!(kept.len() == 1 && kept[0].unlisted && !kept[0].deleted);
        // A hand-made foreign company still goes to the trash as before.
        let foreign = crate::domain::Stock {
            name: "Example Inc".into(),
            ticker: "EXMP".into(),
            country: "US".into(),
            exchange: "NASDAQ".into(),
            ..crate::domain::Stock::default()
        };
        let id = foreign.id.clone();
        a.stocks.push(foreign);
        let (_, trash) = leave_list(&mut a, std::slice::from_ref(&id), false);
        assert_eq!(trash, [id]);
    }

    #[test]
    fn the_whole_market_tab_finds_by_name_or_code_and_opens_a_page() {
        let (_dir, ctx, mut a) = headless();
        a.themes_view.board = Board::Market;
        a.themes_view.query = "라온".into();
        run(&ctx, &mut a, vec![], 0.);
        run(&ctx, &mut a, vec![], 0.1);
        let rect = row_rect(&ctx, "900130").expect("the match is listed");
        assert!(row_rect(&ctx, "900010").is_none(), "others are left out");
        click(&ctx, &mut a, pos2(rect.left() + 40., rect.center().y), 0.2);
        let opened = saved(&a, "900130");
        assert!(opened.len() == 1 && opened[0].unlisted);
        assert_eq!(opened[0].exchange, "KOSDAQ");
        assert_eq!(back_label(&a), "‹ 전체 종목");
        // Codes and industries match too, and spaces in the search are ignored.
        let sample = &crate::themes::sample(Utc::now()).1[1];
        let industries = crate::themes::sample_industries(Utc::now());
        let find = |q: &str| {
            sample
                .members
                .iter()
                .filter(|m| matches(m, industries.of(&m.code), q))
                .map(|m| m.code.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(find("900090"), ["900090"]);
        assert_eq!(find("한빛로보"), ["900010"]);
        assert_eq!(find("가상자동차"), ["90007K"]);
        assert!(find("없는종목").is_empty());
        assert_eq!(find("").len(), sample.members.len());
    }

    #[test]
    fn the_whole_market_shows_each_company_s_industry_and_sorts_by_it() {
        let (_dir, ctx, mut a) = headless();
        a.themes
            .install_industries(Some(crate::themes::sample_industries(Utc::now())));
        a.themes_view.board = Board::Market;
        let shown = |output: &egui::FullOutput| -> Vec<String> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::epaint::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };
        let output = frame(&ctx, &mut a, vec![], 0.);
        let texts = shown(&output);
        assert!(texts.iter().any(|t| t == "업종"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "가상 디스플레이"));
        // 라온게임즈 has no industry yet.
        assert!(texts.iter().any(|t| t == "—"));
        // Sorting by industry puts names in order and the unsorted last.
        a.themes_view.market_sort = (Column::Industry, false);
        let data = a.themes.market().data.unwrap();
        let industries = a.themes.industries().unwrap();
        let mut members: Vec<&Member> = data.members.iter().collect();
        sort_members(&mut members, Column::Industry, false, Some(&industries));
        let first = industries.of(&members[0].code).unwrap();
        assert!(industries.names.values().all(|name| first <= name.as_str()));
        assert_eq!(members.last().unwrap().code, "900130");
        sort_members(&mut members, Column::Industry, true, Some(&industries));
        assert_eq!(members.last().unwrap().code, "900130");
        // Before the industries arrive the table still lists every company.
        a.themes.install_industries(None);
        let output = frame(&ctx, &mut a, vec![], 0.1);
        let texts = shown(&output);
        assert!(texts.iter().any(|t| t == "라온게임즈"));
        assert!(!texts.iter().any(|t| t == "가상 디스플레이"));
    }

    #[test]
    fn tiles_follow_the_search_and_order() {
        let groups = [
            group(1, "2차전지 소재", -1.4, 52),
            group(2, "로봇", 6.8, 14),
            group(3, "반도체 장비", 2.3, 41),
            group(4, "2차 전지(장비)", 0.2, 20),
        ];
        let names = |shown: Vec<&Group>| shown.iter().map(|g| g.no).collect::<Vec<_>>();
        assert_eq!(names(arrange(&groups, "", Order::Strong)), [2, 3, 4, 1]);
        assert_eq!(names(arrange(&groups, "", Order::Weak)), [1, 4, 3, 2]);
        assert_eq!(names(arrange(&groups, "", Order::Size)), [1, 3, 4, 2]);
        // Spaces and case are ignored.
        assert_eq!(names(arrange(&groups, " 2차전지", Order::Strong)), [4, 1]);
        assert!(arrange(&groups, "없는 테마", Order::Strong).is_empty());
    }

    #[test]
    fn company_table_sorts_with_missing_values_last() {
        let member = |name: &str, rate: Option<f64>, cap: Option<u64>| Member {
            code: "000000".into(),
            name: name.into(),
            market: crate::themes::Market::Kospi,
            price: None,
            change: None,
            rate,
            value: None,
            cap,
            reason: String::new(),
        };
        let rows = [
            member("가", Some(1.), Some(5)),
            member("나", None, Some(9)),
            member("다", Some(-3.), None),
            member("라", Some(7.), Some(1)),
        ];
        let order = |column, descending| {
            let mut shown: Vec<&Member> = rows.iter().collect();
            sort_members(&mut shown, column, descending, None);
            shown.iter().map(|m| m.name.as_str()).collect::<String>()
        };
        assert_eq!(order(Column::Rate, true), "라가다나");
        assert_eq!(order(Column::Rate, false), "다가라나");
        assert_eq!(order(Column::Cap, true), "나가라다");
        assert_eq!(order(Column::Name, false), "가나다라");
    }

    #[test]
    fn flat_moves_read_without_a_sign() {
        assert_eq!(percent(0.), "0.00%");
        assert_eq!(percent(-0.), "0.00%");
        assert_eq!(percent(1.5), "+1.50%");
        assert_eq!(percent(-7.2), "−7.20%");
    }

    #[test]
    fn amounts_read_in_won_units() {
        assert_eq!(amount(false, Some(20_484_000_000)), "205억");
        assert_eq!(amount(false, Some(783_023_964_350)), "7,830억");
        assert_eq!(amount(false, Some(48_100_000_000_000)), "48.1조");
        assert_eq!(amount(false, Some(40_000_000)), "0.4억");
        assert_eq!(amount(false, None), "—");
        assert_eq!(amount(true, Some(20_484_000_000)), "20.5B");
    }

    #[test]
    fn theme_hub_follows_companies_and_stays_out_of_saved_menus() {
        // Older versions cannot read a page they do not know, so the saved
        // menu list never gains this one; the sidebar shows it anyway.
        assert!(!Page::menu().contains(&Page::Themes));
        let hubs = &crate::workspace::HUBS;
        assert_eq!(hubs[5].ko, "종목");
        assert_eq!(hubs[6].ko, "테마");
        for (index, hub) in hubs.iter().enumerate() {
            for &(_, _, page) in hub.pages {
                assert_eq!(crate::workspace::group(page), Some(index), "{}", hub.ko);
            }
        }
    }

    #[test]
    fn narrow_tables_drop_the_least_needed_columns() {
        let wide = Layout::new(1100., false);
        assert!(wide.value.is_some() && wide.cap.is_some() && wide.change.is_some());
        let middle = Layout::new(640., false);
        assert!(middle.value.is_none() && middle.cap.is_none() && middle.change.is_some());
        let narrow = Layout::new(480., false);
        assert!(narrow.change.is_none());
        assert!(narrow.name >= 120.);
        // The industry column comes and goes without moving the names.
        for width in [480., 640., 820., 900., 1100., 1400., 2000.] {
            let plain = Layout::new(width, false);
            let market = Layout::new(width, true);
            assert_eq!(plain.name, market.name, "{width}");
            assert!(market.industry.is_none_or(|w| w >= INDUSTRY), "{width}");
        }
        assert!(Layout::new(820., true).industry.is_none());
        assert!(Layout::new(1100., true).industry.is_some());
    }

    #[test]
    fn wide_tables_keep_the_company_column_in_proportion() {
        let total = |l: &Layout| {
            l.name
                + l.industry.unwrap_or(0.)
                + l.market
                + l.numbers().iter().map(|(_, w)| w).sum::<f32>()
                + l.action
        };
        for width in [480., 640., 820., 1100., 1400., 2000.] {
            for industries in [false, true] {
                let layout = Layout::new(width, industries);
                assert!((total(&layout) - width).abs() < 0.5, "{width}");
                assert!(layout.name <= 360., "{width}: {}", layout.name);
            }
        }
        // A wide pane spreads its room over the numbers, not the names.
        let wide = Layout::new(1400., false);
        assert_eq!(wide.name, 360.);
        assert!(wide.price > 150. && wide.cap.unwrap() > 140.);
        // A narrow one gives names everything the numbers leave.
        let narrow = Layout::new(480., false);
        assert!((narrow.price - 86.).abs() < 0.01 && narrow.name > 160.);
    }
}

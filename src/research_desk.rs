use crate::{
    app::{Atlas, Page},
    database::Database,
    domain::{Document, Kind, Summary},
    theme, workspace,
};
use anyhow::Result;
use chrono::{Datelike, Local, NaiveDate};
use eframe::egui;
mod rail;
use rusqlite::OptionalExtension;

#[derive(Default)]
pub struct ResearchDesk {
    pub(crate) decision_cases: Vec<crate::decision_engine::CaseSummary>,
    decision_failures: (usize, Vec<(String, usize)>),
    pending_reports: usize,
    unread_reports: usize,
    inbox: usize,
    latest: [LatestReport; 2],
    changes: Vec<(Document, Document)>,
    agenda: Vec<rail::Appointment>,
    pub(crate) journal_today: Option<String>,
    related: Vec<rail::Related>,
    loaded_on: Option<NaiveDate>,
    error: bool,
}

impl ResearchDesk {
    pub(crate) fn load(db: &Database, upcoming: &[Summary]) -> Result<Self> {
        let pending_reports = db.conn.query_row(
            "SELECT count(*) FROM research_reports WHERE deleted=0 AND archived=0 AND coalesce(json_extract(meta,'$.status'),'') IN ('','미분류','AI 분석 대기','분석 진행 중')",
            [], |row| row.get(0),
        )?;
        let inbox = db.conn.query_row(
            "SELECT count(*) FROM documents WHERE kind='note' AND deleted=0 AND coalesce(json_extract(json,'$.archived'),0)=0 AND coalesce(json_extract(json,'$.capture.classified'),0)=0",
            [], |row| row.get(0),
        )?;
        let mut due = db.conn.prepare(
            "SELECT d.json FROM documents d
             WHERE d.deleted=0 AND coalesce(json_extract(d.json,'$.archived'),0)=0
               AND ((d.kind='event' AND d.date<date('now','localtime') AND coalesce(json_extract(d.json,'$.traded'),0)=0)
                OR (d.kind='thesis' AND (date(json_extract(d.json,'$.review_due')) <= date('now','localtime') OR EXISTS(SELECT 1 FROM json_each(d.json,'$.sections') s
                    WHERE json_extract(s.value,'$.next_review') BETWEEN '1900-01-01' AND date('now','localtime')))))
             ORDER BY d.date DESC, d.id LIMIT 12",
        )?;
        let due = due
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect::<Result<Vec<_>>>()?;
        let mut latest = db.conn.prepare(
            "SELECT d.json,l.stock_id FROM documents d JOIN entity_links l ON l.document_id=d.id
             WHERE d.kind='review' AND d.deleted=0 AND (SELECT count(*) FROM entity_links e WHERE e.document_id=d.id)=1
             ORDER BY d.date DESC,d.updated DESC LIMIT 12",
        )?;
        let mut changes = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut previous = db.conn.prepare(
            "SELECT d.json FROM documents d JOIN entity_links l ON l.document_id=d.id
             WHERE l.stock_id=?1 AND d.kind='review' AND d.deleted=0 AND d.date<?2
               AND (SELECT count(*) FROM entity_links e WHERE e.document_id=d.id)=1
             ORDER BY d.date DESC,d.updated DESC LIMIT 1",
        )?;
        for row in latest.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (json, stock) = row?;
            if !seen.insert(stock.clone()) {
                continue;
            }
            let current: Document = serde_json::from_str(&json)?;
            if let Some(json) = previous
                .query_row(rusqlite::params![stock, current.date], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
            {
                let old: Document = serde_json::from_str(&json)?;
                if !changes_between(&current, &old).is_empty() {
                    changes.push((current, old));
                }
            }
            if changes.len() == 4 {
                break;
            }
        }
        let briefing = crate::intelligence::load_briefing(&db.conn)?;
        let telegram = crate::telegram::store::listing(&db.conn, &Default::default())?.latest;
        let latest = [
            LatestReport::new(
                briefing.batch.clone(),
                briefing.title,
                briefing.date,
                briefing.author,
                briefing
                    .topics
                    .iter()
                    .flatten()
                    .filter(|row| row.batch == briefing.batch)
                    .map(|row| (row.heading.as_str(), row.text.as_str())),
            ),
            telegram.map_or_else(LatestReport::default, |row| {
                LatestReport::new(
                    row.id,
                    row.title,
                    row.date,
                    row.author,
                    row.sections
                        .iter()
                        .map(|(heading, text)| (heading.as_str(), text.as_str())),
                )
            }),
        ];
        let today = Local::now().date_naive();
        let journal_today = db
            .conn
            .query_row(
                "SELECT id FROM documents WHERE kind='journal' AND deleted=0 AND date=?1
             AND coalesce(json_extract(json,'$.archived'),0)=0 ORDER BY updated DESC,id LIMIT 1",
                [today.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let decision_cases = crate::decision_engine::list(db, None)?;
        let agenda = rail::appointments(upcoming, &due, &decision_cases, today);
        Ok(Self {
            decision_cases,
            decision_failures: crate::decision_engine::error_summary(db)?,
            unread_reports: db.conn.query_row("SELECT count(*) FROM research_reports WHERE deleted=0 AND archived=0 AND opened=''",[],|r|r.get(0))?,
            pending_reports,
            inbox,
            latest,
            changes,
            agenda,
            related: rail::related(db)?,
            journal_today,
            loaded_on: Some(today),
            error: false,
        })
    }

    pub(crate) fn unavailable(error: anyhow::Error) -> Self {
        tracing::warn!(%error, "Unable to load research desk");
        Self {
            error: true,
            ..Default::default()
        }
    }
}

fn changes_between(current: &Document, old: &Document) -> Vec<String> {
    let mut changes = vec![];
    for (field, before, after, suffix) in [
        (
            "기대수익률",
            old.expected_return_pct,
            current.expected_return_pct,
            "%",
        ),
        (
            "확신도",
            Some(old.confidence),
            Some(current.confidence),
            "%",
        ),
    ] {
        if let (Some(before), Some(after)) = (before, after) {
            if (before - after).abs() > 0.0001 {
                changes.push(format!("{field} {before:.1}{suffix} → {after:.1}{suffix}"));
            }
        }
    }
    if old.expected_profit != current.expected_profit {
        changes.push("순이익 추정 입력 변경".into());
    }
    if old.fair_value != current.fair_value {
        changes.push("주당 적정가치 변경".into());
    }
    if old.counter != current.counter {
        changes.push("반대 근거 변경".into());
    }
    changes
}

#[derive(Default)]
struct LatestReport {
    id: String,
    title: String,
    byline: String,
    excerpt: String,
}

impl LatestReport {
    fn new<'a>(
        id: String,
        title: String,
        date: String,
        author: String,
        excerpts: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let excerpt = excerpts
            .filter_map(|(heading, markdown)| {
                let text = crate::document_viewer::preview_line(markdown);
                (!text.is_empty()).then(|| format!("{heading} · {text}"))
            })
            .take(2)
            .collect::<Vec<_>>()
            .join("  ");
        Self {
            id,
            title,
            byline: [date, author]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            excerpt,
        }
    }
}

const GAP: f32 = 16.;
pub(crate) const MAX_WIDTH: f32 = 3000.;
const MIN_DOCK_WIDTH: f32 = 1200.;

#[derive(Debug, PartialEq)]
struct DeskLayout {
    width: f32,
    offset: f32,
    center: f32,
    rail: Option<f32>,
}

impl DeskLayout {
    fn new(available: f32, show_rail: bool) -> Self {
        let width = available.clamp(0., MAX_WIDTH);
        let rail_width = (width * 0.27).round().clamp(340., 560.);
        let rail = (show_rail && width >= MIN_DOCK_WIDTH && width - rail_width - GAP >= 780.)
            .then_some(rail_width);
        Self {
            width,
            offset: ((available - width) / 2.).max(0.),
            center: width - rail.map_or(0., |width| width + GAP),
            rail,
        }
    }
}

fn action(ui: &mut egui::Ui, label: &str, primary: bool) -> egui::Response {
    let button = if primary {
        theme::primary_button(ui, label)
    } else {
        egui::Button::new(label)
    };
    let response = ui.add(button.min_size(egui::vec2(0., 32.)));
    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
    response
}

fn card<R>(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    theme::panel(ui)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            ui.label(theme::headline(title, 19.));
            ui.separator();
            contents(ui)
        })
        .inner
}

pub(crate) fn split<T>(
    ui: &mut egui::Ui,
    left: f32,
    right: f32,
    state: &mut T,
    first: impl FnOnce(&mut T, &mut egui::Ui),
    second: impl FnOnce(&mut T, &mut egui::Ui),
) {
    let bounds = ui.available_rect_before_wrap();
    let mut left_bounds = bounds;
    left_bounds.set_width(left);
    let mut right_bounds = bounds;
    right_bounds.min.x += left + GAP;
    right_bounds.set_width(right);
    let mut child = |bounds: egui::Rect, side| {
        let mut column = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(side)
                .max_rect(bounds)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        // Keep columns separate horizontally; vertical clipping belongs to the scroll viewport.
        let mut clip = column.clip_rect();
        clip.min.x = clip.min.x.max(bounds.min.x);
        clip.max.x = clip.max.x.min(bounds.max.x);
        column.set_clip_rect(clip);
        column.set_width(bounds.width());
        column
    };
    let mut left_ui = child(left_bounds, "desk-left-column");
    first(state, &mut left_ui);
    let mut right_ui = child(right_bounds, "desk-right-column");
    second(state, &mut right_ui);
    let bottom = left_ui.min_rect().max.y.max(right_ui.min_rect().max.y);
    ui.allocate_rect(
        egui::Rect::from_min_max(bounds.min, egui::pos2(right_bounds.max.x, bottom)),
        egui::Sense::hover(),
    );
}

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_ready(a: &Atlas) -> bool {
    a.desk.research.loaded_on.is_some() || a.desk.research.error
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let today = Local::now().date_naive();
    if a.desk.research.loaded_on.is_some_and(|day| day != today)
        && a.desk.research_day_requested != Some(today)
    {
        a.desk.research_day_requested = Some(today);
        a.refresh();
    }
    let show_rail = a
        .prefs
        .layout
        .inspector_by_page
        .get("desk")
        .copied()
        .unwrap_or(true);
    let layout = DeskLayout::new(ui.available_width(), show_rail);
    if layout.rail.is_some() {
        a.desk.review_drawer = false;
    }
    let mut bounds = ui.available_rect_before_wrap();
    bounds.min.x += layout.offset;
    bounds.set_width(layout.width);
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bounds), |ui| {
        ui.set_width(layout.width);
        ui.set_clip_rect(ui.clip_rect().intersect(bounds));
        header(a, ui, today, &layout);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("research-home")
            .auto_shrink([false, false]);
        let to_top = a.desk.audit_desk_top;
        if to_top {
            crate::market_pulse_view::cancel_jump(ui.ctx());
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let shown = scroll.show(ui, |ui| {
            if a.desk.research.error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "연구 데스크 자료를 불러오지 못했습니다.",
                );
                if action(ui, "새로 고침", false).clicked() {
                    a.refresh();
                }
            }
            workflow(a, ui, today);
            ui.add_space(GAP - ui.spacing().item_spacing.y);
            crate::market_pulse_view::show(a, ui);
            ui.add_space(GAP - ui.spacing().item_spacing.y);
            crate::market_outlook::panel(a, ui);
            ui.add_space(GAP + 10.);
            let work = ui.label(theme::overline(ui, a.t("오늘의 작업", "Today's work")));
            crate::market_pulse_view::land(ui, &work, "work");
            ui.add_space(6. - ui.spacing().item_spacing.y);
            rail::focus_banner(a, ui, today);
            ui.add_space(GAP - ui.spacing().item_spacing.y);
            metrics(a, ui);
            ui.add_space(GAP);
            if let Some(rail_width) = layout.rail {
                split(ui, layout.center, rail_width, a, center, |a, ui| {
                    rail::show(a, ui, today)
                });
            } else {
                center(a, ui);
            }
        });
        // An eased scroll still running (a jump toward a section the page
        // cannot lift to the top) pulls a reset offset back down, so the
        // top is held until the page is really there.
        if to_top {
            a.desk.audit_desk_top = shown.state.offset.y > 0.5;
            if a.desk.audit_desk_top {
                ui.ctx().request_repaint();
            }
        }
        if a.prefs.page == Page::Dashboard && a.desk.review_drawer {
            drawer(a, ui, today);
        }
    });
}

fn header(a: &mut Atlas, ui: &mut egui::Ui, today: NaiveDate, layout: &DeskLayout) {
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::headline(a.t("연구 데스크", "Research desk"), 29.));
            let weekday = ["월", "화", "수", "목", "금", "토", "일"]
                [today.weekday().num_days_from_monday() as usize];
            ui.weak(if a.prefs.english {
                today.format("%A, %B %-d").to_string()
            } else {
                format!("{} {weekday}요일", today.format("%-m월 %-d일"))
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if layout.rail.is_some() {
                if action(ui, "검토 패널 접기", false).clicked() {
                    set_rail(a, false);
                }
            } else {
                let response = action(ui, a.t("검토 현황", "Review panel"), false);
                if !a.desk.review_drawer && a.desk.review_restore_focus > 0 {
                    response.request_focus();
                    a.desk.review_restore_focus -= 1;
                    if a.desk.review_restore_focus > 0 {
                        ui.ctx().request_repaint();
                    }
                }
                if response.clicked() {
                    a.desk.review_drawer = true;
                    a.desk.review_drawer_focus = true;
                }
                if DeskLayout::new(layout.width, true).rail.is_some()
                    && action(ui, "패널 고정", false).clicked()
                {
                    set_rail(a, true);
                }
            }
        });
    });
    ui.add_space(10.);
}

pub(crate) fn toggle(a: &mut Atlas, ctx: &egui::Context) {
    let width = ctx.screen_rect().width();
    let nav = if workspace::sidebar_expanded(a, ctx) {
        a.prefs.layout.sidebar_width.clamp(200., 272.)
    } else {
        56.
    };
    let available = width - nav - if width < 1440. { 32. } else { 48. };
    let enabled = a
        .prefs
        .layout
        .inspector_by_page
        .get("desk")
        .copied()
        .unwrap_or(true);
    if DeskLayout::new(available, true).rail.is_some() {
        set_rail(a, !enabled);
    } else {
        a.desk.review_drawer = !a.desk.review_drawer;
        a.desk.review_drawer_focus = a.desk.review_drawer;
    }
}

fn set_rail(a: &mut Atlas, visible: bool) {
    a.prefs
        .layout
        .inspector_by_page
        .insert("desk".into(), visible);
    a.desk.review_drawer = false;
    a.persist();
}

fn drawer(a: &mut Atlas, parent: &egui::Ui, today: NaiveDate) {
    let ctx = parent.ctx();
    let screen = ctx.screen_rect();
    let width = (screen.width() - 18.).clamp(160., 448.);
    let height = (screen.height() - 82.).max(135.);
    let id = egui::Id::new("desk-review-drawer");
    let opening = std::mem::take(&mut a.desk.review_drawer_focus);
    let dialog = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(egui::Align2::RIGHT_TOP, egui::vec2(0., 48.)))
        .frame(theme::panel(parent).inner_margin(12))
        .show(ctx, |ui| {
            ui.set_width(width - 26.);
            ui.set_height(height - 26.);
            let mut close = false;
            ui.horizontal(|ui| {
                ui.label(theme::headline("검토 현황", 23.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = action(ui, "검토 패널 닫기", false);
                    if opening {
                        response.request_focus();
                    }
                    close = response.clicked();
                });
            });
            ui.separator();
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("desk-review-scroll")
                .auto_shrink([false, false]);
            if opening {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show(ui, |ui| rail::show(a, ui, today));
            close
        });
    if dialog.inner || dialog.should_close() {
        a.desk.review_drawer = false;
        // The modal layer still owns focus on the frame that closes it.
        a.desk.review_restore_focus = 2;
        ctx.request_repaint();
    }
}

/// Every way to start work from the desk, in one row: bring material in,
/// find it, then write.
fn workflow(a: &mut Atlas, ui: &mut egui::Ui, today: NaiveDate) {
    ui.horizontal_wrapped(|ui| {
        if action(ui, a.t("자료 가져오기", "Import material"), true).clicked() {
            crate::import_material::open(a);
        }
        if action(ui, a.t("자료 찾기", "Find research"), false).clicked() {
            workspace::open_palette(a);
        }
        ui.add_space(8.);
        if action(ui, a.t("오늘의 일기", "Today's journal"), false).clicked() {
            workspace::today_journal(a, today);
        }
        if action(ui, a.t("새 투자 검토", "New review"), false).clicked() {
            crate::decision_workspace::start(a, None);
        }
        if action(ui, a.t("새 투자 가설", "New thesis"), false).clicked() {
            workspace::compose(a, Kind::Thesis);
        }
    });
}

/// Four counts as clickable tiles; each opens the list it counts.
fn metrics(a: &mut Atlas, ui: &mut egui::Ui) {
    let desk = &a.desk.research;
    let values = [
        (
            "미분석 리포트",
            "Unanalysed",
            "AI 분석 대기",
            "Awaiting analysis",
            desk.pending_reports,
        ),
        (
            "미분류 자료",
            "Unclassified",
            "정리가 필요한 노트",
            "Notes to sort",
            desk.inbox,
        ),
        (
            "보유 종목",
            "Holdings",
            "보유 종목 보기",
            "Open holdings",
            a.stocks.iter().filter(|s| s.holding && !s.deleted).count(),
        ),
        (
            "미열람 리포트",
            "Unread",
            "아직 읽지 않음",
            "Not opened yet",
            desk.unread_reports,
        ),
    ];
    let loaded = desk.loaded_on.is_some();
    let width = ui.available_width();
    let columns = if width >= 620. { 4 } else { 2 };
    let cell = (width - GAP * (columns - 1) as f32) / columns as f32;
    let mut clicked = None;
    for (row_index, row) in values.chunks(columns).enumerate() {
        if row_index > 0 {
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (offset, (ko, en, hint_ko, hint_en, count)) in row.iter().enumerate() {
                let index = row_index * columns + offset;
                let name = a.t(ko, en);
                let value = if loaded {
                    count.to_string()
                } else {
                    "—".into()
                };
                if tile(ui, cell, name, &value, a.t(hint_ko, hint_en)) {
                    clicked = Some(index);
                }
            }
        });
    }
    match clicked {
        Some(0) => crate::library::view::open_shelf(a, "AI 분석 대기"),
        Some(1) => {
            a.navigate(Page::Documents(Kind::Note));
            a.filter.unclassified_only = true;
            a.refresh();
        }
        Some(2) => a.navigate(Page::Stocks(true)),
        Some(_) => crate::library::view::open_shelf(a, "미열람"),
        None => {}
    }
}

fn tile(ui: &mut egui::Ui, width: f32, name: &str, value: &str, hint: &str) -> bool {
    let visuals = ui.visuals().clone();
    let shown = theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            // 18 px margin and 1 px stroke on each side.
            ui.set_width((width - 38.).max(40.));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                ui.add(egui::Label::new(theme::overline(ui, name)).truncate());
                ui.label(theme::headline(value, 28.).color(visuals.strong_text_color()));
                ui.add(egui::Label::new(egui::RichText::new(hint).small().weak()).truncate());
            });
        });
    let rect = shown.response.rect;
    let response = ui
        .interact(
            rect,
            ui.id().with(("desk-metric", name)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            theme::RADIUS_PANEL,
            egui::Stroke::new(
                1_f32,
                theme::tint(visuals.window_stroke.color, visuals.hyperlink_color, 0.6),
            ),
            egui::StrokeKind::Inside,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    crate::ui_audit::mark_scrolled(ui, &response, name, "button");
    response.clicked()
}

fn center(a: &mut Atlas, ui: &mut egui::Ui) {
    let open = {
        let reports = &a.desk.research.latest;
        let mut chosen = None;
        let width = ui.available_width();
        if width >= 760. {
            let cell = (width - GAP) / 2.;
            split(
                ui,
                cell,
                cell,
                &mut chosen,
                |chosen, ui| {
                    if latest_card(a, ui, &reports[0], 0) {
                        *chosen = Some(0);
                    }
                },
                |chosen, ui| {
                    if latest_card(a, ui, &reports[1], 1) {
                        *chosen = Some(1);
                    }
                },
            );
        } else {
            for (index, report) in reports.iter().enumerate() {
                if latest_card(a, ui, report, index) {
                    chosen = Some(index);
                }
            }
        }
        chosen.map(|index| (index, reports[index].id.clone()))
    };
    if let Some((index, id)) = open {
        match (index, id.is_empty()) {
            (0, false) => crate::intelligence::open_recent(a, id),
            (0, true) => a.navigate(Page::Intelligence),
            (_, false) => crate::telegram::open_report(a, id),
            (_, true) => a.navigate(Page::Telegram),
        }
        return;
    }
    ui.add_space(GAP - ui.spacing().item_spacing.y);
    if crate::hub::view::desk_card(a, ui) {
        return;
    }
    workspace::home_records(a, ui);
    if !a.desk.risks.is_empty() {
        ui.collapsing("약화·반증된 가설", |ui| {
            for item in a.desk.risks.clone() {
                if action(ui, &item.title, false).clicked() {
                    workspace::open_doc(a, item.id, Kind::Thesis);
                }
            }
        });
    }
    if !a.desk.research.changes.is_empty() {
        ui.collapsing("최근 리뷰 변경", |ui| {
            for (current, previous) in a.desk.research.changes.clone() {
                if ui.link(current.display_title()).clicked() {
                    workspace::open_doc(a, current.id.clone(), Kind::Review);
                }
                ui.weak(format!(
                    "{} · {}",
                    current.date,
                    changes_between(&current, &previous).join(" · ")
                ));
            }
        });
    }
}

fn latest_card(a: &Atlas, ui: &mut egui::Ui, report: &LatestReport, index: usize) -> bool {
    let title = if index == 0 {
        a.t("최신 투자 인텔리전스", "Latest intelligence")
    } else {
        a.t("최신 텔레그램 분석", "Latest Telegram analysis")
    };
    card(ui, title, |ui| {
        ui.set_min_height(
            if a.desk
                .research
                .latest
                .iter()
                .any(|report| !report.id.is_empty())
            {
                132.
            } else {
                76.
            },
        );
        if report.id.is_empty() {
            ui.weak(if a.desk.research.error {
                "최신 리포트 확인 불가"
            } else if a.desk.research.loaded_on.is_none() {
                "리포트 불러오는 중…"
            } else {
                "등록된 리포트 없음"
            });
            return action(
                ui,
                if index == 0 {
                    "글로벌 인텔리전스 열기"
                } else {
                    "텔레그램 열기"
                },
                false,
            )
            .clicked();
        }
        let label = if report.title.trim().is_empty() {
            "제목 없는 리포트"
        } else {
            &report.title
        };
        let response = ui
            .add(
                egui::Button::new(theme::headline(label, 16.))
                    .truncate()
                    .frame(false),
            )
            .on_hover_text(label);
        crate::ui_audit::mark_scrolled(ui, &response, label, "button");
        ui.add(egui::Label::new(egui::RichText::new(&report.byline).weak().size(13.)).truncate());
        if !report.excerpt.is_empty() {
            let mut job = egui::text::LayoutJob::simple(
                report.excerpt.clone(),
                egui::FontId::proportional(14.),
                ui.visuals().text_color(),
                ui.available_width().min(640.),
            );
            job.wrap.max_rows = 3;
            ui.label(ui.fonts(|fonts| fonts.layout_job(job)));
        }
        response.clicked()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desk_columns_follow_logical_space_and_cap_only_the_desk() {
        for (usable, x, center, rail) in [
            (1664., 0., 1199., Some(449.)),
            (2304., 0., 1728., Some(560.)),
            (3584., 292., 2424., Some(560.)),
            (1192., 0., 1192., None),
            (812., 0., 812., None),
        ] {
            let layout = DeskLayout::new(usable, true);
            assert_eq!(
                (layout.offset, layout.center, layout.rail),
                (x, center, rail)
            );
        }
        assert_eq!(DeskLayout::new(3584., false).rail, None);
        assert!(DeskLayout::new(1200., true).center >= 780.);
    }

    #[test]
    fn desk_refresh_uses_saved_reports_and_current_calendar_state() -> Result<()> {
        use crate::{domain::Stock, library::store};

        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock = Stock {
            name: "테스트 종목".into(),
            holding: true,
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let mut report = store::Report::new();
        report.stocks.push(stock.id);
        store::save(&mut db, &report, "등록")?;
        let mut event = Document::new(Kind::Event);
        event.title = "테스트 일정".into();
        db.save_document(&event, "등록")?;

        let load = |db: &Database| {
            let feed = crate::workspace::Feed::load(db, None)?;
            ResearchDesk::load(db, &feed.upcoming)
        };
        let desk = load(&db)?;
        assert_eq!((desk.pending_reports, desk.unread_reports), (1, 1));
        assert_eq!((desk.related.len(), desk.agenda.len()), (1, 1));

        db.conn.execute(
            "UPDATE research_reports SET opened=?1 WHERE id=?2",
            rusqlite::params![crate::domain::now(), report.id],
        )?;
        assert_eq!(load(&db)?.unread_reports, 0);
        report = store::load(&db.conn, &report.id)?;
        report.archived = true;
        store::save(&mut db, &report, "보관")?;
        event.traded = true;
        db.save_document(&event, "완료")?;

        let desk = load(&db)?;
        assert_eq!((desk.pending_reports, desk.unread_reports), (0, 0));
        assert!(desk.related.is_empty());
        assert!(desk.agenda.is_empty());
        Ok(())
    }
}

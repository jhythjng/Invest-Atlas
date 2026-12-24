use crate::{
    analytics,
    app::{Atlas, Command, Page},
    database::Database,
    domain::{Kind, Stock},
    page_kit, theme,
};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, Color32, RichText, Stroke};
#[path = "company_overview.rs"]
mod company_overview;
pub const METRICS: [&str; 9] = [
    "투자 매력도 (점)",
    "확신도 (%)",
    "기대수익률 (%)",
    "예상 순이익 (입력 단위)",
    "시가총액 (입력 단위)",
    "포트폴리오 비중 (%)",
    "적정 시가총액 (종목 기준 통화)",
    "기록 당시 주가 (종목 기준 통화)",
    "공시 순이익 (확정 · 입력 단위)",
];
#[derive(Clone)]
pub struct Point {
    pub id: String,
    pub updated: String,
    pub date: NaiveDate,
    pub values: [Option<f64>; 9],
    pub earnings_period: String,
    pub earnings_source: String,
}
pub fn history(db: &Database, id: &str) -> anyhow::Result<Vec<Point>> {
    let mut stmt=db.conn.prepare("SELECT d.json FROM documents d JOIN entity_links l ON l.document_id=d.id WHERE l.stock_id=?1 AND d.kind='review' AND d.deleted=0 ORDER BY d.date DESC,d.updated DESC LIMIT 240")?;
    let mut points = vec![];
    let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
    for row in rows {
        let d: crate::domain::Document = serde_json::from_str(&row?)?;
        points.push(Point {
            id: d.id,
            updated: d.updated,
            date: NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")?,
            values: [
                analytics::score(&d.sections)?.0,
                Some(d.confidence),
                d.expected_return_pct,
                d.expected_profit,
                d.market_cap,
                d.portfolio_weight_pct,
                d.fair_cap,
                d.price,
                d.reported_profit,
            ],
            earnings_period: d.earnings_period,
            earnings_source: d.earnings_source,
        });
    }
    points.reverse();
    Ok(points)
}
#[derive(Clone, Copy, Debug)]
pub enum FinancialField {
    Price,
    ExpectedProfit,
    ExpectedReturn,
}

impl FinancialField {
    fn for_metric(metric: usize) -> Option<Self> {
        match metric {
            7 => Some(Self::Price),
            3 => Some(Self::ExpectedProfit),
            2 => Some(Self::ExpectedReturn),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Price => "주가",
            Self::ExpectedProfit => "예상 순이익",
            Self::ExpectedReturn => "기대수익률 (%)",
        }
    }
}

pub struct FinancialEdit {
    field: Option<FinancialField>,
    targets: Vec<(String, String)>,
    date: NaiveDate,
    text: String,
    pub pending: bool,
    pub error: Option<String>,
}

pub enum FinancialChange {
    Cell(FinancialField, Option<f64>),
    Row([Option<f64>; 3]),
}

fn parse_financial_value(text: &str, percentage: bool) -> anyhow::Result<Option<f64>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let text = if percentage {
        text.strip_suffix('%').unwrap_or(text).trim()
    } else {
        text
    };
    let value = text
        .parse::<f64>()
        .map_err(|_| anyhow::anyhow!("유한한 숫자를 입력하세요."))?;
    anyhow::ensure!(value.is_finite(), "유한한 숫자를 입력하세요.");
    Ok(Some(value))
}

fn parse_financial_edit(
    text: &str,
    field: Option<FinancialField>,
) -> anyhow::Result<Vec<FinancialChange>> {
    if let Some(field) = field {
        return Ok(vec![FinancialChange::Cell(
            field,
            parse_financial_value(text, matches!(field, FinancialField::ExpectedReturn))?,
        )]);
    }
    let rows = text.trim_end_matches(['\r', '\n']);
    rows.split('\n')
        .enumerate()
        .map(|(index, row)| {
            let mut cells = row.trim_end_matches('\r').split('\t');
            let (Some(price), Some(profit), Some(returns), None) =
                (cells.next(), cells.next(), cells.next(), cells.next())
            else {
                anyhow::bail!(
                    "{}행에 주가, 예상 순이익, 기대수익률을 각각 입력하세요.",
                    index + 1
                );
            };
            (|| -> anyhow::Result<_> {
                Ok(FinancialChange::Row([
                    parse_financial_value(price, false)?,
                    parse_financial_value(profit, false)?,
                    parse_financial_value(returns, true)?,
                ]))
            })()
            .map_err(|error| anyhow::anyhow!("{}행: {error}", index + 1))
        })
        .collect()
}

pub fn save_financial_edits(
    db: &mut Database,
    updates: Vec<(String, String, FinancialChange)>,
) -> anyhow::Result<()> {
    db.update_review_documents(updates, apply_financial_change)
}

fn apply_financial_change(
    review: &mut crate::domain::Document,
    change: FinancialChange,
) -> Option<&'static str> {
    let original = [
        review.price,
        review.expected_profit,
        review.expected_return_pct,
    ];
    let reason = match change {
        FinancialChange::Cell(field, value) => {
            match field {
                FinancialField::Price => review.price = value,
                FinancialField::ExpectedProfit => review.expected_profit = value,
                FinancialField::ExpectedReturn => review.expected_return_pct = value,
            }
            "재무 표 셀 편집"
        }
        FinancialChange::Row([price, profit, returns]) => {
            review.price = price;
            review.expected_profit = profit;
            review.expected_return_pct = returns;
            "재무 표 붙여넣기"
        }
    };
    (original
        != [
            review.price,
            review.expected_profit,
            review.expected_return_pct,
        ])
    .then_some(reason)
}

fn edit_financial_cell(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(edit) = &mut a.desk.finance_edit else {
        return;
    };
    let mut open_source = None;
    let mut submit = None;
    let mut cancel = false;
    egui::Window::new(edit.field.map_or("재무 값 붙여넣기", FinancialField::label))
        .id(egui::Id::new("financial-cell-editor"))
        .collapsible(false)
        .resizable(false)
        .show(ui.ctx(), |ui| {
            ui.label(edit.date.to_string());
            if edit.field.is_some() {
                ui.add_enabled(
                    !edit.pending,
                    crate::theme::field(&mut edit.text).hint_text("미입력"),
                );
            } else {
                ui.label("주가 → 예상 순이익 → 기대수익률 (%)");
                ui.label(format!(
                    "선택한 날짜부터 선택 당시 표 순서로 최대 {}행을 수정합니다.",
                    edit.targets.len()
                ));
                ui.label("스프레드시트에서 연속된 열 3개를 복사해 붙여넣으세요.");
                ui.label("빈 셀을 저장하면 기존 값이 지워집니다.");
                ui.add_enabled(
                    !edit.pending,
                    crate::theme::area(&mut edit.text)
                        .desired_width(360.)
                        .desired_rows(2),
                );
            }
            if let Some(error) = &edit.error {
                ui.label(error);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!edit.pending, egui::Button::new("저장"))
                    .clicked()
                {
                    match parse_financial_edit(&edit.text, edit.field) {
                        Ok(changes) if changes.len() <= edit.targets.len() => {
                            submit = Some(changes)
                        }
                        Ok(_) => edit.error = Some("붙여넣을 행이 대상 범위를 초과합니다.".into()),
                        Err(error) => edit.error = Some(error.to_string()),
                    }
                }
                if ui
                    .add_enabled(!edit.pending, egui::Button::new("원본 리뷰 열기"))
                    .clicked()
                {
                    open_source = edit.targets.first().map(|t| t.0.clone());
                }
                cancel = ui
                    .add_enabled(!edit.pending, egui::Button::new("취소"))
                    .clicked();
            });
        });
    if let Some(id) = open_source {
        a.desk.finance_edit = None;
        crate::workspace::open_doc(a, id, Kind::Review);
    } else if cancel {
        a.desk.finance_edit = None;
    } else if let Some(changes) = submit {
        edit.pending = true;
        edit.error = None;
        let updates = edit
            .targets
            .iter()
            .cloned()
            .zip(changes)
            .map(|((id, updated), change)| (id, updated, change))
            .collect();
        a.send(Command::FinancialCell(updates));
    }
}

/// 실적 및 가치: what the reviews recorded, as charts, a comparison or a table.
fn charts(a: &mut Atlas, ui: &mut egui::Ui) {
    let days = a.desk.days;
    let cutoff = chrono::Local::now().date_naive() - chrono::Duration::days(days);
    let points: Vec<Point> = a
        .desk
        .points
        .iter()
        .filter(|p| days == 0 || p.date >= cutoff)
        .cloned()
        .collect();
    let recorded: [bool; METRICS.len()] =
        std::array::from_fn(|i| points.iter().any(|p| p.values[i].is_some()));
    let count = (!points.is_empty())
        .then(|| page_kit::count(points.len(), points.len() >= 240, a.prefs.english));
    let title = a.t("리뷰에 적은 값", "Values from reviews");
    page_kit::list(
        ui,
        title,
        count.as_deref(),
        |_| {},
        |ui| {
            ui.horizontal_wrapped(|ui| chart_controls(a, ui, &recorded));
            ui.add_space(6.);
            if points.is_empty() {
                let (title, note) = if days == 0 {
                    (
                        a.t("아직 종목 리뷰가 없습니다.", "No reviews yet."),
                        a.t(
                            "투자 판단 → 종목 리뷰에서 리뷰를 쓰고 주가나 예상 순이익을 적으면 여기에 추이가 그려집니다.",
                            "Write a review with a price or expected profit to see its trend here.",
                        ),
                    )
                } else {
                    (
                        a.t(
                            "이 기간에 쓴 리뷰가 없습니다.",
                            "No reviews in this period.",
                        ),
                        a.t("기간을 전체로 바꿔 보세요.", "Try all time."),
                    )
                };
                page_kit::list_empty(ui, title, note);
            } else {
                chart_body(a, ui, &points, &recorded);
            }
        },
    );
}

/// The view switch, the period and, for the charts, which metrics to draw.
fn chart_controls(a: &mut Atlas, ui: &mut egui::Ui, recorded: &[bool; METRICS.len()]) {
    let views = [
        a.t("개별 차트", "Charts"),
        a.t("변화율 비교", "Change comparison"),
        a.t("데이터 표", "Data table"),
    ];
    let current = match (a.desk.show_finance_table, a.desk.compare_finance_trends) {
        (true, _) => 2,
        (false, true) => 1,
        (false, false) => 0,
    };
    if let Some(chosen) = page_kit::segmented(ui, &views, current) {
        a.desk.show_finance_table = chosen == 2;
        a.desk.compare_finance_trends = chosen == 1;
    }
    let period_options = [
        (30, a.t("1개월", "1 month")),
        (90, a.t("3개월", "3 months")),
        (365, a.t("1년", "1 year")),
        (0, a.t("전체 기간", "All time")),
    ];
    let period = period_options
        .iter()
        .find(|(days, _)| *days == a.desk.days)
        .map_or(period_options[3].1, |(_, label)| *label);
    egui::ComboBox::from_id_salt("finance-period")
        .selected_text(period)
        .show_ui(ui, |ui| {
            for (days, label) in period_options {
                ui.selectable_value(&mut a.desk.days, days, label);
            }
        });
    if current == 0 {
        let of = recorded.iter().filter(|&&on| on).count();
        let shown = drawn(&a.desk.metrics, recorded).len();
        ui.menu_button(
            format!("{} {shown}/{of} ▼", a.t("표시 지표", "Metrics")),
            |ui| {
                for (i, name) in METRICS.iter().enumerate() {
                    // A metric no review recorded has nothing to draw.
                    ui.add_enabled_ui(recorded[i], |ui| {
                        crate::theme::check(ui, &mut a.desk.metrics[i], *name);
                    });
                }
            },
        );
    }
}

/// The metrics to draw: the chosen ones that some review recorded.
fn drawn(chosen: &[bool; METRICS.len()], recorded: &[bool; METRICS.len()]) -> Vec<usize> {
    (0..METRICS.len())
        .filter(|&i| chosen[i] && recorded[i])
        .collect()
}

fn chart_body(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    points: &[Point],
    recorded: &[bool; METRICS.len()],
) {
    let refs: Vec<&Point> = points.iter().collect();
    if a.desk.show_finance_table {
        let previous = a.prefs.layout.financial_table;
        financial_table(
            ui,
            &refs,
            &mut a.desk.finance_sort,
            &mut a.error,
            &mut a.desk.finance_edit,
            &mut a.prefs.layout.financial_table,
        );
        if previous != a.prefs.layout.financial_table {
            a.persist();
        }
        edit_financial_cell(a, ui);
        return;
    }
    if a.desk.compare_finance_trends {
        compare_financial_trends(ui, &refs);
        return;
    }
    let shown = drawn(&a.desk.metrics, recorded);
    if shown.is_empty() {
        page_kit::list_empty(
            ui,
            a.t("그릴 지표가 없습니다.", "Nothing to draw."),
            a.t(
                "표시 지표에서 볼 지표를 고르세요.",
                "Choose metrics to display in the menu.",
            ),
        );
        return;
    }
    const CHART: f32 = 520.;
    let gap = page_kit::GAP;
    let columns = (((ui.available_width() + gap) / (CHART + gap)) as usize).clamp(1, 3);
    egui::ScrollArea::vertical()
        .id_salt("finance-charts")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for row in shown.chunks(columns) {
                ui.columns(columns, |cells| {
                    for (ui, &metric) in cells.iter_mut().zip(row) {
                        metric_chart(ui, points, metric);
                    }
                });
                ui.add_space(gap);
            }
        });
}

/// One metric: its name and latest value over its trend.
fn metric_chart(ui: &mut egui::Ui, points: &[Point], metric: usize) {
    let name = METRICS[metric];
    let series: Vec<_> = points.iter().map(|p| (p.date, p.values[metric])).collect();
    ui.horizontal(|ui| {
        ui.strong(name);
        if let Some(value) = series.iter().rev().find_map(|(_, value)| *value) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(theme::headline(plain_number(value), 16.));
            });
        }
    });
    plot(ui, &series, name);
}

/// A value with thousands separators and at most two decimals.
fn plain_number(value: f64) -> String {
    let text = format!("{:.2}", value.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push('.');
        out.push_str(part);
    }
    if value < 0. && out != "0" {
        out.insert(0, '−');
    }
    out
}

const COMPARISON_METRICS: [(usize, &str, Color32, Color32); 3] = [
    (
        0,
        "투자 매력도",
        Color32::from_rgb(111, 175, 255),
        Color32::from_rgb(33, 82, 155),
    ),
    (
        7,
        "기록 주가",
        Color32::from_rgb(64, 201, 154),
        Color32::from_rgb(12, 114, 76),
    ),
    (
        3,
        "예상 순이익 (추정)",
        Color32::from_rgb(238, 175, 82),
        Color32::from_rgb(155, 87, 8),
    ),
];

fn normalized_trend(points: &[&Point], metric: usize) -> Option<(NaiveDate, Vec<Option<f64>>)> {
    let index = points.iter().position(|point| {
        point.values[metric].is_some_and(|value| value.is_finite() && value != 0.)
    })?;
    let baseline = points[index].values[metric]?;
    let relative = points
        .iter()
        .enumerate()
        .map(|(i, point)| {
            if i < index {
                return None;
            }
            point.values[metric]
                .map(|value| (value / baseline.abs() - baseline.signum()) * 100.)
                .filter(|change| change.is_finite())
        })
        .collect();
    Some((points[index].date, relative))
}

fn compare_financial_trends(ui: &mut egui::Ui, points: &[&Point]) {
    ui.small("첫 번째 유효한 0이 아닌 값 대비 변화율 (%) · (현재값 − 기준값) ÷ |기준값| × 100");
    let id = ui.make_persistent_id("review-comparison-metrics");
    let mut visibility = ui
        .data(|data| data.get_temp::<[bool; 3]>(id))
        .unwrap_or([true; 3]);
    ui.horizontal_wrapped(|ui| {
        for ((_, title, _, _), visible) in COMPARISON_METRICS.iter().zip(&mut visibility) {
            crate::theme::check(ui, visible, *title);
        }
    });
    ui.data_mut(|data| data.insert_temp(id, visibility));

    let dark = ui.visuals().dark_mode;
    let mut series = Vec::new();
    for ((metric, title, night, day), visible) in COMPARISON_METRICS.into_iter().zip(visibility) {
        if visible {
            if let Some((baseline, trend)) = normalized_trend(points, metric) {
                let color = if dark { night } else { day };
                ui.colored_label(color, format!("{title} · 기준일 {baseline}"));
                series.push((metric, title, color, trend));
            } else {
                ui.small(format!("{title} · 비교할 기준값 없음"));
            }
        }
    }
    let Some(first) = points.first().map(|point| point.date) else {
        ui.small("표시할 리뷰가 없습니다.");
        return;
    };
    if series.is_empty() {
        return;
    }
    let mut min: f64 = 0.;
    let mut max: f64 = 0.;
    for (_, _, _, trend) in &series {
        for value in trend.iter().flatten().copied() {
            min = min.min(value);
            max = max.max(value);
        }
    }
    let last = points.last().expect("first review exists").date;
    let span = (last - first).num_days().max(1) as f32;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(80.), 205.),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4., ui.visuals().faint_bg_color);
    let plot = egui::Rect::from_min_max(
        rect.min + egui::vec2(68., 14.),
        rect.max - egui::vec2(12., 28.),
    );
    let scale = max.abs().max(min.abs()).max(1.);
    let x_at = |date: NaiveDate| {
        if last == first {
            plot.center().x
        } else {
            plot.left() + plot.width() * (date - first).num_days() as f32 / span
        }
    };
    let y_at = |value: f64| {
        if max == min {
            plot.center().y
        } else {
            let ratio = ((value / scale - min / scale) / (max / scale - min / scale)) as f32;
            plot.bottom() - plot.height() * ratio
        }
    };
    let axis = ui.visuals().weak_text_color();
    painter.hline(
        plot.x_range(),
        y_at(0.),
        Stroke::new(1_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
    );
    for value in if min == max { vec![0.] } else { vec![min, max] } {
        painter.text(
            egui::pos2(plot.left() - 6., y_at(value)),
            egui::Align2::RIGHT_CENTER,
            format!("{value:.1}%"),
            crate::theme::chart_font(ui),
            axis,
        );
    }
    for (date, x, align) in [
        (first, plot.left(), egui::Align2::LEFT_BOTTOM),
        (last, plot.right(), egui::Align2::RIGHT_BOTTOM),
    ] {
        if date == first && align == egui::Align2::RIGHT_BOTTOM {
            continue;
        }
        painter.text(
            egui::pos2(x, rect.bottom() - 3.),
            align,
            date.to_string(),
            crate::theme::chart_font(ui),
            axis,
        );
    }
    let hover = response
        .hover_pos()
        .filter(|mouse| plot.contains(*mouse))
        .and_then(|mouse| {
            points
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (x_at(a.date) - mouse.x)
                        .abs()
                        .total_cmp(&(x_at(b.date) - mouse.x).abs())
                })
                .map(|(index, _)| index)
        });
    for (_, _, color, trend) in &series {
        let mut previous = None;
        for (index, value) in trend.iter().enumerate() {
            if let Some(value) = value {
                let position = egui::pos2(x_at(points[index].date), y_at(*value));
                if let Some(from) = previous {
                    painter.line_segment([from, position], Stroke::new(1.7_f32, *color));
                }
                let isolated =
                    previous.is_none() && trend.get(index + 1).is_none_or(Option::is_none);
                if isolated || hover == Some(index) {
                    painter.circle_filled(position, 2.7, *color);
                }
                previous = Some(position);
            } else {
                previous = None;
            }
        }
    }
    if let Some(index) = hover {
        let point = points[index];
        let mut details = point.date.to_string();
        for (metric, title, _, trend) in &series {
            let change = match (point.values[*metric], trend[index]) {
                (Some(raw), Some(percent)) => format!("{raw:.2} · {percent:+.2}%"),
                (Some(raw), None) => format!("{raw:.2} · 비교값 없음"),
                (None, _) => "미입력".into(),
            };
            details.push_str(&format!("\n{title}  {change}"));
        }
        response.on_hover_text(details);
    }
}

const FINANCIAL_COLUMNS: [&str; 6] = [
    "날짜",
    "투자 매력도",
    "주가",
    "예상 순이익 (추정)",
    "기대수익률",
    "공시 순이익 (확정)",
];
const FINANCIAL_INDICES: [usize; 5] = [0, 7, 3, 2, 8];
const EARNINGS_HEADERS: [&str; 2] = ["공시 실적 기간", "공시 출처"];

fn spreadsheet_text(text: &str) -> String {
    let clean = text.replace(['\t', '\r', '\n'], " ");
    if clean.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{clean}")
    } else {
        clean
    }
}

fn financial_workbook(
    rows: &[&Point],
) -> Result<rust_xlsxwriter::Workbook, rust_xlsxwriter::XlsxError> {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("재무 기록")?;
    sheet.set_freeze_panes(1, 1)?;
    let column_count = FINANCIAL_COLUMNS.len() + EARNINGS_HEADERS.len();
    sheet.set_column_range_width(0, (column_count - 1) as u16, 20)?;
    let header = Format::new().set_bold();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    let percent_format = Format::new().set_num_format("0.00%");
    for (column, name) in FINANCIAL_COLUMNS
        .iter()
        .chain(EARNINGS_HEADERS.iter())
        .enumerate()
    {
        sheet.write_string_with_format(0, column as u16, *name, &header)?;
    }
    for (index, point) in rows.iter().enumerate() {
        let row = index as u32 + 1;
        let date = point.date;
        if let Ok(year) = u16::try_from(date.year()) {
            if let Ok(date) = ExcelDateTime::from_ymd(year, date.month() as u8, date.day() as u8) {
                sheet.write_datetime_with_format(row, 0, date, &date_format)?;
            } else {
                sheet.write_string(row, 0, date.to_string())?;
            }
        } else {
            sheet.write_string(row, 0, date.to_string())?;
        }
        for (index, metric) in FINANCIAL_INDICES.iter().copied().enumerate() {
            if let Some(value) = point.values[metric].filter(|number| number.is_finite()) {
                let column = index as u16 + 1;
                if metric == 2 {
                    sheet.write_number_with_format(row, column, value / 100.0, &percent_format)?;
                } else {
                    sheet.write_number(row, column, value)?;
                }
            }
        }
        for (column, value) in [&point.earnings_period, &point.earnings_source]
            .into_iter()
            .enumerate()
        {
            if !value.trim().is_empty() {
                sheet.write_string(row, (FINANCIAL_COLUMNS.len() + column) as u16, value)?;
            }
        }
    }
    sheet.autofilter(0, 0, rows.len() as u32, (column_count - 1) as u16)?;
    Ok(workbook)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
enum FinancialUnit {
    #[default]
    Original,
    Thousand,
    Million,
    Billion,
}

impl FinancialUnit {
    fn label(self) -> &'static str {
        match self {
            Self::Original => "입력 단위",
            Self::Thousand => "천",
            Self::Million => "백만",
            Self::Billion => "십억",
        }
    }

    fn divisor(self) -> f64 {
        match self {
            Self::Original => 1.0,
            Self::Thousand => 1_000.0,
            Self::Million => 1_000_000.0,
            Self::Billion => 1_000_000_000.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FinancialPresentation {
    widths: [f32; 5],
    reported_width: f32,
    unit: FinancialUnit,
}

impl Default for FinancialPresentation {
    fn default() -> Self {
        Self {
            widths: [135.0; 5],
            reported_width: 155.,
            unit: FinancialUnit::Original,
        }
    }
}

fn formatted_financial_value(value: Option<f64>, metric: usize, unit: FinancialUnit) -> String {
    value.map_or_else(
        || "—".into(),
        |value| match metric {
            7 | 3 | 8 => format!("{:.2}", value / unit.divisor()),
            2 => format!("{value:.2}%"),
            _ => format!("{value:.2}"),
        },
    )
}

fn financial_table(
    ui: &mut egui::Ui,
    points: &[&Point],
    sort: &mut (usize, bool),
    error: &mut Option<String>,
    edit: &mut Option<FinancialEdit>,
    presentation: &mut FinancialPresentation,
) {
    let columns = FINANCIAL_COLUMNS;
    let indices = FINANCIAL_INDICES;
    let mut rows = points.to_vec();
    let (column, ascending) = *sort;
    rows.sort_by(|a, b| {
        let order = if column == 0 {
            a.date.cmp(&b.date)
        } else {
            let metric = indices[column - 1];
            match (a.values[metric], b.values[metric]) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, None) => a.date.cmp(&b.date),
            }
        };
        if ascending {
            order
        } else {
            order.reverse()
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("표 설정 ▼", |ui| {
            ui.strong("금액 표시 단위");
            for unit in [
                FinancialUnit::Original,
                FinancialUnit::Thousand,
                FinancialUnit::Million,
                FinancialUnit::Billion,
            ] {
                ui.selectable_value(&mut presentation.unit, unit, unit.label());
            }
            ui.separator();
            ui.strong("열 너비");
            for (label, width) in columns.iter().zip(
                presentation
                    .widths
                    .iter_mut()
                    .chain(std::iter::once(&mut presentation.reported_width)),
            ) {
                ui.horizontal(|ui| {
                    ui.label(*label);
                    ui.add(
                        egui::DragValue::new(width)
                            .range(80.0..=400.0)
                            .suffix(" px"),
                    );
                });
            }
            if ui.small_button("기본 보기 복원").clicked() {
                *presentation = FinancialPresentation::default();
            }
        });
        if ui
            .button("표 복사")
            .on_hover_text("입력 단위로 복사")
            .clicked()
        {
            let mut text = [columns.as_slice(), EARNINGS_HEADERS.as_slice()]
                .concat()
                .join("\t");
            for point in &rows {
                text.push('\n');
                text.push_str(&point.date.to_string());
                for index in indices {
                    text.push('\t');
                    if let Some(value) = point.values[index] {
                        text.push_str(&value.to_string());
                    }
                }
                for value in [&point.earnings_period, &point.earnings_source] {
                    text.push('\t');
                    text.push_str(&spreadsheet_text(value));
                }
            }
            ui.ctx().copy_text(text);
        }
        let (mut csv, mut excel) = (false, false);
        ui.menu_button("내보내기 ▼", |ui| {
            csv = ui.button("CSV 파일 (.csv)").clicked();
            excel = ui.button("Excel 파일 (.xlsx)").clicked();
            if csv || excel {
                ui.close_menu();
            }
        });
        if csv {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("atlas-financial-history.csv")
                .save_file()
            {
                let result = (|| -> anyhow::Result<()> {
                    let mut writer = csv::Writer::from_path(path)?;
                    writer.write_record(columns.into_iter().chain(EARNINGS_HEADERS))?;
                    for point in &rows {
                        let values = indices.map(|index| {
                            point.values[index]
                                .map(|v| v.to_string())
                                .unwrap_or_default()
                        });
                        writer.write_record(
                            std::iter::once(point.date.to_string())
                                .chain(values)
                                .chain([
                                    spreadsheet_text(&point.earnings_period),
                                    spreadsheet_text(&point.earnings_source),
                                ]),
                        )?;
                    }
                    writer.flush()?;
                    Ok(())
                })();
                if let Err(reason) = result {
                    *error = Some(reason.to_string());
                }
            }
        }
        if excel {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Excel", &["xlsx"])
                .set_file_name("atlas-financial-history.xlsx")
                .save_file()
            {
                if let Err(reason) = financial_workbook(&rows).and_then(|mut book| book.save(path))
                {
                    *error = Some(reason.to_string());
                }
            }
        }
        ui.weak(format!("금액 표시 단위 · {}", presentation.unit.label()));
    });
    ui.small("날짜를 선택하면 해당 행부터 붙여넣을 수 있습니다. 편집 및 내보내기는 입력 단위를 사용합니다.");
    egui::ScrollArea::horizontal()
        .id_salt("finance-table-x")
        .show_viewport(ui, |ui, viewport| {
            let [date, score, price, expected, returns] = presentation.widths;
            let widths = [date, score, price, expected, returns, presentation.reported_width]
                .map(|width| width.clamp(80.0, 400.0));
            let total_width = widths.iter().sum();
            let (header, _) =
                ui.allocate_exact_size(egui::vec2(total_width, 36.), egui::Sense::hover());
            let (cells, pinned) = finance_row_cells(header, widths, viewport.left());
            let visible = ui.clip_rect();
            let metric_clip = egui::Rect::from_min_max(
                egui::pos2(pinned.right().min(visible.right()), visible.top()),
                visible.max,
            );
            ui.painter().rect_filled(header.intersect(visible), 5., ui.visuals().faint_bg_color);
            for (index, heading) in columns.iter().enumerate() {
                let label = if column == index {
                    format!("{heading} {}", if ascending { "↑" } else { "↓" })
                } else {
                    (*heading).to_owned()
                };
                let rect = if index == 0 { pinned } else { cells[index] };
                if index > 0 && !rect.intersects(metric_clip) {
                    continue;
                }
                let mut cell = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("heading", index))
                        .max_rect(rect)
                        .layout(egui::Layout::centered_and_justified(
                            egui::Direction::TopDown,
                        )),
                );
                if index > 0 {
                    cell.set_clip_rect(metric_clip.intersect(rect));
                }
                if cell.add(egui::Button::new(label).frame(false)).clicked() {
                    *sort = (index, index != column || !ascending);
                }
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("finance-table-y")
                .show(ui, |ui| {
                    for (row_index, point) in rows.iter().enumerate() {
                        ui.push_id(&point.id, |ui| {
                            let (row, _) = ui.allocate_exact_size(
                                egui::vec2(total_width, 36.),
                                egui::Sense::hover(),
                            );
                            let (cells, pinned) = finance_row_cells(row, widths, viewport.left());
                            let mut clip = ui.clip_rect();
                            clip.min.x = pinned.right().min(clip.right());
                            let date = ui
                                .new_child(
                                    egui::UiBuilder::new()
                                        .id_salt("date")
                                        .max_rect(pinned)
                                        .layout(egui::Layout::centered_and_justified(
                                            egui::Direction::TopDown,
                                        )),
                                )
                                .add(egui::Button::new(point.date.to_string()).frame(false))
                                .on_hover_text("이 날짜부터 주가·예상 순이익·기대수익률 붙여넣기");
                            if date.clicked() && edit.is_none() {
                                *edit = Some(FinancialEdit {
                                    targets: rows[row_index..]
                                        .iter()
                                        .map(|point| (point.id.clone(), point.updated.clone()))
                                        .collect(),
                                    date: point.date,
                                    field: None,
                                    text: String::new(),
                                    pending: false,
                                    error: None,
                                });
                            }
                            for (index, metric) in indices.into_iter().enumerate() {
                                let rect = cells[index + 1];
                                if !rect.intersects(clip) {
                                    continue;
                                }
                                let value = RichText::new(formatted_financial_value(
                                    point.values[metric],
                                    metric,
                                    presentation.unit,
                                ))
                                .monospace();
                                let mut cell = ui.new_child(
                                    egui::UiBuilder::new()
                                        .id_salt(index)
                                        .max_rect(rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                cell.set_clip_rect(clip.intersect(rect));
                                if let Some(field) = FinancialField::for_metric(metric) {
                                    if cell.button(value).clicked() && edit.is_none() {
                                        *edit = Some(FinancialEdit {
                                            targets: vec![(
                                                point.id.clone(),
                                                point.updated.clone(),
                                            )],
                                            date: point.date,
                                            field: Some(field),
                                            text: point.values[metric]
                                                .map_or_else(String::new, |value| {
                                                    value.to_string()
                                                }),
                                            pending: false,
                                            error: None,
                                        });
                                    }
                                } else {
                                    let response = cell.label(value);
                                    if metric == 8 {
                                        let period = if point.earnings_period.is_empty() { "미입력" } else { &point.earnings_period };
                                        let source = if point.earnings_source.is_empty() { "미입력" } else { &point.earnings_source };
                                        response.on_hover_text(format!("공시 실적 기간: {period}\n출처: {source}\n리뷰에서 편집할 수 있습니다."));
                                    }
                                }
                            }
                            ui.separator();
                        });
                    }
                });
        });
}

fn finance_row_cells<const N: usize>(
    row: egui::Rect,
    widths: [f32; N],
    horizontal_offset: f32,
) -> ([egui::Rect; N], egui::Rect) {
    let mut left = row.left();
    let cells = widths.map(|width| {
        let cell =
            egui::Rect::from_min_size(egui::pos2(left, row.top()), egui::vec2(width, row.height()));
        left += width;
        cell
    });
    (cells, cells[0].translate(egui::vec2(horizontal_offset, 0.)))
}

pub fn plot(ui: &mut egui::Ui, points: &[(NaiveDate, Option<f64>)], name: &str) {
    /// Points from which looking closer at the latest ones helps.
    const ZOOMED: usize = 24;
    let zoom_id = ui.make_persistent_id(("chart-zoom", name));
    let mut zoom = ui.data(|d| d.get_temp::<usize>(zoom_id)).unwrap_or(1);
    if points.len() >= ZOOMED {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(zoom < points.len(), egui::Button::new("＋"))
                .on_hover_text("최근 구간 확대")
                .clicked()
            {
                zoom = (zoom * 2).min(points.len());
            }
            if ui
                .add_enabled(zoom > 1, egui::Button::new("−"))
                .on_hover_text("기간 축소")
                .clicked()
            {
                zoom = (zoom / 2).max(1);
            }
            ui.small(format!("{zoom}×"));
        });
        ui.data_mut(|d| d.insert_temp(zoom_id, zoom));
    } else {
        zoom = 1;
    }
    let count = points.len().div_ceil(zoom).max(2).min(points.len());
    let points = &points[points.len() - count..];
    let values: Vec<_> = points.iter().filter_map(|p| p.1).collect();
    if values.is_empty() {
        ui.small("입력된 값이 없습니다.");
        return;
    }
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(80.), 150.),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6., ui.visuals().faint_bg_color);
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let weak = ui.visuals().weak_text_color();
    let font = crate::theme::chart_font(ui);
    let label = |value: f64| painter.layout_no_wrap(plain_number(value), font.clone(), weak);
    let scale = if max > min { vec![max, min] } else { vec![max] };
    let labels: Vec<_> = scale.iter().map(|value| (*value, label(*value))).collect();
    let room = labels.iter().map(|(_, g)| g.size().x).fold(0., f32::max);
    let plot = egui::Rect::from_min_max(
        rect.min + egui::vec2(14., 16.),
        rect.max - egui::vec2(room + 22., 32.),
    );
    let y_at = |value: f64| {
        if max > min {
            plot.bottom() - plot.height() * ((value - min) / (max - min)) as f32
        } else {
            plot.center().y
        }
    };
    for (value, galley) in labels {
        let y = y_at(value);
        painter.hline(
            plot.x_range(),
            y,
            Stroke::new(1_f32, ui.visuals().window_stroke.color),
        );
        let at = egui::pos2(plot.right() + 10., y - galley.size().y / 2.);
        painter.galley(at, galley, weak);
    }
    let first = points[0].0;
    let last = points[points.len() - 1].0;
    let x_at = |date: NaiveDate| {
        if last == first {
            plot.center().x
        } else {
            let span = (last - first).num_days() as f32;
            plot.left() + plot.width() * (date - first).num_days() as f32 / span
        }
    };
    let dates = if first == last {
        vec![(plot.center().x, egui::Align2::CENTER_BOTTOM, first)]
    } else {
        vec![
            (plot.left(), egui::Align2::LEFT_BOTTOM, first),
            (plot.right(), egui::Align2::RIGHT_BOTTOM, last),
        ]
    };
    for (x, align, date) in dates {
        painter.text(
            egui::pos2(x, rect.bottom() - 7.),
            align,
            date.format("%Y.%m.%d").to_string(),
            font.clone(),
            weak,
        );
    }
    let accent = ui.visuals().hyperlink_color;
    let mut prev = None;
    let mut nearest: Option<(f32, egui::Pos2, NaiveDate, f64)> = None;
    let mut end = None;
    for (index, (date, value)) in points.iter().enumerate() {
        let Some(value) = *value else {
            prev = None;
            continue;
        };
        let pos = egui::pos2(x_at(*date), y_at(value));
        if let Some(from) = prev {
            painter.line_segment([from, pos], Stroke::new(2_f32, accent));
        } else if points.get(index + 1).is_none_or(|p| p.1.is_none()) {
            // A value with no neighbour has no line to show it.
            painter.circle_filled(pos, 3., accent);
        }
        prev = Some(pos);
        end = Some(pos);
        if let Some(mouse) = response.hover_pos() {
            let distance = (mouse.x - pos.x).abs();
            if nearest.is_none_or(|(d, ..)| distance <= d) {
                nearest = Some((distance, pos, *date, value));
            }
        }
    }
    let ring = Stroke::new(2_f32, ui.visuals().faint_bg_color);
    if let Some((_, pos, date, value)) = nearest {
        painter.vline(pos.x, plot.y_range(), Stroke::new(1_f32, weak));
        painter.circle(pos, 4.5, accent, ring);
        response.on_hover_text(format!("{date} · {name} · {}", plain_number(value)));
    } else if let Some(pos) = end {
        painter.circle(pos, 4.5, accent, ring);
    }
}
/// Least height the report and study boards need below the company header.
const BOARD_MIN: f32 = 380.;

pub fn company(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock) {
    if a.editor.is_some() {
        super::ui::documents(a, ui);
        return;
    }
    // In a short window the header, comment and tabs leave the boards too
    // little room, so the whole page scrolls and the board takes a full view.
    let full = ui.available_height();
    let chrome = ui.data(|d| d.get_temp::<f32>(chrome_id())).unwrap_or(420.);
    if board_tab(a.desk.tab) && full - chrome < BOARD_MIN {
        egui::ScrollArea::vertical()
            .id_salt("company-page")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| company_page(a, ui, s, Some(full.max(BOARD_MIN))));
    } else {
        company_page(a, ui, s, None);
    }
}

/// Tabs that hold a list or board needing a full view in a short window.
fn board_tab(tab: usize) -> bool {
    matches!(
        tab,
        crate::stock_reports::TAB | 5 | crate::hub::view::STOCK_TAB
    ) || crate::stock_news_view::owns(tab)
}

fn chrome_id() -> egui::Id {
    egui::Id::new("company-page-chrome")
}

fn company_page(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock, board: Option<f32>) {
    let top = ui.cursor().top();
    if !company_header(a, ui, s) {
        return;
    }
    ui.add_space(8.);
    crate::stock_comment::show(a, ui, s);
    ui.add_space(9.);
    let tabs_top = ui.cursor().top();
    company_tabs(a, ui);
    ui.separator();
    let chrome = ui.cursor().top() - top;
    // Switching to a board tab in a scrolling page brings the tabs to the top
    // so the board is in view; the header and comment stay above.
    // A board tab chosen in a fixed page is remembered only once the page
    // scrolls, so the next frame still sees the change.
    let tab_id = egui::Id::new("company-page-tab");
    ui.data_mut(|d| d.insert_temp(chrome_id(), chrome));
    let last = ui.data(|d| d.get_temp::<usize>(tab_id));
    if board.is_some() && last.is_some_and(|tab| tab != a.desk.tab) {
        let x = ui.max_rect().x_range();
        let rect = egui::Rect::from_x_y_ranges(x, tabs_top..=tabs_top + 1.);
        ui.scroll_to_rect(rect, Some(egui::Align::Min));
    }
    if board.is_some() || !board_tab(a.desk.tab) {
        ui.data_mut(|d| d.insert_temp(tab_id, a.desk.tab));
    }
    let board_body = |a: &mut Atlas, ui: &mut egui::Ui| {
        if crate::stock_news_view::owns(a.desk.tab) {
            crate::stock_news_view::tab(a, ui, s);
        } else if a.desk.tab == crate::hub::view::STOCK_TAB {
            crate::hub::view::stock(a, ui, s);
        } else {
            research_tab(a, ui, s);
        }
    };
    match a.desk.tab {
        tab if board_tab(tab) => match board {
            Some(height) => {
                let size = egui::vec2(ui.available_width(), height);
                let layout = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    // Hold the full height while the board loads, so the
                    // page can scroll the tabs to the top on the first frame.
                    ui.set_min_height(height);
                    board_body(a, ui);
                });
            }
            None => board_body(a, ui),
        },
        0 => company_overview::show(a, ui, s),
        8 => {
            if crate::decision_routes::company(a, ui, s) {
                super::ui::documents(a, ui);
            }
        }
        3 => charts(a, ui),
        crate::calculators::VALUATION_TAB => crate::calculators::valuation(a, ui),
        crate::calculators::SCENARIO_TAB => crate::calculators::scenarios(a, ui),
        4 => {
            egui::ScrollArea::vertical().show(ui, |ui| crate::tracking::panel(a, ui));
        }
        _ => {
            if a.desk.tab == 6 {
                timeline_filters(a, ui);
            }
            super::ui::documents(a, ui);
        }
    }
}

fn research_tab(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock) {
    if a.desk.tab == crate::stock_reports::TAB {
        crate::stock_reports::show(a, ui, s);
        return;
    }
    crate::md_board::show(
        a,
        ui,
        crate::md_board::Slot::Stock,
        crate::md_board::Scope {
            kind: Kind::Note,
            stock: Some(s.id.clone()),
        },
        &STUDY,
    );
}

fn company_header(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) -> bool {
    let mut back = false;
    ui.horizontal_wrapped(|ui| {
        let held = match a.desk.company_origin {
            Some(Page::Stocks(held)) => held,
            _ => stock.holding,
        };
        let label = if a.desk.company_origin == Some(Page::Themes) {
            crate::themes_view::back_label(a)
        } else if held {
            a.t("‹ 보유 종목", "‹ Positions").to_owned()
        } else {
            a.t("‹ 관심 종목", "‹ Watchlist").to_owned()
        };
        let response = ui.button(&label);
        crate::ui_audit::mark(ui, &response, &label, "button");
        back = response.clicked();
        if !back {
            switch_company(a, ui, stock);
        }
    });
    if back {
        a.navigate(a.desk.company_origin.unwrap_or(Page::Stocks(stock.holding)));
        return false;
    }
    if a.active_stock.as_deref() != Some(stock.id.as_str()) {
        return false;
    }
    let notes = crate::themes_view::notes(a, &stock.ticker);
    let en = a.prefs.english;
    ui.add_space(7.);
    theme::panel(ui)
        .inner_margin(egui::Margin::same(15))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            if width >= 570. {
                // Last frame's width of the actions keeps their right edge on
                // the panel's; the first frame reserves room for all four.
                let measured = ui.id().with("company-actions-width");
                let actions_width = ui.data(|d| d.get_temp::<f32>(measured)).unwrap_or(360.);
                let identity_width = width - actions_width - ui.spacing().item_spacing.x;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(identity_width, 0.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(identity_width);
                            asset_price(a, ui, stock);
                        },
                    );
                    let used = ui
                        .horizontal(|ui| company_actions(a, ui, stock))
                        .response
                        .rect
                        .width();
                    if (used - actions_width).abs() > 0.5 {
                        ui.data_mut(|d| d.insert_temp(measured, used));
                        ui.ctx().request_repaint();
                    }
                });
            } else {
                asset_price(a, ui, stock);
                ui.add_space(7.);
                ui.horizontal_wrapped(|ui| company_actions(a, ui, stock));
            }
            if !notes.is_empty() {
                theme_notes(ui, &notes, en);
            }
        });
    a.editor.is_none()
}

/// NAVER's word on why the company is in each theme read so far, shown on
/// its page instead of under its name in the theme table.
fn theme_notes(ui: &mut egui::Ui, notes: &[(String, String)], en: bool) {
    const SHOWN: usize = 3;
    ui.add_space(12.);
    ui.label(theme::overline(
        ui,
        if en {
            "Why it is in the theme · NAVER"
        } else {
            "테마 편입 사유 · NAVER 증권"
        },
    ));
    for (name, reason) in notes.iter().take(SHOWN) {
        ui.add_space(6.);
        ui.label(egui::RichText::new(name).strong());
        ui.add(
            egui::Label::new(egui::RichText::new(reason).color(ui.visuals().text_color())).wrap(),
        );
    }
    if notes.len() > SHOWN {
        ui.add_space(4.);
        ui.weak(if en {
            format!("and {} more themes", notes.len() - SHOWN)
        } else {
            format!("외 {}개 테마", notes.len() - SHOWN)
        });
    }
}

fn switch_company(a: &mut Atlas, ui: &mut egui::Ui, current: &Stock) {
    let mut open = None;
    ui.menu_button(a.t("종목 전환", "Switch symbol"), |ui| {
        let id = ui.id().with("search");
        let mut query = ui
            .data_mut(|data| data.get_temp::<String>(id))
            .unwrap_or_default();
        let input = ui.add(
            crate::theme::field(&mut query)
                .hint_text(a.t("종목명 또는 코드", "Name or symbol"))
                .desired_width(215.),
        );
        let search = query.trim().to_lowercase();
        let mut candidates: Vec<_> = a
            .stocks
            .iter()
            .filter(|stock| {
                !stock.deleted
                    && stock.id != current.id
                    && (search.is_empty()
                        || crate::library::store::stock_terms(stock)
                            .to_lowercase()
                            .contains(&search))
            })
            .collect();
        candidates.sort_by_key(|&stock| {
            (
                !a.prefs.pinned.contains(&stock.id),
                !stock.holding,
                &stock.name,
                &stock.ticker,
            )
        });
        if candidates.is_empty() {
            ui.weak(a.t("일치하는 등록 종목 없음", "No matching symbols"));
        }
        let confirmed = ui.input(|input| {
            input.key_pressed(egui::Key::Enter)
                && !input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Ime(_)))
        });
        if !search.is_empty() && !a.desk.ime_preedit && input.lost_focus() && confirmed {
            if let Some(stock) = candidates.first() {
                open = Some(stock.id.clone());
                query.clear();
                ui.close_menu();
            }
        }
        egui::ScrollArea::vertical()
            .max_height(220.)
            .show(ui, |ui| {
                for stock in candidates {
                    let label = if stock.ticker.is_empty() {
                        stock.name.clone()
                    } else {
                        format!("{}  ·  {}", stock.name, stock.ticker)
                    };
                    if ui.selectable_label(false, label).clicked() {
                        open = Some(stock.id.clone());
                        query.clear();
                        ui.close_menu();
                    }
                }
            });
        ui.data_mut(|data| data.insert_temp(id, query));
    });
    if let Some(id) = open {
        crate::workspace::open_stock(a, &id);
    }
}

fn asset_price(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) {
    use crate::quotes::{change_color, grouped, seoul};
    let symbol = [&stock.ticker, &stock.exchange, &stock.currency]
        .into_iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    ui.horizontal_top(|ui| {
        let (tile, _) = ui.allocate_exact_size(egui::vec2(56., 56.), egui::Sense::hover());
        page_kit::monogram(ui, tile, &stock.name, &stock.industry);
        ui.add_space(4.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            ui.horizontal_wrapped(|ui| {
                if !symbol.is_empty() {
                    ui.label(theme::overline(ui, symbol));
                }
                // A company can be on both lists at once.
                if stock.holding {
                    theme::kind_label(ui, Kind::Thesis, a.t("보유", "Holding"));
                }
                if crate::stock_category::on_list(stock, false) {
                    theme::kind_label(ui, Kind::Journal, a.t("관심", "Watchlist"));
                } else if stock.unlisted {
                    let label = a.t("+ 관심", "+ Watch");
                    let add = ui
                        .small_button(label)
                        .on_hover_text(a.t("관심 종목에 담습니다", "Put on the watchlist"));
                    crate::ui_audit::mark(ui, &add, "종목 화면 + 관심", "button");
                    if add.clicked() {
                        crate::stock_category::add_to_list(
                            a,
                            std::slice::from_ref(&stock.id),
                            false,
                        );
                    }
                }
                // The company's own pages, as set in its details.
                for (label, url) in [
                    (a.t("홈페이지", "Website"), &stock.website),
                    ("IR", &stock.ir),
                ] {
                    let url = url.trim();
                    if url.starts_with("https://") || url.starts_with("http://") {
                        ui.add(egui::Hyperlink::from_label_and_url(
                            egui::RichText::new(label).small(),
                            url,
                        ));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(theme::headline(&stock.name, 30.)).wrap());
                if !stock.industry.trim().is_empty() {
                    let (tile, ink) = page_kit::industry_colors(ui.visuals(), &stock.industry);
                    egui::Frame::new()
                        .fill(tile)
                        .corner_radius(9)
                        .inner_margin(egui::Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(theme::headline(&stock.industry, 12.).color(ink))
                        });
                }
            });
        });
    });
    ui.add_space(4.);
    if stock.holding {
        let weight = crate::portfolio_overview::recorded_weight(a, &stock.id).map_or_else(
            || a.t("미기록", "Unrecorded").into(),
            |weight| format!("{weight:.1}%"),
        );
        ui.weak(format!("{} {weight}", a.t("기록 비중", "Recorded weight")));
    }
    a.quotes.subscribe(stock);
    let quote = a.quotes.snapshot(stock);
    ui.add_space(3.);
    let Some(price) = quote.price else {
        let message = if !quote.supported {
            a.t(
                "이 종목의 시세를 제공하지 않습니다",
                "Quotes unavailable for this listing",
            )
        } else if quote.failed {
            a.t(
                "시세 조회 실패 · 새로고침으로 재시도",
                "Price unavailable · Refresh to retry",
            )
        } else {
            a.t("시세 조회 중…", "Loading price…")
        };
        ui.weak(message);
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::headline(grouped(price), 37.));
        ui.weak(a.t("원", "KRW"));
        let amount = quote.change.map(|change| {
            let sign = if change < 0 {
                "−"
            } else if change > 0 {
                "+"
            } else {
                ""
            };
            format!("{sign}{}", grouped(change.unsigned_abs()))
        });
        let percent = quote.percent.map(|value| format!("{value:+.2}%"));
        let label = match (amount, percent) {
            (Some(amount), Some(percent)) => format!("{amount} ({percent})"),
            (Some(amount), None) => amount,
            (None, Some(percent)) => percent,
            (None, None) => String::new(),
        };
        if !label.is_empty() {
            let direction = quote
                .change
                .map_or_else(|| quote.percent.unwrap_or_default(), |v| v as f64);
            let color = change_color(ui, direction, a.prefs.layout.local_colors);
            ui.label(theme::headline(label, 16.).color(color))
                .on_hover_text(a.t("전일 종가 대비", "Change from previous close"));
        }
    });
    ui.horizontal_wrapped(|ui| {
        if let Some(day) = quote.day {
            let today = chrono::Utc::now().with_timezone(&seoul()).date_naive();
            let label = if day == today {
                a.t("오늘 시세", "Today")
            } else {
                a.t("최근 거래일", "Last trading day")
            };
            ui.small(RichText::new(format!("{label} {day}  ·  NAVER 증권")).weak());
        }
        if let Some(fetched) = quote.fetched {
            let time = fetched.with_timezone(&seoul()).format("%m-%d %H:%M");
            ui.small(RichText::new(format!("{} {time} KST", a.t("조회", "Retrieved"))).weak());
        }
        if quote.failed {
            ui.small(
                RichText::new(a.t(
                    "갱신 실패 · 마지막 조회가",
                    "Refresh failed · last received price",
                ))
                .color(ui.visuals().warn_fg_color),
            );
        } else if quote.loading {
            ui.small(RichText::new(a.t("갱신 중", "Updating")).weak());
        }
    });
}

fn company_actions(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) {
    // One menu for every record kind keeps the header to a single row.
    let label = a.t("＋ 기록 ▼", "＋ Add ▼");
    let trigger = theme::primary_button(ui, label);
    let menu = egui::menu::menu_custom_button(ui, trigger, |ui| {
        ui.set_min_width(180.);
        for kind in [
            Kind::Review,
            Kind::Decision,
            Kind::Thesis,
            Kind::Journal,
            Kind::Note,
            Kind::Event,
        ] {
            if ui.button(kind.label(a.prefs.english)).clicked() {
                a.new_document(kind);
                ui.close_menu();
            }
        }
        if let Some(review) = a.desk.context.iter().find(|doc| doc.kind == Kind::Review) {
            ui.separator();
            if ui
                .button(a.t("최근 리뷰 복제", "Duplicate latest review"))
                .clicked()
            {
                let mut draft = crate::writing::cloned_review(review);
                a.new_document(Kind::Review);
                draft.id = a.selected.clone().expect("new review is selected");
                draft.stock_ids = vec![stock.id.clone()];
                a.editor = Some(draft);
                ui.close_menu();
            }
        }
    });
    crate::ui_audit::mark(ui, &menu.response, label, "button");
    a.quotes.refresh_button(ui, a.prefs.english);
    let pinned = a.prefs.pinned.contains(&stock.id);
    let label = if pinned {
        a.t("★ 즐겨찾기", "★ Favorite")
    } else {
        a.t("☆ 즐겨찾기", "☆ Favorite")
    };
    if ui
        .add(
            egui::Button::new(label)
                .selected(pinned)
                .corner_radius(crate::theme::RADIUS_CONTROL),
        )
        .on_hover_text(if pinned {
            a.t("즐겨찾기에서 제거", "Remove from favorites")
        } else {
            a.t("즐겨찾기에 추가", "Add to favorites")
        })
        .clicked()
    {
        if pinned {
            a.prefs.pinned.retain(|id| id != &stock.id);
        } else {
            a.prefs.pinned.push(stock.id.clone());
        }
        a.persist();
    }
    ui.menu_button(a.t("종목 관리", "Manage"), |ui| {
        use crate::stock_category::{
            add_to_list, copy_lists, leave_list, move_lists, on_list, stays_without_list,
        };
        let en = a.prefs.english;
        let current = a
            .stocks
            .iter()
            .find(|s| s.id == stock.id)
            .cloned()
            .unwrap_or_else(|| stock.clone());
        let ids = [stock.id.clone()];
        if current.unlisted {
            // Opened from the theme screen or taken off its lists: either
            // list can take it.
            for held in [false, true] {
                let label = match (held, en) {
                    (false, false) => "관심 종목에 담기",
                    (false, true) => "Put on the watchlist",
                    (true, false) => "보유 종목에 담기",
                    (true, true) => "Put on holdings",
                };
                if ui.button(label).clicked() {
                    add_to_list(a, &ids, held);
                    ui.close_menu();
                }
            }
        } else if on_list(&current, true) && on_list(&current, false) {
            // On both lists: either one can let it go.
            for held in [false, true] {
                let label = match (held, en) {
                    (false, false) => "관심 종목에서 빼기",
                    (false, true) => "Take off the watchlist",
                    (true, false) => "보유 종목에서 빼기",
                    (true, true) => "Take off holdings",
                };
                if ui.button(label).clicked() {
                    leave_list(a, &ids, held);
                    ui.close_menu();
                }
            }
        } else {
            let held = current.holding;
            if ui.button(crate::stock_form::move_label(en, held)).clicked() {
                move_lists(a, &ids, !held);
                ui.close_menu();
            }
            if ui
                .button(crate::stock_form::copy_label(en, !held))
                .clicked()
            {
                copy_lists(a, &ids, !held);
                ui.close_menu();
            }
            // A listing stays saved on no list, its research kept.
            if stays_without_list(&current) {
                let label = match (held, en) {
                    (false, false) => "관심 종목에서 빼기",
                    (false, true) => "Take off the watchlist",
                    (true, false) => "보유 종목에서 빼기",
                    (true, true) => "Take off holdings",
                };
                if ui.button(label).clicked() {
                    leave_list(a, &ids, held);
                    ui.close_menu();
                }
            }
        }
        if ui
            .button(a.t("종목 정보 편집", "Edit company details"))
            .clicked()
        {
            crate::stock_form::edit(a, stock);
            ui.close_menu();
        }
        // Collections are made from the command palette; list them only
        // when there is one to tick.
        if !a.prefs.layout.folders.is_empty() {
            ui.separator();
            ui.strong(a.t("컬렉션", "Collections"));
            let mut changed = false;
            egui::ScrollArea::vertical()
                .max_height(220.)
                .show(ui, |ui| {
                    for collection in &mut a.prefs.layout.folders {
                        let mut included = collection.stocks.contains(&stock.id);
                        if crate::theme::check(ui, &mut included, &collection.name).changed() {
                            collection.stocks.retain(|id| id != &stock.id);
                            if included {
                                collection.stocks.push(stock.id.clone());
                            }
                            changed = true;
                        }
                    }
                });
            if changed {
                a.persist();
            }
        }
        ui.separator();
        if crate::deletion::button(ui, a.prefs.english, false).clicked() {
            crate::deletion::stock(a, stock);
            ui.close_menu();
        }
    });
}

/// Wording of the company research tab (Markdown research notes).
const STUDY: crate::md_board::Texts = crate::md_board::Texts {
    list: ("연구 글", "Research notes"),
    empty: ("아직 연구 글이 없습니다", "No research notes yet"),
    empty_note: (
        "이 종목을 직접 조사한 내용을 Markdown으로 남기세요. ＋ 글 올리기, Ctrl+V 붙여넣기나 파일 끌어다 놓기로 올릴 수 있습니다.",
        "Keep your own research on this company as Markdown: Add article, Ctrl+V or a dropped file.",
    ),
};

/// The name of one tab of the company page.
pub(crate) fn company_tab_label(tab: usize, en: bool) -> &'static str {
    const LABELS: [(&str, &str); 16] = [
        ("개요", "Overview"),
        ("종목 리뷰", "Reviews"),
        ("투자 가설", "Theses"),
        ("실적 및 가치", "Financials"),
        ("추적 지표", "Indicators"),
        ("연구 · Markdown", "Research · Markdown"),
        ("타임라인", "Timeline"),
        ("리포트 · PDF & Markdown", "Reports · PDF & Markdown"),
        ("의사결정", "Decisions"),
        ("투자 일기", "Journal"),
        ("가치 평가", "Valuation"),
        ("시나리오", "Scenarios"),
        ("뉴스", "News"),
        ("공시", "Filings"),
        ("증권사 리포트", "Broker reports"),
        ("모든 자료", "All materials"),
    ];
    let (ko, english) = LABELS[tab.min(LABELS.len() - 1)];
    if en {
        english
    } else {
        ko
    }
}

fn company_tabs(a: &mut Atlas, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    let tabs: [&str; 16] = std::array::from_fn(|tab| company_tab_label(tab, en));
    let groups = [
        (a.t("개요", "Overview"), &[0][..]),
        (a.t("리서치", "Research"), &[7, 5]),
        (a.t("뉴스", "News"), &[crate::stock_news_view::NEWS_TAB]),
        (
            a.t("공시", "Filings"),
            &[crate::stock_news_view::FILINGS_TAB],
        ),
        (
            a.t("증권사 리포트", "Broker reports"),
            &[crate::stock_news_view::REPORTS_TAB],
        ),
        (a.t("재무 및 시세", "Financials and quotes"), &[3, 4]),
        (a.t("가치 평가", "Valuation"), &[10, 11]),
        (a.t("투자 판단", "Decision"), &[8, 2, 1]),
        (
            a.t("타임라인", "Timeline"),
            &[6, crate::hub::view::STOCK_TAB],
        ),
    ];
    if a.desk.tab == 9 {
        // The journal list is the timeline filtered to journal entries; keep
        // that filter for a tab remembered from an earlier version.
        a.desk.tab = 6;
        a.filter.chronological = true;
        a.persist();
    }
    let mut tab = a.desk.tab.min(tabs.len() - 1);
    let mut current = groups
        .iter()
        .position(|(_, children)| children.contains(&tab))
        .unwrap_or(0);
    let labels = groups.iter().map(|(label, _)| *label).collect::<Vec<_>>();
    // The English labels outgrow a narrow window; the bar scrolls sideways
    // then instead of cutting off the last tabs.
    let chosen = egui::ScrollArea::horizontal()
        .id_salt("company-tabs")
        .show(ui, |ui| page_kit::segmented(ui, &labels, current))
        .inner;
    if let Some(index) = chosen {
        current = index;
        tab = groups[index].1[0];
    }
    let children = groups[current].1;
    if children.len() > 1 {
        ui.add_space(2.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.;
            for &index in children {
                if theme::tab(ui, tabs[index], tab == index).clicked() {
                    tab = index;
                }
            }
        });
    }
    select_company_tab(a, tab);
}

pub(crate) fn select_company_tab(a: &mut Atlas, tab: usize) {
    if tab == a.desk.tab {
        return;
    }
    a.desk.tab = tab;
    a.filter.days = 0;
    a.filter.decision = Default::default();
    a.filter.chronological = tab == 6;
    a.filter.kind = match tab {
        1 => Some(Kind::Review),
        2 => Some(Kind::Thesis),
        5 => Some(Kind::Note),
        8 => Some(Kind::Decision),
        9 => Some(Kind::Journal),
        _ => None,
    };
    a.filter.offset = 0;
    a.filter.query.clear();
    a.refresh();
    a.persist();
}

fn timeline_filters(a: &mut Atlas, ui: &mut egui::Ui) {
    let previous = (a.filter.kind, a.filter.days);
    let english = a.prefs.english;
    let all_types = a.t("전체 유형", "All types");
    let all_time = a.t("전체 기간", "All time");
    let kind_label = |kind: Option<Kind>| kind.map_or(all_types, |kind| kind.label(english));
    let period_label = |days| match days {
        0 => all_time.to_owned(),
        days if english => format!("Last {days} days"),
        days => format!("최근 {days}일"),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(a.t("유형", "Type"));
        egui::ComboBox::from_id_salt("company-timeline-kind")
            .selected_text(kind_label(a.filter.kind))
            .show_ui(ui, |ui| {
                for kind in std::iter::once(None).chain(Kind::ALL.into_iter().map(Some)) {
                    ui.selectable_value(&mut a.filter.kind, kind, kind_label(kind));
                }
            });
        ui.label(a.t("기간", "Period"));
        egui::ComboBox::from_id_salt("company-timeline-period")
            .selected_text(period_label(a.filter.days))
            .show_ui(ui, |ui| {
                for days in [0, 30, 90, 365] {
                    ui.selectable_value(&mut a.filter.days, days, period_label(days));
                }
            });
    });
    if previous != (a.filter.kind, a.filter.days) {
        a.filter.offset = 0;
        a.refresh();
    }
}

#[cfg(test)]
mod financial_tests {
    use super::{drawn, plain_number, METRICS};
    use super::{financial_workbook, Database, FinancialField, Kind, NaiveDate, Point};
    use std::io::{Cursor, Read};

    fn save_financial_edit(
        db: &mut Database,
        id: &str,
        updated: &str,
        change: super::FinancialChange,
    ) -> anyhow::Result<()> {
        super::save_financial_edits(db, vec![(id.into(), updated.into(), change)])
    }

    #[test]
    fn financial_cell_edits_keep_review_history_and_reject_stale_values() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut review = crate::domain::Document::new(Kind::Review);
        review.title = "기존 제목".into();
        review.body = "기존 본문".into();
        review.price = Some(100.0);
        db.save_document(&review, "초기")?;
        save_financial_edit(
            &mut db,
            &review.id,
            &review.updated,
            super::FinancialChange::Cell(FinancialField::Price, Some(120.0)),
        )?;
        let current = db.document(&review.id)?;
        assert_eq!(current.price, Some(120.0));
        assert_eq!(current.body, review.body);
        assert!(save_financial_edit(
            &mut db,
            &review.id,
            &review.updated,
            super::FinancialChange::Cell(FinancialField::Price, Some(80.0)),
        )
        .is_err());
        assert!(save_financial_edit(
            &mut db,
            &review.id,
            &current.updated,
            super::FinancialChange::Cell(FinancialField::Price, Some(f64::INFINITY)),
        )
        .is_err());
        save_financial_edit(
            &mut db,
            &review.id,
            &current.updated,
            super::FinancialChange::Cell(FinancialField::Price, None),
        )?;
        assert_eq!(db.document(&review.id)?.price, None);
        let versions = db.versions(&review.id)?;
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[2].document.price, Some(100.0));
        Ok(())
    }

    #[test]
    fn finance_presentation_scales_money_only_and_defaults_for_legacy_settings() {
        use super::{formatted_financial_value, FinancialPresentation, FinancialUnit};
        let legacy: crate::workspace::Layout = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.financial_table, FinancialPresentation::default());
        assert_eq!(
            formatted_financial_value(Some(-125_000.0), 3, FinancialUnit::Thousand),
            "-125.00"
        );
        assert_eq!(
            formatted_financial_value(Some(12.5), 2, FinancialUnit::Million),
            "12.50%"
        );
        assert_eq!(
            formatted_financial_value(Some(75.0), 0, FinancialUnit::Billion),
            "75.00"
        );
        assert_eq!(
            formatted_financial_value(None, 7, FinancialUnit::Thousand),
            "—"
        );
    }

    #[test]
    fn finance_date_cell_stays_at_the_viewport_left_edge() {
        let row = eframe::egui::Rect::from_min_size(
            eframe::egui::pos2(-75., 30.),
            eframe::egui::vec2(570., 36.),
        );
        let (cells, date) = super::finance_row_cells(row, [90., 100., 110., 120., 150.], 75.);
        assert_eq!(date.left(), 0.);
        assert_eq!(date.width(), 90.);
        assert_eq!(cells[1].left(), 15.);
        assert_eq!(date.top(), cells[1].top());
    }

    #[test]
    fn finance_table_scroll_moves_prices_but_not_dates() {
        use eframe::egui;
        let ctx = egui::Context::default();
        let point = Point {
            id: "pin-test".into(),
            updated: String::new(),
            date: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
            values: [None, None, None, None, None, None, None, Some(1234.0), None],
            earnings_period: String::new(),
            earnings_source: String::new(),
        };
        let render = |offset| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(470., 300.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id(egui::Id::new("finance-table-x"));
                        let mut state = egui::scroll_area::State::load(ctx, id).unwrap_or_default();
                        state.offset.x = offset;
                        state.store(ctx, id);
                        super::financial_table(
                            ui,
                            &[&point],
                            &mut (0, true),
                            &mut None,
                            &mut None,
                            &mut Default::default(),
                        );
                    });
                },
            );
            let position = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos),
                        _ => None,
                    })
                    .unwrap()
            };
            (position("2026-11-25"), position("1234.00"))
        };
        let (date, price) = render(0.);
        let (scrolled_date, scrolled_price) = render(90.);
        assert_eq!(date, scrolled_date);
        assert_eq!(price.y, scrolled_price.y);
        assert!((price.x - scrolled_price.x - 90.).abs() < 2.);
    }

    #[test]
    fn pasted_financial_row_saves_as_one_revision() -> anyhow::Result<()> {
        use super::{parse_financial_edit, FinancialChange};
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut review = crate::domain::Document::new(Kind::Review);
        review.expected_profit = Some(11.0);
        db.save_document(&review, "초기")?;
        assert!(parse_financial_edit("100\tbroken\t2%", None).is_err());
        assert_eq!(
            parse_financial_edit("100\t200\t2%\n300\t400\t1%", None)?.len(),
            2
        );
        assert!(save_financial_edit(
            &mut db,
            &review.id,
            &review.updated,
            FinancialChange::Row([Some(12.), Some(f64::INFINITY), None])
        )
        .is_err());
        assert_eq!(db.document(&review.id)?.expected_profit, Some(11.0));
        let parsed = parse_financial_edit("100\t\t2.5%\r\n", None)?.remove(0);
        save_financial_edit(&mut db, &review.id, &review.updated, parsed)?;
        let updated = db.document(&review.id)?;
        assert_eq!(
            [
                updated.price,
                updated.expected_profit,
                updated.expected_return_pct
            ],
            [Some(100.), None, Some(2.5)]
        );
        assert_eq!(db.versions(&review.id)?.len(), 2);
        Ok(())
    }

    #[test]
    fn multi_row_paste_rolls_back_earlier_edits_when_a_later_review_is_stale() -> anyhow::Result<()>
    {
        use super::{save_financial_edits, FinancialChange};
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let first = crate::domain::Document::new(Kind::Review);
        let second = crate::domain::Document::new(Kind::Review);
        db.save_document(&first, "초기")?;
        db.save_document(&second, "초기")?;
        let batch = |second_revision: &str| {
            vec![
                (
                    first.id.clone(),
                    first.updated.clone(),
                    FinancialChange::Row([Some(12.), None, None]),
                ),
                (
                    second.id.clone(),
                    second_revision.into(),
                    FinancialChange::Row([Some(24.), None, None]),
                ),
            ]
        };
        assert!(save_financial_edits(&mut db, batch("stale")).is_err());
        assert_eq!(db.document(&first.id)?.price, None);
        assert_eq!(db.versions(&first.id)?.len(), 1);
        save_financial_edits(&mut db, batch(&second.updated))?;
        assert_eq!(db.document(&first.id)?.price, Some(12.));
        assert_eq!(db.document(&second.id)?.price, Some(24.));
        assert_eq!(db.versions(&first.id)?.len(), 2);
        assert_eq!(db.versions(&second.id)?.len(), 2);
        Ok(())
    }

    #[test]
    fn trend_comparison_preserves_gaps_and_uses_magnitude_for_negative_baseline() {
        let points: Vec<_> = [Some(0.), Some(-20.), None, Some(-10.), Some(0.)]
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                let mut values = [None; 9];
                values[3] = value;
                Point {
                    id: index.to_string(),
                    updated: String::new(),
                    date: NaiveDate::from_ymd_opt(2026, 11, 20 + index as u32).unwrap(),
                    values,
                    earnings_period: String::new(),
                    earnings_source: String::new(),
                }
            })
            .collect();
        let rows: Vec<_> = points.iter().collect();
        let (baseline, trend) = super::normalized_trend(&rows, 3).unwrap();
        assert_eq!(baseline, points[1].date);
        assert_eq!(trend, [None, Some(0.), None, Some(50.), Some(100.)]);
        assert!(super::normalized_trend(&rows, 7).is_none());
    }

    #[test]
    fn reported_earnings_are_optional_and_remain_distinct_from_estimates() -> anyhow::Result<()> {
        let mut legacy = crate::domain::Document::new(Kind::Review);
        legacy.expected_profit = Some(100.);
        let json = serde_json::to_value(&legacy)?;
        assert!(json.get("reported_profit").is_none());
        let restored: crate::domain::Document = serde_json::from_value(json)?;
        assert_eq!(restored.reported_profit, None);
        assert_eq!(restored.expected_profit, Some(100.));
        legacy.reported_profit = Some(-30.);
        legacy.earnings_period = "2026 Q3".into();
        legacy.earnings_source = "분기 공시".into();
        crate::database::validate_document(&legacy)?;
        assert!(legacy.markdown().contains("공시 순이익: -30"));
        assert_eq!(super::spreadsheet_text("=1+1"), "'=1+1");
        assert_eq!(super::spreadsheet_text("Q3\t공시"), "Q3 공시");
        Ok(())
    }

    #[test]
    fn chart_numbers_carry_separators_and_drop_empty_decimals() {
        assert_eq!(plain_number(12_400.), "12,400");
        assert_eq!(plain_number(1_234_567.5), "1,234,567.5");
        assert_eq!(plain_number(-1_000.25), "−1,000.25");
        assert_eq!(plain_number(-0.001), "0");
        assert_eq!(plain_number(999.), "999");
    }

    #[test]
    fn only_chosen_metrics_with_a_value_are_drawn() {
        let mut recorded = [false; METRICS.len()];
        recorded[1] = true;
        recorded[7] = true;
        let mut chosen = [true; METRICS.len()];
        assert_eq!(drawn(&chosen, &recorded), [1, 7]);
        chosen[1] = false;
        assert_eq!(drawn(&chosen, &recorded), [7]);
    }

    #[test]
    fn xlsx_preserves_numeric_types_percentage_and_missing_cells() {
        let point = Point {
            id: "xlsx-review".into(),
            updated: String::new(),
            date: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
            values: [
                Some(75.0),
                None,
                Some(12.5),
                None,
                None,
                None,
                None,
                Some(12400.0),
                Some(-30.0),
            ],
            earnings_period: "2026 Q3".into(),
            earnings_source: "공시".into(),
        };
        let bytes = financial_workbook(&[&point])
            .unwrap()
            .save_to_buffer()
            .unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut sheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut sheet)
            .unwrap();
        assert!(sheet.contains(r#"<c r="A2" s="2"><v>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="B2"><v>75</v></c>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="C2"><v>12400</v></c>"#), "{sheet}");
        assert!(!sheet.contains(r#"<c r="D2""#), "{sheet}");
        assert!(sheet.contains(r#"<c r="F2"><v>-30</v></c>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="G2" t="s">"#), "{sheet}");
        assert!(
            sheet.contains(r#"<c r="E2" s="3"><v>0.125</v></c>"#),
            "{sheet}"
        );
    }
}

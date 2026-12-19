use crate::{
    app::Atlas,
    domain::{Kind, Stock},
    library::view,
    theme,
    tracking::Weight,
    workspace,
};
use eframe::egui::{self, RichText};
use std::collections::{BTreeMap, BTreeSet};

fn valid_weight(record: &Weight) -> Option<f64> {
    record
        .weight
        .filter(|weight| (0.0..=100.0).contains(weight))
}

pub(crate) fn recorded_weight(a: &Atlas, stock_id: &str) -> Option<f64> {
    a.desk
        .weights
        .iter()
        .find(|record| record.stock_id == stock_id)
        .and_then(valid_weight)
}

struct Exposure<'a> {
    count: usize,
    total: f64,
    recorded: Vec<(&'a Weight, f64)>,
    industries: Vec<Industry<'a>>,
}

#[derive(Default)]
struct Industry<'a> {
    name: &'a str,
    weight: f64,
    count: usize,
}

impl<'a> Exposure<'a> {
    fn from_holdings(stocks: &[Stock], weights: &'a [Weight]) -> Self {
        let holdings = stocks
            .iter()
            .filter(|stock| stock.holding && !stock.deleted)
            .map(|stock| stock.id.as_str())
            .collect::<BTreeSet<_>>();
        let mut sectors = BTreeMap::<&str, Industry<'_>>::new();
        let mut recorded = Vec::new();
        let mut total = 0.;
        for entry in weights
            .iter()
            .filter(|entry| holdings.contains(entry.stock_id.as_str()))
        {
            let Some(weight) = valid_weight(entry) else {
                continue;
            };
            recorded.push((entry, weight));
            let name = entry.industry.trim();
            let industry = sectors.entry(name).or_insert_with(|| Industry {
                name,
                ..Industry::default()
            });
            industry.weight += weight;
            industry.count += 1;
            total += weight;
        }
        recorded.sort_by(|(_, left), (_, right)| right.total_cmp(left));
        let mut industries = sectors.into_values().collect::<Vec<_>>();
        industries.sort_by(|left, right| right.weight.total_cmp(&left.weight));
        Self {
            count: holdings.len(),
            total,
            recorded,
            industries,
        }
    }
}

enum Open {
    Stock(String),
    Review(String),
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let positions = Exposure::from_holdings(&a.stocks, &a.desk.weights);
    if positions.count == 0 {
        return;
    }
    let mut open = None;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline(
                    a.t("포트폴리오 요약", "Portfolio overview"),
                    19.,
                ));
                crate::page_kit::chip(
                    ui,
                    a.t("최근 단독 종목 리뷰 기준", "Latest single-company reviews"),
                );
            });
            ui.add_space(6.);
            metrics(a, ui, &positions, &mut open);
            ui.add_space(10.);
            draw_industries(a, ui, &positions, &mut open);
        });
    match open {
        Some(Open::Stock(id)) => workspace::open_stock(a, &id),
        Some(Open::Review(id)) => workspace::open_doc(a, id, Kind::Review),
        None => {}
    }
    ui.add_space(crate::page_kit::GAP - ui.spacing().item_spacing.y);
}

fn metrics(a: &Atlas, ui: &mut egui::Ui, exposure: &Exposure<'_>, open: &mut Option<Open>) {
    let gap = 12.;
    let cols = if ui.available_width() >= 520. { 3. } else { 1. };
    let width = ((ui.available_width() - (cols - 1.) * gap) / cols - 1.).floor();
    let recorded = exposure.recorded.len();
    let missing = exposure.count - recorded;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        metric(
            ui,
            width,
            a.t("보유 종목", "Holdings"),
            &exposure.count.to_string(),
            |ui| {
                ui.weak(a.t("등록된 보유 종목", "Tracked holdings"));
            },
        );
        metric(
            ui,
            width,
            a.t("기록 비중 합계", "Recorded weight"),
            &if recorded == 0 {
                "—".into()
            } else {
                format!("{:.1}%", exposure.total)
            },
            |ui| {
                let coverage = format!(
                    "{recorded}/{} {}",
                    exposure.count,
                    a.t("종목 입력", "recorded")
                );
                ui.add(egui::Label::new(RichText::new(coverage).weak()).truncate())
                    .on_hover_text(format!(
                        "{missing} {}",
                        a.t("종목 비중 미입력", "weights missing")
                    ));
            },
        );
        let largest = exposure.recorded.first();
        metric(
            ui,
            width,
            a.t("최대 종목 비중", "Largest weight"),
            &largest.map_or_else(|| "—".into(), |(_, weight)| format!("{weight:.1}%")),
            |ui| {
                if let Some((entry, _)) = largest {
                    let caption = egui::Label::new(
                        RichText::new(format!("{} ›", entry.name))
                            .color(ui.visuals().hyperlink_color),
                    )
                    .sense(egui::Sense::click())
                    .truncate();
                    if ui
                        .add(caption)
                        .on_hover_text(&entry.name)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *open = Some(Open::Stock(entry.stock_id.clone()));
                    }
                } else {
                    ui.weak(a.t("비중 미입력", "No weights yet"));
                }
            },
        );
    });
    if exposure.total > 100.005 {
        ui.add_space(6.);
        ui.colored_label(
            ui.visuals().warn_fg_color,
            a.t(
                "입력 합계가 100%를 넘습니다. 종목별 리뷰 비중을 확인하세요.",
                "Recorded weight exceeds 100%. Check the weights in the reviews.",
            ),
        );
    }
}

/// Figure tile: a small label, the value large, a caption under it.
fn metric(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    value: &str,
    caption: impl FnOnce(&mut egui::Ui),
) {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(theme::tint(
            visuals.window_fill,
            visuals.strong_text_color(),
            0.03,
        ))
        .stroke(egui::Stroke::new(1_f32, visuals.window_stroke.color))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            // Margins and the stroke sit outside the inner width.
            ui.set_width((width - 30.).max(40.));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                ui.label(theme::overline(ui, label));
                ui.label(theme::headline(value, 26.));
                caption(ui);
            });
        });
}

fn draw_industries(a: &Atlas, ui: &mut egui::Ui, exposure: &Exposure<'_>, open: &mut Option<Open>) {
    ui.label(theme::overline(ui, a.t("산업 구성", "Industry mix")));
    if exposure.industries.is_empty() {
        ui.weak(a.t(
            "종목별 리뷰에 포트폴리오 비중을 입력하면 산업별 비중이 표시됩니다.",
            "Add portfolio weights to company reviews to see industry exposure.",
        ));
        return;
    }
    // One bar for the whole book: each industry's share in its colour, the
    // unrecorded rest as the empty track.
    let visuals = ui.visuals().clone();
    let scale = exposure.total.max(100.);
    let (bar, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 12.), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(bar, 6., visuals.extreme_bg_color);
    let mut x = bar.left();
    let shown = exposure
        .industries
        .iter()
        .filter(|sector| sector.weight > 0.)
        .count();
    for (index, sector) in exposure
        .industries
        .iter()
        .filter(|sector| sector.weight > 0.)
        .enumerate()
    {
        let width = (sector.weight / scale) as f32 * bar.width();
        let right = (x + width).min(bar.right());
        let (_, ink) = crate::page_kit::industry_colors(&visuals, sector.name);
        // Only the bar's own ends are rounded.
        let left_end = if index == 0 { 6 } else { 0 };
        let right_end = if index + 1 == shown && right >= bar.right() - 0.5 {
            6
        } else {
            0
        };
        painter.rect_filled(
            egui::Rect::from_min_max(egui::pos2(x, bar.top()), egui::pos2(right, bar.bottom())),
            egui::CornerRadius {
                nw: left_end,
                sw: left_end,
                ne: right_end,
                se: right_end,
            },
            ink,
        );
        x = right;
    }
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 18.;
        for sector in &exposure.industries {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let (_, ink) = crate::page_kit::industry_colors(&visuals, sector.name);
                let (dot, _) = ui.allocate_exact_size(egui::vec2(9., 9.), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4., ink);
                ui.label(industry_label(a, sector.name));
                ui.label(theme::headline(format!("{:.1}%", sector.weight), 13.));
                ui.weak(format!("{} {}", sector.count, a.t("종목", "holdings")));
            });
        }
    });
    ui.add_space(2.);
    egui::CollapsingHeader::new(a.t("비중 입력 근거", "Weight sources"))
        .id_salt("portfolio-industry-exposure")
        .show(ui, |ui| {
            for (entry, weight) in &exposure.recorded {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}  {weight:.1}%", entry.name));
                    if let (Some(id), Some(date)) = (&entry.review_id, &entry.review_date) {
                        if ui
                            .link(date)
                            .on_hover_text(a.t("원본 리뷰 열기", "Open source review"))
                            .clicked()
                        {
                            *open = Some(Open::Review(id.clone()));
                        }
                    }
                });
            }
        });
}

fn industry_label<'a>(a: &Atlas, name: &'a str) -> &'a str {
    if name.is_empty() {
        a.t("미분류", "Unclassified")
    } else {
        name
    }
}

pub(crate) fn reports(a: &mut Atlas, ui: &mut egui::Ui) {
    if a.stocks.iter().any(|stock| stock.holding && !stock.deleted) {
        view::related(a, ui, "보유 종목 관련 리포트", None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database::Database, domain::Document};

    fn holding(name: &str, industry: &str) -> Stock {
        Stock {
            name: name.into(),
            industry: industry.into(),
            holding: true,
            ..Stock::default()
        }
    }

    fn review(date: &str, stock_ids: &[&str], weight: Option<f64>) -> Document {
        let mut doc = Document::new(Kind::Review);
        doc.title = "보유 비중 검토".into();
        doc.date = date.into();
        doc.stock_ids = stock_ids.iter().map(|id| (*id).to_owned()).collect();
        doc.portfolio_weight_pct = weight;
        doc
    }

    #[test]
    fn exposure_uses_latest_single_company_review_and_stock_id() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Database::open(dir.path())?;
        let first = holding("동명 종목", "반도체");
        let second = holding("동명 종목", "에너지");
        let other = holding("세 번째 종목", " 에너지 ");
        for stock in [&first, &second, &other] {
            db.save_stock(stock)?;
        }
        let first_saved = review("2026-03-01", &[&first.id], Some(10.));
        let second_saved = review("2026-03-01", &[&second.id], Some(25.));
        let first_blank = review("2026-03-02", &[&first.id], None);
        let combined = review("2026-03-03", &[&first.id, &second.id], Some(90.));
        let other_zero = review("2026-03-04", &[&other.id], Some(0.));
        for doc in [
            &first_saved,
            &second_saved,
            &first_blank,
            &combined,
            &other_zero,
        ] {
            db.save_document(doc, "검증용 기록")?;
        }

        let weights = crate::tracking::weights(&db)?;
        let cases = [first, second, other];
        let exposure = Exposure::from_holdings(&cases, &weights);
        assert_eq!(exposure.count, 3);
        assert_eq!(exposure.recorded.len(), 2);
        assert_eq!(exposure.total, 25.);
        assert_eq!(exposure.recorded[0].0.stock_id, cases[1].id);
        assert_eq!(
            exposure.recorded[0].0.review_id.as_deref(),
            Some(second_saved.id.as_str())
        );
        assert_eq!(exposure.recorded[1].1, 0.);
        assert_eq!(exposure.industries.len(), 1);
        assert_eq!(exposure.industries[0].count, 2);
        assert_eq!(exposure.industries[0].name, "에너지");
        Ok(())
    }
}

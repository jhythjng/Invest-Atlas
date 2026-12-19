use crate::{
    app::{Atlas, Page},
    domain::Stock,
    quotes, theme, workspace,
};
use eframe::egui::{self, RichText};

pub(crate) fn watchlist(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut stocks = a
        .stocks
        .iter()
        .filter(|stock| !stock.deleted && crate::stock_category::on_list(stock, false))
        .collect::<Vec<_>>();
    stocks.sort_by_key(|stock| !a.prefs.pinned.contains(&stock.id));
    let stocks = stocks.into_iter().take(5).cloned().collect::<Vec<_>>();
    let mut opened = None;
    if stocks.is_empty() {
        ui.label(a.t(
            "관심 종목을 등록하세요.",
            "Add a company to your watchlist.",
        ));
    }
    let dates = stocks
        .iter()
        .any(|stock| a.quotes.snapshot(stock).supported);
    if dates {
        ui.horizontal(|ui| {
            ui.small(a.t("거래일 기준 · NAVER 증권", "Trading date · NAVER Finance"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.small(a.t("최근 가격 · 등락률", "Price · change"));
            });
        });
    }
    for stock in &stocks {
        if row(a, ui, stock) {
            opened = Some(stock.id.clone());
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .link(a.t("관심 종목 전체 보기 →", "Open watchlist →"))
            .clicked()
        {
            a.navigate(Page::Stocks(false));
        }
        if ui
            .small_button(a.t("＋ 종목 추가", "＋ Add company"))
            .clicked()
        {
            crate::stock_form::add(a, false);
        }
    });
    if let Some(stock) = opened {
        workspace::open_stock(a, &stock);
    }
}

fn row(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) -> bool {
    let bounds = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 48.));
    if ui.is_rect_visible(bounds) {
        a.quotes.subscribe(stock);
    }
    let quote = a.quotes.snapshot(stock);
    let english = a.prefs.english;
    let mut open = false;
    ui.push_id(&stock.id, |ui| {
        ui.horizontal(|ui| {
            let width = (ui.available_width() * 0.54).max(55.);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 2.;
                let response = ui.add(
                    egui::Label::new(theme::headline(&stock.name, 15.))
                        .truncate()
                        .sense(egui::Sense::click()),
                );
                open = response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(&stock.name)
                    .clicked();
                ui.add(
                    egui::Label::new(RichText::new(&stock.ticker).monospace().small().weak())
                        .truncate(),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    if let (Some(value), Some(day)) = (quote.price, quote.day) {
                        ui.label(theme::headline(
                            format!(
                                "{}{}",
                                quotes::grouped(value),
                                if english { " KRW" } else { "원" }
                            ),
                            15.,
                        ));
                        ui.horizontal(|ui| {
                            let day = day.format("%m.%d").to_string();
                            let day = if quote.failed { format!("{day}*") } else { day };
                            let date = ui.label(RichText::new(day).small().weak());
                            if quote.failed {
                                date.on_hover_text(a.t(
                                    "갱신 실패로 저장된 시세를 표시합니다.",
                                    "Update failed, showing a cached quote.",
                                ));
                            }
                            if let Some(pct) = quote.percent {
                                ui.colored_label(
                                    quotes::change_color(ui, pct, a.prefs.layout.local_colors),
                                    RichText::new(format!("{pct:+.2}%")).small(),
                                );
                            }
                        });
                    } else if !quote.supported {
                        ui.weak(a.t("시세 미지원", "Unsupported"));
                    } else if quote.failed {
                        ui.weak(a.t("조회 실패", "Unavailable"));
                    } else {
                        ui.weak(a.t("조회 중", "Loading"));
                    }
                });
            });
        });
        ui.separator();
    });
    open
}

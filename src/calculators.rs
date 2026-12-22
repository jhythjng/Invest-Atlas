//! 가치 평가와 시나리오 계산기: 독립 화면과 종목 화면의 가치 평가 탭이 함께 쓴다.

use crate::{
    analytics,
    app::{Atlas, Command, Page},
    deletion::{self, Target},
    domain::{Capture, Kind},
    page_kit, quotes, theme,
    ui::{ScenarioForm, ValuationForm},
    writing::report_list::cell,
};
use eframe::egui::{self, vec2, Align, Layout, RichText};

/// The company page's tabs that hold the calculators.
pub(crate) const VALUATION_TAB: usize = 10;
pub(crate) const SCENARIO_TAB: usize = 11;

/// Widest the calculators run.
const WIDTH: f32 = 1460.;
/// Narrowest pane that holds the inputs and the results side by side.
const SIDE_BY_SIDE: f32 = 700.;

fn local(english: bool, korean: &'static str, en: &'static str) -> &'static str {
    if english {
        en
    } else {
        korean
    }
}

/// Heading of a calculator: the page header on its own page, a section title
/// inside a company page, which already names the company.
fn heading(
    a: &Atlas,
    ui: &mut egui::Ui,
    title: &str,
    note: &str,
    actions: impl FnOnce(&mut egui::Ui),
) {
    if matches!(a.prefs.page, Page::Valuation | Page::Scenarios) {
        let name = a
            .active_stock
            .as_ref()
            .and_then(|id| a.stocks.iter().find(|s| &s.id == id && !s.deleted))
            .map(|s| s.name.as_str());
        let area = local(a.prefs.english, "종목 · 분석 도구", "Companies · Tools");
        let overline = name.map_or_else(|| area.to_owned(), |name| format!("{area} · {name}"));
        page_kit::header(ui, &overline, title, note, actions);
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    } else {
        ui.horizontal(|ui| {
            ui.label(theme::headline(title, 19.));
            ui.with_layout(Layout::right_to_left(Align::Center), actions);
        });
        ui.add(egui::Label::new(RichText::new(note).color(ui.visuals().weak_text_color())).wrap());
        ui.add_space(4.);
    }
}

/// One line of figures: the name on the left, the value at the right edge.
fn figure(ui: &mut egui::Ui, first: bool, label: &str, value: RichText, exact: Option<String>) {
    if !first {
        page_kit::rule(ui);
    }
    ui.horizontal(|ui| {
        ui.set_min_height(28.);
        ui.label(RichText::new(label).color(ui.visuals().weak_text_color()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let shown = ui.add(egui::Label::new(value).truncate());
            if let Some(exact) = exact {
                shown.on_hover_text(exact);
            }
        });
    });
}

pub(crate) fn valuation(a: &mut Atlas, ui: &mut egui::Ui) {
    theme::constrain(ui, WIDTH);
    let stock = a.active_stock.clone();
    let mut form = stock.as_ref().map_or_else(
        || a.valuation.clone(),
        |id| {
            a.prefs
                .layout
                .company_valuations
                .get(id)
                .cloned()
                .unwrap_or_default()
        },
    );
    let before = form.clone();
    let en = a.prefs.english;
    let colors = a.prefs.layout.local_colors;
    let money = tool_currency(a, stock.as_deref());
    let mut reset = false;
    heading(
        a,
        ui,
        a.t("PER 가치 평가", "P/E valuation"),
        a.t(
            "예상 순이익과 목표 PER로 목표 주가를 구합니다. 모든 값은 같은 통화와 목표 시점을 기준으로 넣습니다.",
            "A target price from expected income and a target P/E. Use one currency and one target date.",
        ),
        |ui| {
            reset = ui
                .button(local(en, "입력값 초기화", "Reset inputs"))
                .clicked();
        },
    );
    if reset {
        deletion::ask(
            a,
            Target::Valuation(stock.clone()),
            a.t("가치 평가 입력값", "Valuation inputs"),
            false,
        );
    }
    let mut save = false;
    let mut thesis = None;
    egui::ScrollArea::vertical()
        .id_salt(("valuation-tool", &stock))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if ui.available_width() >= SIDE_BY_SIDE {
                ui.columns(2, |columns| {
                    let height = valuation_inputs(&mut columns[0], &mut form, en, &money);
                    valuation_result(&mut columns[1], &form, en, &money, height);
                });
            } else {
                valuation_inputs(ui, &mut form, en, &money);
                valuation_result(ui, &form, en, &money, 0.);
            }
            if let Ok(result) = form.calculate() {
                ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
                page_kit::list(
                    ui,
                    local(en, "민감도 · 목표 주가", "Target price sensitivity"),
                    None,
                    |_| {},
                    |ui| {
                        ui.weak(local(
                            en,
                            "순이익과 PER이 가정보다 20% 낮거나 높을 때의 목표 주가와 현재 주가 대비 등락입니다.",
                            "Target price and its distance from the current price when income and P/E are 20% lower or higher.",
                        ));
                        ui.add_space(2.);
                        valuation_sensitivity(ui, &form, &result, en, colors);
                    },
                );
                (thesis, save) = save_row(
                    a,
                    ui,
                    stock.as_deref(),
                    local(en, "평가 결과를 연구 노트로 저장", "Save valuation to a note"),
                );
            }
        });
    if form != before {
        if let Some(id) = &stock {
            a.prefs
                .layout
                .company_valuations
                .insert(id.clone(), form.clone());
            a.persist();
            crate::decision_workspace::models_changed(a, id);
        } else {
            a.valuation = form.clone();
            a.send(Command::Setting(
                "valuation".into(),
                serde_json::to_string(&form).unwrap(),
            ));
        }
    }
    if save {
        if let Ok(value) = form.calculate() {
            let title = a.t("PER 가치 평가", "P/E valuation").to_owned();
            let body = valuation_note(&form, &value, &money);
            model_note(a, &title, body, thesis);
        }
    }
}

/// Which thesis the note links to and the button that saves it. The estimate
/// is only as good as its inputs, which the line says.
fn save_row(
    a: &Atlas,
    ui: &mut egui::Ui,
    stock: Option<&str>,
    label: &str,
) -> (Option<String>, bool) {
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    let mut thesis = None;
    let mut save = false;
    ui.horizontal_wrapped(|ui| {
        save = theme::primary(ui, label).clicked();
        thesis = choose_model_thesis(a, ui, stock);
        ui.weak(a.t(
            "계산 결과는 입력한 가정에 따른 추정치입니다.",
            "Results are estimates based on your inputs.",
        ));
    });
    ui.add_space(8.);
    (thesis, save)
}

/// Target prices for incomes and multiples around the assumption, one cell
/// each, tinted by whether the price is above or below today's.
pub(crate) fn valuation_sensitivity(
    ui: &mut egui::Ui,
    form: &ValuationForm,
    result: &analytics::Valuation,
    en: bool,
    local_colors: bool,
) {
    const FACTORS: [f64; 3] = [0.8, 1.0, 1.2];
    ui.columns(4, |columns| {
        for column in columns.iter_mut() {
            column.spacing_mut().item_spacing.y = 6.;
        }
        let caption = |ui: &mut egui::Ui, height: f32, text: String| {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_height(height);
                    ui.add(egui::Label::new(theme::headline(text, 14.)).truncate());
                },
            );
        };
        const HEAD: f32 = 26.;
        const CELL: f32 = 48.;
        caption(
            &mut columns[0],
            HEAD,
            local(en, "순이익 가정", "Net income").to_owned(),
        );
        for (column, multiple) in columns[1..].iter_mut().zip(FACTORS) {
            let multiple = decimal(form.multiple * multiple, 1);
            caption(
                column,
                HEAD,
                if en {
                    format!("P/E {multiple}×")
                } else {
                    format!("PER {multiple}배")
                },
            );
        }
        for earnings in FACTORS {
            caption(
                &mut columns[0],
                CELL,
                if earnings == 1. {
                    local(en, "100% · 가정", "100% · base").to_owned()
                } else {
                    format!("{:.0}%", earnings * 100.)
                },
            );
            for (column, multiple) in columns[1..].iter_mut().zip(FACTORS) {
                let price = result.target_price * earnings * multiple;
                let change = (price / form.current - 1.) * 100.;
                price_cell(
                    column,
                    CELL,
                    price,
                    change,
                    earnings == 1. && multiple == 1.,
                    local_colors,
                );
            }
        }
    });
}

fn price_cell(
    ui: &mut egui::Ui,
    height: f32,
    price: f64,
    change: f64,
    base: bool,
    local_colors: bool,
) {
    let known = change.is_finite();
    let ink = quotes::change_color(ui, if known { change } else { 0. }, local_colors);
    let visuals = ui.visuals().clone();
    // The tint deepens with the distance and stops at half as far again.
    let depth = if known {
        0.05 + (change.abs() / 50.).min(1.) as f32 * 0.13
    } else {
        0.
    };
    let stroke = if base {
        egui::Stroke::new(1.5_f32, visuals.hyperlink_color)
    } else {
        egui::Stroke::new(1_f32, visuals.window_stroke.color)
    };
    egui::Frame::new()
        .fill(theme::tint(visuals.window_fill, ink, depth))
        .stroke(stroke)
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height - 8.);
            ui.spacing_mut().item_spacing.y = 1.;
            ui.add(egui::Label::new(theme::headline(amount(price), 15.)).truncate());
            if known {
                ui.add(
                    egui::Label::new(RichText::new(format!("{change:+.1}%")).small().color(ink))
                        .truncate(),
                );
            }
        });
}

/// The unit a price is in when no company says so: blank rather than a
/// placeholder word after every amount.
fn tool_currency(a: &Atlas, id: Option<&str>) -> String {
    a.stocks
        .iter()
        .find(|stock| Some(stock.id.as_str()) == id && !stock.deleted)
        .map(|s| s.currency.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
        .to_owned()
}

fn decimal(value: f64, places: usize) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let plain = format!("{:.*}", places, value.abs());
    let (whole, fraction) = plain.split_once('.').unwrap_or((plain.as_str(), ""));
    let mut grouped = String::new();
    // A value that rounds to zero has no sign.
    if value < 0. && plain.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        grouped.push('-');
    }
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if !fraction.is_empty() {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    grouped
}

/// Any figure, grouped, with two decimals only when it is not whole.
pub(crate) fn plain(value: f64) -> String {
    decimal(value, if value.fract() == 0. { 0 } else { 2 })
}

/// A price: decimals only where they carry something. 20,751 reads better
/// than 20,750.99, while 12.35 keeps its cents.
fn amount(value: f64) -> String {
    if value.abs() >= 1000. {
        decimal(value, 0)
    } else {
        decimal(value, 2)
    }
}

/// A company-sized amount. Won is read in 조 and 억, so 1,176,000,000,000
/// becomes 1조 1,760억; other currencies and English keep the full number.
fn large(value: f64, won: bool, en: bool, money: &str) -> String {
    const EOK: f64 = 1e8;
    let sized = value.abs() / EOK;
    if en || !won || !value.is_finite() || sized < 1. {
        return with_unit(decimal(value, 0), money);
    }
    let total = sized.round();
    let (jo, eok) = ((total / 1e4).floor(), total % 1e4);
    let sign = if value < 0. { "-" } else { "" };
    let text = match (jo > 0., eok > 0.) {
        (true, true) => format!("{}조 {}억", decimal(jo, 0), decimal(eok, 0)),
        (true, false) => format!("{}조", decimal(jo, 0)),
        _ => format!("{}억", decimal(eok, 0)),
    };
    format!("{sign}{text} 원")
}

fn with_unit(number: String, money: &str) -> String {
    if money.is_empty() {
        number
    } else {
        format!("{number} {money}")
    }
}

/// A drag value that shows thousands separators and takes them back.
fn grouped_value(value: &mut f64, decimals: usize) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .speed(0.1)
        .max_decimals(decimals)
        .custom_formatter(move |value, _| {
            // 24,900 rather than 24,900.00: whole amounts carry no zeros.
            if value.fract() == 0. {
                decimal(value, 0)
            } else {
                decimal(value, decimals)
            }
        })
        .custom_parser(|input| {
            input
                .trim()
                .replace(',', "")
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
        })
}

pub(crate) fn number(ui: &mut egui::Ui, title: &str, value: &mut f64, unit: &str, decimals: usize) {
    ui.label(title);
    let width = if ui.available_width() >= 350. {
        148.
    } else {
        94.
    };
    let input = ui.add_sized([width, 32.], grouped_value(value, decimals));
    crate::ui_audit::mark_scrolled(ui, &input, title, "spinbutton");
    ui.weak(unit);
    ui.end_row();
}

/// The assumptions; returns the height of the panel's contents so the results
/// beside it can match.
pub(crate) fn valuation_inputs(
    ui: &mut egui::Ui,
    f: &mut ValuationForm,
    en: bool,
    money: &str,
) -> f32 {
    theme::panel(ui)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(theme::headline(local(en, "계산 가정", "Assumptions"), 19.));
            ui.add_space(2.);
            egui::Grid::new("valuation-inputs")
                .num_columns(3)
                .spacing([16., 8.])
                .show(ui, |ui| {
                    number(
                        ui,
                        local(en, "예상 순이익", "Expected net income"),
                        &mut f.profit,
                        "",
                        2,
                    );
                    let units = if en {
                        [
                            "Base currency",
                            "KRW 100M",
                            "KRW trillion",
                            "USD million",
                            "USD billion",
                        ]
                    } else {
                        ["기준 통화", "억원", "조원", "백만 달러", "십억 달러"]
                    };
                    ui.label(local(en, "순이익 단위", "Net income unit"));
                    egui::ComboBox::from_id_salt("profit-unit")
                        .selected_text(units.get(f.unit).copied().unwrap_or(units[0]))
                        .show_ui(ui, |ui| {
                            for (i, label) in units.into_iter().enumerate() {
                                ui.selectable_value(&mut f.unit, i, label);
                            }
                        });
                    ui.label("");
                    ui.end_row();
                    for (title, value, unit, decimals) in [
                        (
                            local(en, "목표 PER", "Target P/E"),
                            &mut f.multiple,
                            local(en, "배", "×"),
                            2,
                        ),
                        (
                            local(en, "발행주식 수", "Shares outstanding"),
                            &mut f.shares,
                            local(en, "주", "shares"),
                            0,
                        ),
                        (
                            local(en, "현재 주가", "Current price"),
                            &mut f.current,
                            money,
                            2,
                        ),
                        (
                            local(en, "목표 기간", "Target horizon"),
                            &mut f.years,
                            local(en, "년", "years"),
                            2,
                        ),
                        (
                            local(en, "누적 주당 배당", "Cumulative dividend"),
                            &mut f.dividend,
                            money,
                            2,
                        ),
                        (
                            local(en, "주식 수 희석률", "Share dilution"),
                            &mut f.dilution,
                            "%",
                            2,
                        ),
                    ] {
                        number(ui, title, value, unit, decimals);
                    }
                });
            ui.min_rect().height()
        })
        .inner
}

/// The results, at least `height` tall inside its panel.
pub(crate) fn valuation_result(
    ui: &mut egui::Ui,
    f: &ValuationForm,
    en: bool,
    money: &str,
    height: f32,
) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_min_height(height);
        ui.label(theme::headline(
            local(en, "계산 결과", "Valuation results"),
            19.,
        ));
        match f.calculate() {
            Ok(v) => {
                let won = matches!(f.unit, 1 | 2) || money.eq_ignore_ascii_case("KRW");
                ui.weak(local(en, "추정 목표 주가", "Estimated target"));
                ui.label(theme::headline(
                    with_unit(decimal(v.target_price, 2), money),
                    30.,
                ));
                ui.add_space(4.);
                let strong = |text: String| RichText::new(text).strong();
                for (index, (label, value, exact)) in [
                    (
                        local(en, "총 기대수익률", "Total return"),
                        format!("{:+.2}%", v.upside * 100.),
                        None,
                    ),
                    (
                        local(en, "연환산 수익률", "Annualised return"),
                        format!("{:+.2}%", v.annual_return * 100.),
                        None,
                    ),
                    (
                        local(en, "안전마진", "Margin of safety"),
                        format!("{:.2}%", v.margin * 100.),
                        None,
                    ),
                    (
                        local(en, "목표 시가총액", "Target market cap"),
                        large(v.market_cap, won, en, money),
                        Some(with_unit(decimal(v.market_cap, 0), money)),
                    ),
                    (
                        local(en, "현재 가격 내재 순이익", "Implied net income"),
                        large(v.implied_profit, won, en, money),
                        Some(with_unit(decimal(v.implied_profit, 0), money)),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    figure(ui, index == 0, label, strong(value), exact);
                }
            }
            Err(error) => incomplete(
                ui,
                local(en, "아직 계산할 수 없습니다", "Not enough to calculate yet"),
                &error_text(&error, en),
                local(
                    en,
                    "예상 순이익, 목표 PER, 발행주식 수, 현재 주가를 넣으면 목표 주가가 나옵니다.",
                    "Enter the expected income, target P/E, share count and current price.",
                ),
            ),
        }
    });
}

/// What a result card says while its inputs do not add up.
fn incomplete(ui: &mut egui::Ui, title: &str, reason: &str, hint: &str) {
    ui.add_space(4.);
    ui.label(theme::headline(title, 16.));
    ui.add(egui::Label::new(RichText::new(reason).color(ui.visuals().warn_fg_color)).wrap());
    ui.add(egui::Label::new(RichText::new(hint).color(ui.visuals().weak_text_color())).wrap());
}

pub(crate) fn error_text(error: &analytics::CalculationError, en: bool) -> String {
    let text = error.to_string();
    text.split_once(" / ").map_or_else(
        || text.clone(),
        |(ko, translated)| if en { translated } else { ko }.to_owned(),
    )
}

/// Width of a scenario table's columns after the name: probability, target,
/// dividend, return and the row menu.
const COLUMNS: [f32; 5] = [110., 150., 150., 110., 34.];

pub(crate) fn scenarios(a: &mut Atlas, ui: &mut egui::Ui) {
    theme::constrain(ui, WIDTH);
    let stock = a.active_stock.clone();
    let mut form = stock.as_ref().map_or_else(
        || a.scenario_form.clone(),
        |id| {
            a.prefs
                .layout
                .company_scenarios
                .get(id)
                .cloned()
                .unwrap_or_default()
        },
    );
    let before = form.clone();
    let en = a.prefs.english;
    let colors = a.prefs.layout.local_colors;
    let currency = tool_currency(a, stock.as_deref());
    heading(
        a,
        ui,
        a.t("투자 시나리오", "Investment scenarios"),
        a.t(
            "모든 가격의 목표 시점과 통화를 맞추세요. 확률은 사용자가 입력한 가정입니다.",
            "Use the same target date and currency. Probabilities are your assumptions.",
        ),
        |_| {},
    );
    let mut save = false;
    let mut thesis = None;
    let mut remove = None;
    egui::ScrollArea::vertical()
        .id_salt(("scenario-tool", &stock))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut add = false;
            let count = page_kit::count(form.rows.len(), false, en);
            page_kit::list(
                ui,
                local(en, "시나리오 가정", "Scenario assumptions"),
                Some(&count),
                |ui| add = ui.button(local(en, "＋ 시나리오", "＋ Scenario")).clicked(),
                |ui| {
                    base_row(ui, &mut form, en, &currency);
                    ui.add_space(6.);
                    scenario_table(ui, &mut form, en, &currency, colors, &mut remove);
                },
            );
            if add {
                form.rows.push(analytics::Scenario {
                    name: local(en, "사용자 정의", "Custom").into(),
                    probability: 0.,
                    target: 0.,
                    dividend: 0.,
                });
            }
            ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
            theme::panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                scenario_result(ui, &form, en, &currency, colors);
            });
            if form.calculate().is_ok() {
                (thesis, save) = save_row(
                    a,
                    ui,
                    stock.as_deref(),
                    local(
                        en,
                        "시나리오를 연구 노트로 저장",
                        "Save scenarios to a note",
                    ),
                );
            }
        });
    if form != before {
        if let Some(id) = &stock {
            a.prefs
                .layout
                .company_scenarios
                .insert(id.clone(), form.clone());
            a.persist();
            crate::decision_workspace::models_changed(a, id);
        } else {
            a.scenario_form = form.clone();
            a.send(Command::Setting(
                "scenario_form".into(),
                serde_json::to_string(&form).unwrap(),
            ));
        }
    }
    if let Some((index, name)) = remove {
        deletion::ask(a, Target::Scenario(stock.clone(), index), name, false);
    }
    if save {
        if let Ok(result) = form.calculate() {
            let title = a.t("투자 시나리오", "Investment scenarios").to_owned();
            let body = scenario_note(&form, result, &currency);
            model_note(a, &title, body, thesis);
        }
    }
}

/// The price and horizon every scenario starts from, and whether the
/// probabilities add up.
fn base_row(ui: &mut egui::Ui, form: &mut ScenarioForm, en: bool, currency: &str) {
    let sum: f64 = form.rows.iter().map(|row| row.probability).sum();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        for (title, value, unit) in [
            (
                local(en, "현재 주가", "Current price"),
                &mut form.current,
                currency,
            ),
            (
                local(en, "목표 기간", "Target horizon"),
                &mut form.years,
                local(en, "년", "years"),
            ),
        ] {
            ui.horizontal(|ui| {
                ui.label(title);
                let input = ui.add_sized([118., 32.], grouped_value(value, 2));
                crate::ui_audit::mark_scrolled(ui, &input, title, "spinbutton");
                if !unit.is_empty() {
                    ui.weak(unit);
                }
                ui.add_space(8.);
            });
        }
        ui.horizontal(|ui| {
            ui.label(local(en, "확률 합계", "Total probability"));
            let off = (sum - 100.).abs() > 0.01;
            let text = theme::headline(format!("{}%", decimal(sum, 2)), 16.);
            if off {
                ui.label(text.color(ui.visuals().warn_fg_color));
                let gap = 100. - sum;
                ui.weak(match (en, gap > 0.) {
                    (false, true) => format!("{}% 더 나눠야 합니다", decimal(gap, 2)),
                    (false, false) => format!("{}% 넘었습니다", decimal(-gap, 2)),
                    (true, true) => format!("{}% left to assign", decimal(gap, 2)),
                    (true, false) => format!("{}% too much", decimal(-gap, 2)),
                });
            } else {
                ui.label(text);
            }
        });
    });
}

fn scenario_table(
    ui: &mut egui::Ui,
    form: &mut ScenarioForm,
    en: bool,
    currency: &str,
    local_colors: bool,
    remove: &mut Option<(usize, String)>,
) {
    if form.rows.is_empty() {
        page_kit::list_empty(
            ui,
            local(en, "시나리오가 없습니다.", "No scenarios."),
            local(
                en,
                "＋ 시나리오를 눌러 낙관 · 기준 · 비관처럼 결과를 나눠 보세요.",
                "Press ＋ Scenario to split the outcome, for example bull, base and bear.",
            ),
        );
        return;
    }
    let gaps = ui.spacing().item_spacing.x * COLUMNS.len() as f32;
    let fixed = COLUMNS.iter().sum::<f32>() + gaps;
    const NAME: f32 = 130.;
    let needed = fixed + NAME;
    if ui.available_width() < needed {
        egui::ScrollArea::horizontal()
            .id_salt("scenario-table-width")
            .show(ui, |ui| {
                ui.set_width(needed);
                scenario_rows(ui, form, en, currency, (NAME, 0.), local_colors, remove);
            });
    } else {
        // The rows end at the panel's edge; the name takes what is left up
        // to a readable width, the rest goes to the figures.
        let room = ui.available_width() - fixed;
        let name = room.min(360.);
        let extra = (room - name) / 4.;
        scenario_rows(ui, form, en, currency, (name, extra), local_colors, remove);
    }
}

fn scenario_rows(
    ui: &mut egui::Ui,
    form: &mut ScenarioForm,
    en: bool,
    currency: &str,
    // The name's width and what each figure gets on top of its own.
    (name, extra): (f32, f32),
    local_colors: bool,
    remove: &mut Option<(usize, String)>,
) {
    let [probability, target, dividend, change] =
        [COLUMNS[0], COLUMNS[1], COLUMNS[2], COLUMNS[3]].map(|width| width + extra);
    let menu = COLUMNS[4];
    page_kit::columns(ui, |ui| {
        for (width, title) in [
            (name, local(en, "시나리오", "Scenario")),
            (probability, local(en, "확률", "Probability")),
            (target, local(en, "목표 주가", "Target price")),
            (dividend, local(en, "누적 주당 배당", "Dividend")),
            (change, local(en, "기간 수익률", "Total return")),
            (menu, ""),
        ] {
            cell(ui, width, |ui| {
                ui.weak(RichText::new(title).small());
            });
        }
    });
    ui.add_space(4.);
    let current = form.current;
    for (index, row) in form.rows.iter_mut().enumerate() {
        if index > 0 {
            page_kit::rule(ui);
        }
        page_kit::row(ui, |ui| {
            ui.set_min_height(34.);
            cell(ui, name, |ui| {
                ui.add(
                    theme::field(&mut row.name)
                        .id_salt(("scenario-name", index))
                        // Inside the field's 10-point margins, with a gap after.
                        .desired_width(name - 28.),
                );
            });
            for (width, caption, value, unit) in [
                (
                    probability,
                    local(en, "발생 확률", "Probability"),
                    &mut row.probability,
                    "%",
                ),
                (
                    target,
                    local(en, "목표 주가", "Target price"),
                    &mut row.target,
                    currency,
                ),
                (
                    dividend,
                    local(en, "누적 주당 배당", "Dividend"),
                    &mut row.dividend,
                    currency,
                ),
            ] {
                cell(ui, width, |ui| {
                    let suffix = if unit.is_empty() {
                        String::new()
                    } else {
                        format!(" {unit}")
                    };
                    let input = ui.add_sized(
                        [(width - 12.).min(200.), 30.],
                        grouped_value(value, 2).suffix(suffix),
                    );
                    crate::ui_audit::mark_scrolled(ui, &input, caption, "spinbutton");
                });
            }
            cell(ui, change, |ui| {
                let result = ((row.target + row.dividend) / current - 1.) * 100.;
                if current > 0. && result.is_finite() {
                    let ink = quotes::change_color(ui, result, local_colors);
                    ui.label(theme::headline(format!("{result:+.1}%"), 15.).color(ink));
                } else {
                    ui.weak("—");
                }
            });
            cell(ui, menu, |ui| {
                ui.menu_button("⋯", |ui| {
                    if deletion::text_button(ui, en, false).clicked() {
                        *remove = Some((index, row.name.clone()));
                        ui.close_menu();
                    }
                });
            });
        });
    }
}

fn scenario_result(
    ui: &mut egui::Ui,
    form: &ScenarioForm,
    en: bool,
    currency: &str,
    local_colors: bool,
) {
    let (expected, loss) = match form.calculate() {
        Ok(result) => result,
        Err(error) => {
            ui.label(theme::headline(local(en, "계산 결과", "Results"), 19.));
            incomplete(
                ui,
                local(en, "아직 계산할 수 없습니다", "Not enough to calculate yet"),
                &error_text(&error, en),
                local(
                    en,
                    "현재 주가를 넣고 확률의 합을 100%로 맞추면 기대수익률이 나옵니다.",
                    "Enter the current price and make the probabilities add up to 100%.",
                ),
            );
            return;
        }
    };
    let summary = |ui: &mut egui::Ui| {
        ui.weak(local(
            en,
            "확률 가중 기대수익률",
            "Weighted expected return",
        ));
        let ink = quotes::change_color(ui, expected, local_colors);
        ui.label(theme::headline(format!("{:+.2}%", expected * 100.), 30.).color(ink));
        ui.add_space(4.);
        figure(
            ui,
            true,
            local(en, "기대 가치", "Expected value"),
            RichText::new(with_unit(amount(form.current * (1. + expected)), currency)).strong(),
            None,
        );
        figure(
            ui,
            false,
            local(en, "가정상 손실 확률", "Modelled loss probability"),
            RichText::new(format!("{:.1}%", loss * 100.)).strong(),
            None,
        );
    };
    if ui.available_width() >= SIDE_BY_SIDE {
        ui.scope(|ui| {
            let gap = ui.spacing().item_spacing.x;
            ui.spacing_mut().item_spacing.x = 36.;
            ui.columns(2, |columns| {
                for column in columns.iter_mut() {
                    column.spacing_mut().item_spacing.x = gap;
                }
                summary(&mut columns[0]);
                scenario_return_chart(&mut columns[1], form, en, local_colors);
            });
        });
    } else {
        summary(ui);
        ui.add_space(10.);
        scenario_return_chart(ui, form, en, local_colors);
    }
}

pub(crate) fn scenario_return_chart(
    ui: &mut egui::Ui,
    form: &ScenarioForm,
    en: bool,
    local_colors: bool,
) {
    let rows = form
        .rows
        .iter()
        .map(|row| {
            (
                &row.name,
                ((row.target + row.dividend) / form.current - 1.) * 100.,
            )
        })
        .collect::<Vec<_>>();
    let bound = rows
        .iter()
        .map(|(_, value)| value.abs())
        .fold(1_f64, f64::max);
    ui.label(theme::headline(
        local(en, "시나리오별 수익률", "Return by scenario"),
        16.,
    ));
    const VALUE: f32 = 74.;
    let name = (ui.available_width() * 0.28).clamp(64., 150.);
    let bar =
        (ui.available_width() - name - VALUE - ui.spacing().item_spacing.x * 2.).clamp(80., 520.);
    for (label, value) in rows {
        ui.horizontal(|ui| {
            cell(ui, name, |ui| {
                ui.add(egui::Label::new(RichText::new(label).strong()).truncate());
            });
            let (rect, _) = ui.allocate_exact_size(vec2(bar, 16.), egui::Sense::hover());
            let zero = rect.center().x;
            let end = zero + (value / bound) as f32 * rect.width() * 0.49;
            let ink = quotes::change_color(ui, value, local_colors);
            let painter = ui.painter();
            painter.rect_filled(rect.shrink2(vec2(0., 2.)), 3., ui.visuals().faint_bg_color);
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(zero.min(end), rect.top() + 2.),
                    egui::pos2(zero.max(end), rect.bottom() - 2.),
                ),
                3.,
                ink,
            );
            painter.vline(zero, rect.y_range(), ui.visuals().window_stroke);
            cell(ui, VALUE, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{value:+.1}%")).strong().color(ink));
                });
            });
        });
    }
}

fn choose_model_thesis(a: &Atlas, ui: &mut egui::Ui, stock: Option<&str>) -> Option<String> {
    let stock = stock?;
    let id = ui.make_persistent_id(("model-note-thesis", stock));
    let mut selected = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let theses: Vec<_> = a
        .documents
        .iter()
        .filter(|d| d.kind == Kind::Thesis && !d.deleted)
        .collect();
    let label = theses
        .iter()
        .find(|d| d.id == selected)
        .map_or(a.t("가설 연결 없음", "No thesis linked"), |d| {
            d.title.as_str()
        });
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut selected,
                String::new(),
                a.t("가설 연결 없음", "No thesis linked"),
            );
            for thesis in &theses {
                ui.selectable_value(&mut selected, thesis.id.clone(), &thesis.title);
            }
        });
    ui.data_mut(|data| data.insert_temp(id, selected.clone()));
    theses.iter().any(|d| d.id == selected).then_some(selected)
}

/// A name as one cell of a Markdown table.
fn table_text(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

/// The saved valuation as a note: the results, then the assumptions, both as
/// tables a person can read.
fn valuation_note(form: &ValuationForm, value: &analytics::Valuation, money: &str) -> String {
    let won = matches!(form.unit, 1 | 2) || money.eq_ignore_ascii_case("KRW");
    let unit = ["", "억원", "조원", "백만 달러", "십억 달러"]
        .get(form.unit)
        .copied()
        .unwrap_or_default();
    let unit = if form.unit == 0 { money } else { unit };
    let inputs = form.inputs();
    let rows = [
        ("예상 순이익", with_unit(decimal(inputs[0], 2), unit)),
        ("목표 PER", format!("{}배", decimal(inputs[1], 2))),
        ("발행주식 수", format!("{}주", decimal(inputs[2], 0))),
        ("현재 주가", with_unit(decimal(inputs[3], 2), money)),
        ("목표 기간", format!("{}년", decimal(inputs[4], 2))),
        ("누적 주당 배당", with_unit(decimal(inputs[5], 2), money)),
        ("주식 수 희석률", format!("{}%", decimal(inputs[6], 2))),
    ];
    let mut body = format!(
        "## 계산 결과\n\n| 항목 | 값 |\n| --- | ---: |\n| 목표 주가 | {} |\n| 총 기대수익률 | {:+.2}% |\n| 연환산 수익률 | {:+.2}% |\n| 안전마진 | {:.2}% |\n| 목표 시가총액 | {} |\n| 현재 가격 내재 순이익 | {} |\n\n## 입력 가정\n\n| 항목 | 값 |\n| --- | ---: |\n",
        with_unit(decimal(value.target_price, 2), money),
        value.upside * 100.,
        value.annual_return * 100.,
        value.margin * 100.,
        large(value.market_cap, won, false, money),
        large(value.implied_profit, won, false, money),
    );
    for (label, value) in rows {
        body.push_str(&format!("| {label} | {value} |\n"));
    }
    body
}

fn scenario_note(form: &ScenarioForm, (expected, loss): (f64, f64), money: &str) -> String {
    let mut body = format!(
        "## 가정에 따른 결과\n\n- 확률 가중 기대수익률 {:+.2}%\n- 가정상 손실 확률 {:.1}%\n\n## 입력 가정\n\n- 현재 주가 {}\n- 목표 기간 {}년\n\n| 시나리오 | 확률 | 목표 주가 | 누적 주당 배당 | 기간 수익률 |\n| --- | ---: | ---: | ---: | ---: |\n",
        expected * 100.,
        loss * 100.,
        with_unit(decimal(form.current, 2), money),
        decimal(form.years, 2),
    );
    for row in &form.rows {
        body.push_str(&format!(
            "| {} | {}% | {} | {} | {:+.1}% |\n",
            table_text(&row.name),
            decimal(row.probability, 2),
            with_unit(decimal(row.target, 2), money),
            with_unit(decimal(row.dividend, 2), money),
            ((row.target + row.dividend) / form.current - 1.) * 100.,
        ));
    }
    body.push_str("\n## 발생 조건과 주요 위험\n\n");
    body
}

fn model_note(a: &mut Atlas, title: &str, mut body: String, thesis: Option<String>) {
    let stock = a.active_stock.clone();
    let company = stock
        .as_ref()
        .and_then(|id| a.stocks.iter().find(|s| &s.id == id && !s.deleted))
        .map(|s| s.name.clone());
    a.navigate(Page::Documents(Kind::Note));
    a.new_document(Kind::Note);
    if let Some(doc) = &mut a.editor {
        // The note is one of many in the list; its company tells them apart.
        doc.title = company.map_or_else(|| title.to_owned(), |name| format!("{name} · {title}"));
        doc.stock_ids.extend(stock);
        if let Some(id) = thesis {
            body.push_str(&format!(
                "\n[가정과 연결된 투자 가설](atlas://record/{id})\n"
            ));
            doc.capture = Some(Capture {
                thesis_id: Some(id),
                ..Default::default()
            });
        }
        doc.body = body;
    }
    a.flush("계산 가정 저장");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn company_sized_won_reads_in_jo_and_eok() {
        assert_eq!(large(1_176e9, true, false, "KRW"), "1조 1,760억 원");
        assert_eq!(large(70_840_000_000., true, false, "KRW"), "708억 원");
        assert_eq!(large(2e12, true, false, ""), "2조 원");
        assert_eq!(large(-3.5e10, true, false, "KRW"), "-350억 원");
        // Rounding up to a full 조 carries over instead of showing 10,000억.
        assert_eq!(large(999_996_000_000., true, false, "KRW"), "1조 원");
        assert_eq!(large(5_000_000., true, false, "KRW"), "5,000,000 KRW");
        assert_eq!(large(1.5e9, false, false, "USD"), "1,500,000,000 USD");
        assert_eq!(large(1_176e9, true, true, "KRW"), "1,176,000,000,000 KRW");
        assert_eq!(large(f64::NAN, true, false, ""), "—");
    }

    #[test]
    fn amounts_group_and_keep_only_useful_decimals() {
        assert_eq!(decimal(1234567.891, 2), "1,234,567.89");
        assert_eq!(decimal(-0.001, 2), "0.00");
        assert_eq!(decimal(-1200., 0), "-1,200");
        assert_eq!(amount(20_750.99), "20,751");
        assert_eq!(amount(12.345), "12.35");
    }

    #[test]
    fn a_saved_valuation_lists_its_inputs_as_a_table() {
        let form = ValuationForm::sample();
        let value = form.calculate().unwrap();
        let body = valuation_note(&form, &value, "KRW");
        assert!(body.contains("| 예상 순이익 | 840.00 억원 |"), "{body}");
        assert!(body.contains("| 목표 PER | 14.00배 |"));
        assert!(body.contains("| 목표 시가총액 | 1조 1,760억 원 |"));
        assert!(!body.contains("```"));
    }

    #[test]
    fn a_saved_scenario_survives_a_pipe_in_its_name() {
        let form = ScenarioForm {
            current: 100.,
            years: 1.,
            rows: vec![analytics::Scenario {
                name: "기준 | 유지".into(),
                probability: 100.,
                target: 110.,
                dividend: 0.,
            }],
        };
        let body = scenario_note(&form, form.calculate().unwrap(), "");
        assert!(body.contains("| 기준 \\| 유지 | 100.00% | 110.00 | 0.00 | +10.0% |"));
    }
}

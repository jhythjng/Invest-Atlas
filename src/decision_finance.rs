//! Inputs and as-of snapshots for decision reviews. Each approval owns a frozen copy.
use crate::{
    analytics::{self, CalculationError},
    app::Atlas,
    calculators,
    decision_engine::{Gate, GateState, Policy},
    ui::{ScenarioForm, ValuationForm},
};
use chrono::{Local, NaiveDate};
use eframe::egui;
use serde::{Deserialize, Serialize};

const WEIGHT_TOLERANCE: f64 = 0.05;
const MAX_PRICE_AGE_DAYS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PriceBasis {
    pub date: String,
    pub source: String,
    pub currency: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValuationSnapshot {
    pub input: ValuationForm,
    pub basis: PriceBasis,
    pub result: Option<analytics::Valuation>,
}

impl ValuationSnapshot {
    fn calculation(&self) -> Result<analytics::Valuation, CalculationError> {
        let denomination = match self.input.unit {
            1 | 2 => "KRW",
            3 | 4 => "USD",
            _ => "",
        };
        if !denomination.is_empty()
            && !self.basis.currency.is_empty()
            && !denomination.eq_ignore_ascii_case(self.basis.currency.trim())
        {
            return Err(CalculationError::Range);
        }
        self.input.calculate()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenarioNotes {
    pub assumption: String,
    pub condition: String,
    pub risks: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScenarioResult {
    pub expected_pct: f64,
    pub loss_probability_pct: f64,
    pub worst_pct: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenarioSnapshot {
    pub input: ScenarioForm,
    pub basis: PriceBasis,
    pub notes: Vec<ScenarioNotes>,
    pub result: Option<ScenarioResult>,
}

impl ScenarioSnapshot {
    pub fn calculation(&self) -> Result<ScenarioResult, CalculationError> {
        let (expected, probability) = self.input.calculate()?;
        // The least favourable case matters even when its assigned probability is zero.
        let worst = self
            .input
            .rows
            .iter()
            .map(|row| (row.target + row.dividend) / self.input.current - 1.)
            .fold(f64::INFINITY, f64::min);
        let result = ScenarioResult {
            expected_pct: expected * 100.,
            loss_probability_pct: probability * 100.,
            worst_pct: worst * 100.,
        };
        if !result.worst_pct.is_finite() || !result.expected_pct.is_finite() {
            return Err(CalculationError::NonFinite);
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordedPosition {
    pub id: String,
    pub name: String,
    pub industry: String,
    pub weight: Option<f64>,
    pub review_id: Option<String>,
    pub review_date: Option<String>,
    pub decline: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RiskReview {
    pub holdings: Vec<RecordedPosition>,
    pub selected: RecordedPosition,
    pub captured_on: String,
    pub proposed: Option<f64>,
    pub current_cash: Option<f64>,
    pub confirmed_basis: bool,
    pub thesis_exposure: String,
    pub supply_chain: String,
    pub liquidity: String,
    pub cash_notes: String,
    pub result: Option<RiskResult>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RiskResult {
    pub recorded_weight: f64,
    pub current: Option<f64>,
    pub projected_cash: Option<f64>,
    pub sector_before: Option<f64>,
    pub sector_after: Option<f64>,
    pub largest_sector: Option<f64>,
    pub stress_loss: Option<f64>,
    pub stress_legs: usize,
    pub complete: bool,
}

fn percent(value: Option<f64>) -> Option<f64> {
    value.filter(|p| (0. ..=100.).contains(p))
}

impl RiskReview {
    fn projected_positions(&self) -> impl Iterator<Item = (&RecordedPosition, Option<f64>)> {
        self.holdings
            .iter()
            .filter(|p| p.id != self.selected.id)
            .map(|p| (p, percent(p.weight)))
            .chain(std::iter::once((&self.selected, percent(self.proposed))))
    }

    pub fn calculate(&self) -> RiskResult {
        let sum: f64 = self.holdings.iter().filter_map(|p| percent(p.weight)).sum();
        let current = percent(self.selected.weight);
        let proposed = percent(self.proposed);
        let cash = percent(self.current_cash);
        let projected_cash = cash
            .zip(current)
            .zip(proposed)
            .map(|((cash, old), target)| cash + old - target);
        let target_industry = self.selected.industry.trim();
        let (before, after) = if target_industry.is_empty() {
            (None, None)
        } else {
            let other: f64 = self
                .holdings
                .iter()
                .filter(|p| p.id != self.selected.id && p.industry.trim() == target_industry)
                .filter_map(|p| percent(p.weight))
                .sum();
            (current.map(|w| w + other), proposed.map(|w| w + other))
        };
        let mut sector_weights = std::collections::BTreeMap::new();
        let mut stress = 0.;
        let mut legs = 0;
        for (row, weight) in self.projected_positions() {
            let Some(weight) = weight else {
                continue;
            };
            if !row.industry.trim().is_empty() {
                *sector_weights
                    .entry(row.industry.trim().to_lowercase())
                    .or_insert(0.) += weight;
            }
            if let Some(fall) = percent(row.decline) {
                if weight > 0. {
                    stress += weight * fall / 100.;
                    legs += 1;
                }
            }
        }
        let complete = self.confirmed_basis
            && !self.selected.id.is_empty()
            && self
                .holdings
                .iter()
                .all(|p| percent(p.weight).is_some() && !p.industry.trim().is_empty())
            && after.is_some()
            && cash.is_some_and(|cash| (sum + cash - 100.).abs() <= WEIGHT_TOLERANCE)
            && projected_cash.is_some_and(|cash| (0. ..=100.).contains(&cash));
        RiskResult {
            recorded_weight: sum,
            current,
            projected_cash,
            sector_before: before,
            sector_after: after,
            largest_sector: sector_weights.into_values().reduce(f64::max),
            stress_loss: (legs > 0).then_some(stress),
            stress_legs: legs,
            complete,
        }
    }

    fn refresh(&mut self, a: &Atlas, stock: &str) {
        let Some(target) = a.stocks.iter().find(|s| s.id == stock && !s.deleted) else {
            return;
        };
        let mut rows = Vec::new();
        for held in a.stocks.iter().filter(|s| s.holding && !s.deleted) {
            let record = a.desk.weights.iter().find(|r| r.stock_id == held.id);
            let old = self.holdings.iter().find(|r| r.id == held.id);
            rows.push(RecordedPosition {
                id: held.id.clone(),
                name: held.name.clone(),
                industry: held.industry.clone(),
                weight: record.and_then(|r| percent(r.weight)),
                review_id: record.and_then(|r| r.review_id.clone()),
                review_date: record.and_then(|r| r.review_date.clone()),
                decline: old.and_then(|r| r.decline),
            });
        }
        let old_decline = (self.selected.id == stock)
            .then_some(self.selected.decline)
            .flatten();
        self.selected = rows
            .iter()
            .find(|r| r.id == stock)
            .cloned()
            .unwrap_or(RecordedPosition {
                id: target.id.clone(),
                name: target.name.clone(),
                industry: target.industry.clone(),
                weight: (!target.holding).then_some(0.),
                ..Default::default()
            });
        self.selected.decline = old_decline;
        self.result = None;
        self.holdings = rows;
        self.captured_on = Local::now().date_naive().to_string();
        self.confirmed_basis = false;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alternative {
    pub name: String,
    pub company: String,
    pub rationale: String,
    pub expected_pct: Option<f64>,
    pub years: Option<f64>,
    pub downside_pct: Option<f64>,
    pub confidence: String,
    pub impact: String,
    pub costs: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FinanceReview {
    pub valuation: Option<ValuationSnapshot>,
    pub scenario: Option<ScenarioSnapshot>,
    pub valuation_exempt: String,
    pub scenario_exempt: String,
    pub risk: RiskReview,
    pub alternatives: Vec<Alternative>,
    pub alternative_choice: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    min_return: Option<f64>,
    min_margin: Option<f64>,
    max_position: Option<f64>,
    max_industry: Option<f64>,
    max_loss: Option<f64>,
}

impl Limits {
    pub fn from_policy(policy: Option<&Policy>) -> Self {
        policy.map_or(Self::default(), |p| Self {
            min_return: p.min_return,
            min_margin: p.min_margin,
            max_position: p.max_position,
            max_industry: p.max_industry,
            max_loss: p.max_loss,
        })
    }
}

type Issue = (Gate, GateState, String);

fn diagnostic(gate: Gate, state: GateState, text: &str) -> Issue {
    (gate, state, text.into())
}

impl FinanceReview {
    /// Rebuild results once before an approval is serialized. Historic copies are read as stored.
    pub fn freeze(&mut self) {
        self.risk.result = Some(self.risk.calculate());
        if let Some(model) = &mut self.valuation {
            model.result = model.calculation().ok();
        }
        if let Some(model) = &mut self.scenario {
            model.result = model.calculation().ok();
        }
    }

    pub fn issues(&self, policy: Option<&Policy>) -> Vec<Issue> {
        self.issues_on(Limits::from_policy(policy), Local::now().date_naive())
    }

    fn issues_on(&self, limits: Limits, today: NaiveDate) -> Vec<Issue> {
        let mut issues = Vec::new();
        if let Some(model) = &self.valuation {
            match model.calculation() {
                Ok(result) => {
                    if limits
                        .min_return
                        .is_some_and(|min| result.annual_return * 100. < min)
                    {
                        issues.push(diagnostic(
                            Gate::Principles,
                            GateState::Unmet,
                            "PER 연환산 수익률이 요구 수익률 미만입니다.",
                        ));
                    }
                    if limits
                        .min_margin
                        .is_some_and(|min| result.margin * 100. < min)
                    {
                        issues.push(diagnostic(
                            Gate::Principles,
                            GateState::Unmet,
                            "PER 안전마진이 설정한 기준 미만입니다.",
                        ));
                    }
                }
                Err(error) => issues.push((
                    Gate::Valuation,
                    GateState::Unmet,
                    calculators::error_text(&error, false),
                )),
            }
        } else if self.valuation_exempt.trim().is_empty() {
            issues.push(diagnostic(
                Gate::Valuation,
                GateState::Unknown,
                "PER 평가 또는 다른 평가 방식의 근거를 기록하세요.",
            ));
        }
        if let Some(model) = &self.scenario {
            if let Err(error) = model.calculation() {
                issues.push((
                    Gate::Downside,
                    GateState::Unmet,
                    calculators::error_text(&error, false),
                ));
            }
        } else if self.scenario_exempt.trim().is_empty() {
            issues.push(diagnostic(
                Gate::Downside,
                GateState::Unknown,
                "투자 시나리오와 하락 경우를 확인하세요.",
            ));
        }
        let bases = self
            .valuation
            .iter()
            .map(|m| &m.basis)
            .chain(self.scenario.iter().map(|m| &m.basis));
        for basis in bases {
            let date = NaiveDate::parse_from_str(&basis.date, "%Y-%m-%d").ok();
            if basis.currency.trim().is_empty() || basis.source.trim().is_empty() || date.is_none()
            {
                issues.push(diagnostic(
                    Gate::Freshness,
                    GateState::Unknown,
                    "가격의 기준일·출처·통화를 확인하세요.",
                ));
            } else if date.is_some_and(|d| d > today || (today - d).num_days() > MAX_PRICE_AGE_DAYS)
            {
                issues.push(diagnostic(
                    Gate::Freshness,
                    GateState::Unmet,
                    "가격 기준일을 다시 확인하세요. 기준일이 미래이거나 30일 이전입니다.",
                ));
            }
        }
        if let (Some(value), Some(scenario)) = (&self.valuation, &self.scenario) {
            if value.basis.date != scenario.basis.date
                || !value
                    .basis
                    .currency
                    .trim()
                    .eq_ignore_ascii_case(scenario.basis.currency.trim())
                || (value.input.current - scenario.input.current).abs() > 0.0001
                || (value.input.years - scenario.input.years).abs() > 0.0001
            {
                issues.push(diagnostic(
                    Gate::Freshness,
                    GateState::Unmet,
                    "PER와 시나리오의 현재 가격·기준일·통화·목표 기간이 서로 다릅니다.",
                ));
            }
        }
        let risk = self.risk.calculate();
        if !risk.complete {
            issues.push(diagnostic(
                Gate::Portfolio,
                GateState::Unknown,
                "종목 비중·산업·현금의 기록이 불완전하거나 현재 기준이 확인되지 않았습니다.",
            ));
        }
        if risk.projected_cash.is_some_and(|cash| cash < 0.) {
            issues.push(diagnostic(
                Gate::Portfolio,
                GateState::Unmet,
                "예정 포지션을 만들 현금이 부족합니다.",
            ));
        }
        if limits
            .max_position
            .zip(percent(self.risk.proposed))
            .is_some_and(|(limit, proposed)| proposed > limit)
        {
            issues.push(diagnostic(
                Gate::Portfolio,
                GateState::Unmet,
                "종목 비중 한도 초과",
            ));
        }
        if limits
            .max_industry
            .zip(risk.largest_sector)
            .is_some_and(|(limit, weight)| weight > limit)
        {
            issues.push(diagnostic(
                Gate::Portfolio,
                GateState::Unmet,
                "산업 비중 한도 초과",
            ));
        }
        if let Some(max_loss) = limits.max_loss {
            let worst = self
                .scenario
                .as_ref()
                .and_then(|model| model.calculation().ok());
            let single = worst
                .zip(percent(self.risk.proposed))
                .map(|(r, w)| (-r.worst_pct * w / 100.).max(0.));
            if single.is_some_and(|loss| loss > max_loss)
                || risk.stress_loss.is_some_and(|loss| loss > max_loss)
            {
                issues.push(diagnostic(
                    Gate::Downside,
                    GateState::Unmet,
                    "가정한 하락으로 포트폴리오 허용 손실 기준을 초과합니다.",
                ));
            } else if !risk.complete
                || self
                    .risk
                    .projected_positions()
                    .any(|(p, w)| w.is_some_and(|w| w > 0.) && percent(p.decline).is_none())
            {
                issues.push(diagnostic(
                    Gate::Downside,
                    GateState::Unknown,
                    "동시 하락 검증에 필요한 종목별 하락 가정이나 비중이 부족합니다.",
                ));
            }
        }
        issues
    }
}

fn text(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    let response = ui.add(crate::theme::field(value).desired_width(ui.available_width().min(300.)));
    crate::ui_audit::mark_scrolled(ui, &response, label, "textbox");
}

fn optional_number(
    ui: &mut egui::Ui,
    title: &str,
    current: &mut Option<f64>,
    unit: &str,
    range: std::ops::RangeInclusive<f64>,
) {
    let key = ui.make_persistent_id(("decision-number", title));
    ui.horizontal_wrapped(|ui| {
        ui.label(title);
        let focused = ui.memory(|mem| mem.has_focus(key));
        let display = current.map_or_else(String::new, |v| v.to_string());
        let mut draft = if focused {
            ui.data(|data| data.get_temp::<String>(key))
                .unwrap_or(display)
        } else {
            display
        };
        let response = ui.add(
            crate::theme::field(&mut draft)
                .id(key)
                .desired_width(64.)
                .hint_text("미기록"),
        );
        crate::ui_audit::mark_scrolled(ui, &response, title, "textbox");
        ui.weak(unit);
        let parsed = draft
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| range.contains(v));
        if response.changed() {
            *current = parsed;
        }
        if !draft.trim().is_empty() && parsed.is_none() {
            ui.colored_label(ui.visuals().warn_fg_color, "범위 확인");
        }
        if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(key, draft));
        }
    });
}

fn button(ui: &mut egui::Ui, enabled: bool, label: &str) -> bool {
    let response = ui.add_enabled(enabled, egui::Button::new(label));
    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
    response.clicked()
}

fn basis_editor(ui: &mut egui::Ui, basis: &mut PriceBasis) {
    ui.collapsing("가격 기준", |ui| {
        text(ui, "기준일 (YYYY-MM-DD)", &mut basis.date);
        text(ui, "가격 출처", &mut basis.source);
        text(ui, "기준 통화", &mut basis.currency);
    });
    summary_line(ui, "입력 가격 기준", basis);
}

fn summary_line(ui: &mut egui::Ui, name: &str, basis: &PriceBasis) {
    let parts = [&basis.date, &basis.currency, &basis.source]
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .map(|p| p.trim())
        .collect::<Vec<_>>()
        .join(" · ");
    if !parts.is_empty() {
        ui.weak(format!("{name} · {parts}"));
    }
}

pub(crate) fn model_revision(value: &impl Serialize) -> String {
    use sha2::{Digest, Sha256};
    serde_json::to_vec(value).map_or_else(
        |_| String::new(),
        |data| format!("{:x}", Sha256::digest(data)),
    )
}

pub fn show_models(
    a: &Atlas,
    ui: &mut egui::Ui,
    stock_id: &str,
    finance: &mut FinanceReview,
    limits: Limits,
) {
    let currency = a
        .stocks
        .iter()
        .find(|s| s.id == stock_id && !s.deleted)
        .map(|s| s.currency.trim().to_ascii_uppercase())
        .unwrap_or_default();
    ui.label(crate::theme::headline("기업 가치 평가", 19.));
    let saved = a.prefs.layout.company_valuations.get(stock_id);
    let mut replacement = None;
    ui.horizontal_wrapped(|ui| {
        if button(ui, saved.is_some(), "기존 PER 평가 불러오기") {
            replacement = saved.cloned().map(|input| {
                let revision = model_revision(&input);
                (input, revision)
            });
        }
        if finance.valuation.is_none() && button(ui, true, "이 검토에서 새 PER 계산") {
            replacement = Some((ValuationForm::default(), String::new()));
        }
        if finance.valuation.is_some() && button(ui, true, "PER 연결 해제") {
            finance.valuation = None;
        }
    });
    if let Some((input, revision)) = replacement {
        finance.valuation_exempt.clear();
        finance.valuation = Some(ValuationSnapshot {
            input,
            basis: PriceBasis {
                currency: currency.clone(),
                revision,
                ..Default::default()
            },
            result: None,
        });
    }
    if let Some(model) = &mut finance.valuation {
        basis_editor(ui, &mut model.basis);
        ui.push_id("decision-valuation-input", |ui| {
            calculators::valuation_inputs(
                ui,
                &mut model.input,
                a.prefs.english,
                &model.basis.currency,
            );
            match model.calculation() {
                Ok(result) => {
                    calculators::valuation_result(
                        ui,
                        &model.input,
                        a.prefs.english,
                        &model.basis.currency,
                        0.,
                    );
                    ui.collapsing("목표 주가 민감도", |ui| {
                        calculators::valuation_sensitivity(
                            ui,
                            &model.input,
                            &result,
                            a.prefs.english,
                            a.prefs.layout.local_colors,
                        )
                    });
                }
                Err(error) => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        calculators::error_text(&error, false),
                    );
                }
            }
        });
    } else {
        text(
            ui,
            "PER 해당 없음 또는 다른 평가 방식과 근거",
            &mut finance.valuation_exempt,
        );
    }

    ui.separator();
    ui.label(crate::theme::headline("투자 시나리오", 19.));
    let saved = a.prefs.layout.company_scenarios.get(stock_id);
    let mut replacement = None;
    ui.horizontal_wrapped(|ui| {
        if button(ui, saved.is_some(), "기존 시나리오 불러오기") {
            replacement = saved.cloned().map(|input| {
                let revision = model_revision(&input);
                (input, revision)
            });
        }
        if finance.scenario.is_none() && button(ui, true, "이 검토에서 새 시나리오 작성")
        {
            replacement = Some((ScenarioForm::default(), String::new()));
        }
        if finance.scenario.is_some() && button(ui, true, "시나리오 연결 해제") {
            finance.scenario = None;
        }
    });
    if let Some((input, revision)) = replacement {
        finance.scenario_exempt.clear();
        finance.scenario = Some(ScenarioSnapshot {
            input,
            basis: PriceBasis {
                currency,
                revision,
                ..Default::default()
            },
            ..Default::default()
        });
    }
    if let Some(model) = &mut finance.scenario {
        scenario_editor(ui, model, a.prefs.layout.local_colors);
    } else {
        text(ui, "시나리오 해당 없음 사유", &mut finance.scenario_exempt);
    }
    finance.freeze();
    for (gate, _, reason) in finance.issues_on(limits, Local::now().date_naive()) {
        if matches!(gate, Gate::Valuation | Gate::Freshness | Gate::Principles) {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
        }
    }
}

fn scenario_editor(ui: &mut egui::Ui, model: &mut ScenarioSnapshot, local_colors: bool) {
    basis_editor(ui, &mut model.basis);
    egui::Grid::new("decision-scenario-basis").show(ui, |ui| {
        calculators::number(
            ui,
            "시나리오 현재 주가",
            &mut model.input.current,
            &model.basis.currency,
            2,
        );
        calculators::number(ui, "시나리오 목표 기간", &mut model.input.years, "년", 2);
    });
    ui.weak(
        "확률은 사용자가 입력한 가정입니다. 모든 가격은 위 통화와 같은 시점을 기준으로 합니다.",
    );
    let mut remove = None;
    let current = model.input.current;
    model
        .notes
        .resize_with(model.input.rows.len(), ScenarioNotes::default);
    egui::Grid::new("decision-scenario-comparison")
        .striped(true)
        .show(ui, |ui| {
            ui.strong("시나리오");
            ui.strong("확률 %");
            ui.strong("목표가");
            ui.strong("누적 배당");
            ui.strong("기간 수익률");
            ui.end_row();
            for (index, row) in model.input.rows.iter_mut().enumerate() {
                ui.add(
                    crate::theme::field(&mut row.name)
                        .id_salt(("scenario-name", index))
                        .desired_width(80.),
                );
                ui.add(
                    egui::DragValue::new(&mut row.probability)
                        .range(0. ..=100.)
                        .speed(0.1),
                );
                ui.add(egui::DragValue::new(&mut row.target).range(0. ..=f64::MAX));
                ui.add(egui::DragValue::new(&mut row.dividend).range(0. ..=f64::MAX));
                let value = ((row.target + row.dividend) / current - 1.) * 100.;
                ui.horizontal(|ui| {
                    if current > 0. && value.is_finite() {
                        ui.label(format!("{value:+.1}%"));
                    } else {
                        ui.weak("미확인");
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("검토의 시나리오 삭제")
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
                ui.end_row();
            }
        });
    if let Some(index) = remove {
        model.input.rows.remove(index);
        model.notes.remove(index);
    }
    if button(ui, model.input.rows.len() < 32, "＋ 사용자 시나리오") {
        model.input.rows.push(analytics::Scenario {
            name: "사용자 정의".into(),
            probability: 0.,
            target: 0.,
            dividend: 0.,
        });
        model.notes.push(ScenarioNotes::default());
    }
    for (index, (row, notes)) in model.input.rows.iter().zip(&mut model.notes).enumerate() {
        ui.push_id(index, |ui| {
            ui.collapsing(format!("{} · 가정 및 위험", row.name), |ui| {
                text(ui, "핵심 가정", &mut notes.assumption);
                text(ui, "성립 조건", &mut notes.condition);
                text(ui, "주요 위험", &mut notes.risks);
            });
        });
    }
    let sum: f64 = model.input.rows.iter().map(|r| r.probability).sum();
    ui.label(format!("확률 합계 {sum:.2}%"));
    match model.calculation() {
        Ok(summary) => {
            ui.strong(format!(
                "가중 기대수익률 {:+.2}% · 가정상 손실 확률 {:.2}%",
                summary.expected_pct, summary.loss_probability_pct
            ));
            ui.weak(format!("최저 시나리오 수익률 {:+.2}%", summary.worst_pct));
            calculators::scenario_return_chart(ui, &model.input, false, local_colors);
        }
        Err(error) => {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                calculators::error_text(&error, false),
            );
        }
    }
}

fn percent_label(value: Option<f64>) -> String {
    value.map_or_else(|| "미기록".into(), |v| format!("{v:.2}%"))
}

fn risk_summary(ui: &mut egui::Ui, review: &RiskReview, calculated: &RiskResult) {
    ui.label(format!(
        "종목 비중  {} → {}",
        percent_label(calculated.current),
        percent_label(review.proposed)
    ));
    ui.label(format!(
        "같은 산업의 기록 비중  {} → {}",
        percent_label(calculated.sector_before),
        percent_label(calculated.sector_after)
    ));
    ui.label(format!(
        "현금 비중  {} → {}",
        percent_label(review.current_cash),
        percent_label(calculated.projected_cash)
    ));
    ui.label(format!(
        "기록 종목 {}개 · 기록 비중 합계 {:.2}%",
        review.holdings.len(),
        calculated.recorded_weight
    ));
    if let Some(loss) = calculated.stress_loss {
        ui.strong(format!(
            "동시 하락 가정 {}개 · 적용 비중 기준 손실 {:.2}%p",
            calculated.stress_legs, loss
        ));
    }
    if !calculated.complete {
        ui.weak("비중 검증 미완료 · 보유 기록, 현금과 계산 기준을 확인하세요.");
    }
}

fn weight_chart(
    ui: &mut egui::Ui,
    before: Option<f64>,
    after: Option<f64>,
    limit: Option<f64>,
    colors: crate::theme::Palette,
) {
    if before.is_none() && after.is_none() {
        return;
    }
    let cap = limit;
    let width = ui.available_width().min(560.);
    let range = before
        .into_iter()
        .chain(after)
        .chain(cap)
        .fold(20.0_f64, f64::max)
        .mul_add(1.15, 0.)
        .min(100.) as f32;
    ui.scope(|ui| {
        ui.set_max_width(width);
        ui.label(match cap {
            Some(value) => format!("종목 비중 · 위험 한도 {value:.1}%"),
            None => "종목 비중".into(),
        });
        for (name, value, color) in [
            ("현재", before, colors.muted),
            (
                "예정",
                after,
                if after.zip(cap).is_some_and(|(value, limit)| value > limit) {
                    colors.negative
                } else {
                    colors.accent
                },
            ),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized([43., 18.], egui::Label::new(name));
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2((width - 122.).max(64.), 9.),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(rect, 4., colors.control);
                if let Some(v) = value {
                    let right = rect.left() + rect.width() * (v as f32 / range).clamp(0., 1.);
                    ui.painter().rect_filled(
                        egui::Rect::from_min_max(rect.min, egui::pos2(right, rect.bottom())),
                        4.,
                        color,
                    );
                }
                if let Some(v) = cap {
                    let x = rect.left() + rect.width() * (v as f32 / range).clamp(0., 1.);
                    ui.painter().vline(
                        x,
                        (rect.top() - 3.)..=(rect.bottom() + 3.),
                        egui::Stroke::new(2_f32, colors.negative),
                    );
                }
                ui.small(percent_label(value));
            });
        }
    });
}

pub fn show_risk(
    a: &Atlas,
    ui: &mut egui::Ui,
    stock_id: &str,
    finance: &mut FinanceReview,
    limits: Limits,
) {
    ui.weak("최근 단독 종목 리뷰의 기록 비중을 사용합니다. 실제 평가금액 비중과 비교하고, 미입력 비중과 현금을 구분하세요.");
    let risk = &mut finance.risk;
    if button(ui, !stock_id.is_empty(), "보유 기록 불러오기") {
        risk.refresh(a, stock_id);
    }
    if !risk.captured_on.is_empty() {
        ui.weak(format!("보유 기록을 불러온 날 {}", risk.captured_on));
        if !risk.selected.industry.is_empty() {
            ui.weak(format!("선택한 종목의 산업 · {}", risk.selected.industry));
        }
    }
    optional_number(ui, "예정 종목 비중", &mut risk.proposed, "%", 0. ..=100.);
    let portfolio = risk.calculate();
    let before = portfolio.current;
    let after = percent(risk.proposed);
    let limit = limits.max_position;
    if let Some((limit, proposed)) = limit
        .zip(after)
        .filter(|(limit, proposed)| proposed > limit)
    {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("종목 비중 한도 초과 · {:.1}%p", proposed - limit),
        );
    }
    weight_chart(
        ui,
        before,
        after,
        limit,
        crate::theme::palette(a.prefs.layout.theme),
    );
    optional_number(
        ui,
        "현재 현금 비중",
        &mut risk.current_cash,
        "%",
        0. ..=100.,
    );
    ui.weak("동일한 총자산을 기준으로, 선택 종목의 증감 금액을 현금에 반영한다고 가정합니다.");
    let mut issues = finance.issues_on(limits, Local::now().date_naive());
    issues.sort_by_key(|(_, state, _)| *state != GateState::Unmet);
    for (gate, state, reason) in issues {
        if matches!(gate, Gate::Portfolio | Gate::Downside) && reason != "종목 비중 한도 초과"
        {
            let color = if state == GateState::Unmet {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().warn_fg_color
            };
            ui.colored_label(color, reason);
        }
    }
    let risk = &mut finance.risk;
    let response = crate::theme::check(
        ui,
        &mut risk.confirmed_basis,
        "현재 비중의 합계 및 기준을 확인했습니다",
    );
    crate::ui_audit::mark_scrolled(
        ui,
        &response,
        "현재 비중의 합계 및 기준을 확인했습니다",
        "checkbox",
    );
    risk_summary(ui, risk, &risk.calculate());
    ui.collapsing("동시 하락과 보유 기록", |ui| {
        if !risk.selected.id.is_empty() {
            ui.strong(&risk.selected.name);
            optional_number(ui, "선택 종목의 하락률", &mut risk.selected.decline, "%", 0. ..=100.);
        }
        let mut shown = 0;
        for (index, position) in risk.holdings.iter_mut().enumerate() {
            if position.id == risk.selected.id {
                continue;
            }
            shown += 1;
            ui.push_id(index, |ui| {
                ui.weak(format!("{} · {} · {}", position.name, percent_label(position.weight), position.review_date.as_deref().unwrap_or("기준일 미기록")));
                optional_number(ui, "하락률", &mut position.decline, "%", 0. ..=100.);
            });
        }
        if shown > 0 {
            ui.weak("하락률을 입력한 종목만 합산합니다. 전체 보유 종목의 하락률을 기록하기 전까지 허용 손실 검토는 미완료입니다.");
        }
    });
    ui.collapsing("집중도 및 가용 자금 메모", |ui| {
        text(ui, "동일 가설 집중", &mut risk.thesis_exposure);
        text(ui, "고객·공급망 공통 위험", &mut risk.supply_chain);
        text(ui, "유동성", &mut risk.liquidity);
        text(ui, "투자 가능 자금과 현금 확인", &mut risk.cash_notes);
    });
    finance.risk.result = Some(finance.risk.calculate());
}

pub fn show_alternatives(
    a: &Atlas,
    ui: &mut egui::Ui,
    stock_id: &str,
    finance: &mut FinanceReview,
    _limits: Limits,
) {
    ui.label(crate::theme::headline("대안과 기회비용", 19.));
    ui.horizontal_wrapped(|ui| {
        for name in ["보유 비중 유지", "현금 유지", "다른 종목", "직접 입력"] {
            if button(ui, finance.alternatives.len() < 24, name) {
                finance.alternatives.push(Alternative {
                    name: name.into(),
                    ..Default::default()
                });
            }
        }
    });
    ui.weak(
        "기간이 다른 대안에는 연환산 수익률을 참고로 표시합니다. 자동으로 순위를 매기지 않습니다.",
    );
    let mut remove = None;
    for (index, alt) in finance.alternatives.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.collapsing(alt.name.clone(), |ui| {
                text(ui, "대안 제목", &mut alt.name);
                if !alt.company.is_empty() || alt.name == "다른 종목" {
                    let selected = a
                        .stocks
                        .iter()
                        .find(|s| s.id == alt.company)
                        .map_or("종목 선택", |s| s.name.as_str());
                    egui::ComboBox::from_id_salt("alternative-stock")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for stock in a.stocks.iter().filter(|s| !s.deleted && s.id != stock_id)
                            {
                                ui.selectable_value(
                                    &mut alt.company,
                                    stock.id.clone(),
                                    &stock.name,
                                );
                            }
                        });
                }
                optional_number(
                    ui,
                    "기간 기대수익률",
                    &mut alt.expected_pct,
                    "%",
                    -100. ..=100_000.,
                );
                optional_number(ui, "투자 기간", &mut alt.years, "년", 0. ..=100.);
                optional_number(ui, "하방 위험", &mut alt.downside_pct, "%", 0. ..=100.);
                if let Some((ret, years)) = alt.expected_pct.zip(alt.years).filter(|(_, y)| *y > 0.)
                {
                    let annual = ((1. + ret / 100.).powf(1. / years) - 1.) * 100.;
                    if annual.is_finite() {
                        ui.weak(format!("연환산 수익률 {annual:+.2}%"));
                    }
                }
                text(ui, "경쟁력과 가설 실현 가능성", &mut alt.rationale);
                text(ui, "근거의 충분성", &mut alt.confidence);
                text(ui, "포트폴리오 영향", &mut alt.impact);
                text(ui, "거래 비용과 세금", &mut alt.costs);
                if button(ui, true, "이 검토에서 대안 제거") {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        finance.alternatives.remove(index);
    }
    text(ui, "선택한 대안과 이유", &mut finance.alternative_choice);
}

pub fn show_summary(ui: &mut egui::Ui, finance: &FinanceReview, local_colors: bool) {
    if let Some(model) = &finance.valuation {
        summary_line(ui, "PER 가격 기준", &model.basis);
        if let Some(result) = &model.result {
            ui.label(format!(
                "PER 목표가 {:.2} {} · 총 기대수익률 {:+.2}% · 연환산 {:+.2}% · 안전마진 {:+.2}%",
                result.target_price,
                model.basis.currency,
                result.upside * 100.,
                result.annual_return * 100.,
                result.margin * 100.
            ));
        } else {
            ui.weak("PER 유효한 계산 결과 없음");
        }
    } else if !finance.valuation_exempt.trim().is_empty() {
        ui.label(format!("PER 해당 없음 · {}", finance.valuation_exempt));
    }
    if let Some(model) = &finance.scenario {
        summary_line(ui, "시나리오 가격 기준", &model.basis);
        if let Some(result) = &model.result {
            ui.label(format!(
                "가중 기대수익률 {:+.2}% · 가정상 손실 확률 {:.2}% · 최저 시나리오 {:+.2}%",
                result.expected_pct, result.loss_probability_pct, result.worst_pct
            ));
            calculators::scenario_return_chart(ui, &model.input, false, local_colors);
        } else {
            ui.weak("시나리오 유효한 계산 결과 없음");
        }
    } else if !finance.scenario_exempt.trim().is_empty() {
        ui.label(format!("시나리오 해당 없음 · {}", finance.scenario_exempt));
    }
    if let Some(calculated) = &finance.risk.result {
        risk_summary(ui, &finance.risk, calculated);
    } else {
        risk_summary(ui, &finance.risk, &finance.risk.calculate());
    }
    if !finance.alternative_choice.is_empty() {
        ui.label(format!("검토한 대안 · {}", finance.alternative_choice));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(id: &str, weight: Option<f64>, decline: Option<f64>) -> RecordedPosition {
        RecordedPosition {
            id: id.into(),
            name: id.into(),
            industry: "소재".into(),
            weight,
            decline,
            ..Default::default()
        }
    }

    #[test]
    fn portfolio_patches_selected_weight_and_simultaneous_stress_without_guessing_cash() {
        let review = RiskReview {
            holdings: vec![
                position("A", Some(25.), Some(40.)),
                position("B", Some(35.), Some(20.)),
            ],
            selected: position("A", Some(25.), Some(40.)),
            proposed: Some(40.),
            confirmed_basis: true,
            ..Default::default()
        };
        let unknown = review.calculate();
        assert!(unknown.projected_cash.is_none());
        assert!(!unknown.complete);
        let review = RiskReview {
            current_cash: Some(40.),
            ..review
        };
        let results = review.calculate();
        assert!(results.complete);
        assert_eq!(results.projected_cash, Some(25.));
        assert_eq!(results.sector_before, Some(60.));
        assert_eq!(results.sector_after, Some(75.));
        assert_eq!(results.stress_loss, Some(23.));
        assert_eq!(results.stress_legs, 2);
        let case = FinanceReview {
            risk: review,
            ..Default::default()
        };
        let issues = case.issues(Some(&Policy {
            max_position: Some(30.),
            max_industry: Some(70.),
            max_loss: Some(20.),
            ..Default::default()
        }));
        assert_eq!(
            issues
                .iter()
                .filter(|(_, state, _)| *state == GateState::Unmet)
                .count(),
            3
        );
    }

    #[test]
    fn scenario_rejects_incorrect_total_and_preserves_its_worst_valid_assumption() {
        let mut scenario = ScenarioSnapshot {
            input: ScenarioForm {
                current: 100.,
                years: 1.,
                rows: vec![
                    analytics::Scenario {
                        name: "기준".into(),
                        probability: 100.,
                        target: 115.,
                        dividend: 5.,
                    },
                    analytics::Scenario {
                        name: "비관".into(),
                        probability: 10.,
                        target: 20.,
                        dividend: 0.,
                    },
                ],
            },
            ..Default::default()
        };
        assert_eq!(scenario.calculation(), Err(CalculationError::Probability));
        scenario.input.rows[0].probability = 90.;
        let valid = scenario.calculation().unwrap();
        assert!((valid.expected_pct - 10.).abs() < 0.000001);
        assert_eq!(valid.loss_probability_pct, 10.);
        assert_eq!(valid.worst_pct, -80.);
    }

    #[test]
    fn frozen_results_survive_source_input_changes_and_mismatched_dates_flag_freshness() {
        let valuation = serde_json::from_value::<ValuationForm>(serde_json::json!({
            "profit":100,"multiple":20,"shares":10,"current":100,"years":1,"dividend":0,"dilution":0,"unit":0
        })).unwrap();
        let basis = PriceBasis {
            date: "2026-11-12".into(),
            source: "검증용 기록".into(),
            currency: "KRW".into(),
            ..Default::default()
        };
        let mut review = FinanceReview {
            valuation: Some(ValuationSnapshot {
                input: valuation,
                basis: basis.clone(),
                result: None,
            }),
            scenario: Some(ScenarioSnapshot {
                input: ScenarioForm {
                    current: 100.,
                    years: 1.,
                    rows: vec![analytics::Scenario {
                        name: "기준".into(),
                        probability: 100.,
                        target: 135.,
                        dividend: 0.,
                    }],
                },
                basis: PriceBasis {
                    date: "2026-11-13".into(),
                    ..basis
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        assert!(review
            .issues_on(Limits::default(), today)
            .iter()
            .any(|(gate, state, _)| *gate == Gate::Freshness && *state == GateState::Unmet));
        review.freeze();
        let frozen = review.clone();
        review.valuation.as_mut().unwrap().input.current = 70.;
        review.freeze();
        assert_eq!(frozen.valuation.as_ref().unwrap().input.current, 100.);
        assert_eq!(
            frozen
                .valuation
                .as_ref()
                .unwrap()
                .result
                .as_ref()
                .unwrap()
                .target_price,
            200.
        );
        assert_ne!(review.valuation, frozen.valuation);
    }
}

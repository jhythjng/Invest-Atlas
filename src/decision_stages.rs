//! Workbench inputs for the investment decision stages.
use crate::{
    app::Atlas,
    decision_engine::{DecisionCase, Stage},
    domain::Kind,
    theme, ui_audit,
};
use eframe::egui;

const BIAS: &[(&str, &str)] = &[
    ("bias_momentum", "급등락에 충동적으로 반응하고 있나요?"),
    (
        "bias_fomo",
        "기회를 놓칠지 모른다는 불안감이 판단에 영향을 주나요?",
    ),
    ("bias_loss", "손실을 인정하기 어려워 계속 보유하려 하나요?"),
    (
        "bias_justify",
        "기존 판단을 정당화하기 위해 결론을 정해 두었나요?",
    ),
    (
        "bias_confirmation",
        "투자 의견에 유리한 자료만 찾고 있지는 않나요?",
    ),
    (
        "bias_confidence",
        "최근 투자 성과로 위험을 과소평가하고 있나요?",
    ),
    (
        "bias_anchor",
        "매입 가격이나 과거 고점에 지나치게 매여 있나요?",
    ),
    (
        "bias_recency",
        "새로운 정보가 기존 판단과 충돌할 때 어떻게 검증하나요?",
    ),
];

const MACRO: &[(&str, &str)] = &[
    (
        "macro_rates",
        "금리·유동성·환율 변화에 노출된 경로는 무엇인가요?",
    ),
    (
        "macro_cycle",
        "경기와 인플레이션이 수요·비용·가치 평가에 미치는 영향은 무엇인가요?",
    ),
    (
        "macro_policy",
        "정책·금융시장·지정학 위험이 해당 산업에 미치는 영향은 무엇인가요?",
    ),
    (
        "macro_sensitivity",
        "어떤 환경 변화가 가설을 가장 크게 바꾸나요?",
    ),
];

const INDUSTRY: &[(&str, &str)] = &[
    (
        "industry_demand",
        "산업 성장과 실제 최종 수요를 어떤 자료로 확인했나요?",
    ),
    (
        "industry_supply",
        "공급 능력, 경쟁사 증설 시기와 실제 가동 가능성은 어떤가요?",
    ),
    (
        "industry_cycle",
        "재고, 가격 결정력, 시장점유율에서 사이클의 위치는 어디인가요?",
    ),
    (
        "industry_moat",
        "경쟁사 기술, 대체 기술, 진입장벽과 규제·공급망 위험은 무엇인가요?",
    ),
    (
        "industry_profit",
        "산업이 성장해도 회사의 마진이 하락할 조건은 무엇인가요?",
    ),
];

const COMPANY: &[(&str, &str)] = &[
    (
        "company_model",
        "사업 모델, 경쟁우위, 시장 지위와 고객 의존도는 어떤가요?",
    ),
    (
        "company_cash",
        "매출·영업이익률·현금흐름·투자자본 수익률의 변화는 어떤가요?",
    ),
    (
        "company_balance",
        "부채 만기, 자금 조달, 희석 및 회계 위험은 무엇인가요?",
    ),
    (
        "company_allocation",
        "경영진의 자본 배분과 주주 약속 이행을 무엇으로 검증했나요?",
    ),
    (
        "company_durability",
        "장기 성장이 지속되거나 멈출 조건은 무엇인가요?",
    ),
];

const THESIS: &[(&str, &str)] = &[
    ("thesis_claim", "왜 이 기업에 지금 투자하나요?"),
    (
        "thesis_consensus",
        "현재 시장 기대와 다른 자신의 관점은 무엇인가요?",
    ),
    (
        "thesis_catalyst",
        "어떤 실적·산업 변화와 촉매가 언제 확인돼야 하나요?",
    ),
    (
        "thesis_validation",
        "예상과 반대되는 데이터가 나오면 무엇을 확인하나요?",
    ),
    (
        "thesis_invalidation",
        "가설을 무효화할 조건과 재검토 일정은 무엇인가요?",
    ),
];

const RED_TEAM: &[(&str, &str)] = &[
    (
        "red_loss",
        "큰 손실이 난다면 가장 가능성이 높은 원인은 무엇인가요?",
    ),
    (
        "red_market",
        "시장의 부정적 전망이 맞다는 가장 강력한 근거는 무엇인가요?",
    ),
    (
        "red_competitor",
        "경쟁사가 더 빠르게 성장하는 경우 무엇이 달라지나요?",
    ),
    (
        "red_forecast",
        "실적 전망에 과도한 낙관이나 이중 계산이 들어갔나요?",
    ),
    (
        "red_price",
        "긍정적인 전망이 가격에 이미 반영됐을 가능성은 어떤가요?",
    ),
    ("red_invalidate", "어떤 데이터가 핵심 가설을 무효화하나요?"),
    ("red_oppose", "투자하지 않을 가장 강력한 이유는 무엇인가요?"),
];

fn memo(ui: &mut egui::Ui, id: &str, label: &str, value: &mut String, rows: usize) {
    ui.label(label);
    let response = ui.add(
        crate::theme::area(value)
            .id_salt(id)
            .desired_width(f32::INFINITY)
            .desired_rows(rows)
            .char_limit(24_000),
    );
    ui_audit::mark_scrolled(ui, &response, label, "textbox");
}

fn line(ui: &mut egui::Ui, id: &str, label: &str, value: &mut String) {
    ui.label(label);
    let response = ui.add(
        crate::theme::field(value)
            .id_salt(id)
            .desired_width(f32::INFINITY)
            .char_limit(2048),
    );
    ui_audit::mark_scrolled(ui, &response, label, "textbox");
}

fn questions(ui: &mut egui::Ui, case: &mut DecisionCase, stage: Stage, prompts: &[(&str, &str)]) {
    let primary = prompts
        .len()
        .min(if case.mode == crate::decision_engine::ReviewMode::Quick {
            3
        } else {
            4
        });
    let answers = &mut case.stage_mut(stage).answers;
    let (first, remainder) = prompts.split_at(primary);
    let mut fields = |ui: &mut egui::Ui, entries: &[(&str, &str)]| {
        for &(key, prompt) in entries {
            memo(
                ui,
                key,
                prompt,
                answers.entry(key.to_owned()).or_default(),
                2,
            );
            ui.add_space(5.);
        }
    };
    fields(ui, first);
    if !remainder.is_empty() {
        ui.collapsing("나머지 검토 질문", |ui| fields(ui, remainder));
    }
}

fn observations(ui: &mut egui::Ui, case: &mut DecisionCase, stage: Stage) {
    let review = case.stage_mut(stage);
    ui.collapsing("사실 · 가정 · 외부 분석", |ui| {
        memo(
            ui,
            "findings",
            "출처로 확인한 사실",
            &mut review.findings,
            3,
        );
        memo(
            ui,
            "hypotheses",
            "사용자의 가정과 해석",
            &mut review.assumptions,
            3,
        );
        memo(
            ui,
            "uncertain",
            "아직 확인하지 못한 정보",
            &mut review.unresolved,
            2,
        );
        memo(
            ui,
            "external",
            "AI 분석 초안 붙여넣기",
            &mut review.ai_opinion,
            4,
        );
        ui.weak("외부 분석은 검토 메모에 보관됩니다.");
    });
}

fn market_context(a: &Atlas, ui: &mut egui::Ui) {
    let outlook = &a.prefs.layout.market_outlook;
    ui.collapsing("나의 시장 평가", |ui| {
        if let Some(date) = outlook.updated_on {
            ui.weak(format!("기준일 {date} · 출처 나의 시장 평가"));
            if (chrono::Local::now().date_naive() - date).num_days() > 30 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "30일이 지나 재확인이 필요합니다.",
                );
            }
        }
        for (title, item) in [
            ("금리", &outlook.rates),
            ("유동성", &outlook.liquidity),
            ("정치", &outlook.politics),
            ("산업", &outlook.industry),
        ] {
            let level = item
                .score
                .map_or_else(|| "미평가".to_owned(), |v| format!("{v}/100"));
            ui.label(format!("{title} · {level}"));
            if !item.note.is_empty() {
                ui.weak(&item.note);
            }
        }
    });
}

const PROMPTS: [(&str, &str); 8] = [
    (
        "투자 가설 검증",
        "가설에 포함된 예측, 확인할 데이터, 검증 조건과 무효화 조건을 각각 정리해 주세요.",
    ),
    (
        "반대 의견 분석",
        "가설이 틀렸을 때의 가장 설득력 있는 설명과 이를 뒷받침할 자료를 제시해 주세요.",
    ),
    (
        "기업 경쟁력 검토",
        "경쟁우위의 근거를 확인하고 고객 집중, 자본 배분, 대체 가능성을 검토해 주세요.",
    ),
    (
        "산업 수급 분석",
        "최종 수요, 공급능력, 증설과 실제 가동, 재고, 가격을 분리해 수급을 검토해 주세요.",
    ),
    (
        "가치 평가 가정 검토",
        "주요 입력, 단위, 비교 기준과 이중 계산 가능성을 검토하고 민감도를 설명해 주세요.",
    ),
    (
        "주요 위험 탐색",
        "포트폴리오 집중도, 유동성, 비관적 손실과 회사·산업 위험의 상호작용을 점검해 주세요.",
    ),
    (
        "확증편향 검토",
        "자료 선택과 가정에 개입했을 수 있는 편향, 검증 가능한 반증 질문을 제시해 주세요.",
    ),
    (
        "독립적 판단 재평가",
        "찬반 근거, 대안, 알려진 위험과 미확인 사실을 분리하고 추가 조사 질문을 제시해 주세요.",
    ),
];

fn ai_prompt(ui: &mut egui::Ui, case: &DecisionCase, stage: Stage) {
    ui.collapsing("외부 AI 검토 프롬프트", |ui| {
        let key = ui.id().with(("decision-prompt", &case.id));
        let default = match stage {
            Stage::Bias => 6, Stage::Thesis => 0, Stage::Company => 2,
            Stage::Industry => 3, Stage::Valuation => 4, Stage::Portfolio => 5,
            Stage::RedTeam => 1, _ => 7,
        };
        let mut mode = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(default);
        egui::ComboBox::from_id_salt("prompt-topic")
            .selected_text(PROMPTS[mode].0)
            .show_ui(ui, |ui| {
                for (index, (label, _)) in PROMPTS.iter().enumerate() {
                    ui.selectable_value(&mut mode, index, *label);
                }
            });
        ui.data_mut(|data| data.insert_temp(key, mode));
        let include_id = key.with("include-draft");
        let mut include = ui.data(|data| data.get_temp::<bool>(include_id)).unwrap_or(false);
        if crate::theme::check(ui, &mut include, "이 단계의 사실과 가정을 복사에 포함").changed() {
            ui.data_mut(|data| data.insert_temp(include_id, include));
        }
        let sources_id = key.with("selected-sources");
        let mut sources = ui
            .data(|data| data.get_temp::<std::collections::BTreeSet<String>>(sources_id))
            .unwrap_or_default();
        let candidates = case.thesis.iter().map(|source| ("thesis", source))
            .chain(case.evidence.iter().map(|link| (link.id.as_str(), &link.reference)))
            .collect::<Vec<_>>();
        if !candidates.is_empty() {
            ui.collapsing("프롬프트에 포함할 자료", |ui| {
                for (id, source) in &candidates {
                    let mut selected = sources.contains(*id);
                    if crate::theme::check(ui, &mut selected, &source.title).changed() {
                        if selected {
                            sources.insert((*id).into());
                        } else {
                            sources.remove(*id);
                        }
                    }
                }
            });
            ui.data_mut(|data| data.insert_temp(sources_id, sources.clone()));
        }
        if ui.button("프롬프트 복사").clicked() {
            let mut text = format!(
                "# {}\n\n{}\n\n확인된 사실, 가정, 반대 근거, 미확인 사항과 출처를 Markdown 섹션으로 나눠 주세요. 출처는 날짜와 원문 링크를 남기고 추정치는 그 근거를 설명해 주세요. 정보가 부족하면 추가로 확인할 질문을 적어 주세요. 최종 투자 행동은 사용자가 결정합니다.\n",
                PROMPTS[mode].0, PROMPTS[mode].1,
            );
            if include {
                let review = case.stage_review(stage);
                text.push_str(&format!(
                    "\n## 검토 내용\n\n{}\n\n## 확인한 사실\n\n{}\n\n## 사용자의 가정\n\n{}\n\n## 미확인 정보\n\n{}\n",
                    case.title, review.findings, review.assumptions, review.unresolved,
                ));
                let prompts = match stage {
                    Stage::Bias => BIAS,
                    Stage::Macro => MACRO,
                    Stage::Industry => INDUSTRY,
                    Stage::Company => COMPANY,
                    Stage::Thesis => THESIS,
                    Stage::RedTeam => RED_TEAM,
                    _ => &[],
                };
                for (id, prompt) in prompts {
                    if let Some(answer) = review.answers.get(*id).filter(|value| !value.trim().is_empty()) {
                        text.push_str(&format!("\n### {prompt}\n\n{answer}\n"));
                    }
                }
            }
            for (_, source) in candidates.into_iter().filter(|(id, _)| sources.contains(*id)) {
                text.push_str(&format!(
                    "\n## 참고 자료 · {}\n\n{} · {}\n\n{}\n",
                    source.title, source.date, source.source, source.quote,
                ));
            }
            ui.ctx().copy_text(text);
        }
    });
}

const NEW_BUY: &[(&str, &str)] = &[
    (
        "new_opportunity",
        "새로운 투자 기회가 생긴 이유는 무엇인가요?",
    ),
    ("new_consensus", "시장 기대와 내 분석의 차이는 무엇인가요?"),
    (
        "new_value",
        "현재 가격과 가설의 실현 가능성이 매력적인 이유는 무엇인가요?",
    ),
    ("new_alternative", "대체 투자처보다 나은 근거는 무엇인가요?"),
];
const ADD_BUY: &[(&str, &str)] = &[
    (
        "add_evidence",
        "기존 가설을 강화하는 새로운 증거는 무엇인가요?",
    ),
    (
        "add_price",
        "주가가 떨어져서 추가 매수하려는 것은 아닌가요?",
    ),
    (
        "add_weight",
        "매수 후 종목 및 산업 집중도는 어떻게 변하나요?",
    ),
    ("add_return", "현재 가격에서도 기대수익률이 충분한가요?"),
];
const HOLD: &[(&str, &str)] = &[
    (
        "hold_thesis",
        "기존 가설과 현재 가격에서의 기대수익률은 유효한가요?",
    ),
    ("hold_risk", "새로 확인된 위험은 무엇인가요?"),
    (
        "hold_alternative",
        "세금과 거래비용까지 고려하면 대안보다 보유가 합리적인가요?",
    ),
];
const SELL: &[(&str, &str)] = &[
    ("sell_thesis", "가설이 약화되었거나 무효화되었나요?"),
    (
        "sell_value",
        "가치 평가, 대안, 집중도 중 판단이 바뀐 주요 이유는 무엇인가요?",
    ),
    (
        "sell_emotion",
        "최근 하락세나 감정적 불안에 반응하고 있지는 않나요?",
    ),
];
const OBSERVE: &[(&str, &str)] = &[
    (
        "observe_reason",
        "매매 없이 관찰하는 편이 나은 이유는 무엇인가요?",
    ),
    (
        "observe_trigger",
        "어떤 가격, 정보 또는 검토일에 다시 판단할 건가요?",
    ),
];

pub(crate) fn answer_template(a: &Atlas, ui: &mut egui::Ui, case: &mut DecisionCase) {
    use crate::{
        decision_engine::PlannedAction,
        decision_process::{Action, DecisionProcess},
    };
    let (action, suggested) = match case.planned {
        PlannedAction::NewBuy => (Action::Buy, NEW_BUY),
        PlannedAction::Add => (Action::Buy, ADD_BUY),
        PlannedAction::Hold => (Action::Hold, HOLD),
        PlannedAction::Trim | PlannedAction::Sell => (Action::Sell, SELL),
        PlannedAction::Watch => (Action::Hold, OBSERVE),
    };
    questions(ui, case, Stage::Decision, suggested);
    ui.collapsing("기존 사용자 정의 질문지", |ui| {
        let process = case.questionnaire.get_or_insert_with(|| {
            DecisionProcess::from_templates(&a.prefs.layout.decision_templates)
        });
        process.action = Some(action);
        let assessment = process.assessment_mut(action);
        let summary = assessment.summary(action);
        ui.label(format!(
            "평가한 질문 {} / {} · 받은 점수 {} / {}",
            summary.answered, summary.total, summary.earned, summary.assessed_possible
        ));
        for item in assessment.questions(action).to_vec() {
            ui.push_id(&item.id, |ui| {
                ui.label(format!("{} · 배점 {}", item.title, item.weight));
                if !item.prompt.trim().is_empty() {
                    ui.weak(&item.prompt);
                }
                let response = assessment.answer_mut(&item.id);
                optional_score(ui, "question-score", &mut response.score, "미평가");
                memo(ui, "question-note", "검토 메모", &mut response.note, 2);
                ui.add_space(6.);
            });
        }
    });
}

fn optional_score(ui: &mut egui::Ui, id: &str, score: &mut Option<u8>, empty: &str) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(score.map_or_else(|| empty.to_owned(), |v| v.to_string()))
        .show_ui(ui, |ui| {
            ui.selectable_value(score, None, empty);
            for value in 0..=5 {
                ui.selectable_value(score, Some(value), value.to_string());
            }
        });
}

pub(crate) fn evaluation(a: &mut Atlas, ui: &mut egui::Ui, case: &mut DecisionCase) {
    use crate::decision_engine::{Evaluation, StageStatus};
    if case.score.entries.iter().all(|entry| entry.score.is_none())
        && !a.prefs.layout.investment_evaluations.is_empty()
    {
        ui.menu_button("내 전략 평가표 불러오기", |ui| {
            for template in &a.prefs.layout.investment_evaluations {
                if ui.button(&template.strategy).clicked() {
                    case.score = template.clone();
                    ui.close_menu();
                }
            }
        });
    }
    if case.score.entries.is_empty() {
        if ui.button("예시 평가표 사용").clicked() {
            case.score = Evaluation::example();
        }
        return;
    }
    if ui
        .add_enabled(
            !case.score.strategy.trim().is_empty(),
            egui::Button::new("현재 가중치를 내 전략 평가표로 저장"),
        )
        .clicked()
    {
        let mut template = case.score.clone();
        for entry in &mut template.entries {
            entry.score = None;
            entry.status = StageStatus::Unreviewed;
        }
        let library = &mut a.prefs.layout.investment_evaluations;
        if let Some(existing) = library.iter_mut().find(|e| e.strategy == template.strategy) {
            *existing = template;
        } else {
            library.push(template);
        }
        a.persist();
    }
    let summary = case.score.summary();
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("평가 범위 {:.0}%", summary.coverage * 100.));
        if let Some(earned) = summary.earned {
            ui.strong(format!("평가 점수 {earned:.1} / 100"));
        }
    });
    line(
        ui,
        "evaluation-strategy",
        "평가표 이름",
        &mut case.score.strategy,
    );
    egui::Grid::new("decision-evaluation")
        .num_columns(4)
        .spacing([10., 5.])
        .show(ui, |ui| {
            for heading in ["평가 항목", "가중치", "상태", "점수"] {
                ui.strong(heading);
            }
            ui.end_row();
            for (index, criterion) in case.score.entries.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.add(
                        crate::theme::field(&mut criterion.name)
                            .desired_width(130.)
                            .char_limit(120),
                    );
                    ui.add(egui::DragValue::new(&mut criterion.weight).range(0..=100));
                    egui::ComboBox::from_id_salt("criterion-state")
                        .selected_text(criterion.status.label())
                        .show_ui(ui, |ui| {
                            for status in [
                                StageStatus::Unreviewed,
                                StageStatus::Done,
                                StageStatus::Research,
                                StageStatus::NotApplicable,
                            ] {
                                ui.selectable_value(&mut criterion.status, status, status.label());
                            }
                        });
                    ui.add_enabled_ui(criterion.status == StageStatus::Done, |ui| {
                        optional_score(ui, "criterion-score", &mut criterion.score, "미평가");
                    });
                });
                ui.end_row();
            }
        });
    ui.weak("평가 점수와 필수 위험 검증을 따로 확인하세요.");
}

#[derive(Clone, Default)]
struct Sources {
    query: String,
    rows: Vec<crate::decision_engine::SourceRef>,
    pending: bool,
    error: String,
    /// Set when results arrive, so the first one is brought into view once:
    /// on a short window they land below the edge.
    reveal: bool,
}

fn source_selector(a: &Atlas, ui: &mut egui::Ui, case: &mut DecisionCase, stage: Stage) {
    use crate::decision_engine::{Direction, SourceKind};
    let key = ui.id().with(("decision-source", &case.id, stage));
    let mut state = ui
        .data(|data| data.get_temp::<Sources>(key))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        let query = ui.add(
            crate::theme::field(&mut state.query)
                .hint_text("자료 제목 또는 검색어")
                .char_limit(120),
        );
        ui_audit::mark_scrolled(ui, &query, "연결 자료 검색어", "textbox");
        let button = ui.add_enabled(!state.pending, egui::Button::new("연결할 자료 찾기"));
        ui_audit::mark_scrolled(ui, &button, "연결할 자료 찾기", "button");
        if button.clicked() {
            let query = state.query.trim().to_owned();
            let stock = case.stock_id.clone();
            let ctx = ui.ctx().clone();
            state.pending = true;
            state.error.clear();
            state.rows.clear();
            crate::library::view::job(
                a,
                move |db| {
                    Ok(find_sources(db, stage, &stock, &query).map_err(|error| error.to_string()))
                },
                move |_, result| {
                    ctx.data_mut(|data| {
                        let found = data.get_temp_mut_or_default::<Sources>(key);
                        found.pending = false;
                        match result {
                            Ok(rows) => {
                                if rows.is_empty() {
                                    found.error = "일치하는 기존 기록이 없습니다.".to_owned();
                                }
                                found.reveal = !rows.is_empty();
                                found.rows = rows;
                            }
                            Err(error) => found.error = error,
                        }
                    });
                },
            );
        }
    });
    if state.pending {
        ui.spinner();
    }
    if !state.error.is_empty() {
        ui.weak(&state.error);
    }
    for row in &state.rows {
        let line = ui.horizontal_wrapped(|ui| {
            let already = if stage == Stage::Thesis {
                case.thesis
                    .as_ref()
                    .is_some_and(|source| source.id == row.id && source.version == row.version)
            } else {
                case.evidence
                    .iter()
                    .any(|link| link.reference.kind == row.kind && link.reference.id == row.id)
            };
            let button =
                ui.add_enabled(!already, egui::Button::new(format!("연결 · {}", row.title)));
            ui_audit::mark_scrolled(ui, &button, &format!("연결 · {}", row.title), "button");
            if button.clicked() {
                if stage == Stage::Thesis {
                    case.thesis = Some(row.clone());
                } else if case.evidence.len() < 100 {
                    let _ = case.link_source(
                        row.clone(),
                        if stage == Stage::RedTeam {
                            Direction::Opposing
                        } else {
                            Direction::Supporting
                        },
                    );
                }
            }
            ui.weak(&row.date);
            if row.kind == SourceKind::Thesis && stage != Stage::Thesis {
                ui.weak("투자 가설");
            }
        });
        if std::mem::take(&mut state.reveal) {
            line.response.scroll_to_me(None);
        }
    }
    ui.data_mut(|data| data.insert_temp(key, state));
}

fn find_sources(
    db: &crate::database::Database,
    stage: Stage,
    stock_id: &str,
    query: &str,
) -> anyhow::Result<Vec<crate::decision_engine::SourceRef>> {
    use crate::decision_engine::{source_reference, SourceKind};
    let associated = (!stock_id.is_empty() && query.is_empty()).then_some(stock_id);
    let kinds: &[(Kind, SourceKind)] = match stage {
        Stage::Macro => &[(Kind::Macro, SourceKind::Macro)],
        Stage::Industry => &[(Kind::Industry, SourceKind::Industry)],
        Stage::Company => &[(Kind::Review, SourceKind::Company)],
        Stage::Thesis => &[(Kind::Thesis, SourceKind::Thesis)],
        Stage::Retrospective => &[
            (Kind::Journal, SourceKind::Journal),
            (Kind::Review, SourceKind::Company),
        ],
        _ => &[
            (Kind::Note, SourceKind::Note),
            (Kind::Review, SourceKind::Company),
        ],
    };
    let mut sources = Vec::new();
    for &(kind, source_kind) in kinds {
        let stock = (!matches!(kind, Kind::Macro | Kind::Industry))
            .then_some(associated)
            .flatten();
        let records = db.list(Some(kind), stock, query, false, 0)?;
        for row in records.into_iter().take(8) {
            sources.push(source_reference(db, source_kind, &row.id)?);
        }
    }
    if matches!(stage, Stage::Evidence | Stage::RedTeam) {
        let conn = &db.conn;
        let mut reports = conn.prepare(
            "SELECT r.id FROM research_reports r WHERE r.deleted=0
               AND (?2='' OR EXISTS(SELECT 1 FROM research_companies c WHERE c.report=r.id AND c.stock=?2))
               AND (?1='' OR instr(lower(coalesce(json_extract(r.meta,'$.title'),'')||' '||coalesce(json_extract(r.meta,'$.institution'),'')),lower(?1))>0)
               ORDER BY r.updated DESC LIMIT 8"
        )?;
        for id in reports.query_map(
            rusqlite::params![query, associated.unwrap_or_default()],
            |row| row.get::<_, String>(0),
        )? {
            sources.push(source_reference(db, SourceKind::Research, &id?)?);
        }
        let company = if stock_id.is_empty() || !query.is_empty() {
            String::new()
        } else {
            db.stocks()?
                .into_iter()
                .find(|s| s.id == stock_id)
                .map(|s| s.name)
                .unwrap_or_default()
        };
        let daily = crate::intelligence::store::saved_sources(
            conn,
            &crate::intelligence::store::Filter {
                query: query.into(),
                company,
                ..Default::default()
            },
        )?;
        for row in daily.into_iter().take(5) {
            sources.push(source_reference(db, SourceKind::Daily, &row.batch)?);
        }
        if !query.is_empty() {
            let telegram = crate::telegram::store::listing(
                conn,
                &crate::telegram::store::ListKey {
                    query: query.into(),
                    ..Default::default()
                },
            )?;
            for row in telegram.rows.into_iter().take(5) {
                sources.push(source_reference(db, SourceKind::Telegram, &row.id)?);
            }
        }
    }
    Ok(sources)
}

fn evidence_rows(a: &mut Atlas, ui: &mut egui::Ui, case: &mut DecisionCase, stage: Stage) {
    use crate::decision_engine::{Direction, EvidenceKind, SourceKind};
    if case.evidence.is_empty() {
        ui.weak("아직 연결한 근거가 없습니다.");
    }
    let allowed = |kind| match stage {
        Stage::Macro => kind == SourceKind::Macro,
        Stage::Industry => kind == SourceKind::Industry,
        Stage::Company => kind == SourceKind::Company,
        Stage::Retrospective => matches!(kind, SourceKind::Journal | SourceKind::Company),
        _ => true,
    };
    let id = ui.id().with(("evidence-check", &case.id));
    let now = ui
        .data(|data| data.get_temp::<VersionChecks>(id))
        .unwrap_or_default();
    let mut remove = None;
    let mut seen = std::collections::BTreeSet::new();
    let directions = case
        .evidence
        .iter()
        .map(|link| link.direction)
        .collect::<Vec<_>>();
    let mut entries = |ui: &mut egui::Ui, direction: Option<Direction>| {
        for (link, initial_direction) in case.evidence.iter_mut().zip(&directions) {
            if !allowed(link.reference.kind)
                || direction.is_some_and(|dir| dir != *initial_direction)
            {
                continue;
            }
            let (title, is_duplicate) = evidence_row_title(&mut seen, &link.reference);
            egui::CollapsingHeader::new(title)
                .id_salt(&link.id)
                .default_open(link.reference.kind == SourceKind::External)
                .show(ui, |ui| {
                    if !link.reference.id.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            if ui.link("연결된 원본 열기").clicked() {
                                crate::decision_workspace::open_source(
                                    a,
                                    ui.ctx(),
                                    &link.reference,
                                );
                            }
                            if !link.reference.version.is_empty() {
                                ui.weak(format!("연결 시점의 버전 {}", link.reference.version));
                            }
                            if let Some((_, label)) =
                                now.rows.iter().find(|(key, _)| key == &link.id)
                            {
                                ui.weak(*label);
                            }
                        });
                        ui.weak(format!(
                            "작성일 {}",
                            if link.reference.date.is_empty() {
                                "미확인"
                            } else {
                                &link.reference.date
                            }
                        ));
                    } else {
                        line(ui, "source-title", "자료 제목", &mut link.reference.title);
                        line(
                            ui,
                            "source-date",
                            "작성일 (YYYY-MM-DD)",
                            &mut link.reference.date,
                        );
                    }
                    line(
                        ui,
                        "source-origin",
                        "원본 출처 또는 URL",
                        &mut link.reference.source,
                    );
                    line(
                        ui,
                        "source-asof",
                        "정보 기준일 (YYYY-MM-DD)",
                        &mut link.reference.as_of,
                    );
                    if is_duplicate {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "같은 원본 출처를 인용한 자료가 있습니다.",
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut link.direction, Direction::Supporting, "찬성");
                        let against =
                            ui.selectable_value(&mut link.direction, Direction::Opposing, "반대");
                        ui_audit::mark_scrolled(ui, &against, "반대 근거로 지정", "button");
                        crate::theme::check(ui, &mut link.confirmed, "출처와 내용 확인");
                    });
                    egui::ComboBox::from_id_salt("evidence-kind")
                        .selected_text(evidence_kind(link.kind))
                        .show_ui(ui, |ui| {
                            for kind in [
                                EvidenceKind::Filing,
                                EvidenceKind::CompanyRelease,
                                EvidenceKind::Statistics,
                                EvidenceKind::Analyst,
                                EvidenceKind::News,
                                EvidenceKind::Rumor,
                                EvidenceKind::Ai,
                                EvidenceKind::Other,
                            ] {
                                ui.selectable_value(&mut link.kind, kind, evidence_kind(kind));
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("신뢰도");
                        optional_score(ui, "evidence-confidence", &mut link.confidence, "미평가");
                        ui.label("중요도");
                        optional_score(ui, "evidence-significance", &mut link.importance, "미평가");
                    });
                    if let Some(thesis) = &case.thesis {
                        let mut related = link.thesis_id.as_ref() == Some(&thesis.id);
                        if crate::theme::check(
                            ui,
                            &mut related,
                            format!("가설 연결 · {}", thesis.title),
                        )
                        .changed()
                        {
                            link.thesis_id = related.then(|| thesis.id.clone());
                        }
                    }
                    memo(
                        ui,
                        "evidence-quote",
                        "연결한 원문 또는 인용 문장",
                        &mut link.reference.quote,
                        3,
                    );
                    memo(ui, "evidence-note", "판단에 미치는 영향", &mut link.note, 2);
                    ui.menu_button("더보기", |ui| {
                        if ui.button("× 근거 연결 해제").clicked() {
                            remove = Some(link.id.clone());
                            ui.close_menu();
                        }
                    });
                });
        }
    };

    if matches!(stage, Stage::Evidence | Stage::RedTeam) && ui.available_width() >= 780. {
        ui.columns(2, |columns| {
            columns[0].label(theme::headline("찬성 근거", 16.));
            entries(&mut columns[0], Some(Direction::Supporting));
            columns[1].label(theme::headline("반대 근거", 16.));
            entries(&mut columns[1], Some(Direction::Opposing));
        });
    } else {
        entries(ui, None);
    }
    if let Some(id) = remove {
        case.evidence.retain(|item| item.id != id);
    }
    ui.horizontal_wrapped(|ui| {
        let manual = ui.add_enabled(
            case.evidence.len() < 100 && matches!(stage, Stage::Evidence | Stage::RedTeam),
            egui::Button::new("수동 근거 추가"),
        );
        ui_audit::mark_scrolled(ui, &manual, "수동 근거 추가", "button");
        if manual.clicked() {
            case.evidence.insert(
                0,
                crate::decision_engine::Evidence {
                    id: crate::domain::id(),
                    reference: crate::decision_engine::SourceRef {
                        kind: SourceKind::External,
                        ..Default::default()
                    },
                    direction: if stage == Stage::RedTeam {
                        Direction::Opposing
                    } else {
                        Direction::Supporting
                    },
                    ..Default::default()
                },
            );
        }
        let check = ui.add_enabled(
            !now.pending && (!case.evidence.is_empty() || case.thesis.is_some()),
            egui::Button::new("원본 변경 확인"),
        );
        if check.clicked() {
            verify_links(a, ui, case, id);
        }
        if now.pending {
            ui.spinner();
        }
    });
    if let Some((_, label)) = now.rows.iter().find(|(key, _)| key == "thesis") {
        ui.weak(format!("연결된 투자 가설 · {label}"));
    }
    if !now.error.is_empty() {
        ui.colored_label(ui.visuals().warn_fg_color, &now.error);
    }
}

#[derive(Clone, Default)]
struct VersionChecks {
    pending: bool,
    error: String,
    rows: Vec<(String, &'static str)>,
}

fn verify_links(a: &Atlas, ui: &mut egui::Ui, case: &DecisionCase, id: egui::Id) {
    use crate::decision_engine::{reference_status, ReferenceStatus};
    let context = ui.ctx().clone();
    let mut links = case
        .evidence
        .iter()
        .filter(|item| !item.reference.id.is_empty())
        .map(|item| (item.id.clone(), item.reference.clone()))
        .collect::<Vec<_>>();
    if let Some(thesis) = &case.thesis {
        links.push(("thesis".into(), thesis.clone()));
    }
    ui.data_mut(|data| {
        data.insert_temp(
            id,
            VersionChecks {
                pending: true,
                ..Default::default()
            },
        )
    });
    crate::library::view::job(
        a,
        move |db| {
            let result = links
                .into_iter()
                .map(|(key, source)| {
                    let label = match reference_status(db, &source)? {
                        ReferenceStatus::Current => "연결 버전과 일치",
                        ReferenceStatus::Changed => "원본이 변경됨 · 연결한 인용 보존",
                        ReferenceStatus::Missing => "원본을 찾을 수 없음 · 연결한 인용 보존",
                    };
                    Ok((key, label))
                })
                .collect::<anyhow::Result<Vec<_>>>();
            Ok(match result {
                Ok(rows) => VersionChecks {
                    rows,
                    ..Default::default()
                },
                Err(error) => VersionChecks {
                    error: error.to_string(),
                    ..Default::default()
                },
            })
        },
        move |_, result| context.data_mut(|data| data.insert_temp(id, result)),
    );
}

fn evidence_row_title(
    seen: &mut std::collections::BTreeSet<String>,
    source: &crate::decision_engine::SourceRef,
) -> (String, bool) {
    let title = if source.title.trim().is_empty() {
        "제목 없는 근거"
    } else {
        source.title.trim()
    };
    let origin = source
        .source
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_lowercase();
    let duplicate = origin.contains("://") && !seen.insert(origin);
    (title.to_owned(), duplicate)
}

fn evidence_kind(kind: crate::decision_engine::EvidenceKind) -> &'static str {
    use crate::decision_engine::EvidenceKind::*;
    match kind {
        Filing => "공시",
        CompanyRelease => "기업 발표",
        Statistics => "산업·공공 통계",
        Analyst => "애널리스트 전망",
        News => "언론 보도",
        Rumor => "미확인 소문",
        Ai => "AI 추론",
        Other => "기타 자료",
    }
}

fn thesis_link(a: &mut Atlas, ui: &mut egui::Ui, case: &mut DecisionCase) {
    if let Some(source) = &case.thesis {
        let mut remove = false;
        ui.horizontal_wrapped(|ui| {
            let link = ui.link(&source.title);
            ui_audit::mark_scrolled(ui, &link, "연결한 투자 가설 열기", "button");
            if link.clicked() {
                crate::decision_workspace::open_source(a, ui.ctx(), source);
            }
            ui.weak(format!("{} · 버전 {}", source.date, source.version));
            ui.menu_button("더보기", |ui| {
                if ui.button("× 가설 연결 해제").clicked() {
                    remove = true;
                    ui.close_menu();
                }
            });
        });
        if !source.quote.is_empty() {
            ui.label(&source.quote);
        }
        if remove {
            case.thesis = None;
        }
    }
}

fn optional_number(ui: &mut egui::Ui, key: &str, label: &str, number: &mut Option<f64>, max: f64) {
    ui.push_id(key, |ui| {
        ui.horizontal_wrapped(|ui| {
            let mut present = number.is_some();
            if crate::theme::check(ui, &mut present, label).changed() {
                *number = present.then_some(0.);
            }
            if let Some(value) = number {
                ui.add(
                    egui::DragValue::new(value)
                        .range(0.0..=max)
                        .speed(0.25)
                        .max_decimals(6),
                );
            } else {
                ui.weak("미입력");
            }
        });
    });
}

fn execution(ui: &mut egui::Ui, case: &mut DecisionCase) {
    use crate::decision_engine::ExecutionRecord;
    let plan = &mut case.execution;
    ui.label(theme::headline("예정 계획", 17.));
    line(ui, "planned-size", "예정 투자 규모", &mut plan.planned_size);
    optional_number(
        ui,
        "target-weight",
        "목표 비중 %",
        &mut plan.target_weight,
        100.,
    );
    memo(ui, "plan", "분할 매수·매도와 투자 기간", &mut plan.plan, 2);
    memo(ui, "reevaluate", "재평가 조건", &mut plan.reevaluate, 2);
    line(
        ui,
        "review-date",
        "검토 예정일 (YYYY-MM-DD)",
        &mut plan.review_date,
    );
    if chrono::NaiveDate::parse_from_str(&plan.review_date, "%Y-%m-%d")
        .is_ok_and(|date| date.to_string() == plan.review_date)
    {
        if ui.button("이 날짜를 재검토 일정에 연결").clicked() {
            case.next_review.clone_from(&plan.review_date);
            case.status = crate::decision_engine::ReviewStatus::Scheduled;
        }
    } else if !plan.review_date.is_empty() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "검토일을 YYYY-MM-DD 형식으로 입력하세요.",
        );
    }
    ui.separator();
    ui.label(theme::headline("실제 체결 기록", 17.));
    let mut remove = None;
    for (index, entry) in plan.actual.iter_mut().enumerate() {
        egui::CollapsingHeader::new(format!("체결 {} · {}", index + 1, entry.date))
            .id_salt(("actual", index))
            .default_open(true)
            .show(ui, |ui| {
                line(
                    ui,
                    "actual-date",
                    "실제 체결일 (YYYY-MM-DD)",
                    &mut entry.date,
                );
                optional_number(ui, "actual-price", "체결 가격", &mut entry.price, 1.0e14);
                optional_number(
                    ui,
                    "actual-quantity",
                    "체결 수량",
                    &mut entry.quantity,
                    1.0e14,
                );
                memo(ui, "actual-note", "체결 메모", &mut entry.note, 2);
                ui.menu_button("더보기", |ui| {
                    if ui.button("× 체결 입력 삭제").clicked() {
                        remove = Some(index);
                        ui.close_menu();
                    }
                });
            });
    }
    if let Some(index) = remove {
        plan.actual.remove(index);
    }
    if ui
        .add_enabled(plan.actual.len() < 100, egui::Button::new("실제 체결 추가"))
        .clicked()
    {
        plan.actual.push(ExecutionRecord {
            date: chrono::Local::now().date_naive().to_string(),
            ..Default::default()
        });
    }
    ui.weak("이 계획과 체결 메모는 투자 검토에 보관됩니다.");
}

const ERROR_TYPES: &[&str] = &[
    "확증편향",
    "과도한 낙관",
    "경쟁사 분석 부족",
    "산업 공급 과소평가",
    "수요 과대평가",
    "실적 추정 오류",
    "밸류에이션 오류",
    "지나친 집중 투자",
    "시장 환경 변화",
    "투자 시점 오류",
    "실행 규율 위반",
    "예측 불가능했던 외부 사건",
];

fn outcome_name(outcome: crate::decision_engine::ReviewOutcome) -> &'static str {
    use crate::decision_engine::ReviewOutcome::*;
    match outcome {
        Unrated => "미평가",
        GoodGood => "좋은 판단 · 좋은 결과",
        GoodBad => "좋은 판단 · 나쁜 결과",
        BadGood => "나쁜 판단 · 좋은 결과",
        BadBad => "나쁜 판단 · 나쁜 결과",
    }
}

fn retrospective(
    ui: &mut egui::Ui,
    case: &mut DecisionCase,
    snapshots: &[crate::decision_engine::DecisionSnapshot],
    local_colors: bool,
) {
    use crate::decision_engine::ReviewOutcome;
    if snapshots.is_empty() {
        ui.weak("최종 판단을 저장하면 당시 기록을 기준으로 사후 검증을 작성할 수 있습니다.");
        return;
    }
    let draft = &mut case.post_draft;
    if !snapshots
        .iter()
        .any(|snapshot| snapshot.id == draft.snapshot_id)
    {
        draft.snapshot_id.clone_from(&snapshots[0].id);
    }
    let label = snapshots
        .iter()
        .find(|snapshot| snapshot.id == draft.snapshot_id)
        .map_or_else(
            || "선택".into(),
            |row| crate::domain::local_time(&row.approved_at),
        );
    egui::ComboBox::from_id_salt("outcome-snapshot")
        .selected_text(label)
        .show_ui(ui, |ui| {
            for row in snapshots {
                ui.selectable_value(
                    &mut draft.snapshot_id,
                    row.id.clone(),
                    crate::domain::local_time(&row.approved_at),
                );
            }
        });
    let snapshot = snapshots.iter().find(|row| row.id == draft.snapshot_id);
    let prior =
        |ui: &mut egui::Ui| {
            if let Some(snapshot) = snapshot {
                ui.collapsing("이 판단을 내릴 때 저장한 내용", |ui| {
                    ui.strong(snapshot.approval.action.label());
                    ui.label(&snapshot.approval.reason);
                    if let Some(thesis) = &snapshot.case.thesis {
                        ui.strong(format!("당시 가설 · {}", thesis.title));
                        ui.label(&thesis.quote);
                    }
                    if let Some(quote) = &snapshot.quote {
                        ui.weak(format!(
                            "당시 가격 {:.2} · {} · {}",
                            quote.price, quote.date, quote.source
                        ));
                    }
                    crate::decision_finance::show_summary(ui, &snapshot.case.finance, local_colors);
                    for item in snapshot.case.evidence.iter().filter(|item| {
                        item.direction == crate::decision_engine::Direction::Opposing
                    }) {
                        ui.strong(format!("당시 반대 근거 · {}", item.reference.title));
                        ui.label(&item.reference.quote);
                    }
                });
            }
        };
    let mut current = |ui: &mut egui::Ui| {
        memo(
            ui,
            "actual-results",
            "실제로 확인한 결과",
            &mut draft.actual_results,
            3,
        );
        ui.weak("당시 예상과 실제 실적·가격·수익률·기간·위험을 비교합니다.");
        memo(
            ui,
            "current-thesis",
            "현재 가설과 변경된 이유",
            &mut draft.actual_thesis,
            2,
        );
        memo(
            ui,
            "new-facts",
            "판단 이후 새로 확인한 정보",
            &mut draft.new_information,
            2,
        );
    };
    if ui.available_width() >= 780. {
        ui.columns(2, |columns| {
            columns[0].label(theme::headline("판단 당시", 16.));
            prior(&mut columns[0]);
            columns[1].label(theme::headline("현재 검증", 16.));
            current(&mut columns[1]);
        });
    } else {
        prior(ui);
        current(ui);
    }
    memo(
        ui,
        "process-notes",
        "당시 확인할 수 있었던 자료와 반대 근거의 실제 결과",
        &mut draft.process_notes,
        2,
    );
    memo(
        ui,
        "process-lesson",
        "다음 판단에 반영할 교훈",
        &mut draft.lesson,
        2,
    );
    egui::ComboBox::from_id_salt("outcome-rating")
        .selected_text(outcome_name(draft.outcome))
        .show_ui(ui, |ui| {
            for outcome in [
                ReviewOutcome::Unrated,
                ReviewOutcome::GoodGood,
                ReviewOutcome::GoodBad,
                ReviewOutcome::BadGood,
                ReviewOutcome::BadBad,
            ] {
                ui.selectable_value(&mut draft.outcome, outcome, outcome_name(outcome));
            }
        });
    ui.collapsing("판단 오류 분류", |ui| {
        ui.horizontal_wrapped(|ui| {
            for kind in ERROR_TYPES {
                let mut selected = draft.errors.iter().any(|value| value == kind);
                if crate::theme::check(ui, &mut selected, *kind).changed() {
                    if selected {
                        draft.errors.push((*kind).into());
                    } else {
                        draft.errors.retain(|value| value != kind);
                    }
                }
            }
        });
    });
    let save = ui.add_enabled(
        !draft.actual_results.trim().is_empty() && case.outcomes.len() < 100,
        theme::primary_button(ui, "사후 검증 추가"),
    );
    ui_audit::mark_scrolled(ui, &save, "사후 검증 추가", "button");
    if save.clicked() {
        draft.recorded = crate::domain::now();
        case.outcomes.push(std::mem::take(draft));
    }
    if !case.outcomes.is_empty() {
        ui.separator();
        ui.label(theme::headline("저장한 사후 검증", 17.));
    }
    for review in case.outcomes.iter().rev() {
        egui::CollapsingHeader::new(format!(
            "{} · {}",
            crate::domain::local_time(&review.recorded),
            outcome_name(review.outcome)
        ))
        .default_open(true)
        .show(ui, |ui| {
            for (label, value) in [
                ("확인한 결과", &review.actual_results),
                ("현재 가설", &review.actual_thesis),
                ("새로 확인한 정보", &review.new_information),
                ("판단 과정의 검토", &review.process_notes),
                ("교훈", &review.lesson),
            ] {
                if !value.trim().is_empty() {
                    ui.strong(label);
                    ui.label(value);
                }
            }
            if !review.errors.is_empty() {
                ui.weak(review.errors.join(" · "));
            }
        });
    }
    if case.outcomes.len() > 1 {
        ui.collapsing("이 검토에 기록된 유형별 횟수", |ui| {
            ui.weak(format!(
                "직접 작성한 사후 검증 {}건의 기록입니다.",
                case.outcomes.len()
            ));
            for kind in ERROR_TYPES {
                let count = case
                    .outcomes
                    .iter()
                    .filter(|review| review.errors.iter().any(|value| value == kind))
                    .count();
                if count > 0 {
                    ui.label(format!("{kind} · {count}회"));
                }
            }
        });
    }
}

pub(crate) fn stage_body(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    case: &mut DecisionCase,
    stage: Stage,
    snapshots: &[crate::decision_engine::DecisionSnapshot],
    policy: Option<&crate::decision_engine::Policy>,
) {
    use crate::decision_finance::{self, Limits};
    let limits = Limits::from_policy(policy);
    match stage {
        Stage::Bias => questions(ui, case, stage, BIAS),
        Stage::Macro => {
            market_context(a, ui);
            source_selector(a, ui, case, stage);
            evidence_rows(a, ui, case, stage);
            questions(ui, case, stage, MACRO);
        }
        Stage::Industry => {
            source_selector(a, ui, case, stage);
            evidence_rows(a, ui, case, stage);
            questions(ui, case, stage, INDUSTRY);
        }
        Stage::Company => {
            source_selector(a, ui, case, stage);
            evidence_rows(a, ui, case, stage);
            questions(ui, case, stage, COMPANY);
        }
        Stage::Thesis => {
            thesis_link(a, ui, case);
            source_selector(a, ui, case, stage);
            questions(ui, case, stage, THESIS);
        }
        Stage::Evidence | Stage::RedTeam => {
            source_selector(a, ui, case, stage);
            evidence_rows(a, ui, case, stage);
            if stage == Stage::RedTeam {
                questions(ui, case, stage, RED_TEAM);
            }
        }
        Stage::Valuation => {
            decision_finance::show_models(a, ui, &case.stock_id, &mut case.finance, limits)
        }
        Stage::Alternatives => {
            decision_finance::show_alternatives(a, ui, &case.stock_id, &mut case.finance, limits)
        }
        Stage::Portfolio => {
            decision_finance::show_risk(a, ui, &case.stock_id, &mut case.finance, limits)
        }
        Stage::Execution => execution(ui, case),
        Stage::Retrospective => {
            retrospective(ui, case, snapshots, a.prefs.layout.local_colors);
            ui.collapsing("투자 일기와 종목 리뷰 연결", |ui| {
                source_selector(a, ui, case, stage);
                evidence_rows(a, ui, case, stage);
            });
        }
        Stage::Start | Stage::Decision => return,
    }
    if !matches!(stage, Stage::Execution | Stage::Retrospective) {
        ui.add_space(8.);
        observations(ui, case, stage);
        ai_prompt(ui, case, stage);
    }
}

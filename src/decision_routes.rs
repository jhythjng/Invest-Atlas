//! Entrypoints from the research desk, company and settings.
use crate::{
    app::{Atlas, Page},
    decision_engine::{self, CaseSummary, Policy, PolicyVersion, ReviewStatus},
    decision_workspace as decisions,
    domain::{Kind, Stock},
    library::view::job,
    theme, ui_audit,
};
use eframe::egui;

#[derive(Default)]
pub(crate) struct CompanyCases {
    id: String,
    cases: Vec<CaseSummary>,
    error: Option<String>,
}

pub(crate) fn agenda(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut schedule = a
        .desk
        .research
        .decision_cases
        .iter()
        .filter(|case| {
            !case.next_review.is_empty()
                && !matches!(case.status, ReviewStatus::Reviewed | ReviewStatus::Closed)
        })
        .collect::<Vec<_>>();
    if schedule.is_empty() {
        return;
    }
    schedule.sort_by(|left, right| left.next_review.cmp(&right.next_review));
    let text = a.filter.query.trim();
    let upcoming = schedule
        .into_iter()
        .filter(|case| {
            text.is_empty()
                || case.next_review.contains(text)
                || case.title.to_lowercase().contains(&text.to_lowercase())
        })
        .take(8)
        .map(|case| {
            (
                case.next_review.clone(),
                case.title.clone(),
                case.id.clone(),
            )
        })
        .collect::<Vec<_>>();
    if upcoming.is_empty() {
        return;
    }
    ui.add_space(10.);
    ui.collapsing("투자 판단 재검토 일정", |ui| {
        for (date, title, id) in upcoming {
            let open = ui
                .horizontal_wrapped(|ui| {
                    ui.weak(date);
                    ui.link(title).clicked()
                })
                .inner;
            if open {
                decisions::focus(a, id);
            }
        }
    });
}

pub(crate) fn company(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) -> bool {
    if a.desk.company_decisions.id != stock.id {
        let id = stock.id.clone();
        a.desk.company_decisions = CompanyCases {
            id: id.clone(),
            ..Default::default()
        };
        job(
            a,
            move |db| {
                let cases = decision_engine::list(db, Some(&id)).map_err(|e| e.to_string());
                Ok((id, cases))
            },
            |a, (id, cases)| {
                let state = &mut a.desk.company_decisions;
                if state.id == id {
                    match cases {
                        Ok(rows) => state.cases = rows,
                        Err(error) => state.error = Some(error),
                    }
                }
            },
        );
    }
    let opened = ui
        .horizontal_wrapped(|ui| {
            // Names the row, as 판단 기록 names the one below it.
            ui.label(egui::RichText::new(a.t("투자 검토", "Investment reviews")).strong());
            let start = ui.add(theme::primary_button(ui, "새 투자 검토"));
            ui_audit::mark(ui, &start, "새 투자 검토", "button");
            if start.clicked() {
                decisions::start(a, Some(stock.id.clone()));
                return true;
            }
            if ui.button("의사결정 워크스페이스").clicked() {
                a.navigate(Page::Documents(Kind::Decision));
                return true;
            }
            false
        })
        .inner;
    if opened {
        return false;
    }
    if let Some(error) = &a.desk.company_decisions.error {
        ui.weak(error);
    }
    let cases = a
        .desk
        .company_decisions
        .cases
        .iter()
        .take(6)
        .map(|c| {
            (
                c.id.clone(),
                c.title.clone(),
                c.status,
                c.stage,
                c.updated.clone(),
            )
        })
        .collect::<Vec<_>>();
    for (id, title, status, stage, updated) in cases {
        let open = ui
            .horizontal_wrapped(|ui| {
                let button = ui.link(title);
                ui.weak(format!(
                    "{} · {} · {}",
                    status.label(),
                    stage.label(),
                    crate::domain::local_day(&updated)
                ));
                button.clicked()
            })
            .inner;
        if open {
            decisions::focus(a, id);
            return false;
        }
    }
    if !a.desk.company_decisions.cases.is_empty() {
        ui.separator();
    }
    true
}

pub(crate) fn changed(a: &mut Atlas) {
    a.desk.company_decisions = CompanyCases::default();
    if a.prefs.page == Page::Dashboard {
        a.refresh();
    }
}

#[derive(Default)]
pub(crate) struct PolicyEditor {
    loading: bool,
    loaded: bool,
    saving: bool,
    history: Vec<PolicyVersion>,
    draft: Policy,
    checks: String,
    error: Option<String>,
}

fn policy_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(
        crate::theme::area(value)
            .desired_rows(2)
            .desired_width(ui.available_width().min(540.)),
    );
}

fn percent(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<f64>,
    range: std::ops::RangeInclusive<f64>,
) {
    ui.horizontal_wrapped(|ui| {
        let mut enabled = value.is_some();
        if crate::theme::check(ui, &mut enabled, label).changed() {
            *value = enabled.then_some(0.);
        }
        if let Some(value) = value {
            ui.add(
                egui::DragValue::new(value)
                    .speed(0.1)
                    .range(range)
                    .suffix("%"),
            );
        }
    });
}

pub(crate) fn investment_policy(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.collapsing("개인 투자 원칙과 위험 기준", |ui| {
        if !a.desk.investment_policy.loaded && !a.desk.investment_policy.loading {
            a.desk.investment_policy.loading = true;
            job(
                a,
                |db| Ok(decision_engine::policies(db).map_err(|e| e.to_string())),
                |a, outcome| {
                    let editor = &mut a.desk.investment_policy;
                    editor.loading = false;
                    editor.loaded = true;
                    match outcome {
                        Ok(mut history) => {
                            history.sort_by_key(|v| std::cmp::Reverse(v.version));
                            editor.draft = history
                                .first()
                                .map(|v| v.policy.clone())
                                .unwrap_or_default();
                            editor.checks = editor.draft.required.join("\n");
                            editor.history = history;
                        }
                        Err(error) => editor.error = Some(error),
                    }
                },
            );
        }
        let editor = &mut a.desk.investment_policy;
        if editor.loading {
            ui.spinner();
            return;
        }
        ui.weak(
            editor
                .history
                .first()
                .map(|v| {
                    format!(
                        "현재 버전 {} · {}",
                        v.version,
                        crate::domain::local_time(&v.saved)
                    )
                })
                .unwrap_or_else(|| "저장된 원칙이 없습니다".into()),
        );
        let save = ui
            .add_enabled_ui(!editor.saving, |ui| {
                let policy = &mut editor.draft;
                ui.horizontal_wrapped(|ui| {
                    ui.label("원칙 이름");
                    ui.add(crate::theme::field(&mut policy.name));
                    ui.label("목표 투자 기간");
                    ui.add(crate::theme::field(&mut policy.horizon));
                });
                percent(
                    ui,
                    "최소 요구 수익률",
                    &mut policy.min_return,
                    -100. ..=1000.,
                );
                percent(ui, "최소 안전마진", &mut policy.min_margin, 0. ..=100.);
                percent(ui, "최대 종목 비중", &mut policy.max_position, 0. ..=100.);
                percent(ui, "최대 산업 비중", &mut policy.max_industry, 0. ..=100.);
                percent(ui, "최대 가정 손실", &mut policy.max_loss, 0. ..=100.);
                egui::CollapsingHeader::new("매매·현금·재검토 규칙").show(ui, |ui| {
                    policy_field(ui, "현금 보유 원칙", &mut policy.cash);
                    policy_field(ui, "추가 매수 조건", &mut policy.add);
                    policy_field(ui, "매도 및 비중 축소 조건", &mut policy.reduce);
                    policy_field(ui, "가설 재검토 조건", &mut policy.review);
                    policy_field(ui, "충동적 매매 방지 규칙", &mut policy.guard);
                });
                policy_field(ui, "사용자 필수 확인 조건 · 한 줄씩", &mut editor.checks);
                let save = ui.add(theme::primary_button(ui, "원칙 새 버전 저장"));
                ui_audit::mark_scrolled(ui, &save, "원칙 새 버전 저장", "button");
                save.clicked()
            })
            .inner;
        if let Some(error) = &editor.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.collapsing("원칙 변경 이력", |ui| {
            if editor.history.is_empty() {
                ui.weak("저장한 버전이 없습니다.");
            }
            for entry in &editor.history {
                egui::CollapsingHeader::new(format!(
                    "v{} · {} · {}",
                    entry.version,
                    entry.policy.name,
                    crate::domain::local_time(&entry.saved)
                ))
                .id_salt(entry.version)
                .show(ui, |ui| {
                    let p = &entry.policy;
                    for (label, value) in [
                        ("기간", &p.horizon),
                        ("현금", &p.cash),
                        ("추가 매수", &p.add),
                        ("축소", &p.reduce),
                        ("재검토", &p.review),
                        ("충동 방지", &p.guard),
                    ] {
                        if !value.is_empty() {
                            ui.label(format!("{label} · {value}"));
                        }
                    }
                    for (label, value) in [
                        ("최소 수익률", p.min_return),
                        ("최소 안전마진", p.min_margin),
                        ("최대 종목", p.max_position),
                        ("최대 산업", p.max_industry),
                        ("최대 가정 손실", p.max_loss),
                    ] {
                        if let Some(value) = value {
                            ui.label(format!("{label} · {value:.1}%"));
                        }
                    }
                    for check in &p.required {
                        ui.label(check);
                    }
                });
            }
        });
        if save {
            let mut draft = editor.draft.clone();
            draft.required = editor
                .checks
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            editor.saving = true;
            editor.error = None;
            job(
                a,
                move |db| Ok(decision_engine::save_policy(db, draft).map_err(|e| e.to_string())),
                |a, outcome| {
                    let editor = &mut a.desk.investment_policy;
                    editor.saving = false;
                    match outcome {
                        Ok(version) => {
                            editor.draft = version.policy.clone();
                            editor.checks = editor.draft.required.join("\n");
                            if editor
                                .history
                                .first()
                                .is_none_or(|v| v.version != version.version)
                            {
                                editor.history.insert(0, version);
                            }
                            decisions::policy_changed(a);
                        }
                        Err(error) => editor.error = Some(error),
                    }
                },
            );
        }
    });
}

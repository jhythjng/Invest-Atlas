//! A compact view of the user's evidence, current checks and recorded judgment.
use super::button;
use crate::domain::local_time;
use crate::{
    decision_diagram::{issue_color, status},
    decision_engine::{
        DecisionCase, DecisionSnapshot, Direction, FinalAction, GateIssue, GateState,
        PlannedAction, ReviewMode, ReviewStatus, Stage, StageStatus,
    },
    theme::{self, Palette},
};
use eframe::egui;

pub(super) fn is_finalized(status: ReviewStatus) -> bool {
    matches!(
        status,
        ReviewStatus::Decided
            | ReviewStatus::Scheduled
            | ReviewStatus::Deferred
            | ReviewStatus::Reviewed
            | ReviewStatus::Closed
    )
}

pub(super) fn invalidation(case: &DecisionCase) -> Option<&str> {
    case.stages
        .get(&Stage::Thesis)
        .and_then(|review| review.answers.get("thesis_invalidation"))
        .map(|answer| answer.trim())
        .filter(|answer| !answer.is_empty())
}

struct Check<'a> {
    target: Stage,
    action: &'static str,
    detail: &'a str,
    risk: bool,
}

fn next_check<'a>(case: &'a DecisionCase, issues: &'a [GateIssue]) -> Option<Check<'a>> {
    let quick_start = case.mode == ReviewMode::Quick
        && case.stage == Stage::Start
        && matches!(
            status(case, Stage::Start),
            StageStatus::Unreviewed | StageStatus::Active
        );
    let needs_identity = case.title.trim().is_empty() || case.stock_id.trim().is_empty();
    let linked_quick_start = quick_start && !case.evidence.is_empty();
    if needs_identity && !linked_quick_start {
        return Some(Check {
            target: Stage::Start,
            action: "검토 대상 정하기",
            detail: "종목과 검토 제목을 기록하세요.",
            risk: false,
        });
    }

    let action = if case.stage == Stage::Decision {
        case.approval_draft.action
    } else {
        match case.planned {
            PlannedAction::NewBuy => FinalAction::NewBuy,
            PlannedAction::Add => FinalAction::Add,
            PlannedAction::Hold => FinalAction::Hold,
            PlannedAction::Trim => FinalAction::Trim,
            PlannedAction::Sell => FinalAction::Sell,
            PlannedAction::Watch => FinalAction::Defer,
        }
    };
    let failed = |issue: &&GateIssue| {
        issue.state == GateState::Unmet && case.requires_exception(issue.gate, action)
    };
    if let Some(issue) = issues
        .iter()
        .filter(failed)
        .find(|issue| issue.target() == case.stage)
        .or_else(|| issues.iter().find(failed))
    {
        return Some(Check {
            target: issue.target(),
            action: "중요 위험 확인",
            detail: &issue.reason,
            risk: true,
        });
    }
    if let Some((stage, review)) = case.ordered_stages().into_iter().find_map(|stage| {
        case.stages
            .get(&stage)
            .filter(|review| review.status == StageStatus::Research)
            .map(|review| (stage, review))
    }) {
        return Some(Check {
            target: stage,
            action: "추가 조사 확인",
            detail: if !review.reason.trim().is_empty() {
                &review.reason
            } else if !review.unresolved.trim().is_empty() {
                &review.unresolved
            } else {
                stage.label()
            },
            risk: false,
        });
    }
    if quick_start {
        return Some(if case.evidence.is_empty() {
            Check {
                target: Stage::Thesis,
                action: "가설 정리하기",
                detail: "왜 투자할지, 어떤 사실이 판단을 바꿀지 기록하세요.",
                risk: false,
            }
        } else {
            Check {
                target: Stage::Evidence,
                action: "연결한 근거 검토",
                detail: "원문을 확인하고 찬성·반대 근거를 정리하세요.",
                risk: false,
            }
        });
    }
    None
}

pub(super) fn show(
    ui: &mut egui::Ui,
    case: &mut DecisionCase,
    issues: &[GateIssue],
    snapshot: Option<&DecisionSnapshot>,
    colors: Palette,
) {
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if is_finalized(case.status) {
                if let Some(snapshot) = snapshot {
                    recorded(ui, case, snapshot);
                } else {
                    ui.weak("저장된 최종 판단이 없습니다.");
                }
                return;
            }
            if let Some(check) = next_check(case, issues) {
                let target = check.target;
                let mut clicked = false;
                ui.horizontal(|ui| {
                    if case.stage == target {
                        ui.strong(check.action);
                    } else {
                        clicked = button(ui, check.action)
                            .on_hover_text(target.label())
                            .clicked();
                    }
                    let color = if check.risk {
                        issue_color(ui, colors, GateState::Unmet)
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    line(
                        ui,
                        egui::RichText::new(check.detail).color(color),
                        check.detail,
                    );
                });
                if clicked {
                    case.stage = target;
                }
            }
            let supporting = case
                .evidence
                .iter()
                .filter(|e| e.direction == Direction::Supporting)
                .count();
            let opposing = case.evidence.len() - supporting;
            let unconfirmed = case.evidence.iter().filter(|e| !e.confirmed).count();
            ui.horizontal_wrapped(|ui| {
                let thesis = case
                    .thesis
                    .as_ref()
                    .map_or("가설", |source| source.title.as_str());
                let thesis_hint = invalidation(case)
                    .map(|condition| format!("{thesis}\n무효화 조건 · {condition}"));
                if button(ui, "투자 가설")
                    .on_hover_text(thesis_hint.as_deref().unwrap_or(thesis))
                    .clicked()
                {
                    case.stage = Stage::Thesis;
                }
                let evidence =
                    format!("찬성 근거 {supporting} · 반대 {opposing} · 확인 대기 {unconfirmed}");
                if button(ui, &evidence)
                    .on_hover_text("찬반 근거 열기")
                    .clicked()
                {
                    case.stage = Stage::Evidence;
                }
                if let Some(condition) = invalidation(case) {
                    line(
                        ui,
                        egui::RichText::new(format!("무효화 조건 · {condition}")).weak(),
                        condition,
                    );
                }
            });
        });
}

fn recorded(ui: &mut egui::Ui, case: &mut DecisionCase, snapshot: &DecisionSnapshot) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!(
            "저장된 판단 · {}",
            snapshot.approval.action.label()
        ));
        ui.weak(local_time(&snapshot.approved_at));
        if !snapshot.approval.next_review.trim().is_empty() {
            ui.label(format!("재검토 {}", snapshot.approval.next_review));
        }
        if case.stage != Stage::Decision && button(ui, "판단 기록 열기").clicked() {
            case.stage = Stage::Decision;
        }
    });
    let reason = snapshot.approval.reason.trim();
    if !reason.is_empty() {
        line(ui, egui::RichText::new(reason), reason);
    }
}

fn line(ui: &mut egui::Ui, text: egui::RichText, detail: &str) {
    ui.add(egui::Label::new(text).truncate())
        .on_hover_text(detail);
}

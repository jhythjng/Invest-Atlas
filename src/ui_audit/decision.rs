//! Drives the new workflow through rendered controls and checks committed SQLite state.
use super::{
    fixtures::Fixtures,
    plan::{step, Action, Step, View},
};
use crate::{
    app::{Atlas, Page},
    database::Database,
    decision_engine::{
        self, Direction, FinalAction, PlannedAction, ReviewStatus, SourceKind, Stage, StageStatus,
    },
    domain::Kind,
};
use anyhow::{ensure, Context, Result};
use eframe::egui::{Key, Modifiers};

const CASE_TITLE: &str = "합성 투자 검토 · 수급 반증";
const BIAS_RESPONSE: &str = "당일 주가 움직임을 근거로 사용하지 않고 다음 분기 재고를 확인한다.";
const DEFER_REASON: &str = "재고 발표 이전에는 포트폴리오 비중을 늘리지 않는다.";
const REVIEW_DATE: &str = "2030-01-15";
const COUNTER_TITLE: &str = "재고 증가 반대 근거";
const OUTCOME: &str = "분기 자료에서 신규 주문 증가가 재고 감소로 이어지지 않았다.";
const AUDIT_DECISION: Page = Page::Documents(Kind::Decision);

#[derive(Clone, Copy)]
pub(super) enum Verify {
    Created,
    Bias,
    Planned,
    Link(SourceKind),
    Counter,
    Research,
    StageStatus(Stage, StageStatus),
    Review,
    ReadingThesis,
    Stage(Stage),
    Valuation,
    Scenario,
    Portfolio,
    Limit,
    Deferred,
    FinalDraft(FinalAction),
    /// The newest 개선 메모 hides this value in its text and picture.
    Note(&'static str),
}

impl Verify {
    pub fn description(self) -> &'static str {
        match self {
            Self::Created => "SQLite에서 새 케이스의 제목과 종목 참조 확인",
            Self::Planned => "예정 행동이 종목과 함께 저장됐는지 확인",
            Self::Link(_) => "연결한 실제 자료의 ID와 버전을 SQLite에서 확인",
            Self::Counter => "반대 방향으로 저장된 근거와 미확인 상태 확인",
            Self::Research => "조건 분기에서 전체 추가 조사 상태와 근거 단계 이동 확인",
            Self::Review => "승인 ID와 연결된 사후 검증 결과 확인",
            Self::ReadingThesis => "연결된 동일 가설이 집중 읽기 모드에 열렸는지 확인",
            Self::Limit => "사용자 원칙의 20% 한도 및 계획 비중 35%의 위반 확인",
            Self::Bias => "SQLite에 자동 저장된 편향 답변 확인",
            Self::StageStatus(_, _) => "SQLite에서 선택한 단계 상태 확인",
            Self::Stage(_) => "SQLite에서 선택된 검토 단계 확인",
            Self::Valuation => "SQLite에서 가치 평가의 실제 계산 결과 확인",
            Self::Scenario => "SQLite에서 시나리오 확률과 결과 확인",
            Self::Portfolio => "기록 비중과 포트폴리오 데이터 부족 처리 확인",
            Self::Deferred => "SQLite에서 보류 판단과 승인 스냅샷 확인",
            Self::FinalDraft(_) => "선택한 최종 행동이 실제 초안에 저장되었는지 확인",
            Self::Note(_) => "개선 메모 파일에 비밀값이 없고 사진의 비밀 입력칸이 검은지 확인",
        }
    }
}

fn verified(id: &'static str, action: Action, expected: &'static str, check: Verify) -> Step {
    let mut result = step(id, action, expected);
    result.verify = Some(check);
    result
}

pub(super) fn plans() -> Vec<(&'static str, Vec<Step>)> {
    use Action::{Chord, Click, Open, Paste, Replace, Restart, ScrollTo};

    vec![(
        "engine-workflow",
        vec![
            step("company", Open(View::Company(8)), "새 투자 검토"),
            step("start", Click("새 투자 검토"), "판단 나침반"),
            step(
                "compass-answer",
                Click("서두르는 마음 · 아니다"),
                "1/4 답변",
            ),
            step("compass-next", Click("다음 질문 단계"), "금리 방향"),
            step(
                "compass-result",
                Click("나침반 단계: 결과"),
                "판정을 움직인 답",
            ),
            step("workbench", Click("상세 검토"), "검토 제목"),
            step("title", Click("검토 제목"), "예정 행동"),
            verified("created", Replace(CASE_TITLE), CASE_TITLE, Verify::Created),
            step("action-select", Click("매매 없이 관찰"), "추가 매수"),
            verified(
                "action-choice",
                Click("추가 매수"),
                "예정 행동",
                Verify::Planned,
            ),
            step("diagram-detail", Click("상세 프로세스"), "단계: 감정·편향"),
            step("diagram-full", Click("전체 다이어그램"), "단계: 감정·편향"),
            step(
                "diagram-dismiss",
                Chord(Modifiers::NONE, Key::Escape),
                "단계 목록",
            ),
            step(
                "bias",
                Click("단계: 감정·편향"),
                "급등락에 충동적으로 반응하고 있나요?",
            ),
            step(
                "bias-focus",
                Click("급등락에 충동적으로 반응하고 있나요?"),
                "급등락에 충동적으로 반응하고 있나요?",
            ),
            verified(
                "bias-saved",
                Paste(BIAS_RESPONSE),
                BIAS_RESPONSE,
                Verify::Bias,
            ),
            step("macro", Click("단계: 거시경제"), "연결할 자료 찾기"),
            step(
                "macro-picker",
                Click("연결할 자료 찾기"),
                "연결할 자료 찾기",
            ),
            step(
                "macro-found",
                ScrollTo("연결 · 설비 투자와 금리 점검"),
                "연결 · 설비 투자와 금리 점검",
            ),
            verified(
                "macro-linked",
                Click("연결 · 설비 투자와 금리 점검"),
                "설비 투자와 금리 점검",
                Verify::Link(SourceKind::Macro),
            ),
            step("industry", Click("단계: 산업"), "연결할 자료 찾기"),
            step(
                "industry-picker",
                Click("연결할 자료 찾기"),
                "첨단 소재 수요 점검",
            ),
            verified(
                "industry-linked",
                Click("연결 · 첨단 소재 수요 점검"),
                "첨단 소재 수요 점검",
                Verify::Link(SourceKind::Industry),
            ),
            step(
                "company-review",
                Click("단계: 기업 펀더멘털"),
                "연결할 자료 찾기",
            ),
            step(
                "company-picker",
                Click("연결할 자료 찾기"),
                "종목 리뷰 합성 분기 점검 8",
            ),
            verified(
                "company-linked",
                Click("연결 · 종목 리뷰 합성 분기 점검 8"),
                "종목 리뷰 합성 분기 점검 8",
                Verify::Link(SourceKind::Company),
            ),
            step("thesis", Click("단계: 투자 가설"), "연결할 자료 찾기"),
            step(
                "thesis-picker",
                Click("연결할 자료 찾기"),
                "투자 가설 합성 분기 점검 8",
            ),
            verified(
                "thesis-linked",
                Click("연결 · 투자 가설 합성 분기 점검 8"),
                "투자 가설 합성 분기 점검 8",
                Verify::Link(SourceKind::Thesis),
            ),
            verified(
                "reading-thesis",
                Click("연결한 투자 가설 열기"),
                "읽기 본문 제목",
                Verify::ReadingThesis,
            ),
            verified(
                "return-to-thesis",
                Click("‹ 투자 검토로 돌아가기"),
                "투자 가설",
                Verify::Stage(Stage::Thesis),
            ),
            step(
                "valuation",
                Click("단계: 가치 평가·시나리오"),
                "기존 PER 평가 불러오기",
            ),
            verified(
                "scenario-loaded",
                Click("기존 시나리오 불러오기"),
                "가격 기준",
                Verify::Scenario,
            ),
            step(
                "valuation-visible",
                ScrollTo("기존 PER 평가 불러오기"),
                "기존 PER 평가 불러오기",
            ),
            verified(
                "valuation-loaded",
                Click("기존 PER 평가 불러오기"),
                "기업 가치 평가",
                Verify::Valuation,
            ),
            step(
                "portfolio",
                Click("단계: 포트폴리오 위험"),
                "보유 기록 불러오기",
            ),
            verified(
                "portfolio-loaded",
                Click("보유 기록 불러오기"),
                "보유 기록 불러오기",
                Verify::Portfolio,
            ),
            step(
                "projected-visible",
                ScrollTo("예정 종목 비중"),
                "예정 종목 비중",
            ),
            step(
                "projected-weight",
                Click("예정 종목 비중"),
                "예정 종목 비중",
            ),
            verified(
                "limit-exceeded",
                Paste("35"),
                "종목 비중 한도 초과",
                Verify::Limit,
            ),
            step(
                "conditions",
                Click("조건 분기 지도"),
                "검증 결과 · 추가 조사와 재검토",
            ),
            verified(
                "risk-branch",
                Click("조건 확인: 포트폴리오 한도"),
                "예정 종목 비중",
                Verify::Stage(Stage::Portfolio),
            ),
            step(
                "risk-from-another-stage",
                Click("단계: 투자 가설"),
                "중요 위험 확인",
            ),
            verified(
                "risk-shortcut",
                Click("중요 위험 확인"),
                "예정 종목 비중",
                Verify::Stage(Stage::Portfolio),
            ),
            step("status-picker-last", Click("이 단계 상태"), "해당 없음"),
            verified(
                "status-last-option",
                Click("해당 없음"),
                "해당 없음",
                Verify::StageStatus(Stage::Portfolio, StageStatus::NotApplicable),
            ),
            step("status-picker", Click("이 단계 상태"), "추가 조사"),
            step("research", Click("추가 조사"), "추가 조사"),
            step(
                "research-map",
                Click("조건 분기 지도"),
                "추가 조사 → 찬반 근거",
            ),
            step(
                "research-map-exit",
                Chord(Modifiers::NONE, Key::Escape),
                "추가 조사로 이동",
            ),
            verified(
                "research-branch",
                Click("추가 조사로 이동"),
                "찬반 근거",
                Verify::Research,
            ),
            verified(
                "back-to-thesis",
                Click("단계: 투자 가설"),
                "투자 가설",
                Verify::Stage(Stage::Thesis),
            ),
            step("red-team", Click("단계: 최종 반대 검토"), "최종 반대 검토"),
            step(
                "manual-visible",
                ScrollTo("수동 근거 추가"),
                "수동 근거 추가",
            ),
            step("manual-evidence", Click("수동 근거 추가"), "제목 없는 근거"),
            step("title-visible", ScrollTo("자료 제목"), "자료 제목"),
            step("counter-focus", Click("자료 제목"), "자료 제목"),
            verified(
                "counter-saved",
                Paste(COUNTER_TITLE),
                COUNTER_TITLE,
                Verify::Counter,
            ),
            step("defer-summary", Click("단계: 최종 판단"), "최종 행동"),
            step("pass-visible", ScrollTo("투자하지 않음"), "투자하지 않음"),
            verified(
                "final-action",
                Click("투자하지 않음"),
                "투자하지 않음",
                Verify::FinalDraft(FinalAction::Pass),
            ),
            step("defer-visible", ScrollTo("보류"), "보류"),
            verified(
                "final-defer",
                Click("보류"),
                "보류",
                Verify::FinalDraft(FinalAction::Defer),
            ),
            step("reason-visible", ScrollTo("판단 이유"), "판단 이유"),
            step("reason", Click("판단 이유"), "판단 이유"),
            step("reason-entered", Paste(DEFER_REASON), DEFER_REASON),
            step("date-visible", ScrollTo("다음 검토일"), "다음 검토일"),
            step("review-date", Click("다음 검토일"), "다음 검토일"),
            step("review-date-entered", Replace(REVIEW_DATE), REVIEW_DATE),
            step(
                "approval-visible",
                ScrollTo("최종 판단 검토"),
                "최종 판단 검토",
            ),
            step(
                "approval-dialog",
                Click("최종 판단 검토"),
                "사용자 최종 판단 확인",
            ),
            step("confirm", Click("사용자 최종 판단 확인"), "판단 승인"),
            verified("snapshot", Click("판단 승인"), CASE_TITLE, Verify::Deferred),
            verified("restore", Restart, CASE_TITLE, Verify::Deferred),
            step("record-list", Open(View::DecisionCatalog), CASE_TITLE),
            step("focus-review-search", Click("검토 검색"), "검토 검색"),
            step(
                "no-review-match",
                Replace("없는 검토 제목"),
                "검색 조건에 맞는 검토가 없습니다.",
            ),
            step("search-title", Replace("수급 반증"), CASE_TITLE),
            verified("reopen", Click(CASE_TITLE), DEFER_REASON, Verify::Deferred),
            step("post-workbench", Click("상세 검토"), "상세 프로세스"),
            step("post-detail", Click("상세 프로세스"), "단계: 사후 검증"),
            step("post-review", Click("단계: 사후 검증"), "사후 검증"),
            step(
                "outcome-visible",
                ScrollTo("실제로 확인한 결과"),
                "실제로 확인한 결과",
            ),
            step(
                "post-focus",
                Click("실제로 확인한 결과"),
                "실제로 확인한 결과",
            ),
            step("post-entered", Paste(OUTCOME), OUTCOME),
            step("add-visible", ScrollTo("사후 검증 추가"), "사후 검증 추가"),
            verified(
                "post-saved",
                Click("사후 검증 추가"),
                "사후 검증",
                Verify::Review,
            ),
        ],
    )]
}

pub(super) fn check(
    verify: Verify,
    db: &Database,
    fixture: &Fixtures,
    atlas: &Atlas,
) -> Result<()> {
    if let Verify::Note(secret) = verify {
        return crate::improvement_notes_view::audit_check(atlas, secret);
    }
    let summary = decision_engine::list(db, Some(&fixture.stock))?
        .into_iter()
        .find(|summary| summary.title == CASE_TITLE)
        .context("합성 종목에 연결된 검토 기록을 찾지 못했습니다.")?;
    let case = decision_engine::load(db, &summary.id)?;
    match verify {
        Verify::Created => ensure!(
            case.stock_id == fixture.stock,
            "회사에서 종목을 이어받지 못했습니다."
        ),
        Verify::Bias => ensure!(
            case.stage_review(Stage::Bias)
                .answers
                .get("bias_momentum")
                .is_some_and(|value| value == BIAS_RESPONSE),
            "편향 답변이 저장되지 않았습니다."
        ),
        Verify::Planned => ensure!(
            case.planned == PlannedAction::Add,
            "예정 행동이 저장되지 않았습니다."
        ),
        Verify::Link(kind) => {
            let source = if kind == SourceKind::Thesis {
                case.thesis.as_ref()
            } else {
                case.evidence
                    .iter()
                    .find(|e| e.reference.kind == kind)
                    .map(|e| &e.reference)
            };
            let source = source.context("선택한 자료와 케이스가 연결되지 않았습니다.")?;
            ensure!(
                !source.id.is_empty() && !source.version.is_empty(),
                "자료 ID 및 버전이 저장되지 않았습니다."
            );
        }
        Verify::ReadingThesis => ensure!(
            atlas.selected.as_ref() == case.thesis.as_ref().map(|r| &r.id)
                && atlas.desk.reader.is_some(),
            "연결한 투자 가설을 집중 읽기로 열지 못했습니다."
        ),
        Verify::Counter => ensure!(
            case.evidence
                .iter()
                .any(|e| e.reference.title == COUNTER_TITLE
                    && e.direction == Direction::Opposing
                    && !e.confirmed),
            "확인 전 반대 근거가 저장되지 않았습니다."
        ),
        Verify::Research => ensure!(
            summary.stage == Stage::Evidence && summary.status == ReviewStatus::Research,
            "추가 조사 상태와 찬반 근거 단계 이동이 저장되지 않았습니다."
        ),
        Verify::StageStatus(stage, status) => ensure!(
            case.stage_review(stage).status == status,
            "선택한 단계 상태를 저장하지 못했습니다."
        ),
        Verify::Stage(stage) => ensure!(
            summary.stage == stage,
            "마지막 선택 단계가 저장되지 않았습니다."
        ),
        Verify::Valuation => {
            let snapshot = case
                .finance
                .valuation
                .as_ref()
                .context("불러온 가치 평가가 저장되지 않았습니다.")?;
            let result = snapshot
                .result
                .as_ref()
                .context("불러온 가치 평가의 계산 결과가 없습니다.")?;
            ensure!(
                (result.target_price - 20_750.99).abs() < 1.,
                "기대 목표가와 계산 결과가 다릅니다."
            );
            ensure!(
                snapshot.basis.currency == "KRW",
                "가치 평가 통화가 보존되지 않았습니다."
            );
        }
        Verify::Scenario => {
            let result = case
                .finance
                .scenario
                .as_ref()
                .and_then(|s| s.result.as_ref())
                .context("시나리오의 확률 및 수익률이 저장되지 않았습니다.")?;
            let expected = (25. * (25_420. / 17_500. - 1.))
                + (55. * (21_380. / 17_500. - 1.))
                + (20. * (14_720. / 17_500. - 1.));
            ensure!(
                (result.expected_pct - expected).abs() < 1e-8
                    && result.loss_probability_pct == 20.
                    && result.worst_pct < 0.,
                "시나리오 계산 결과가 합성 입력과 다릅니다."
            );
        }
        Verify::Portfolio => {
            ensure!(
                case.finance.risk.selected.weight == Some(18.4),
                "기존 포트폴리오 비중과 다릅니다."
            );
            ensure!(
                case.finance
                    .risk
                    .holdings
                    .iter()
                    .any(|position| position.weight.is_none()),
                "미입력 비중이 보존되지 않았습니다."
            );
        }
        Verify::Limit => {
            let policy =
                decision_engine::policy(db)?.context("합성 정책을 불러오지 못했습니다.")?;
            ensure!(
                policy.policy.max_position == Some(20.) && case.finance.risk.proposed == Some(35.),
                "위험 한도 또는 계획 비중이 저장되지 않았습니다."
            );
            ensure!(
                case.issues(Some(&policy.policy))
                    .iter()
                    .any(|issue| issue.reason == "종목 비중 한도 초과"),
                "한도 위반이 계산되지 않았습니다."
            );
        }
        Verify::Review => {
            let snapshots = decision_engine::snapshots(db, &summary.id)?;
            let snapshot = snapshots.first().context("사후 검증 대상이 없습니다.")?;
            ensure!(
                case.outcomes
                    .iter()
                    .any(|row| row.snapshot_id == snapshot.id && row.actual_results == OUTCOME),
                "승인 시점과 연결된 사후 검증이 저장되지 않았습니다."
            );
        }
        Verify::FinalDraft(action) => {
            ensure!(
                case.approval_draft.action == action,
                "저장된 최종 행동이 선택과 일치하지 않습니다."
            );
        }
        Verify::Deferred => {
            let snapshots = decision_engine::snapshots(db, &summary.id)?;
            ensure!(
                snapshots.len() == 1,
                "승인 스냅샷이 한 번 저장되지 않았습니다."
            );
            let snapshot = &snapshots[0];
            ensure!(
                snapshot.approval.action == FinalAction::Defer
                    && snapshot.approval.reason == DEFER_REASON
                    && snapshot.approval.next_review == REVIEW_DATE,
                "승인 행동, 이유 또는 재검토일이 다릅니다."
            );
            ensure!(
                !snapshot.issues.is_empty(),
                "보류 전 미해결 위험이 보존되지 않았습니다."
            );
            ensure!(
                atlas.prefs.page == AUDIT_DECISION,
                "의사결정 화면으로 복귀하지 못했습니다."
            );
        }
        // Checked above, before the decision record is looked up.
        Verify::Note(_) => {}
    }
    Ok(())
}

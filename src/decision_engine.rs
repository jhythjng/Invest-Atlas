//! Decision reviews and their immutable approval records.
//!
//! Each record has its own SQLite settings row so existing workspaces and backups keep their
//! format. Draft writes compare their revision. Approval writes the draft and inserts a separate
//! snapshot in the same transaction.
use crate::{
    database::Database,
    decision_finance::FinanceReview,
    decision_process::DecisionProcess,
    domain::{id, now, Kind, Stock},
};
use anyhow::{bail, ensure, Context, Result};
use chrono::{Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const CASE: &str = "decision-review-v1/";
const SNAPSHOT: &str = "decision-approval-v1/";
const POLICY: &str = "investing-policy-v1/";

macro_rules! choices {
    ($name:ident, $initial:ident, $($variant:ident => $label:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name { $($variant),+ }
        impl Default for $name {
            fn default() -> Self { Self::$initial }
        }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub const fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
        }
    }
}

choices!(Stage, Start,
    Start => "검토 시작", Bias => "감정·편향", Macro => "거시경제", Industry => "산업",
    Company => "기업 펀더멘털", Thesis => "투자 가설", Evidence => "찬반 근거",
    Valuation => "가치 평가·시나리오", Alternatives => "대안·기회비용",
    Portfolio => "포트폴리오 위험", RedTeam => "최종 반대 검토", Decision => "최종 판단",
    Execution => "실행 계획", Retrospective => "사후 검증",
);
choices!(StageStatus, Unreviewed,
    Unreviewed => "미검토", Active => "검토 중", Done => "검토 완료", Research => "추가 조사",
    Blocked => "중요 문제", NotApplicable => "해당 없음",
);
choices!(ReviewStatus, Draft,
    Draft => "초안", Review => "검토 중", Research => "추가 조사 필요",
    Blocked => "중요 문제 발견", Deferred => "보류", Ready => "최종 검토 준비",
    Decided => "판단 완료", Scheduled => "재검토 예정", Reviewed => "사후 검증 완료",
    Closed => "종료",
);
choices!(ReviewMode, Quick, Quick => "빠른 검토", Deep => "정밀 검토");
choices!(PlannedAction, Watch,
    NewBuy => "신규 매수", Add => "추가 매수", Hold => "보유 유지", Trim => "일부 비중 축소",
    Sell => "전량 매도", Watch => "매매 없이 관찰",
);
choices!(FinalAction, Defer,
    NewBuy => "신규 매수", Add => "추가 매수", Hold => "보유",
    Trim => "비중 축소", Sell => "전량 매도", Defer => "보류", Pass => "투자하지 않음",
);
choices!(Gate, Accounting,
    Accounting => "재무·회계 위험", Thesis => "가설 무효화 조건", Evidence => "근거 신뢰도",
    UnknownFacts => "주요 미확인 사실", Portfolio => "포트폴리오 한도",
    Downside => "비관적 손실", Valuation => "가치 평가 유효성", Freshness => "가격·자료 기준일",
    Principles => "개인 투자 원칙",
);
choices!(GateState, Unknown,
    Met => "충족", Unmet => "미충족", Unknown => "미확인",
    NotApplicable => "해당 없음", Exception => "예외 승인",
);
choices!(SourceKind, Research,
    Thesis => "투자 가설", Macro => "거시경제", Industry => "산업 연구", Company => "기업 리뷰",
    Research => "리서치 라이브러리", Daily => "글로벌 리서치", Telegram => "텔레그램",
    Note => "연구 노트", Journal => "투자 일기", External => "외부 자료",
);
choices!(Direction, Supporting, Supporting => "찬성", Opposing => "반대");
choices!(EvidenceKind, Other,
    Filing => "공시", CompanyRelease => "기업 발표", Statistics => "통계", Analyst => "애널리스트",
    News => "보도", Rumor => "미확인 소문", Ai => "AI 분석", Other => "기타",
);
choices!(ReviewOutcome, Unrated,
    Unrated => "미평가", GoodGood => "좋은 판단·좋은 결과", GoodBad => "좋은 판단·나쁜 결과",
    BadGood => "나쁜 판단·좋은 결과", BadBad => "나쁜 판단·나쁜 결과",
);

impl Stage {
    pub fn previous(self) -> Option<Self> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
    }

    pub fn next(self) -> Self {
        Self::ALL.get(self.index() + 1).copied().unwrap_or(self)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&stage| stage == self).unwrap()
    }
}

impl SourceKind {
    const fn document(self) -> Option<Kind> {
        Some(match self {
            Self::Thesis => Kind::Thesis,
            Self::Macro => Kind::Macro,
            Self::Industry => Kind::Industry,
            Self::Company => Kind::Review,
            Self::Note => Kind::Note,
            Self::Journal => Kind::Journal,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StageReview {
    pub status: StageStatus,
    pub findings: String,
    pub assumptions: String,
    pub ai_opinion: String,
    pub unresolved: String,
    pub reason: String,
    pub answers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GateCheck {
    pub state: GateState,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateIssue {
    pub gate: Gate,
    pub state: GateState,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
}

impl GateIssue {
    fn new(gate: Gate, state: GateState, reason: String) -> Self {
        Self {
            gate,
            state,
            reason,
            stage: None,
            origin: String::new(),
        }
    }

    fn at(mut self, stage: Stage, origin: impl Into<String>) -> Self {
        self.stage = Some(stage);
        self.origin = origin.into();
        self
    }

    pub(crate) fn target(&self) -> Stage {
        self.stage.unwrap_or_else(|| self.gate.stage())
    }
}

impl Gate {
    pub(crate) fn stage(self) -> Stage {
        match self {
            Self::Accounting => Stage::Company,
            Self::Thesis => Stage::Thesis,
            Self::Evidence | Self::UnknownFacts => Stage::Evidence,
            Self::Portfolio | Self::Downside | Self::Principles => Stage::Portfolio,
            Self::Valuation | Self::Freshness => Stage::Valuation,
        }
    }

    pub(crate) fn requires_exception(self, action: FinalAction) -> bool {
        match action {
            FinalAction::Defer | FinalAction::Pass => false,
            FinalAction::Trim | FinalAction::Sell => {
                !matches!(self, Self::Portfolio | Self::Downside | Self::Valuation)
            }
            _ => true,
        }
    }
}

pub(crate) fn unique_issues(issues: impl IntoIterator<Item = GateIssue>) -> Vec<GateIssue> {
    let mut seen = BTreeSet::new();
    issues
        .into_iter()
        .filter(|issue| {
            seen.insert((
                issue.gate,
                issue.state,
                issue.stage,
                issue.origin.clone(),
                issue.reason.trim().to_owned(),
            ))
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceRef {
    pub kind: SourceKind,
    pub id: String,
    pub title: String,
    pub version: String,
    pub date: String,
    pub as_of: String,
    pub source: String,
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Evidence {
    pub id: String,
    pub reference: SourceRef,
    pub direction: Direction,
    pub kind: EvidenceKind,
    pub confidence: Option<u8>,
    pub importance: Option<u8>,
    pub confirmed: bool,
    pub thesis_id: Option<String>,
    pub note: String,
}

impl Default for Evidence {
    fn default() -> Self {
        Self {
            id: id(),
            reference: SourceRef::default(),
            direction: Direction::default(),
            kind: EvidenceKind::default(),
            confidence: None,
            importance: None,
            confirmed: false,
            thesis_id: None,
            note: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketQuote {
    pub price: f64,
    pub date: String,
    pub as_of: String,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub name: String,
    pub horizon: String,
    pub min_return: Option<f64>,
    pub min_margin: Option<f64>,
    pub max_position: Option<f64>,
    pub max_industry: Option<f64>,
    pub max_loss: Option<f64>,
    pub cash: String,
    pub add: String,
    pub reduce: String,
    pub review: String,
    pub guard: String,
    pub required: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyVersion {
    pub version: u64,
    pub saved: String,
    pub policy: Policy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Approval {
    pub action: FinalAction,
    pub reason: String,
    pub next_review: String,
    pub exceptions: BTreeMap<Gate, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExecutionRecord {
    pub date: String,
    pub price: Option<f64>,
    pub quantity: Option<f64>,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExecutionPlan {
    pub planned_size: String,
    pub target_weight: Option<f64>,
    pub plan: String,
    pub reevaluate: String,
    pub review_date: String,
    pub actual: Vec<ExecutionRecord>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostReview {
    pub snapshot_id: String,
    pub recorded: String,
    pub actual_results: String,
    pub actual_thesis: String,
    pub new_information: String,
    pub process_notes: String,
    pub lesson: String,
    pub outcome: ReviewOutcome,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Evaluation {
    pub strategy: String,
    pub entries: Vec<Criterion>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Criterion {
    pub name: String,
    pub weight: u16,
    pub score: Option<u8>,
    pub status: StageStatus,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvaluationSummary {
    /// Normalized result on a scale of 0–100. Unanswered items are excluded from the result.
    pub earned: Option<f64>,
    /// Fraction (0–1) of applicable weight that has been scored.
    pub coverage: f64,
}

impl Evaluation {
    pub fn example() -> Self {
        Self {
            strategy: String::new(),
            entries: [
                ("거시경제", 10),
                ("산업 성장과 수급", 15),
                ("기업 경쟁력", 15),
                ("재무와 실적", 15),
                ("가설과 근거", 15),
                ("가치 평가", 15),
                ("하방 위험", 10),
                ("투자 촉매", 5),
            ]
            .into_iter()
            .map(|(name, weight)| Criterion {
                name: name.into(),
                weight,
                ..Default::default()
            })
            .collect(),
        }
    }

    pub fn summary(&self) -> EvaluationSummary {
        let mut weight = 0.;
        let mut assessed = 0.;
        let mut scored = 0.;
        for entry in &self.entries {
            if entry.status == StageStatus::NotApplicable {
                continue;
            }
            let value = f64::from(entry.weight);
            weight += value;
            if let Some(score) = entry
                .score
                .filter(|n| *n <= 5)
                .filter(|_| !matches!(entry.status, StageStatus::Research | StageStatus::Blocked))
            {
                assessed += value;
                scored += value * f64::from(score);
            }
        }
        EvaluationSummary {
            earned: (assessed > 0.).then(|| scored * 20. / assessed),
            coverage: if weight > 0. { assessed / weight } else { 0. },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionCase {
    pub id: String,
    pub revision: u64,
    pub title: String,
    pub stock_id: String,
    pub date: String,
    pub updated: String,
    pub holding: Option<bool>,
    pub trigger: String,
    pub horizon: String,
    pub strategy: String,
    pub planned: PlannedAction,
    pub stage: Stage,
    pub status: ReviewStatus,
    pub mode: ReviewMode,
    pub stages: BTreeMap<Stage, StageReview>,
    pub research_order: Vec<Stage>,
    pub thesis: Option<SourceRef>,
    pub evidence: Vec<Evidence>,
    pub gates: BTreeMap<Gate, GateCheck>,
    pub policy_checks: BTreeMap<String, GateCheck>,
    pub finance: FinanceReview,
    pub execution: ExecutionPlan,
    pub outcomes: Vec<PostReview>,
    pub post_draft: PostReview,
    pub questionnaire: Option<DecisionProcess>,
    pub score: Evaluation,
    pub approval_draft: Approval,
    pub quote: Option<MarketQuote>,
    pub next_review: String,
    /// Answers to the decision compass. Absent in reviews written before it existed.
    #[serde(skip_serializing_if = "crate::decision_compass::Compass::is_empty")]
    pub compass: crate::decision_compass::Compass,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaseSummary {
    pub id: String,
    pub title: String,
    pub stock_id: String,
    pub date: String,
    pub updated: String,
    pub stage: Stage,
    pub status: ReviewStatus,
    pub open_issues: usize,
    pub important_issues: usize,
    pub(crate) priority_issue: Option<GateIssue>,
    pub(crate) portfolio_issue: Option<GateIssue>,
    pub(crate) portfolio_known: bool,
    pub(crate) portfolio_unmet: usize,
    pub(crate) portfolio_unknown: usize,
    pub planned: PlannedAction,
    pub final_action: Option<FinalAction>,
    pub(crate) approved_at: Option<String>,
    pub counter_evidence: usize,
    pub next_review: String,
    pub compass: Option<crate::decision_compass::Badge>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionSnapshot {
    pub id: String,
    pub approved_at: String,
    pub approval: Approval,
    pub case: DecisionCase,
    pub policy: Option<PolicyVersion>,
    pub issues: Vec<GateIssue>,
    pub stock: Option<Stock>,
    pub quote: Option<MarketQuote>,
    pub prior: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub target: Stage,
    pub reason: String,
}

pub(crate) const RESEARCH_STAGES: [Stage; 10] = [
    Stage::Bias,
    Stage::Macro,
    Stage::Industry,
    Stage::Company,
    Stage::Thesis,
    Stage::Evidence,
    Stage::Valuation,
    Stage::Alternatives,
    Stage::Portfolio,
    Stage::RedTeam,
];

impl DecisionCase {
    pub fn new(stock_id: String) -> Self {
        Self {
            id: id(),
            stock_id,
            date: Local::now().date_naive().to_string(),
            updated: now(),
            ..Self::default()
        }
    }

    pub(crate) fn link_source(
        &mut self,
        reference: SourceRef,
        direction: Direction,
    ) -> Result<bool> {
        if self.evidence.iter().any(|entry| {
            entry.reference.kind == reference.kind && entry.reference.id == reference.id
        }) {
            return Ok(false);
        }
        ensure!(
            self.evidence.len() < 100,
            "한 검토에는 근거를 최대 100개 연결할 수 있습니다."
        );
        self.evidence.push(Evidence {
            reference,
            direction,
            thesis_id: self.thesis.as_ref().map(|item| item.id.clone()),
            ..Default::default()
        });
        Ok(true)
    }

    pub fn stage_review(&self, stage: Stage) -> StageReview {
        self.stages.get(&stage).cloned().unwrap_or_default()
    }

    pub fn stage_mut(&mut self, stage: Stage) -> &mut StageReview {
        self.stages.entry(stage).or_default()
    }

    pub fn completed(&self) -> usize {
        self.stages
            .values()
            .filter(|review| {
                matches!(
                    review.status,
                    StageStatus::Done | StageStatus::NotApplicable
                )
            })
            .count()
    }

    pub(crate) fn ordered_stages(&self) -> [Stage; 14] {
        let mut order = [Stage::Start; 14];
        order[1..11].copy_from_slice(&RESEARCH_STAGES);
        if self.research_order.len() == 10
            && RESEARCH_STAGES
                .iter()
                .all(|stage| self.research_order.contains(stage))
        {
            order[1..11].copy_from_slice(&self.research_order);
        }
        order[11..].copy_from_slice(&[Stage::Decision, Stage::Execution, Stage::Retrospective]);
        order
    }

    pub(crate) fn adjacent(&self, stage: Stage, step: isize) -> Option<Stage> {
        let order = self.ordered_stages();
        let index = order.iter().position(|&item| item == stage)?;
        order.get(index.checked_add_signed(step)?).copied()
    }

    pub fn next_stage(&self) -> Stage {
        self.transition().target
    }

    pub fn transition(&self) -> Transition {
        let stage = self.stage;
        let review = self.stage_review(stage);
        let (target, reason) = match review.status {
            StageStatus::Research => (
                if stage == Stage::Evidence {
                    Stage::Thesis
                } else {
                    Stage::Evidence
                },
                "자료 확인 또는 가설 재검토가 필요합니다.",
            ),
            StageStatus::Blocked => (
                if stage == Stage::Portfolio {
                    Stage::Portfolio
                } else {
                    Stage::Thesis
                },
                "중요 문제를 검토한 뒤 조건을 다시 확인하세요.",
            ),
            StageStatus::Done | StageStatus::NotApplicable
                if stage == Stage::Portfolio
                    && self
                        .issues(None)
                        .iter()
                        .any(|issue| issue.gate == Gate::Portfolio) =>
            {
                (
                    Stage::Portfolio,
                    "비중·스트레스 조건을 다시 확인하거나 보류할 수 있습니다.",
                )
            }
            StageStatus::Done | StageStatus::NotApplicable => (
                self.adjacent(stage, 1).unwrap_or(stage),
                "다음 검토 단계로 이동합니다.",
            ),
            _ => (stage, "이 단계의 상태와 검토 내용을 먼저 기록하세요."),
        };
        Transition {
            target,
            reason: if review.reason.trim().is_empty() {
                reason.into()
            } else {
                review.reason
            },
        }
    }

    pub fn move_next(&mut self) -> Transition {
        let transition = self.transition();
        let state = self.stage_review(self.stage).status;
        self.stage = transition.target;
        self.status = match state {
            StageStatus::Research => ReviewStatus::Research,
            StageStatus::Blocked => ReviewStatus::Blocked,
            _ if self.stage == Stage::Decision && self.issues(None).is_empty() => {
                ReviewStatus::Ready
            }
            _ if self.status == ReviewStatus::Draft => ReviewStatus::Review,
            _ => self.status,
        };
        transition
    }

    pub(crate) fn requires_exception(&self, gate: Gate, action: FinalAction) -> bool {
        let plan_increases_exposure = matches!(action, FinalAction::Trim | FinalAction::Sell)
            && self
                .finance
                .risk
                .proposed
                .zip(self.finance.risk.calculate().current)
                .is_some_and(|(after, before)| after > before);
        gate.requires_exception(if plan_increases_exposure {
            FinalAction::Hold
        } else {
            action
        })
    }

    pub fn issues(&self, policy: Option<&Policy>) -> Vec<GateIssue> {
        let mut issues = Vec::new();
        for &gate in Gate::ALL {
            let default = GateCheck::default();
            let check = self.gates.get(&gate).unwrap_or(&default);
            if let Some((state, reason)) = unresolved(check) {
                issues.push(GateIssue::new(gate, state, reason))
            }
        }
        for (&stage, review) in &self.stages {
            if !review.unresolved.trim().is_empty() || review.status == StageStatus::Research {
                issues.push(
                    GateIssue::new(
                        Gate::UnknownFacts,
                        GateState::Unknown,
                        format!(
                            "{} · {}",
                            stage.label(),
                            if review.unresolved.trim().is_empty() {
                                "추가 조사 중"
                            } else {
                                &review.unresolved
                            }
                        ),
                    )
                    .at(stage, "stage-note"),
                );
            }
            if review.status == StageStatus::Blocked {
                issues.push(
                    GateIssue::new(
                        match stage {
                            Stage::Thesis => Gate::Thesis,
                            Stage::Portfolio => Gate::Portfolio,
                            _ => Gate::UnknownFacts,
                        },
                        GateState::Unmet,
                        format!(
                            "{} · {}",
                            stage.label(),
                            if review.reason.trim().is_empty() {
                                "중요 문제"
                            } else {
                                &review.reason
                            }
                        ),
                    )
                    .at(stage, "stage-blocked"),
                );
            }
        }
        for evidence in &self.evidence {
            if evidence.reference.kind == SourceKind::External
                && evidence.reference.id.is_empty()
                && evidence.reference.source.trim().is_empty()
                && !matches!(evidence.kind, EvidenceKind::Other | EvidenceKind::Ai)
            {
                issues.push(
                    GateIssue::new(
                        Gate::Evidence,
                        GateState::Unknown,
                        format!(
                            "수동으로 기록한 자료의 출처 미확인 · {}",
                            evidence.reference.title
                        ),
                    )
                    .at(Stage::Evidence, &evidence.id),
                );
            }
            let relevant = evidence.direction == Direction::Opposing
                || evidence.importance.is_some_and(|n| n >= 4);
            if relevant && !evidence.confirmed {
                issues.push(
                    GateIssue::new(
                        Gate::Evidence,
                        GateState::Unknown,
                        format!("미해결 근거 · {}", evidence.reference.title),
                    )
                    .at(Stage::Evidence, &evidence.id),
                );
            }
        }
        if let Some(policy) = policy {
            for text in &policy.required {
                let check = self.policy_checks.get(text).cloned().unwrap_or_default();
                if let Some((state, reason)) = unresolved(&check) {
                    issues.push(GateIssue::new(
                        Gate::Principles,
                        state,
                        format!("{text} · {reason}"),
                    ));
                }
            }
        }
        issues.extend(
            self.finance
                .issues(policy)
                .into_iter()
                .map(|(gate, state, reason)| GateIssue::new(gate, state, reason)),
        );
        issues
    }
}

fn unresolved(check: &GateCheck) -> Option<(GateState, String)> {
    let state = check.state;
    let reason = check.reason.trim();
    match state {
        GateState::Met => None,
        GateState::NotApplicable if !reason.is_empty() => None,
        GateState::Unmet if reason.is_empty() => Some((state, "미충족 사유를 기록하세요.".into())),
        GateState::Unmet => Some((state, reason.into())),
        GateState::NotApplicable => {
            Some((GateState::Unknown, "해당 없음 사유를 기록하세요.".into()))
        }
        GateState::Exception => Some((
            GateState::Unknown,
            "예외 승인 사유는 최종 판단에서 기록하세요.".into(),
        )),
        GateState::Unknown if reason.is_empty() => Some((state, "검증 결과가 없습니다.".into())),
        GateState::Unknown => Some((state, reason.into())),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceStatus {
    Current,
    Changed,
    Missing,
}

pub fn source_reference(db: &Database, kind: SourceKind, id: &str) -> Result<SourceRef> {
    current_source(&db.conn, kind, id)?.context("저장된 자료를 찾을 수 없습니다.")
}

pub fn reference_status(db: &Database, reference: &SourceRef) -> Result<ReferenceStatus> {
    check_reference(&db.conn, reference)
}

fn current_source(conn: &Connection, kind: SourceKind, id: &str) -> Result<Option<SourceRef>> {
    let mut reference = SourceRef {
        kind,
        id: id.into(),
        ..SourceRef::default()
    };
    if let Some(doc_kind) = kind.document() {
        let row: Option<(String, i64)> = conn.query_row(
            "SELECT json, COALESCE((SELECT max(id) FROM document_versions WHERE document_id=?1),0)
             FROM documents WHERE id=?1 AND kind=?2 AND deleted=0",
            params![id, doc_kind.key()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        let Some((raw, version)) = row else {
            return Ok(None);
        };
        let doc: crate::domain::Document = serde_json::from_str(&raw)?;
        reference.title = doc.display_title().into();
        reference.version = if version > 0 {
            version.to_string()
        } else {
            digest(&raw)
        };
        reference.date = doc.date;
        reference.source = if doc.sources.trim().is_empty() {
            doc.capture
                .map_or_else(String::new, |capture| capture.source)
        } else {
            doc.sources
        };
    } else {
        match kind {
            SourceKind::Research => {
                let exists: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM research_reports WHERE id=?1 AND deleted=0)",
                    [id],
                    |r| r.get(0),
                )?;
                if !exists {
                    return Ok(None);
                }
                let report = crate::library::store::load(conn, id)?;
                reference.title = report.title();
                reference.version = report.revision.to_string();
                reference.date = report.get("published_date");
                reference.source = report.get("institution");
            }
            SourceKind::Daily => {
                let mut stmt = conn.prepare(
                    "SELECT title, COALESCE(NULLIF(analyzed,''),NULLIF(published,''),NULLIF(occurred,''),substr(imported,1,10)),
                     provider, json_array(id,COALESCE(saved_body,body),meta, title) FROM intel_report
                     WHERE source=?1 AND state='saved' ORDER BY ordinal",
                )?;
                let mut rows = stmt.query([id])?;
                let Some(first) = rows.next()? else {
                    return Ok(None);
                };
                reference.title = first.get(0)?;
                reference.date = first.get(1)?;
                reference.source = first.get(2)?;
                let content: String = first.get(3)?;
                let mut hash = Sha256::new();
                hash.update(content.as_bytes());
                while let Some(row) = rows.next()? {
                    let value: String = row.get(3)?;
                    hash.update(value.as_bytes());
                }
                reference.version = format!("{:x}", hash.finalize());
            }
            SourceKind::Telegram => {
                let row: Option<(String,String,String,String)> = conn.query_row(
                    "SELECT title,date,channel,markdown FROM telegram_entries WHERE id=?1 AND deleted=0",
                    [id],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
                ).optional()?;
                let Some((title, date, channel, markdown)) = row else {
                    return Ok(None);
                };
                let meta = crate::telegram::store::metadata(&markdown);
                reference.version = digest(&serde_json::to_string(&(
                    &title, &date, &channel, &markdown,
                ))?);
                reference.title = title;
                reference.date = date;
                reference.source = if meta.source.is_empty() {
                    channel
                } else {
                    meta.source
                };
            }
            _ => return Ok(None),
        }
    }
    if reference.as_of.is_empty() {
        reference.as_of.clone_from(&reference.date);
    }
    Ok(Some(reference))
}

fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

fn check_reference(conn: &Connection, reference: &SourceRef) -> Result<ReferenceStatus> {
    if reference.id.is_empty() && reference.kind == SourceKind::External {
        return Ok(if reference.source.trim().is_empty() {
            ReferenceStatus::Missing
        } else {
            ReferenceStatus::Current
        });
    }
    Ok(match current_source(conn, reference.kind, &reference.id)? {
        None => ReferenceStatus::Missing,
        Some(current) if current.version == reference.version && !reference.version.is_empty() => {
            ReferenceStatus::Current
        }
        Some(_) => ReferenceStatus::Changed,
    })
}

fn live_issues(
    conn: &Connection,
    case: &DecisionCase,
    policy: Option<&Policy>,
) -> Result<Vec<GateIssue>> {
    Ok(unique_issues(
        case.issues(policy)
            .into_iter()
            .chain(reference_issues(conn, case)?),
    ))
}

fn reference_issues(conn: &Connection, case: &DecisionCase) -> Result<Vec<GateIssue>> {
    let mut issues = vec![];
    if let Some(thesis) = &case.thesis {
        if let Some(thesis_json) = conn
            .query_row(
                "SELECT json FROM documents WHERE id=?1 AND kind='thesis' AND deleted=0",
                [&thesis.id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            let doc: crate::domain::Document = serde_json::from_str(&thesis_json)?;
            if ["반증됨", "무효화", "무효", "invalidated"].contains(&doc.status.trim()) {
                issues.push(
                    GateIssue::new(
                        Gate::Thesis,
                        GateState::Unmet,
                        format!("무효화된 투자 가설 · {}", thesis.title),
                    )
                    .at(Stage::Thesis, &thesis.id),
                );
            }
        }
        add_reference_issue(conn, &mut issues, Gate::Thesis, thesis)?;
    }
    let mut seen = BTreeSet::new();
    for evidence in &case.evidence {
        let reference = &evidence.reference;
        if seen.insert((
            reference.kind,
            &reference.id,
            &reference.version,
            &reference.source,
        )) {
            add_reference_issue(conn, &mut issues, Gate::Evidence, reference)?;
        }
    }
    let valuation = case
        .finance
        .valuation
        .as_ref()
        .map(|model| model.basis.revision.as_str())
        .filter(|version| !version.is_empty());
    let scenario = case
        .finance
        .scenario
        .as_ref()
        .map(|model| model.basis.revision.as_str())
        .filter(|version| !version.is_empty());
    if valuation.is_some() || scenario.is_some() {
        let row: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key='preferences'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let prefs: crate::app::Preferences = row
            .map(|row| serde_json::from_str(&row))
            .transpose()?
            .unwrap_or_default();
        let references = [
            (
                "PER 평가",
                valuation,
                prefs
                    .layout
                    .company_valuations
                    .get(&case.stock_id)
                    .map(crate::decision_finance::model_revision),
            ),
            (
                "투자 시나리오",
                scenario,
                prefs
                    .layout
                    .company_scenarios
                    .get(&case.stock_id)
                    .map(crate::decision_finance::model_revision),
            ),
        ];
        for (name, from, to) in references {
            if let Some(from) = from.filter(|from| Some(*from) != to.as_deref()) {
                issues.push(GateIssue::new(
                    Gate::Valuation,
                    GateState::Unknown,
                    format!("종목의 {name} 원본이 변경되었거나 사라졌습니다. 현재 기준을 다시 확인하세요."),
                ).at(Stage::Valuation, from));
            }
        }
    }
    Ok(issues)
}

fn add_reference_issue(
    conn: &Connection,
    issues: &mut Vec<GateIssue>,
    gate: Gate,
    reference: &SourceRef,
) -> Result<()> {
    if reference.kind == SourceKind::External && reference.id.is_empty() {
        return Ok(());
    }
    let notice = match check_reference(conn, reference)? {
        ReferenceStatus::Current => return Ok(()),
        ReferenceStatus::Changed => "원본이 변경됐습니다. 인용한 버전을 확인하세요.",
        ReferenceStatus::Missing => "원본을 찾을 수 없습니다.",
    };
    let stage = match reference.kind {
        SourceKind::Thesis => Stage::Thesis,
        SourceKind::Macro => Stage::Macro,
        SourceKind::Industry => Stage::Industry,
        SourceKind::Company => Stage::Company,
        _ => Stage::Evidence,
    };
    issues.push(
        GateIssue::new(
            gate,
            GateState::Unknown,
            format!("{} · {notice}", reference.title),
        )
        .at(stage, format!("{}:{}", reference.id, reference.version)),
    );
    Ok(())
}

impl DecisionCase {
    pub(crate) fn reference_issues(&self, db: &Database) -> Result<Vec<GateIssue>> {
        reference_issues(&db.conn, self)
    }

    pub fn live_issues(&self, db: &Database, policy: Option<&Policy>) -> Result<Vec<GateIssue>> {
        live_issues(&db.conn, self, policy)
    }
}

pub fn list(db: &Database, stock: Option<&str>) -> Result<Vec<CaseSummary>> {
    let policy = policy(db)?;
    let stock = stock.filter(|id| !id.is_empty());
    let mut stmt = db.conn.prepare(
        "SELECT value FROM settings WHERE key LIKE ?1
         AND (?2 IS NULL OR json_extract(value,'$.stock_id')=?2)
         ORDER BY json_extract(value,'$.updated') DESC,key",
    )?;
    let rows = stmt.query_map(params![format!("{CASE}%"), stock], |row| {
        row.get::<_, String>(0)
    })?;
    let mut latest_action = db.conn.prepare(
        "SELECT json_quote(json_extract(value,'$.approval.action')), json_extract(value,'$.approved_at') FROM settings
         WHERE key LIKE ?1 ORDER BY key DESC LIMIT 1",
    )?;
    rows.map(|row| {
        let case: DecisionCase = serde_json::from_str(&row?)?;
        let issues = live_issues(
            &db.conn,
            &case,
            policy.as_ref().map(|version| &version.policy),
        )?;
        let (final_action, approved_at) = if matches!(
            case.status,
            ReviewStatus::Decided
                | ReviewStatus::Scheduled
                | ReviewStatus::Deferred
                | ReviewStatus::Reviewed
        ) {
            if let Some((json, date)) = latest_action
                .query_row([format!("{SNAPSHOT}{}/%", case.id)], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
                })
                .optional()?
            {
                (serde_json::from_str::<Option<FinalAction>>(&json)?, date)
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };
        let portfolio_issues = || {
            issues
                .iter()
                .filter(|issue| matches!(issue.gate, Gate::Portfolio | Gate::Downside))
        };
        Ok(CaseSummary {
            id: case.id,
            title: case.title,
            stock_id: case.stock_id,
            date: case.date,
            updated: case.updated,
            stage: case.stage,
            status: case.status,
            open_issues: issues
                .iter()
                .map(|issue| issue.gate)
                .collect::<BTreeSet<_>>()
                .len(),
            important_issues: issues
                .iter()
                .filter(|issue| issue.state == GateState::Unmet)
                .count(),
            priority_issue: issues
                .iter()
                .find(|issue| issue.state == GateState::Unmet)
                .cloned(),
            portfolio_issue: portfolio_issues()
                .find(|issue| issue.state == GateState::Unmet)
                .or_else(|| portfolio_issues().find(|issue| issue.state == GateState::Unknown))
                .cloned(),
            portfolio_known: case.finance.risk.calculate().complete,
            portfolio_unmet: portfolio_issues()
                .filter(|issue| issue.state == GateState::Unmet)
                .count(),
            portfolio_unknown: portfolio_issues()
                .filter(|issue| issue.state == GateState::Unknown)
                .count(),
            planned: case.planned,
            final_action,
            approved_at,
            counter_evidence: case
                .evidence
                .iter()
                .filter(|item| item.direction == Direction::Opposing && !item.confirmed)
                .count(),
            compass: case.compass.reading(case.holding).badge(),
            next_review: case.next_review,
        })
    })
    .collect()
}

pub(crate) fn error_summary(db: &Database) -> Result<(usize, Vec<(String, usize)>)> {
    let mut stmt = db.conn.prepare(
        "SELECT reason.value, count(*) FROM settings
         JOIN json_each(settings.value,'$.outcomes') AS review
         JOIN json_each(review.value,'$.errors') AS reason
         WHERE settings.key LIKE ?1 AND reason.type='text' AND reason.value<>''
         GROUP BY reason.value ORDER BY count(*) DESC, reason.value LIMIT 12",
    )?;
    let key = format!("{CASE}%");
    let rows = stmt
        .query_map([&key], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sample=db.conn.query_row(
        "SELECT coalesce(sum(json_array_length(value,'$.outcomes')),0) FROM settings WHERE key LIKE ?1",
        [&key],|row|row.get(0))?;
    Ok((sample, rows))
}

pub fn load(db: &Database, id: &str) -> Result<DecisionCase> {
    read::<DecisionCase>(&db.conn, &format!("{CASE}{id}"))?
        .context("저장된 투자 검토를 찾을 수 없습니다.")
}

pub fn snapshots(db: &Database, case_id: &str) -> Result<Vec<DecisionSnapshot>> {
    read_series(&db.conn, &format!("{SNAPSHOT}{case_id}/"))
}

pub fn policy(db: &Database) -> Result<Option<PolicyVersion>> {
    latest(&db.conn, POLICY)
}

pub fn policies(db: &Database) -> Result<Vec<PolicyVersion>> {
    read_series(&db.conn, POLICY)
}

fn read<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    raw.map(|json| Ok(serde_json::from_str(&json)?)).transpose()
}

fn read_series<T: DeserializeOwned>(conn: &Connection, prefix: &str) -> Result<Vec<T>> {
    let mut stmt =
        conn.prepare("SELECT value FROM settings WHERE key LIKE ?1 ORDER BY key DESC")?;
    let rows = stmt.query_map([format!("{prefix}%")], |r| r.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}

fn latest<T: DeserializeOwned>(conn: &Connection, prefix: &str) -> Result<Option<T>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key LIKE ?1 ORDER BY key DESC LIMIT 1",
            [format!("{prefix}%")],
            |r| r.get(0),
        )
        .optional()?;
    json.map(|json| Ok(serde_json::from_str(&json)?))
        .transpose()
}

pub fn save_policy(db: &mut Database, mut policy: Policy) -> Result<PolicyVersion> {
    for (title, value, lowest) in [
        ("최소 요구 수익률", policy.min_return, -100.),
        ("최소 안전마진", policy.min_margin, 0.),
        ("최대 종목 비중", policy.max_position, 0.),
        ("최대 산업 비중", policy.max_industry, 0.),
        ("허용 손실", policy.max_loss, 0.),
    ] {
        let upper = if title == "최소 요구 수익률" {
            f64::INFINITY
        } else {
            100.
        };
        ensure!(
            value.is_none_or(|v| v.is_finite() && v >= lowest && v <= upper),
            "{title}에 유효한 백분율을 입력하세요."
        );
    }
    policy.required = policy
        .required
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let prior = latest::<PolicyVersion>(&tx, POLICY)?;
    if let Some(existing) = prior.as_ref().filter(|v| v.policy == policy) {
        return Ok(existing.clone());
    }
    let version = prior.map_or(1, |v| v.version.saturating_add(1));
    let saved = PolicyVersion {
        version,
        saved: now(),
        policy,
    };
    insert(&tx, &format!("{POLICY}{version:020}"), &saved)?;
    tx.commit()?;
    Ok(saved)
}

fn insert(conn: &Connection, key: &str, value: &impl Serialize) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2)",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

fn valid_date(value: &str) -> bool {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok_and(|date| date.to_string() == value)
}

fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.hyphenated().to_string() == value)
}

/// Preserve optimistic revision of the caller until the database transaction commits.
pub fn save(db: &mut Database, draft: &mut DecisionCase) -> Result<()> {
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let stored = write_case(&tx, draft, false)?;
    tx.commit()?;
    *draft = stored;
    Ok(())
}

fn write_case(
    tx: &Transaction<'_>,
    draft: &DecisionCase,
    force_revision: bool,
) -> Result<DecisionCase> {
    ensure!(uuid(&draft.id), "투자 검토의 식별자가 올바르지 않습니다.");
    let key = format!("{CASE}{}", draft.id);
    let current = read::<DecisionCase>(tx, &key)?;
    ensure!(
        current.as_ref().map_or(0, |case| case.revision) == draft.revision,
        "다른 곳에서 변경된 투자 검토입니다. 다시 열어 비교하세요."
    );
    if let Some(current) = &current {
        ensure!(
            draft.outcomes.starts_with(&current.outcomes),
            "이미 기록된 사후 검증은 보존됩니다. 새 검증 기록을 추가하세요."
        );
    }
    if draft.outcomes.len() > current.as_ref().map_or(0, |prior| prior.outcomes.len()) {
        let ids: BTreeSet<String> =
            read_series::<DecisionSnapshot>(tx, &format!("{SNAPSHOT}{}/", draft.id))?
                .into_iter()
                .map(|snap| snap.id)
                .collect();
        for review in &draft.outcomes {
            ensure!(
                ids.contains(&review.snapshot_id),
                "이 검토에 저장된 최종 판단을 연결하세요."
            );
            ensure!(
                !review.actual_results.trim().is_empty() || !review.process_notes.trim().is_empty(),
                "확인한 결과 또는 판단 과정의 평가를 기록하세요."
            );
        }
    }
    if !force_revision && current.as_ref().is_some_and(|case| case == draft) {
        return Ok(draft.clone());
    }
    let mut stored = draft.clone();
    stored.revision = stored
        .revision
        .checked_add(1)
        .context("투자 검토 버전 한도를 초과했습니다.")?;
    stored.updated = now();
    tx.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key,serde_json::to_string(&stored)?],
    )?;
    Ok(stored)
}

/// An approval is user initiated. Record potential exceptions explicitly and leave transaction
/// records and portfolio weights to their existing, independent tools.
pub fn approve(
    db: &mut Database,
    draft: &mut DecisionCase,
    approval: Approval,
) -> Result<DecisionSnapshot> {
    approve_checked(db, draft, approval, None)
}

pub(crate) fn approve_checked(
    db: &mut Database,
    draft: &mut DecisionCase,
    approval: Approval,
    expected_policy: Option<Option<u64>>,
) -> Result<DecisionSnapshot> {
    ensure!(!draft.title.trim().is_empty(), "검토 제목을 입력하세요.");
    ensure!(
        valid_date(&draft.date),
        "판단일을 YYYY-MM-DD 형식으로 입력하세요."
    );
    ensure!(
        !approval.reason.trim().is_empty(),
        "최종 판단 이유를 입력하세요."
    );
    ensure!(
        approval.next_review.is_empty() || valid_date(&approval.next_review),
        "재검토일을 YYYY-MM-DD 형식으로 입력하세요."
    );
    ensure!(uuid(&draft.id), "투자 검토의 식별자가 올바르지 않습니다.");

    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let raw: Option<String> = tx
        .query_row(
            "SELECT json FROM stocks WHERE id=?1 AND deleted=0",
            [&draft.stock_id],
            |r| r.get(0),
        )
        .optional()?;
    let raw = raw.context("등록된 종목을 연결하세요.")?;
    let stock: Stock = serde_json::from_str(&raw)?;
    let policy = latest::<PolicyVersion>(&tx, POLICY)?;
    ensure!(
        expected_policy
            .is_none_or(|expected| expected == policy.as_ref().map(|version| version.version)),
        "투자 원칙이 변경됐습니다. 최신 기준을 확인한 뒤 다시 승인하세요."
    );
    let issues = live_issues(&tx, draft, policy.as_ref().map(|version| &version.policy))?;
    let gates: BTreeSet<_> = issues.iter().map(|issue| issue.gate).collect();
    for (gate, reason) in &approval.exceptions {
        ensure!(
            gates.contains(gate) && !reason.trim().is_empty(),
            "예외 승인은 해당 위험이 미해결 상태이고 구체적인 이유가 있을 때만 기록할 수 있습니다."
        );
    }
    if !matches!(approval.action, FinalAction::Defer | FinalAction::Pass) {
        let open: Vec<_> = gates
            .iter()
            .filter(|gate| {
                draft.requires_exception(**gate, approval.action)
                    && !approval.exceptions.contains_key(gate)
            })
            .map(|g| g.label())
            .collect();
        if !open.is_empty() {
            bail!("아직 판단에 필요한 검증이 남았습니다 · {}", open.join(", "));
        }
    }

    let latest = latest::<DecisionSnapshot>(&tx, &format!("{SNAPSHOT}{}/", draft.id))?;
    let mut approved = draft.clone();
    approved.approval_draft = approval.clone();
    approved.next_review.clone_from(&approval.next_review);
    approved.stage = Stage::Decision;
    approved.stage_mut(Stage::Decision).status = StageStatus::Done;
    approved.status = match approval.action {
        FinalAction::Defer => ReviewStatus::Deferred,
        _ if !approval.next_review.is_empty() => ReviewStatus::Scheduled,
        _ => ReviewStatus::Decided,
    };
    let approved_at = now();
    let stored = write_case(&tx, &approved, true)?;
    let mut frozen = stored.clone();
    frozen.finance.freeze();
    let quote = frozen.quote.clone().filter(|quote| {
        quote.price.is_finite()
            && quote.price > 0.
            && valid_date(&quote.date)
            && !quote.source.trim().is_empty()
    });
    let snapshot = DecisionSnapshot {
        id: id(),
        approved_at,
        quote,
        approval,
        case: frozen,
        policy,
        issues,
        stock: Some(stock),
        prior: latest.map(|snapshot| snapshot.id),
    };
    insert(
        &tx,
        &format!(
            "{SNAPSHOT}{}/{:020}/{}",
            stored.id, stored.revision, snapshot.id
        ),
        &snapshot,
    )?;
    tx.commit()?;
    *draft = stored;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backup, domain::Document};

    fn fixture(db: &Database) -> Result<DecisionCase> {
        let stock = Stock {
            name: "합성 소재 기업".into(),
            ticker: "QA27".into(),
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let mut case = DecisionCase::new(stock.id);
        case.title = "소재 공급망 검토".into();
        case.date = "2026-12-04".into();
        Ok(case)
    }

    fn defer() -> Approval {
        Approval {
            reason: "수요와 공급 여력을 다시 확인한다.".into(),
            ..Approval::default()
        }
    }

    #[test]
    fn reduced_exposure_does_not_clear_risks_or_require_buy_only_exceptions() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut db = Database::open(directory.path())?;
        let mut case = fixture(&db)?;
        for &gate in Gate::ALL {
            case.gates.insert(
                gate,
                GateCheck {
                    state: GateState::Met,
                    reason: "확인".into(),
                },
            );
        }
        case.gates.insert(
            Gate::Portfolio,
            GateCheck {
                state: GateState::Unmet,
                reason: "현재 비중 초과".into(),
            },
        );
        let approval = Approval {
            action: FinalAction::NewBuy,
            ..defer()
        };
        assert!(approve(&mut db, &mut case, approval).is_err());
        let approval = Approval {
            action: FinalAction::Sell,
            ..defer()
        };
        let snapshot = approve(&mut db, &mut case, approval)?;
        assert!(snapshot
            .issues
            .iter()
            .any(|issue| issue.gate == Gate::Portfolio && issue.state == GateState::Unmet));
        assert!(snapshot.approval.exceptions.is_empty());
        Ok(())
    }

    #[test]
    fn distinct_sources_with_the_same_title_keep_their_own_issue() {
        let one = GateIssue::new(Gate::Evidence, GateState::Unknown, "같은 제목".into())
            .at(Stage::Evidence, "ref1");
        let other = GateIssue::new(Gate::Evidence, GateState::Unknown, "같은 제목".into())
            .at(Stage::Evidence, "ref2");
        assert_eq!(
            unique_issues([one.clone(), other.clone(), one.clone()]),
            vec![one, other]
        );
    }

    #[test]
    fn customised_order_keeps_the_review_and_approval_stages() {
        let mut review = DecisionCase {
            research_order: RESEARCH_STAGES.into_iter().rev().collect(),
            ..Default::default()
        };
        review.stage_mut(Stage::Start).status = StageStatus::Done;
        assert_eq!(review.transition().target, Stage::RedTeam);
        assert_eq!(
            review.ordered_stages()[11..],
            [Stage::Decision, Stage::Execution, Stage::Retrospective]
        );
        review.research_order = vec![Stage::Macro, Stage::Decision];
        assert_eq!(review.transition().target, Stage::Bias);
    }

    #[test]
    fn high_score_and_research_branch_do_not_satisfy_risk_gates() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut case = fixture(&db)?;
        case.score = Evaluation::example();
        for item in &mut case.score.entries {
            item.score = Some(5);
        }
        assert_eq!(case.score.summary().earned, Some(100.));
        assert_eq!(case.score.summary().coverage, 1.);
        case.stage = Stage::Thesis;
        case.stage_mut(Stage::Thesis).status = StageStatus::Research;
        assert_eq!(case.move_next().target, Stage::Evidence);
        assert_eq!(case.status, ReviewStatus::Research);
        case.gates.insert(
            Gate::Accounting,
            GateCheck {
                state: GateState::Unmet,
                reason: "회계 공시 확인 필요".into(),
            },
        );
        save(&mut db, &mut case)?;
        let buy = Approval {
            action: FinalAction::NewBuy,
            ..defer()
        };
        assert!(approve(&mut db, &mut case, buy.clone()).is_err());
        assert!(snapshots(&db, &case.id)?.is_empty());
        assert_eq!(load(&db, &case.id)?, case);

        let mut exception = buy;
        let issues = case.live_issues(&db, None)?;
        for issue in issues {
            exception.exceptions.insert(
                issue.gate,
                "사용자가 자료 공백을 확인했고 제한된 규모에서만 실행할 계획.".into(),
            );
        }
        let snapshot = approve(&mut db, &mut case, exception.clone())?;
        assert_eq!(snapshot.approval.exceptions, exception.exceptions);
        assert!(snapshot
            .issues
            .iter()
            .any(|i| i.gate == Gate::Accounting && i.state == GateState::Unmet));
        assert_eq!(case.status, ReviewStatus::Decided);
        Ok(())
    }

    #[test]
    fn approval_is_atomic_and_drafts_compare_revisions() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut case = fixture(&db)?;
        save(&mut db, &mut case)?;
        let mut stale = case.clone();
        case.title = "수정한 제목".into();
        save(&mut db, &mut case)?;
        stale.title = "다른 세션".into();
        assert!(save(&mut db, &mut stale).is_err());
        assert_eq!(stale.revision, 1);
        assert!(approve(&mut db, &mut stale, defer()).is_err());

        db.conn.execute_batch("CREATE TRIGGER fail_snapshot BEFORE INSERT ON settings
            WHEN NEW.key LIKE 'decision-approval-v1/%' BEGIN SELECT RAISE(ABORT,'disk write simulation'); END;")?;
        assert!(approve(&mut db, &mut case, defer()).is_err());
        assert_eq!(case.revision, 2);
        assert_eq!(load(&db, &case.id)?, case);
        assert!(snapshots(&db, &case.id)?.is_empty());
        db.conn.execute_batch("DROP TRIGGER fail_snapshot;")?;

        let first = approve(&mut db, &mut case, defer())?;
        let second = approve(&mut db, &mut case, defer())?;
        assert_eq!(second.prior.as_deref(), Some(first.id.as_str()));
        assert!(second.case.revision > first.case.revision);
        assert_eq!(snapshots(&db, &case.id)?, vec![second, first]);
        Ok(())
    }

    #[test]
    fn existing_judgment_and_changed_sources_survive_backup_and_reopening() -> Result<()> {
        let source = tempfile::tempdir()?;
        let target = tempfile::tempdir()?;
        let backups = tempfile::tempdir()?;
        let mut database = Database::open(source.path())?;
        let mut old = Document::new(Kind::Decision);
        old.title = "0.26 투자 판단".into();
        old.body = "## 당시 가정\n\n원본 판단 기록".into();
        database.save_document(&old, "이전 형식")?;
        assert!(list(&database, None)?.is_empty());

        let mut thesis = Document::new(Kind::Thesis);
        thesis.title = "재고 감소".into();
        thesis.body = "월별 재고가 감소할 것으로 본다.".into();
        database.save_document(&thesis, "첫 가설")?;
        let mut case = fixture(&database)?;
        case.thesis = Some(source_reference(&database, SourceKind::Thesis, &thesis.id)?);
        assert_eq!(
            reference_status(&database, case.thesis.as_ref().unwrap())?,
            ReferenceStatus::Current
        );
        let model = Policy {
            name: "위험 기록".into(),
            max_position: Some(10.),
            ..Policy::default()
        };
        let policy = save_policy(&mut database, model)?;
        let prior = approve(&mut database, &mut case, defer())?;
        let original_id = prior.id.clone();
        thesis.status = "반증됨".into();
        thesis.updated = now();
        database.save_document(&thesis, "가설 무효화")?;
        assert_eq!(
            reference_status(&database, case.thesis.as_ref().unwrap())?,
            ReferenceStatus::Changed
        );
        let live = case.live_issues(&database, Some(&policy.policy))?;
        assert!(live
            .iter()
            .any(|issue| issue.gate == Gate::Thesis && issue.state == GateState::Unmet));

        case.outcomes.push(PostReview {
            snapshot_id: original_id.clone(),
            recorded: now(),
            actual_results: "수요가 기대 이하였다.".into(),
            ..PostReview::default()
        });
        save(&mut database, &mut case)?;
        case.outcomes[0].actual_results = "이미 제출한 평가 수정".into();
        assert!(save(&mut database, &mut case).is_err());

        let folder = backups.path().join("out");
        let zip = backup::create(&database, &folder, 3)?;
        let mut restored = Database::open(target.path())?;
        backup::restore(&mut restored, &zip.path, &target.path().join("previous"))?;
        assert_eq!(restored.document(&old.id)?.body, old.body);
        assert_eq!(restored.versions(&old.id)?.len(), 1);
        assert_eq!(list(&restored, Some(&prior.case.stock_id))?.len(), 1);
        let reopened = load(&restored, &case.id)?;
        assert_eq!(reopened.outcomes[0].snapshot_id, original_id);
        assert_eq!(reopened.outcomes[0].actual_results, "수요가 기대 이하였다.");
        assert_eq!(snapshots(&restored, &case.id)?, vec![prior]);
        restored.integrity()?;
        Ok(())
    }
}

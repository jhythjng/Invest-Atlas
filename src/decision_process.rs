use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::OnceLock,
};

pub const MAX_SCORE: u8 = 5;
pub const MAX_QUESTIONS: usize = 40;
pub const MAX_WEIGHT: u16 = 100;
pub const WEIGHT_STEP: u16 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Buy,
    Sell,
    Hold,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::Buy, Self::Sell, Self::Hold];

    pub fn key(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
            Self::Hold => "hold",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Buy => "매수",
            Self::Sell => "매도",
            Self::Hold => "보유",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::Buy => "Buy",
            Self::Sell => "Sell",
            Self::Hold => "Hold",
        }
    }

    pub fn questions(self) -> &'static [Question] {
        match self {
            Self::Buy => &BUY,
            Self::Sell => &SELL,
            Self::Hold => &HOLD,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Buy => 0,
            Self::Sell => 1,
            Self::Hold => 2,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Question {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub prompt: &'static str,
    pub weight: u16,
}

impl Question {
    pub fn points(self, score: u8) -> u16 {
        weighted_points(self.weight, score)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionSpec {
    pub id: String,
    pub group: String,
    pub title: String,
    pub prompt: String,
    pub weight: u16,
}

impl QuestionSpec {
    pub fn new(
        group: impl Into<String>,
        title: impl Into<String>,
        prompt: impl Into<String>,
        weight: u16,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            group: group.into(),
            title: title.into(),
            prompt: prompt.into(),
            weight,
        }
    }

    pub fn points(&self, score: u8) -> u16 {
        weighted_points(self.weight, score)
    }
}

impl From<Question> for QuestionSpec {
    fn from(question: Question) -> Self {
        Self {
            id: question.id.into(),
            group: question.group.into(),
            title: question.title.into(),
            prompt: question.prompt.into(),
            weight: question.weight,
        }
    }
}

fn weighted_points(weight: u16, score: u8) -> u16 {
    (u32::from(score.min(MAX_SCORE)) * u32::from(weight) / u32::from(MAX_SCORE)) as u16
}

pub fn default_questions(action: Action) -> &'static [QuestionSpec] {
    static QUESTIONS: OnceLock<[Vec<QuestionSpec>; 3]> = OnceLock::new();
    &QUESTIONS.get_or_init(|| {
        Action::ALL.map(|action| {
            action
                .questions()
                .iter()
                .copied()
                .map(QuestionSpec::from)
                .collect()
        })
    })[action.index()]
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestionnaireTemplates {
    #[serde(skip_serializing_if = "Option::is_none")]
    buy: Option<Vec<QuestionSpec>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sell: Option<Vec<QuestionSpec>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hold: Option<Vec<QuestionSpec>>,
}

impl QuestionnaireTemplates {
    pub fn default_questions(action: Action) -> &'static [QuestionSpec] {
        default_questions(action)
    }

    pub fn questions(&self, action: Action) -> &[QuestionSpec] {
        let custom = match action {
            Action::Buy => &self.buy,
            Action::Sell => &self.sell,
            Action::Hold => &self.hold,
        };
        custom
            .as_deref()
            .unwrap_or_else(|| default_questions(action))
    }

    pub fn set_questions(
        &mut self,
        action: Action,
        mut questions: Vec<QuestionSpec>,
    ) -> Result<(), TemplateError> {
        if !(1..=MAX_QUESTIONS).contains(&questions.len()) {
            return Err(TemplateError::Count);
        }
        for question in &mut questions {
            question.id = question.id.trim().to_owned();
            question.title = question.title.trim().to_owned();
            question.group = if question.group.trim().is_empty() {
                "점검 항목".into()
            } else {
                question.group.trim().to_owned()
            };
            question.prompt = question.prompt.trim().to_owned();
        }
        let mut ids = BTreeSet::new();
        for (index, question) in questions.iter().enumerate() {
            let row = index + 1;
            if question.id.is_empty() {
                return Err(TemplateError::MissingId(row));
            }
            if !ids.insert(question.id.as_str()) {
                return Err(TemplateError::DuplicateId(row));
            }
            if question.title.is_empty() {
                return Err(TemplateError::MissingTitle(row));
            }
            if !(WEIGHT_STEP..=MAX_WEIGHT).contains(&question.weight)
                || !question.weight.is_multiple_of(WEIGHT_STEP)
            {
                return Err(TemplateError::InvalidWeight(row));
            }
        }
        *self.custom_mut(action) = Some(questions);
        Ok(())
    }

    pub fn reset(&mut self, action: Action) {
        *self.custom_mut(action) = None;
    }

    fn custom_mut(&mut self, action: Action) -> &mut Option<Vec<QuestionSpec>> {
        match action {
            Action::Buy => &mut self.buy,
            Action::Sell => &mut self.sell,
            Action::Hold => &mut self.hold,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateError {
    Count,
    MissingId(usize),
    DuplicateId(usize),
    MissingTitle(usize),
    InvalidWeight(usize),
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Count => write!(f, "질문은 1개부터 {MAX_QUESTIONS}개까지 저장할 수 있습니다."),
            Self::MissingId(row) => write!(f, "{row}번째 질문의 식별자가 없습니다."),
            Self::DuplicateId(row) => write!(f, "{row}번째 질문의 식별자가 앞 질문과 같습니다."),
            Self::MissingTitle(row) => write!(f, "{row}번째 질문 제목을 입력하세요."),
            Self::InvalidWeight(row) => write!(
                f,
                "{row}번째 질문의 배점은 {WEIGHT_STEP}점부터 {MAX_WEIGHT}점까지 {WEIGHT_STEP}점 단위로 입력하세요.",
            ),
        }
    }
}

impl std::error::Error for TemplateError {}

const THESIS: &str = "판단 가설";
const EVIDENCE: &str = "근거와 가격";
const RISKS: &str = "위험과 대안";
const PLAN: &str = "실행과 재검토";

const fn question(
    id: &'static str,
    group: &'static str,
    title: &'static str,
    prompt: &'static str,
    weight: u16,
) -> Question {
    Question {
        id,
        group,
        title,
        prompt,
        weight,
    }
}

const BUY: [Question; 10] = [
    question(
        "buy_thesis",
        THESIS,
        "투자 가설과 기간",
        "어떤 변화가 어느 기간에 기업의 현금흐름이나 경쟁력에 영향을 주나요? 가설을 한 문장으로 설명해 보세요.",
        10,
    ),
    question(
        "buy_driver",
        THESIS,
        "가격에 반영되지 않은 요인",
        "현재 가격에 이미 반영됐다고 보는 기대는 무엇인가요? 시장의 기대와 내 판단이 다른 이유를 확인할 수 있나요?",
        10,
    ),
    question(
        "buy_quality",
        EVIDENCE,
        "사업과 재무의 질",
        "최근 공시에서 이익과 현금흐름, 부채 상환 능력, 경쟁력의 근거를 확인했나요? 자료와 기준일을 남겨 보세요.",
        10,
    ),
    question(
        "buy_range",
        EVIDENCE,
        "가격과 시나리오",
        "현재 가격을 보수·기준·낙관 시나리오의 가치 범위와 비교했나요? 가장 민감한 가정과 가격 여유를 적어 보세요.",
        15,
    ),
    question(
        "buy_downside",
        RISKS,
        "최악의 경우와 감내 범위",
        "가설이 틀렸을 때 예상하는 손실 범위는 얼마인가요? 매매 유동성·급격한 가격 변동을 포함해 감내 범위를 판단했나요?",
        15,
    ),
    question(
        "buy_exposure",
        RISKS,
        "포트폴리오 집중도",
        "매수 후 종목·산업·환율 노출은 어떻게 바뀌나요? 같은 위험을 가진 기존 종목까지 포함했나요?",
        10,
    ),
    question(
        "buy_alternative",
        RISKS,
        "대기와 다른 투자 대안",
        "지금 사는 경우와 가격 또는 실적을 더 기다리는 경우, 다른 후보에 자금을 쓰는 경우를 비교했나요?",
        10,
    ),
    question(
        "buy_size",
        PLAN,
        "진입 가격과 비중",
        "진입 가격 범위, 목표 비중과 최대 비중을 정했나요? 분할 여부와 거래 비용·체결 가능성도 고려했나요?",
        10,
    ),
    question(
        "buy_invalidation",
        PLAN,
        "가설이 틀렸다고 판단할 조건",
        "어떤 수치나 사건이 나타나면 매수를 중단하거나 기존 가설을 다시 검토할 건가요?",
        5,
    ),
    question(
        "buy_recheck",
        PLAN,
        "다음 점검과 기록",
        "다음 확인 날짜와 자료가 정해졌나요? 최근 상승이나 뉴스에 반응한 충동을 다시 점검했나요?",
        5,
    ),
];

const SELL: [Question; 10] = [
    question(
        "sell_reason",
        THESIS,
        "매도 이유",
        "가설 훼손, 가치 실현, 비중 조정, 현금 필요 중 무엇이 매도 이유인가요? 보유할 때 세운 계획과 비교했나요?",
        10,
    ),
    question(
        "sell_thesis",
        THESIS,
        "가설을 바꾼 사실",
        "처음 투자한 이유 중 달라진 것을 확인했나요? 단기 주가 움직임과 기업의 실제 변화를 따로 기록해 보세요.",
        10,
    ),
    question(
        "sell_confirmation",
        EVIDENCE,
        "매도 근거의 확인",
        "공시나 실적 등 확인할 수 있는 자료가 여러 방향에서 판단을 뒷받침하나요? 일회성 요인이나 반대 증거를 살폈나요?",
        10,
    ),
    question(
        "sell_residual",
        EVIDENCE,
        "남은 상승 가능성과 하락 위험",
        "현재 가격에서 매도 후 놓칠 수 있는 상승과 보유를 지속할 때의 하락을 각각 추정했나요?",
        15,
    ),
    question(
        "sell_choices",
        RISKS,
        "전량 매도·일부 축소·보유 비교",
        "전량 매도, 일부 축소, 보유를 계속하는 경우 각각 포트폴리오와 손실 가능성이 어떻게 바뀌나요?",
        15,
    ),
    question(
        "sell_cost",
        RISKS,
        "세금과 체결 비용",
        "세금, 수수료, 스프레드, 주문 규모와 매매 유동성을 고려한 실제 처분 금액을 확인했나요?",
        10,
    ),
    question(
        "sell_redeploy",
        RISKS,
        "매도 후 자금과 위험",
        "매도 자금을 현금으로 둘지 다른 자산으로 옮길지 비교했나요? 변경 후 집중도나 환율 노출은 어떻게 달라지나요?",
        10,
    ),
    question(
        "sell_execution",
        PLAN,
        "매도 수량과 실행 조건",
        "줄이려는 비중, 주문 규모와 가격 범위, 분할 여부를 정했나요? 공시 일정이나 유동성에 따른 대응 기준이 있나요?",
        10,
    ),
    question(
        "sell_pause",
        PLAN,
        "매도 계획을 다시 볼 조건",
        "어떤 반대 증거나 새로운 정보가 나오면 매도를 미루거나 비중을 다시 정할 건가요?",
        5,
    ),
    question(
        "sell_review",
        PLAN,
        "사후 점검 기준",
        "매도 뒤 무엇을 확인할지 정했나요? 가격 결과와 당시 판단의 질을 나눠 평가할 수 있나요?",
        5,
    ),
];

const HOLD: [Question; 10] = [
    question(
        "hold_thesis",
        THESIS,
        "보유 가설의 유효성",
        "최초 투자 가설을 현재 정보로 다시 설명할 수 있나요? 새로 투자한다면 같은 가설을 채택할지 생각해 보세요.",
        10,
    ),
    question(
        "hold_milestones",
        THESIS,
        "기간과 진행 상황",
        "기대하던 변화가 정한 기간 안에 진행 중인가요? 확인할 수 있는 중간 지표를 정했나요?",
        10,
    ),
    question(
        "hold_health",
        EVIDENCE,
        "최근 사업과 재무 상태",
        "최근 공시에서 현금흐름, 부채, 경쟁 환경과 주요 지표의 변화를 확인했나요?",
        10,
    ),
    question(
        "hold_value",
        EVIDENCE,
        "현재 가격의 기대 보상",
        "매수가 대신 현재 가격을 기준으로 향후 보상과 손실 가능성을 다시 비교했나요?",
        15,
    ),
    question(
        "hold_concentration",
        RISKS,
        "현재 집중도와 손실 감내",
        "종목, 업종, 환율 등 위험이 겹쳐도 현재 비중을 감내할 수 있나요? 필요할 때 줄일 유동성이 충분한가요?",
        15,
    ),
    question(
        "hold_opportunity",
        RISKS,
        "보유의 기회비용",
        "현재 비중을 유지하는 경우와 일부 줄이거나 다른 투자·현금으로 전환하는 경우를 비교했나요?",
        10,
    ),
    question(
        "hold_bias",
        RISKS,
        "보유 편향과 반대 증거",
        "손익분기점에 대한 집착이나 기존 보유 때문에 판단을 미루고 있지 않나요? 보유에 가장 불리한 증거를 적어 보세요.",
        10,
    ),
    question(
        "hold_monitor",
        PLAN,
        "계속 확인할 지표",
        "어떤 실적, 발주, 현금흐름 지표를 어떤 빈도로 확인할 건가요? 허용 범위를 정했나요?",
        10,
    ),
    question(
        "hold_resize",
        PLAN,
        "비중을 바꿀 조건",
        "어떤 가격, 비중, 공시 또는 가설 변화에서 추가 매수나 비중 축소 검토를 시작할 건가요?",
        5,
    ),
    question(
        "hold_review",
        PLAN,
        "다음 판단 시점",
        "다음 실적 발표나 정기 점검일을 정했나요? 그 전에 어떤 사건이 발생하면 다시 열어 볼 건가요?",
        5,
    ),
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<u8>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Answer {
    pub fn valid_score(&self) -> Option<u8> {
        self.score.filter(|score| *score <= MAX_SCORE)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Assessment {
    /// The exact prompts and weights in use when this record was created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<QuestionSpec>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, Answer>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub conclusion: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub recheck_condition: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub review_date: String,
    /// Time of the most recent explicit snapshot. Later draft edits do not change it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub last_snapshot: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_conclusion: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub snapshot_market: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<Outcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub recorded: String,
    pub snapshot: String,
    pub expectation: String,
    pub observed: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub market: String,
}

impl Assessment {
    pub fn questions(&self, action: Action) -> &[QuestionSpec] {
        self.questions
            .as_deref()
            .unwrap_or_else(|| default_questions(action))
    }

    pub fn answer(&self, id: &str) -> Option<&Answer> {
        self.answers.get(id)
    }

    pub fn answer_mut(&mut self, id: &str) -> &mut Answer {
        self.answers.entry(id.to_owned()).or_default()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.answers
            .values()
            .all(|answer| *answer == Answer::default())
            && self.conclusion.is_empty()
            && self.recheck_condition.is_empty()
            && self.review_date.is_empty()
            && self.reviews.is_empty()
            && self.last_snapshot.is_empty()
    }

    fn is_unrecorded(&self) -> bool {
        self.questions.is_none() && self.is_empty()
    }

    pub fn summary(&self, action: Action) -> ScoreSummary {
        let mut summary = ScoreSummary::default();
        for question in self.questions(action) {
            summary.possible = summary.possible.saturating_add(question.weight);
            summary.total += 1;
            if let Some(score) = self.answer(&question.id).and_then(Answer::valid_score) {
                summary.earned = summary.earned.saturating_add(question.points(score));
                summary.assessed_possible =
                    summary.assessed_possible.saturating_add(question.weight);
                summary.answered += 1;
            }
        }
        summary
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScoreSummary {
    pub earned: u16,
    pub possible: u16,
    pub assessed_possible: u16,
    pub answered: usize,
    pub total: usize,
}

impl ScoreSummary {
    pub fn complete(self) -> bool {
        self.total != 0 && self.total == self.answered
    }

    pub fn assessed_percent(self) -> Option<f32> {
        (self.assessed_possible != 0)
            .then(|| 100. * f32::from(self.earned) / f32::from(self.assessed_possible))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionProcess {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(skip_serializing_if = "Assessment::is_unrecorded")]
    pub buy: Assessment,
    #[serde(skip_serializing_if = "Assessment::is_unrecorded")]
    pub sell: Assessment,
    #[serde(skip_serializing_if = "Assessment::is_unrecorded")]
    pub hold: Assessment,
}

impl DecisionProcess {
    pub fn from_templates(templates: &QuestionnaireTemplates) -> Self {
        let mut process = Self::default();
        for action in Action::ALL {
            process.assessment_mut(action).questions = Some(templates.questions(action).to_vec());
        }
        process
    }

    pub fn assessment(&self, action: Action) -> &Assessment {
        match action {
            Action::Buy => &self.buy,
            Action::Sell => &self.sell,
            Action::Hold => &self.hold,
        }
    }

    pub fn assessment_mut(&mut self, action: Action) -> &mut Assessment {
        match action {
            Action::Buy => &mut self.buy,
            Action::Sell => &mut self.sell,
            Action::Hold => &mut self.hold,
        }
    }

    pub fn append_markdown(&self, output: &mut String) {
        use std::fmt::Write as _;

        for action in Action::ALL {
            let assessment = self.assessment(action);
            let selected = self.action == Some(action);
            if assessment.is_empty() && !selected {
                continue;
            }
            let summary = assessment.summary(action);
            let status = if selected { " · 선택한 검토" } else { "" };
            let progress = if summary.complete() {
                ""
            } else {
                " · 작성 중"
            };
            let _ = write!(
                output,
                "\n## 투자 의사결정 · {}{status}\n\n점수 {}/{}점{progress} · 평가 {}/{}개\n\n",
                action.label(),
                summary.earned,
                summary.possible,
                summary.answered,
                summary.total,
            );
            for review in &assessment.reviews {
                let _ = writeln!(
                    output,
                    "### 사후 검증 · {}\n\n판단 시점 {}\n\n당시 예상 · {}\n\n확인한 결과 · {}\n",
                    review.recorded, review.snapshot, review.expectation, review.observed
                );
                for field in [&review.market, &review.category] {
                    if !field.is_empty() {
                        let _ = writeln!(output, "{field}\n");
                    }
                }
            }
            for question in assessment.questions(action) {
                let Some(answer) = assessment.answer(&question.id) else {
                    continue;
                };
                if answer.score.is_none() && answer.note.is_empty() {
                    continue;
                }
                let score = match answer.valid_score() {
                    Some(score) => format!(
                        "{score}/{MAX_SCORE} · {}/{}점",
                        question.points(score),
                        question.weight,
                    ),
                    None => "미평가".to_string(),
                };
                let _ = writeln!(
                    output,
                    "### {}\n\n{}\n\n{score}\n\n{}\n",
                    question.title, question.prompt, answer.note,
                );
            }
            for (label, value) in [
                ("결론 및 실행 계획", &assessment.conclusion),
                ("판단을 다시 검토할 조건", &assessment.recheck_condition),
                ("다음 검토일", &assessment.review_date),
                ("마지막 판단 스냅샷", &assessment.last_snapshot),
                ("저장 시 확인 가능한 시세", &assessment.snapshot_market),
            ] {
                if !value.is_empty() {
                    let _ = writeln!(output, "### {label}\n\n{value}\n");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Document, Kind};
    use std::collections::BTreeSet;

    #[test]
    fn each_path_totals_one_hundred_and_has_distinct_question_ids() {
        let mut ids = BTreeSet::new();
        for action in Action::ALL {
            let mut assessment = Assessment::default();
            assert_eq!(assessment.summary(action).assessed_percent(), None);
            for question in action.questions() {
                assert!(ids.insert(question.id));
                assert_eq!(question.weight % u16::from(MAX_SCORE), 0);
                assessment.answer_mut(question.id).score = Some(MAX_SCORE);
            }
            let summary = assessment.summary(action);
            assert_eq!(summary.earned, 100);
            assert_eq!(summary.possible, 100);
            assert_eq!(summary.assessed_percent(), Some(100.));
            assert!(summary.complete());
            assert_eq!(
                serde_json::to_value(action).unwrap().as_str(),
                Some(action.key())
            );
            for question in action.questions() {
                assessment.answer_mut(question.id).score = Some(0);
            }
            let lowest = assessment.summary(action);
            assert!(lowest.complete());
            assert_eq!(lowest.assessed_percent(), Some(0.));
        }
    }

    #[test]
    fn unscored_answers_only_earn_points_after_scoring() {
        let mut assessment = Assessment::default();
        assessment.answer_mut("buy_thesis").score = Some(0);
        assessment.answer_mut("buy_driver").note = "공시 대기".into();
        assessment.answer_mut("buy_quality").score = Some(3);
        assessment.answer_mut("buy_range").score = Some(u8::MAX);
        assessment.answer_mut("unknown_future_question").score = Some(MAX_SCORE);
        assert_eq!(
            assessment.summary(Action::Buy),
            ScoreSummary {
                earned: 6,
                possible: 100,
                assessed_possible: 20,
                answered: 2,
                total: 10,
            }
        );
        assert_eq!(
            assessment.summary(Action::Buy).assessed_percent(),
            Some(30.)
        );
        assert_eq!(assessment.summary(Action::Sell).answered, 0);
        assert!(!assessment.summary(Action::Buy).complete());
    }

    #[test]
    fn old_document_and_independent_action_drafts_round_trip() -> anyhow::Result<()> {
        let mut original = Document::new(Kind::Decision);
        original.facts = "이전에 저장한 확인 항목".into();
        assert!(original.decision_process.is_some());
        original.decision_process = None;
        let raw = serde_json::to_value(&original)?;
        assert!(raw.get("decision_process").is_none());
        let mut document: Document = serde_json::from_value(raw)?;
        assert_eq!(document, original);

        let process = document.decision_process.insert(DecisionProcess {
            action: Some(Action::Sell),
            ..DecisionProcess::default()
        });
        process.buy.answer_mut("buy_range").note = "매수 검토 코멘트".into();
        process.sell.answer_mut("sell_cost").score = Some(MAX_SCORE);
        process.sell.review_date = "2026-12-10".into();
        process.sell.last_snapshot = "2026-11-27T23:00:00Z".into();
        process.hold.conclusion = "실적 이후 확인".into();
        let json = serde_json::to_string(&document)?;
        assert_eq!(serde_json::from_str::<Document>(&json)?, document);
        let markdown = document.markdown();
        assert!(markdown.contains("이전에 저장한 확인 항목"));
        assert!(markdown.contains("매수 검토 코멘트"));
        assert!(markdown.contains("매도 · 선택한 검토"));
        assert!(markdown.contains("점수 10/100점"));
        assert!(markdown.contains("2026-12-10"));
        assert!(markdown.contains("2026-11-27T23:00:00Z"));
        assert!(markdown.contains("실적 이후 확인"));
        Ok(())
    }

    #[test]
    fn edits_change_future_assessments_and_keep_archived_prompts_and_weights() -> anyhow::Result<()>
    {
        let mut templates = QuestionnaireTemplates::default();
        let mut first = QuestionSpec::new("내 기준", "원래 질문", "원래 근거", 15);
        let second = QuestionSpec::new("내 기준", "두 번째 질문", "", 25);
        templates.set_questions(Action::Buy, vec![first.clone(), second])?;

        let mut previous = DecisionProcess::from_templates(&templates);
        previous.action = Some(Action::Buy);
        let answer = previous.buy.answer_mut(&first.id);
        answer.score = Some(4);
        answer.note = "당시 내 판단".into();
        let serialized = serde_json::to_string(&previous)?;
        let reopened: DecisionProcess = serde_json::from_str(&serialized)?;
        assert_eq!(reopened, previous);
        assert!(reopened.sell.is_empty());
        assert!(reopened.sell.questions.is_some());
        assert!(reopened.hold.is_empty());
        assert!(reopened.hold.questions.is_some());

        first.title = "고친 질문".into();
        first.prompt = "고친 근거".into();
        first.weight = 10;
        templates.set_questions(Action::Buy, vec![first.clone()])?;
        let current = DecisionProcess::from_templates(&templates);
        assert_eq!(reopened.buy.questions(Action::Buy)[0].title, "원래 질문");
        assert_eq!(current.buy.questions(Action::Buy)[0].title, "고친 질문");
        assert_eq!(current.buy.questions(Action::Buy)[0].id, first.id);
        assert_eq!(reopened.buy.summary(Action::Buy).earned, 12);
        assert_eq!(reopened.buy.summary(Action::Buy).possible, 40);
        assert_eq!(current.buy.summary(Action::Buy).earned, 0);
        assert_eq!(current.buy.summary(Action::Buy).possible, 10);
        let mut markdown = String::new();
        reopened.append_markdown(&mut markdown);
        assert!(markdown.contains("원래 질문"));
        assert!(markdown.contains("원래 근거"));
        assert!(markdown.contains("당시 내 판단"));
        assert!(markdown.contains("점수 12/40점"));
        assert!(!markdown.contains("고친 질문"));
        Ok(())
    }

    #[test]
    fn old_json_uses_original_defaults_and_invalid_edits_leave_preferences_unchanged(
    ) -> anyhow::Result<()> {
        let old: DecisionProcess = serde_json::from_str(
            r#"{"action":"sell","sell":{"answers":{"sell_reason":{"score":4,"note":"이전 판단"}}}}"#,
        )?;
        assert!(old.sell.questions.is_none());
        assert_eq!(old.sell.summary(Action::Sell).earned, 8);
        assert_eq!(old.sell.summary(Action::Sell).possible, 100);

        let mut templates: QuestionnaireTemplates = serde_json::from_str("{}")?;
        assert_eq!(
            templates.questions(Action::Sell),
            default_questions(Action::Sell)
        );
        let mut edited = QuestionSpec::new(" ", " 재검토 질문 ", " 자료 확인 ", 30);
        assert_eq!(
            templates.set_questions(Action::Sell, vec![edited.clone(), edited.clone()]),
            Err(TemplateError::DuplicateId(2))
        );
        edited.weight = 12;
        assert_eq!(
            templates.set_questions(Action::Sell, vec![edited.clone()]),
            Err(TemplateError::InvalidWeight(1))
        );
        assert_eq!(templates.questions(Action::Sell).len(), 10);
        edited.weight = 30;
        templates.set_questions(Action::Sell, vec![edited])?;
        let stored: QuestionnaireTemplates =
            serde_json::from_str(&serde_json::to_string(&templates)?)?;
        assert_eq!(templates, stored);
        assert_eq!(stored.questions(Action::Sell)[0].title, "재검토 질문");
        assert_eq!(stored.questions(Action::Sell)[0].prompt, "자료 확인");
        assert_eq!(stored.questions(Action::Sell)[0].group, "점검 항목");
        assert_eq!(
            stored.questions(Action::Buy),
            default_questions(Action::Buy)
        );
        templates.reset(Action::Sell);
        assert_eq!(
            templates.questions(Action::Sell),
            default_questions(Action::Sell)
        );
        assert_eq!(old.sell.summary(Action::Sell).earned, 8);
        Ok(())
    }
}

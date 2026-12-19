//! 판단 나침반: 감정·거시경제·유동성·정책·산업·기업·가격·위험 질문에 답한 내용을
//! 매도 ← 보유 → 매수 한 축으로 모은다.
//!
//! 점수는 사용자가 입력한 답을 같은 기준으로 비교하는 도구다. 답하지 않은 질문은
//! 0점이 아니라 미응답으로 계산에서 빠지고, 응답 비율이 낮으면 판정을 보류한다.
//! 답은 질문 ID별로 투자 검토 안에 저장되므로 승인 스냅샷이 당시 답을 그대로 보존한다.
use crate::decision_engine::FinalAction;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Each answer sits on a five-step scale from -2 (strongly toward selling) to +2.
pub const MAX_ANSWER: i8 = 2;
/// Share of the directional weight that must be answered before a verdict is shown.
pub const MIN_COVERAGE: f32 = 0.5;
/// Emotion temperature (0–100) from which the verdict carries a cooling-off warning.
pub const EMOTION_ALERT: u8 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Factor {
    Emotion,
    Macro,
    Liquidity,
    Policy,
    Industry,
    Company,
    Valuation,
    Risk,
}

impl Factor {
    pub const ALL: [Self; 8] = [
        Self::Emotion,
        Self::Macro,
        Self::Liquidity,
        Self::Policy,
        Self::Industry,
        Self::Company,
        Self::Valuation,
        Self::Risk,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Emotion => "감정 점검",
            Self::Macro => "거시경제",
            Self::Liquidity => "유동성·수급",
            Self::Policy => "정치·정책",
            Self::Industry => "산업",
            Self::Company => "기업",
            Self::Valuation => "가격·가치",
            Self::Risk => "위험 관리",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::Emotion => "감정",
            Self::Macro => "거시",
            Self::Liquidity => "유동성",
            Self::Policy => "정책",
            Self::Industry => "산업",
            Self::Company => "기업",
            Self::Valuation => "가격",
            Self::Risk => "위험",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::Emotion => {
                "판단 전에 지금 감정이 결정을 밀고 있지 않은지 먼저 확인합니다. 이 답은 방향이 아니라 감정 온도에만 쓰입니다."
            }
            Self::Macro => "금리·경기·환율·물가가 이 투자에 순풍인지 역풍인지 답합니다.",
            Self::Liquidity => "시장에 도는 돈과 이 종목의 수급, 실제로 사고팔 수 있는 거래량을 봅니다.",
            Self::Policy => "규제, 지정학·무역 갈등, 선거 같은 정치 일정이 만드는 영향을 봅니다.",
            Self::Industry => "산업의 수요·공급·사이클·판가가 어느 쪽으로 움직이는지 봅니다.",
            Self::Company => "실적, 재무 안정성, 경쟁우위, 경영진, 처음 세운 가설을 점검합니다.",
            Self::Valuation => "가격이 가치보다 싼지, 시장 기대가 과한지, 가격을 움직일 계기가 있는지 봅니다.",
            Self::Risk => "틀렸을 때의 손실, 포트폴리오 집중, 기대 보상과 위험의 균형을 봅니다.",
        }
    }

    /// Share of the verdict in percent. The emotion check only sets the temperature.
    pub const fn weight(self) -> u16 {
        match self {
            Self::Emotion => 0,
            Self::Macro => 12,
            Self::Liquidity => 12,
            Self::Policy => 8,
            Self::Industry => 15,
            Self::Company => 20,
            Self::Valuation => 18,
            Self::Risk => 15,
        }
    }

    pub const fn directional(self) -> bool {
        !matches!(self, Self::Emotion)
    }

    pub fn prompts(self) -> impl Iterator<Item = &'static Prompt> {
        PROMPTS.iter().filter(move |prompt| prompt.factor == self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub id: &'static str,
    pub factor: Factor,
    /// Short name used in result lists.
    pub title: &'static str,
    pub question: &'static str,
    pub hint: &'static str,
    /// Labels for the answers -2, -1, 0, +1 and +2.
    pub scale: [&'static str; 5],
    /// Relative weight within its factor.
    pub weight: u8,
    /// The most negative answer is a red flag that caps the verdict at reducing.
    pub critical: bool,
}

const FEELING: [&str; 5] = ["전혀 아니다", "아니다", "보통", "그렇다", "매우 그렇다"];
const EFFECT: [&str; 5] = ["매우 불리", "불리", "중립", "유리", "매우 유리"];
const TREND: [&str; 5] = ["크게 악화", "악화", "변화 없음", "개선", "크게 개선"];

const fn prompt(
    id: &'static str,
    factor: Factor,
    title: &'static str,
    question: &'static str,
    hint: &'static str,
    scale: [&'static str; 5],
    weight: u8,
) -> Prompt {
    Prompt {
        id,
        factor,
        title,
        question,
        hint,
        scale,
        weight,
        critical: false,
    }
}

/// Marks a question whose worst answer caps the verdict.
const fn critical(mut prompt: Prompt) -> Prompt {
    prompt.critical = true;
    prompt
}

pub static PROMPTS: [Prompt; 29] = [
    prompt(
        "emo_rush",
        Factor::Emotion,
        "서두르는 마음",
        "최근 가격이 크게 움직여서 서둘러 결정하고 싶나요?",
        "급등·급락 직후라면 하루 쉬고 같은 질문에 다시 답해 보세요.",
        FEELING,
        1,
    ),
    prompt(
        "emo_anchor",
        Factor::Emotion,
        "매입가·고점에 대한 집착",
        "내 매입가나 과거 고점·저점 때문에 결정을 미루거나 서두르고 있나요?",
        "지금 처음 이 종목을 본다면 같은 결정을 할지 생각해 보세요.",
        FEELING,
        1,
    ),
    prompt(
        "emo_confirm",
        Factor::Emotion,
        "확증 편향",
        "내 생각을 지지하는 자료만 골라서 보고 있나요?",
        "반대 의견 중 가장 설득력 있는 근거를 하나 떠올려 보세요.",
        FEELING,
        1,
    ),
    prompt(
        "emo_crowd",
        Factor::Emotion,
        "분위기 추종",
        "숫자보다 뉴스·커뮤니티의 분위기가 판단에 더 큰 영향을 주나요?",
        "판단 근거를 숫자와 확인된 사실로만 다시 적어 보세요.",
        FEELING,
        1,
    ),
    prompt(
        "macro_rates",
        Factor::Macro,
        "금리 방향",
        "금리 흐름은 이 기업의 가치와 자금 조달에 어떤가요?",
        "기준금리 전망, 장기 금리, 회사의 부채 구조를 함께 봅니다.",
        EFFECT,
        3,
    ),
    prompt(
        "macro_cycle",
        Factor::Macro,
        "경기 흐름",
        "경기 흐름은 이 기업 제품의 수요에 어떤가요?",
        "제조업 지수, 소비, 설비 투자처럼 수요와 직결된 지표를 봅니다.",
        EFFECT,
        3,
    ),
    prompt(
        "macro_fx",
        Factor::Macro,
        "환율·원자재",
        "환율과 원자재 가격은 이 기업의 이익에 어떤가요?",
        "수출 비중, 원가에서 원자재가 차지하는 비중을 확인합니다.",
        EFFECT,
        2,
    ),
    prompt(
        "macro_inflation",
        Factor::Macro,
        "물가와 가격 전가",
        "물가 흐름에서 이 기업은 비용 상승을 판매가에 넘길 수 있나요?",
        "원가 상승 시기에 마진이 유지됐는지 과거 실적으로 확인합니다.",
        EFFECT,
        2,
    ),
    prompt(
        "liq_market",
        Factor::Liquidity,
        "시장 유동성",
        "시장 전체의 유동성(통화량·신용 여건)은 위험자산에 우호적인가요?",
        "중앙은행 자산, 신용 스프레드, 증시 자금 흐름을 봅니다.",
        ["매우 긴축", "긴축", "중립", "완화", "매우 완화"],
        3,
    ),
    prompt(
        "liq_flow",
        Factor::Liquidity,
        "종목 수급",
        "이 종목의 수급(기관·외국인 매매, 공매도 흐름)은 어떤가요?",
        "최근 몇 주의 순매수 방향과 공매도 잔고 변화를 확인합니다.",
        ["강한 매도 우위", "매도 우위", "균형", "매수 우위", "강한 매수 우위"],
        3,
    ),
    prompt(
        "liq_trading",
        Factor::Liquidity,
        "매매 가능성",
        "거래량은 내가 원하는 규모로 사고팔기에 충분한가요?",
        "하루 거래대금 대비 내 주문 규모와 호가 간격을 봅니다.",
        ["매우 부족", "부족", "보통", "충분", "매우 충분"],
        2,
    ),
    prompt(
        "policy_regulation",
        Factor::Policy,
        "규제·정책",
        "규제와 정부 정책의 변화는 이 산업에 어떤 영향을 주나요?",
        "보조금, 세제, 인허가, 가격 규제처럼 이익에 닿는 정책을 봅니다.",
        EFFECT,
        3,
    ),
    prompt(
        "policy_geo",
        Factor::Policy,
        "지정학·무역",
        "지정학 갈등과 관세·수출 통제는 이 기업에 어떤가요?",
        "주요 고객과 생산 거점이 어느 나라에 있는지 확인합니다.",
        EFFECT,
        3,
    ),
    prompt(
        "policy_events",
        Factor::Policy,
        "정치 일정의 불확실성",
        "선거·정책 발표 같은 가까운 정치 일정이 만드는 불확실성은 얼마나 큰가요?",
        "결과에 따라 실적 전제가 크게 바뀌는 일정이 있는지 봅니다.",
        ["매우 큼", "큼", "보통", "작음", "거의 없음"],
        2,
    ),
    prompt(
        "ind_demand",
        Factor::Industry,
        "산업 수요",
        "산업의 최종 수요는 성장하고 있나요?",
        "업계 출하량, 주요 고객의 투자 계획, 재고 수준을 봅니다.",
        ["크게 감소", "감소", "정체", "성장", "강하게 성장"],
        3,
    ),
    prompt(
        "ind_supply",
        Factor::Industry,
        "공급과 경쟁",
        "공급 능력과 경쟁 강도는 어떤가요?",
        "경쟁사 증설 일정, 신규 진입자, 가격 경쟁 여부를 봅니다.",
        ["공급 과잉·출혈 경쟁", "경쟁 심화", "보통", "경쟁 완화", "공급 부족"],
        3,
    ),
    prompt(
        "ind_cycle",
        Factor::Industry,
        "사이클 위치",
        "산업 사이클은 지금 어느 위치에 있나요?",
        "재고와 가동률, 과거 사이클의 고점·저점과 비교합니다.",
        ["정점 통과·하강", "정점 부근", "중간", "회복 초입", "바닥 탈출"],
        2,
    ),
    prompt(
        "ind_pricing",
        Factor::Industry,
        "제품 가격",
        "산업의 제품 가격(판가) 흐름은 어떤가요?",
        "대표 제품의 계약 가격과 현물 가격 추세를 봅니다.",
        ["급락", "하락", "보합", "상승", "급등"],
        2,
    ),
    prompt(
        "co_earnings",
        Factor::Company,
        "실적 추세",
        "매출과 이익의 추세는 어떤가요?",
        "최근 분기 실적과 다음 분기 전망을 함께 봅니다.",
        TREND,
        3,
    ),
    critical(prompt(
        "co_cash",
        Factor::Company,
        "재무 안정성",
        "현금흐름과 재무 안정성은 어떤가요?",
        "영업현금흐름, 부채 만기, 자금 조달 필요성을 확인합니다. '위험'은 핵심 위험 신호로 표시됩니다.",
        ["위험", "취약", "보통", "양호", "매우 탄탄"],
        3,
    )),
    prompt(
        "co_moat",
        Factor::Company,
        "경쟁우위",
        "기술·점유율·브랜드 같은 경쟁우위는 강해지고 있나요?",
        "시장점유율과 마진이 경쟁사보다 나은지 비교합니다.",
        ["크게 약화", "약화", "유지", "강화", "크게 강화"],
        2,
    ),
    prompt(
        "co_management",
        Factor::Company,
        "경영진과 주주 정책",
        "경영진의 자본 배분과 주주 정책은 믿을 만한가요?",
        "과거 약속 이행, 증자·인수 이력, 배당과 자사주 정책을 봅니다.",
        ["매우 의심", "의심", "보통", "신뢰", "매우 신뢰"],
        2,
    ),
    critical(prompt(
        "co_thesis",
        Factor::Company,
        "투자 가설",
        "처음 세운 투자 가설은 지금도 유효한가요?",
        "가설을 뒷받침하던 사실이 그대로인지 확인합니다. '완전히 깨짐'은 핵심 위험 신호로 표시됩니다.",
        ["완전히 깨짐", "약해짐", "그대로", "강해짐", "크게 강해짐"],
        3,
    )),
    prompt(
        "val_level",
        Factor::Valuation,
        "가치 대비 가격",
        "현재 가격은 내가 추정한 적정 가치와 비교해 어떤가요?",
        "보수·기준·낙관 시나리오의 가치 범위와 비교합니다.",
        ["크게 고평가", "고평가", "적정", "저평가", "크게 저평가"],
        4,
    ),
    prompt(
        "val_expect",
        Factor::Valuation,
        "시장 기대",
        "시장의 기대(컨센서스)는 내가 보는 현실과 비교해 어떤가요?",
        "기대가 지나치게 높으면 좋은 실적에도 가격이 오르기 어렵습니다.",
        ["지나치게 낙관", "다소 낙관", "비슷", "다소 비관", "지나치게 비관"],
        3,
    ),
    prompt(
        "val_catalyst",
        Factor::Valuation,
        "가격을 움직일 계기",
        "6–12개월 안에 가격을 움직일 계기(실적·신제품·정책)가 있나요?",
        "날짜를 특정할 수 있는 사건인지 확인합니다.",
        ["뚜렷한 악재", "약한 악재", "없음", "약한 호재", "뚜렷한 호재"],
        2,
    ),
    critical(prompt(
        "risk_downside",
        Factor::Risk,
        "최악의 손실",
        "가설이 틀렸을 때의 손실은 감내할 수 있는 수준인가요?",
        "비관 시나리오의 하락률과 내 비중을 곱해 계좌 손실로 환산합니다. '감내 불가'는 핵심 위험 신호로 표시됩니다.",
        ["감내 불가", "부담", "감내 가능", "여유", "충분한 여유"],
        3,
    )),
    prompt(
        "risk_portfolio",
        Factor::Risk,
        "포트폴리오 집중",
        "이 종목의 비중과 다른 보유 종목과의 위험 겹침은 적절한가요?",
        "같은 산업·환율·고객에 노출된 종목까지 합쳐서 봅니다.",
        ["과도한 집중", "다소 집중", "적정", "여유", "충분한 여유"],
        2,
    ),
    prompt(
        "risk_reward",
        Factor::Risk,
        "보상과 위험",
        "예상 상승 여력과 하락 위험을 비교하면 어느 쪽이 큰가요?",
        "목표 가치까지의 상승률과 비관 시나리오의 하락률을 비교합니다.",
        ["하락이 훨씬 큼", "하락이 큼", "비슷", "상승이 큼", "상승이 훨씬 큼"],
        3,
    ),
];

pub fn prompt_by_id(id: &str) -> Option<&'static Prompt> {
    PROMPTS.iter().find(|prompt| prompt.id == id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compass {
    /// Answers by question ID on the -2…+2 scale. Unanswered questions are absent.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, i8>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub notes: BTreeMap<String, String>,
}

impl Compass {
    pub fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.notes.values().all(|note| note.trim().is_empty())
    }

    /// A stored answer, ignoring values outside the scale.
    pub fn answer(&self, id: &str) -> Option<i8> {
        self.answers
            .get(id)
            .copied()
            .filter(|value| (-MAX_ANSWER..=MAX_ANSWER).contains(value))
    }

    pub fn set(&mut self, id: &str, value: Option<i8>) {
        match value.filter(|value| (-MAX_ANSWER..=MAX_ANSWER).contains(value)) {
            Some(value) => {
                self.answers.insert(id.to_owned(), value);
            }
            None => {
                self.answers.remove(id);
            }
        }
    }

    pub fn progress(&self, factor: Factor) -> (usize, usize) {
        factor.prompts().fold((0, 0), |(answered, total), prompt| {
            (
                answered + usize::from(self.answer(prompt.id).is_some()),
                total + 1,
            )
        })
    }

    /// Direction of one factor on -1…+1, or the emotion temperature on 0…1.
    pub fn factor_score(&self, factor: Factor) -> Option<f32> {
        let mut weight = 0.;
        let mut sum = 0.;
        for prompt in factor.prompts() {
            let Some(value) = self.answer(prompt.id) else {
                continue;
            };
            let w = f32::from(prompt.weight);
            weight += w;
            sum += if factor.directional() {
                w * f32::from(value) / f32::from(MAX_ANSWER)
            } else {
                w * f32::from(value + MAX_ANSWER) / f32::from(2 * MAX_ANSWER)
            };
        }
        (weight > 0.).then(|| sum / weight)
    }

    pub fn reading(&self, holding: Option<bool>) -> Reading {
        let directional = || Factor::ALL.into_iter().filter(|f| f.directional());
        let total_weight: f32 = directional().map(|f| f32::from(f.weight())).sum();
        let answered_weight: f32 = directional()
            .filter(|f| self.factor_score(*f).is_some())
            .map(|f| f32::from(f.weight()))
            .sum();
        let mut coverage = 0.;
        let mut drivers = Vec::new();
        for factor in directional() {
            let prompts = || factor.prompts();
            let factor_total: f32 = prompts().map(|p| f32::from(p.weight)).sum();
            let factor_answered: f32 = prompts()
                .filter(|p| self.answer(p.id).is_some())
                .map(|p| f32::from(p.weight))
                .sum();
            if factor_total > 0. {
                coverage +=
                    f32::from(factor.weight()) / total_weight * factor_answered / factor_total;
            }
            if factor_answered == 0. {
                continue;
            }
            for prompt in prompts() {
                if let Some(value) = self.answer(prompt.id) {
                    // Points on the -100…+100 scale; the drivers add up to the score.
                    let points = 100. * f32::from(factor.weight()) / answered_weight
                        * f32::from(prompt.weight)
                        * f32::from(value)
                        / (factor_answered * f32::from(MAX_ANSWER));
                    drivers.push(Driver {
                        prompt,
                        value,
                        points,
                    });
                }
            }
        }
        drivers.sort_by(|a, b| b.points.abs().total_cmp(&a.points.abs()));
        let score = (answered_weight > 0.)
            .then(|| drivers.iter().map(|driver| driver.points).sum::<f32>())
            .map(|score| score.round().clamp(-100., 100.) as i32);
        let red_flags: Vec<&'static Prompt> = PROMPTS
            .iter()
            .filter(|prompt| prompt.critical && self.answer(prompt.id) == Some(-MAX_ANSWER))
            .collect();
        let raw = score.map(Signal::from_score);
        let signal = raw.map(|signal| {
            if red_flags.is_empty() {
                signal
            } else {
                signal.min(Signal::Reduce)
            }
        });
        let emotion = self
            .factor_score(Factor::Emotion)
            .map(|value| (value * 100.).round() as u8);
        let (answered, total) = Factor::ALL
            .into_iter()
            .map(|factor| self.progress(factor))
            .fold((0, 0), |(a, t), (answered, total)| {
                (a + answered, t + total)
            });
        Reading {
            score,
            raw,
            signal,
            holding,
            coverage,
            answered,
            total,
            emotion,
            red_flags,
            factors: directional()
                .map(|factor| (factor, self.factor_score(factor)))
                .collect(),
            drivers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Signal {
    Sell,
    Reduce,
    Hold,
    Accumulate,
    Buy,
}

impl Signal {
    pub const ALL: [Self; 5] = [
        Self::Sell,
        Self::Reduce,
        Self::Hold,
        Self::Accumulate,
        Self::Buy,
    ];

    /// Score ranges: ≤ -40 sell, ≤ -15 reduce, below 15 hold, below 40 accumulate.
    pub fn from_score(score: i32) -> Self {
        match score {
            ..=-40 => Self::Sell,
            -39..=-15 => Self::Reduce,
            -14..=14 => Self::Hold,
            15..=39 => Self::Accumulate,
            _ => Self::Buy,
        }
    }

    /// Lower and upper score of the range on the -100…+100 axis.
    pub const fn range(self) -> (i32, i32) {
        match self {
            Self::Sell => (-100, -40),
            Self::Reduce => (-40, -15),
            Self::Hold => (-15, 15),
            Self::Accumulate => (15, 40),
            Self::Buy => (40, 100),
        }
    }

    pub const fn label(self, holding: Option<bool>) -> &'static str {
        match (holding, self) {
            (Some(false), Self::Sell) => "투자하지 않음",
            (Some(false), Self::Reduce) => "매수 보류",
            (Some(false), Self::Hold) => "관망",
            (Some(false), Self::Accumulate) => "분할 매수",
            (Some(false), Self::Buy) => "매수",
            (Some(true), Self::Sell) => "매도",
            (Some(true), Self::Reduce) => "비중 축소",
            (Some(true), Self::Hold) => "보유",
            (Some(true), Self::Accumulate) => "추가 매수",
            (Some(true), Self::Buy) => "비중 확대",
            (None, Self::Sell) => "매도",
            (None, Self::Reduce) => "비중 축소",
            (None, Self::Hold) => "보유·관망",
            (None, Self::Accumulate) => "분할 매수",
            (None, Self::Buy) => "매수",
        }
    }

    /// The broad side of the decision the signal belongs to.
    pub const fn side(self) -> &'static str {
        match self {
            Self::Sell | Self::Reduce => "매도",
            Self::Hold => "보유",
            Self::Accumulate | Self::Buy => "매수",
        }
    }

    pub const fn final_action(self, holding: Option<bool>) -> FinalAction {
        match (holding, self) {
            (Some(false), Self::Sell) => FinalAction::Pass,
            (Some(false), Self::Reduce | Self::Hold) => FinalAction::Defer,
            (Some(false) | None, Self::Accumulate | Self::Buy) => FinalAction::NewBuy,
            (_, Self::Sell) => FinalAction::Sell,
            (_, Self::Reduce) => FinalAction::Trim,
            (_, Self::Hold) => FinalAction::Hold,
            (Some(true), Self::Accumulate | Self::Buy) => FinalAction::Add,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Driver {
    pub prompt: &'static Prompt,
    /// The answer on the -2…+2 scale.
    pub value: i8,
    /// Contribution on the -100…+100 score axis.
    pub points: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// -100 (sell) … +100 (buy). `None` before any directional answer.
    pub score: Option<i32>,
    /// Signal from the score alone.
    pub raw: Option<Signal>,
    /// Signal after red flags cap it at reducing.
    pub signal: Option<Signal>,
    pub holding: Option<bool>,
    /// Share (0–1) of the directional weight that has been answered.
    pub coverage: f32,
    pub answered: usize,
    pub total: usize,
    /// 0 (calm) … 100 (driven by emotion).
    pub emotion: Option<u8>,
    pub red_flags: Vec<&'static Prompt>,
    pub factors: Vec<(Factor, Option<f32>)>,
    /// Answers sorted by the size of their effect on the score.
    pub drivers: Vec<Driver>,
}

impl Reading {
    /// Too few answers to show a verdict.
    pub fn pending(&self) -> bool {
        self.score.is_none() || self.coverage < MIN_COVERAGE
    }

    pub fn emotional(&self) -> bool {
        self.emotion.is_some_and(|value| value >= EMOTION_ALERT)
    }

    pub fn capped(&self) -> bool {
        self.raw != self.signal
    }

    pub fn verdict(&self) -> Option<&'static str> {
        self.signal.map(|signal| signal.label(self.holding))
    }

    pub fn badge(&self) -> Option<Badge> {
        Some(Badge {
            score: self.score?,
            signal: self.signal?,
            pending: self.pending(),
            holding: self.holding,
        })
    }

    pub fn supporting(&self, positive: bool, limit: usize) -> Vec<Driver> {
        self.drivers
            .iter()
            .filter(|driver| {
                if positive {
                    driver.points >= 0.5
                } else {
                    driver.points <= -0.5
                }
            })
            .take(limit)
            .copied()
            .collect()
    }

    /// One plain sentence explaining what moved the verdict.
    pub fn explanation(&self) -> String {
        let Some(signal) = self.signal else {
            return "아직 방향을 정할 답이 없습니다.".into();
        };
        let names = |positive| {
            self.supporting(positive, 2)
                .iter()
                .map(|driver| driver.prompt.title)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (up, down) = (names(true), names(false));
        let mut text = match (up.is_empty(), down.is_empty()) {
            (false, false) => {
                format!("매수 쪽으로 당긴 답은 {up}, 매도 쪽으로 당긴 답은 {down}입니다.")
            }
            (false, true) => {
                format!("매수 쪽으로 당긴 답은 {up}입니다. 뚜렷한 반대 요인은 없습니다.")
            }
            (true, false) => {
                format!("매도 쪽으로 당긴 답은 {down}입니다. 뚜렷한 지지 요인은 없습니다.")
            }
            (true, true) => "답한 요인들이 어느 쪽으로도 크게 기울지 않았습니다.".into(),
        };
        if self.capped() {
            text.push_str(&format!(
                " 핵심 위험 신호가 있어 판정을 '{}' 이하로 제한했습니다.",
                Signal::Reduce.label(self.holding)
            ));
        }
        if signal == Signal::Hold && !self.pending() {
            text.push_str(" 새 정보가 나올 때까지 현재 상태를 유지하는 쪽입니다.");
        }
        text
    }
}

impl Driver {
    pub fn answer(&self) -> &'static str {
        self.prompt.scale[usize::try_from(self.value + MAX_ANSWER).unwrap_or(2).min(4)]
    }
}

/// Compact result kept with review summaries for lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badge {
    pub score: i32,
    pub signal: Signal,
    pub pending: bool,
    pub holding: Option<bool>,
}

impl Badge {
    pub fn text(self) -> String {
        if self.pending {
            format!("나침반 {:+} · 답변 더 필요", self.score)
        } else {
            format!(
                "나침반 {:+} · {}",
                self.score,
                self.signal.label(self.holding)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn answer_all(compass: &mut Compass, value: i8) {
        for prompt in PROMPTS.iter().filter(|p| p.factor.directional()) {
            compass.set(prompt.id, Some(value));
        }
    }

    #[test]
    fn questions_cover_every_factor_with_distinct_ids_and_full_weight() {
        let ids: BTreeSet<_> = PROMPTS.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), PROMPTS.len());
        for factor in Factor::ALL {
            assert!(factor.prompts().count() >= 3, "{factor:?}");
            for prompt in factor.prompts() {
                assert!(prompt.weight > 0);
                assert!(prompt.scale.iter().all(|label| !label.is_empty()));
            }
        }
        let total: u16 = Factor::ALL.iter().map(|f| f.weight()).sum();
        assert_eq!(total, 100);
        assert_eq!(Factor::Emotion.weight(), 0);
    }

    #[test]
    fn unanswered_questions_are_excluded_and_low_coverage_waits() {
        let mut compass = Compass::default();
        let empty = compass.reading(Some(true));
        assert_eq!(empty.score, None);
        assert!(empty.pending());
        assert_eq!(empty.explanation(), "아직 방향을 정할 답이 없습니다.");

        compass.set("val_level", Some(2));
        let one = compass.reading(Some(true));
        assert_eq!(one.score, Some(100));
        assert!(one.pending(), "one answer is not enough for a verdict");
        assert!(one.coverage < MIN_COVERAGE);

        answer_all(&mut compass, 0);
        compass.set("val_level", Some(2));
        let full = compass.reading(Some(true));
        assert!((full.coverage - 1.).abs() < 1e-4);
        assert!(!full.pending());
        let sum: f32 = full.drivers.iter().map(|d| d.points).sum();
        assert_eq!(full.score, Some(sum.round() as i32));
        assert_eq!(full.drivers[0].prompt.id, "val_level");
    }

    #[test]
    fn extremes_map_to_sell_and_buy_with_holding_specific_actions() {
        let mut compass = Compass::default();
        answer_all(&mut compass, MAX_ANSWER);
        let buy = compass.reading(Some(true));
        assert_eq!(buy.score, Some(100));
        assert_eq!(buy.signal, Some(Signal::Buy));
        assert_eq!(buy.verdict(), Some("비중 확대"));
        assert_eq!(Signal::Buy.final_action(Some(true)), FinalAction::Add);
        assert_eq!(Signal::Buy.final_action(Some(false)), FinalAction::NewBuy);

        answer_all(&mut compass, -MAX_ANSWER);
        let sell = compass.reading(Some(false));
        assert_eq!(sell.score, Some(-100));
        assert_eq!(sell.signal, Some(Signal::Sell));
        assert_eq!(sell.verdict(), Some("투자하지 않음"));
        assert_eq!(Signal::Sell.final_action(Some(false)), FinalAction::Pass);
        assert_eq!(Signal::Sell.final_action(Some(true)), FinalAction::Sell);
        assert_eq!(Signal::Hold.final_action(Some(true)), FinalAction::Hold);
        assert_eq!(Signal::Reduce.final_action(None), FinalAction::Trim);
    }

    #[test]
    fn score_ranges_are_contiguous() {
        for score in -100..=100 {
            let signal = Signal::from_score(score);
            let (low, high) = signal.range();
            assert!(low <= score && score <= high, "{score} {signal:?}");
        }
        assert_eq!(Signal::from_score(-15), Signal::Reduce);
        assert_eq!(Signal::from_score(15), Signal::Accumulate);
    }

    #[test]
    fn a_broken_thesis_caps_an_otherwise_positive_verdict() {
        let mut compass = Compass::default();
        answer_all(&mut compass, MAX_ANSWER);
        compass.set("co_thesis", Some(-MAX_ANSWER));
        let reading = compass.reading(Some(true));
        assert_eq!(reading.raw, Some(Signal::Buy));
        assert_eq!(reading.signal, Some(Signal::Reduce));
        assert!(reading.capped());
        assert_eq!(reading.red_flags.len(), 1);
        assert!(reading.explanation().contains("비중 축소"));
    }

    #[test]
    fn emotion_sets_temperature_without_moving_the_score() {
        let mut compass = Compass::default();
        answer_all(&mut compass, 1);
        let calm = compass.reading(None);
        for prompt in Factor::Emotion.prompts() {
            compass.set(prompt.id, Some(MAX_ANSWER));
        }
        let heated = compass.reading(None);
        assert_eq!(calm.score, heated.score);
        assert_eq!(calm.emotion, None);
        assert_eq!(heated.emotion, Some(100));
        assert!(heated.emotional());
        for prompt in Factor::Emotion.prompts() {
            compass.set(prompt.id, Some(-MAX_ANSWER));
        }
        assert_eq!(compass.reading(None).emotion, Some(0));
    }

    #[test]
    fn stored_answers_round_trip_and_invalid_values_are_ignored() -> anyhow::Result<()> {
        let mut compass = Compass::default();
        assert!(compass.is_empty());
        compass.set("macro_rates", Some(1));
        compass.set("macro_cycle", Some(9));
        compass
            .notes
            .insert("macro_rates".into(), "인하 기대".into());
        assert_eq!(compass.answer("macro_cycle"), None);
        let json = serde_json::to_string(&compass)?;
        assert_eq!(serde_json::from_str::<Compass>(&json)?, compass);
        let tampered: Compass = serde_json::from_str(r#"{"answers":{"macro_rates":7}}"#)?;
        assert_eq!(tampered.answer("macro_rates"), None);
        assert_eq!(tampered.reading(None).score, None);
        compass.set("macro_rates", None);
        assert_eq!(compass.answer("macro_rates"), None);
        Ok(())
    }

    #[test]
    fn reviews_without_answers_keep_their_stored_shape() {
        let mut case = crate::decision_engine::DecisionCase::new("stock".into());
        let stored = serde_json::to_value(&case).unwrap();
        assert!(stored.get("compass").is_none());
        let reopened: crate::decision_engine::DecisionCase =
            serde_json::from_value(stored).unwrap();
        assert!(reopened.compass.is_empty());

        case.compass.set("co_thesis", Some(-2));
        let stored = serde_json::to_string(&case).unwrap();
        let reopened: crate::decision_engine::DecisionCase = serde_json::from_str(&stored).unwrap();
        assert_eq!(reopened.compass.answer("co_thesis"), Some(-2));
    }
}

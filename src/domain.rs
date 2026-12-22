use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub fn id() -> String {
    Uuid::new_v4().to_string()
}
pub fn now() -> String {
    Utc::now().to_rfc3339()
}

/// A stored UTC time as a person reads it here: local date and minute.
/// Text that is not a stored time comes back unchanged.
pub fn local_time(stamp: &str) -> String {
    local(stamp, "%Y-%m-%d %H:%M")
}

/// The local calendar day of a stored UTC time. Its first ten characters are
/// the UTC day, which in Korea is yesterday until nine in the morning.
pub fn local_day(stamp: &str) -> String {
    local(stamp, "%Y-%m-%d")
}

fn local(stamp: &str, format: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(stamp).map_or_else(
        |_| stamp.to_owned(),
        |time| {
            time.with_timezone(&chrono::Local)
                .format(format)
                .to_string()
        },
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Stock {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub english_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aliases: String,
    pub id: String,
    pub name: String,
    pub ticker: String,
    pub country: String,
    pub exchange: String,
    pub currency: String,
    pub industry: String,
    pub holding: bool,
    pub tags: String,
    pub website: String,
    pub ir: String,
    pub created: String,
    pub deleted: bool,
    /// 종목 화면 머리말 아래에 보이는 짧은 개인 코멘트.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// 관심 종목 · 보유 종목 목록에서 묶는 분류 이름. 비어 있으면 미분류.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// `holding` · `category` 밖에 같은 종목이 더 담긴 목록과 분류. 한 곳에만
    /// 담긴 종목은 비어 있어 이전 버전과 같은 모양으로 저장된다. 보유 종목에
    /// 담긴 곳이 하나라도 있으면 `holding`이 참이 되도록 보유 쪽을 앞에 둔다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Place>,
    /// 관심 · 보유 어느 목록에도 없는 종목(테마 · 전체 종목에서 연 종목,
    /// 목록에서 뺀 상장 종목). 이때 `holding` · `category` · `also`는 비어 있다.
    /// 참일 때만 저장해 목록에 있는 종목은 이전 버전과 같은 모양으로 남고,
    /// 이 필드를 모르는 이전 버전은 이 종목을 관심 종목(미분류)에 보인다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlisted: bool,
}

/// 글에 붙이는 분류가 앱의 어디에 있는 것인지.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopicSource {
    /// 테마 화면의 업종, 또는 종목 정보에 적은 산업.
    Industry,
    /// 테마 화면의 테마.
    Theme,
    /// 관심 · 보유 종목 목록의 분류.
    Category,
}

impl TopicSource {
    pub const ALL: [Self; 3] = [Self::Industry, Self::Theme, Self::Category];

    /// 저장된 글자. SQL 비교에도 쓴다.
    pub fn key(self) -> &'static str {
        match self {
            Self::Industry => "industry",
            Self::Theme => "theme",
            Self::Category => "category",
        }
    }
}

/// 글에 붙인 산업 · 테마 · 종목 분류 하나. 같은 것인지는 `source`와 `name`으로
/// 가린다. `no`는 테마 화면의 묶음 번호로, 그 화면을 바로 열 때만 쓴다.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Topic {
    pub source: TopicSource,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no: Option<u32>,
}

impl PartialEq for Topic {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source && self.name == other.name
    }
}
impl Eq for Topic {}

/// 종목이 담긴 목록(보유 · 관심) 하나와 그 목록 안의 분류.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Place {
    pub holding: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
}
impl Default for Stock {
    fn default() -> Self {
        Self {
            english_name: String::new(),
            aliases: String::new(),
            id: id(),
            name: String::new(),
            ticker: String::new(),
            country: "KR".into(),
            exchange: "KRX".into(),
            currency: "KRW".into(),
            industry: String::new(),
            holding: false,
            tags: String::new(),
            website: String::new(),
            ir: String::new(),
            created: now(),
            deleted: false,
            comment: String::new(),
            category: String::new(),
            also: Vec::new(),
            unlisted: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Journal,
    Review,
    Macro,
    Industry,
    Thesis,
    Note,
    Decision,
    Event,
}
impl Kind {
    pub const ALL: [Self; 8] = [
        Self::Journal,
        Self::Review,
        Self::Macro,
        Self::Industry,
        Self::Thesis,
        Self::Note,
        Self::Decision,
        Self::Event,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Journal => "journal",
            Self::Review => "review",
            Self::Macro => "macro",
            Self::Industry => "industry",
            Self::Thesis => "thesis",
            Self::Note => "note",
            Self::Decision => "decision",
            Self::Event => "event",
        }
    }
    pub fn label(self, en: bool) -> &'static str {
        if en {
            match self {
                Self::Journal => "Journal",
                Self::Review => "Company reviews",
                Self::Macro => "Macroeconomics",
                Self::Industry => "Industry research",
                Self::Thesis => "Investment theses",
                Self::Note => "Research notes",
                Self::Decision => "Decision records",
                Self::Event => "Calendar & tasks",
            }
        } else {
            match self {
                Self::Journal => "투자 일기",
                Self::Review => "종목 리뷰",
                Self::Macro => "거시경제",
                Self::Industry => "산업 연구",
                Self::Thesis => "투자 가설",
                Self::Note => "자료 및 연구 노트",
                Self::Decision => "투자 판단 기록",
                Self::Event => "투자 일정 및 할 일",
            }
        }
    }
    /// Label of the button that starts a record of this kind, so each page
    /// says what it creates.
    pub fn new_label(self, en: bool) -> &'static str {
        if en {
            match self {
                Self::Journal => "＋ New entry",
                Self::Review => "＋ New review",
                Self::Macro | Self::Industry => "＋ New article",
                Self::Thesis => "＋ New thesis",
                Self::Note => "＋ New note",
                Self::Decision => "＋ New decision",
                Self::Event => "＋ New event",
            }
        } else {
            match self {
                Self::Journal => "＋ 새 일기",
                Self::Review => "＋ 새 리뷰",
                Self::Macro | Self::Industry => "＋ 새 글",
                Self::Thesis => "＋ 새 가설",
                Self::Note => "＋ 새 메모",
                Self::Decision => "＋ 새 판단",
                Self::Event => "＋ 새 일정",
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Section {
    #[serde(default)]
    pub modified: String,
    pub name: String,
    pub weight: f64,
    pub score: Option<f64>,
    pub confidence: f64,
    pub facts: String,
    pub interpretation: String,
    pub forecast: String,
    pub counter: String,
    pub uncertainty: String,
    pub changes: String,
    pub condition: String,
    pub sources: String,
    pub next_review: String,
}
impl Section {
    fn fields(&self) -> [(&'static str, &str); 9] {
        [
            ("사실", &self.facts),
            ("해석", &self.interpretation),
            ("예상", &self.forecast),
            ("반대 증거", &self.counter),
            ("불확실성", &self.uncertainty),
            ("변화", &self.changes),
            ("변경 조건", &self.condition),
            ("출처", &self.sources),
            ("다음 검토", &self.next_review),
        ]
    }

    /// Whether anything was scored or written here.
    pub(crate) fn assessed(&self) -> bool {
        self.score.is_some()
            || self
                .fields()
                .iter()
                .any(|(_, text)| !text.trim().is_empty())
    }

    /// The section as Markdown, with the fields that were filled in.
    fn markdown(&self) -> String {
        let score = self
            .score
            .map_or_else(|| "미평가".into(), |score| score.to_string());
        let mut out = format!(
            "\n## {}\n점수: {score}, 가중치: {}, 확신도: {}\n",
            self.name, self.weight, self.confidence
        );
        for (label, text) in self.fields() {
            if !text.trim().is_empty() {
                out.push_str(&format!("\n{label}: {text}\n"));
            }
        }
        out
    }
}

pub fn sections() -> Vec<Section> {
    [
        ("거시경제", 8.),
        ("금융시장 및 유동성", 7.),
        ("산업 성장성 및 사이클", 15.),
        ("기업 경쟁력", 15.),
        ("미래 실적", 20.),
        ("밸류에이션", 20.),
        ("시장 기대치 및 수급", 5.),
        ("미래 시나리오 및 위험", 10.),
    ]
    .into_iter()
    .map(|(name, weight)| Section {
        modified: String::new(),
        name: name.into(),
        weight,
        score: None,
        confidence: 50.,
        facts: String::new(),
        interpretation: String::new(),
        forecast: String::new(),
        counter: String::new(),
        uncertainty: String::new(),
        changes: String::new(),
        condition: String::new(),
        sources: String::new(),
        next_review: String::new(),
    })
    .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Capture {
    pub classified: bool,
    pub industry: String,
    pub thesis_id: Option<String>,
    pub source: String,
    pub confidence: String,
    pub review_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionReference {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub source_date: String,
    pub source_updated: String,
    pub captured_at: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Document {
    #[serde(default)]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indicator: Option<crate::tracking::Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<Capture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_process: Option<crate::decision_process::DecisionProcess>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decision_references: Vec<DecisionReference>,
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub date: String,
    pub body: String,
    pub tags: String,
    /// 산업 분석글에 붙인 산업 · 테마 · 종목 분류. 비어 있으면 저장하지 않아
    /// 붙이지 않은 글은 이전 버전과 같은 모양으로 남는다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<Topic>,
    pub stock_ids: Vec<String>,
    pub facts: String,
    pub interpretation: String,
    pub counter: String,
    pub next: String,
    pub sources: String,
    pub mood: String,
    pub fear: f64,
    pub greed: f64,
    pub buy_impulse: f64,
    pub sell_impulse: f64,
    pub confidence: f64,
    pub traded: bool,
    pub status: String,
    pub sections: Vec<Section>,
    pub price: Option<f64>,
    pub fair_value: Option<f64>,
    #[serde(default)]
    pub fair_cap: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub forecast_period: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub forecast_unit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub forecast_basis: String,
    pub expected_profit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_profit: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub earnings_period: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub earnings_source: String,
    pub market_cap: Option<f64>,
    pub expected_return_pct: Option<f64>,
    pub portfolio_weight_pct: Option<f64>,
    #[serde(default)]
    pub thesis_at_review: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub verification: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub invalidation: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub change_reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub review_due: String,
    #[serde(default)]
    pub decision_at_review: String,
    #[serde(default)]
    pub emotion_at_review: String,
    pub created: String,
    pub updated: String,
    pub deleted: bool,
}
impl Document {
    pub fn new(kind: Kind) -> Self {
        Self {
            id: id(),
            archived: false,
            indicator: None,
            capture: None,
            decision_process: (kind == Kind::Decision).then(Default::default),
            decision_references: Vec::new(),
            kind,
            title: String::new(),
            date: Local::now().format("%Y-%m-%d").to_string(),
            body: String::new(),
            tags: String::new(),
            topics: vec![],
            stock_ids: vec![],
            facts: String::new(),
            interpretation: String::new(),
            counter: String::new(),
            next: String::new(),
            sources: String::new(),
            mood: "차분함".into(),
            fear: 0.,
            greed: 0.,
            buy_impulse: 0.,
            sell_impulse: 0.,
            confidence: 50.,
            traded: false,
            status: if kind == Kind::Thesis {
                "검증 중"
            } else {
                "작성 중"
            }
            .into(),
            sections: if kind == Kind::Review {
                sections()
            } else {
                vec![]
            },
            price: None,
            fair_value: None,
            fair_cap: None,
            forecast_period: String::new(),
            forecast_unit: String::new(),
            forecast_basis: String::new(),
            expected_profit: None,
            reported_profit: None,
            earnings_period: String::new(),
            earnings_source: String::new(),
            market_cap: None,
            expected_return_pct: None,
            portfolio_weight_pct: None,
            thesis_at_review: String::new(),
            verification: String::new(),
            invalidation: String::new(),
            change_reason: String::new(),
            review_due: String::new(),
            decision_at_review: String::new(),
            emotion_at_review: String::new(),
            created: now(),
            updated: now(),
            deleted: false,
        }
    }
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            "제목 없는 기록"
        } else {
            &self.title
        }
    }
    pub fn markdown(&self) -> String {
        let mut out=format!("# {}\n\n{} · {}\n\n{}\n\n## 객관적 사실 / Facts\n{}\n\n## 해석 / Interpretation\n{}\n\n## 반대 증거 / Counter evidence\n{}\n\n## 다음 확인 / Next\n{}\n\n## 출처 / Sources\n{}\n\n태그: {}\n",self.display_title(),self.date,self.kind.key(),self.body,self.facts,self.interpretation,self.counter,self.next,self.sources,self.tags);
        if self.kind == Kind::Review
            && (self.reported_profit.is_some()
                || !self.earnings_period.is_empty()
                || !self.earnings_source.is_empty())
        {
            let profit = self
                .reported_profit
                .map_or_else(|| "미입력".into(), |value| value.to_string());
            out.push_str(&format!("\n## 공시 실적 / Reported earnings\n공시 순이익: {profit}\n실적 기간: {}\n공시 출처: {}\n", self.earnings_period, self.earnings_source));
        }
        if let Some(m) = &self.indicator {
            out.push_str(&format!(
                "\n{}  {} {}\n",
                m.name,
                m.value
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "미입력".into()),
                m.unit
            ));
        }
        if self.kind == Kind::Review {
            for (label, value) in [
                ("투자 가설 / Thesis", &self.thesis_at_review),
                ("투자 판단 / Decision", &self.decision_at_review),
                ("감정 상태 / Emotion", &self.emotion_at_review),
            ] {
                if !value.is_empty() {
                    out.push_str(&format!("\n## {label}\n{value}\n"));
                }
            }
        }
        if let Some(process) = &self.decision_process {
            process.append_markdown(&mut out);
        }
        if self.kind == Kind::Decision {
            for (label, value) in [
                ("이전 투자 가설", self.thesis_at_review.as_str()),
                ("당시 기업가치 판단", self.decision_at_review.as_str()),
                ("당시 최종 판단", self.status.as_str()),
            ] {
                if !value.trim().is_empty() && value != "작성 중" {
                    out.push_str(&format!("\n## {label}\n{value}\n"));
                }
            }
            if self.traded {
                out.push_str("\n실제 매매함\n");
            }
        }
        if self.kind == Kind::Thesis {
            for (label, value) in [
                ("검증 조건", &self.verification),
                ("무효화 조건", &self.invalidation),
                ("검토 예정일", &self.review_due),
                ("판단 변경 이유", &self.change_reason),
            ] {
                if !value.trim().is_empty() {
                    out.push_str(&format!("\n## {label}\n{value}\n"));
                }
            }
        }
        for s in &self.sections {
            out.push_str(&s.markdown());
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<DecisionSummary>,
    #[serde(default)]
    pub has_indicator: bool,
    /// A thesis's status (검증 중 · 강화됨 · …); empty for other kinds.
    #[serde(default)]
    pub state: String,
    /// An event marked done.
    #[serde(default)]
    pub done: bool,
    pub excerpt: String,
    pub tags: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<Topic>,
    pub stock_names: String,
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub date: String,
    pub updated: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionSummary {
    pub action: Option<crate::decision_process::Action>,
    pub earned: u16,
    pub possible: u16,
    pub answered: usize,
    pub total: usize,
}

impl DecisionSummary {
    pub(crate) fn from_process(process: &crate::decision_process::DecisionProcess) -> Self {
        let mut result = Self {
            action: process.action,
            earned: 0,
            possible: 0,
            answered: 0,
            total: 0,
        };
        if let Some(action) = process.action {
            let score = process.assessment(action).summary(action);
            result.earned = score.earned;
            result.possible = score.possible;
            result.answered = score.answered;
            result.total = score.total;
        }
        result
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DecisionFilter {
    #[default]
    All,
    Action(crate::decision_process::Action),
    Unclassified,
}

impl DecisionFilter {
    pub(crate) fn query_key(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Action(action) => Some(action.key()),
            Self::Unclassified => Some(""),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub id: i64,
    pub created: String,
    pub reason: String,
    pub document: Document,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    #[serde(default)]
    pub deleted: bool,
    pub id: String,
    pub name: String,
    pub body: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    #[serde(default)]
    pub deleted: bool,
    pub id: String,
    pub document_id: String,
    pub name: String,
    pub stored_name: String,
    pub bytes: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Export {
    pub format_version: u32,
    pub stocks: Vec<Stock>,
    pub documents: Vec<Document>,
    pub versions: Vec<Version>,
    pub templates: Vec<Template>,
    pub attachments: Vec<Attachment>,
}

#[cfg(test)]
mod time_tests {
    use super::{local_day, local_time};

    #[test]
    fn stored_times_show_the_local_day_and_other_text_is_left_alone() {
        let stamp = "2026-12-21T23:30:00Z";
        let here = chrono::DateTime::parse_from_rfc3339(stamp)
            .unwrap()
            .with_timezone(&chrono::Local);
        assert_eq!(local_time(stamp), here.format("%Y-%m-%d %H:%M").to_string());
        assert_eq!(local_day(stamp), here.format("%Y-%m-%d").to_string());
        // The same instant written with Korea's offset shows the same time.
        assert_eq!(local_time("2026-12-22T08:30:00+09:00"), local_time(stamp));
        assert_eq!(local_time("2026-12-22"), "2026-12-22");
        assert_eq!(local_day(""), "");
    }

    #[test]
    fn a_review_section_exports_only_what_was_written() {
        let mut section = super::sections().remove(0);
        assert!(!section.assessed());
        assert_eq!(
            section.markdown(),
            "\n## 거시경제\n점수: 미평가, 가중치: 8, 확신도: 50\n"
        );
        section.score = Some(7.5);
        section.facts = "금리 동결".into();
        assert!(section.assessed());
        assert_eq!(
            section.markdown(),
            "\n## 거시경제\n점수: 7.5, 가중치: 8, 확신도: 50\n\n사실: 금리 동결\n"
        );
    }
}

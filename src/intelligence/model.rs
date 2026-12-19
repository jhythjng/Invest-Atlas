use anyhow::{ensure, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const MAX_SOURCE: usize = 12 * 1024 * 1024;
pub const MAX_REPORTS: usize = 200;
pub const TAXONOMY: &[&str] = &[
    "매크로 경제/통화정책/기준금리",
    "매크로 경제/국제경제",
    "반도체/메모리/HBM",
    "반도체/제조/파운드리",
    "반도체/장비 및 소재",
    "IT 및 인공지능/AI 인프라/GPU",
    "소프트웨어",
    "인터넷 및 플랫폼",
    "클라우드 및 데이터센터/데이터센터/전력",
    "바이오 및 제약",
    "헬스케어 및 의료기기",
    "자동차 및 전기차",
    "배터리",
    "로봇 및 자동화",
    "에너지",
    "전력 및 발전 인프라",
    "금융",
    "보험",
    "산업재",
    "기계 및 건설",
    "조선",
    "항공 및 방산",
    "철강 및 화학",
    "광물 및 원자재",
    "소비재",
    "유통",
    "식품",
    "화장품 및 명품",
    "게임 및 엔터테인먼트",
    "미디어",
    "통신",
    "부동산 및 리츠",
    "운송 및 물류",
    "우주산업",
    "신흥 기술 및 신규 산업",
];

pub const EVENT_TYPES: &[&str] = &[
    "실적 발표",
    "실적 가이던스",
    "실적 전망 변경",
    "증권사 리포트",
    "기업 공시",
    "인수합병",
    "신규 계약 및 수주",
    "생산능력 확대",
    "설비 투자",
    "기술 혁신 및 상용화",
    "임상시험 및 신약 승인",
    "특허 및 기술이전",
    "가격 및 수요 변화",
    "공급망 변화",
    "경쟁 환경 변화",
    "정책 및 규제",
    "경영진 발언",
    "자금 조달 및 증자",
    "배당 및 자사주",
    "내부자 거래",
    "주가 급등락",
    "기업 지배구조 변화",
    "법률 및 소송",
    "산업 구조 변화",
];
pub const DISCOVERY_STATES: &[&str] = &[
    "발굴",
    "추가 조사",
    "관심 종목 등록",
    "투자 검토",
    "보류",
    "제외",
];
pub const DISCOVERY_REASONS: &[&str] = &[
    "구조적 성장",
    "실적 턴어라운드",
    "이익률 개선",
    "공급 부족",
    "신규 시장 진입",
    "기술 혁신",
    "시장점유율 확대",
    "경쟁 완화",
    "자산가치 재평가",
    "밸류에이션 정상화",
    "시장의 과도한 비관 가능성",
    "정책 수혜",
    "장기 성장 동력",
    "기업 구조조정",
];
pub const THESIS_STATES: &[&str] = &[
    "가설 강화",
    "가설 약화",
    "가설 반박",
    "새로운 가설",
    "변화 없음",
    "판단 보류",
];
pub const RELATION_TYPES: &[&str] = &[
    "경쟁사",
    "고객사",
    "공급사",
    "협력사",
    "모회사",
    "자회사",
    "지분 투자",
    "산업 생태계",
    "대체 기술",
    "원자재·장비 공급망",
];
pub const FACT_TYPES: &[&str] = &[
    "확정 사실",
    "기업 주장",
    "시장 전망",
    "애널리스트 의견",
    "AI 추론",
    "미확인 루머",
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Company {
    pub name: String,
    pub exchange: String,
    pub ticker: String,
    pub legal_id: String,
    pub region: String,
    pub aliases: Vec<String>,
    pub industries: Vec<String>,
    pub tier: Option<u8>,
    pub exposure: String,
}
impl Company {
    pub fn key(&self) -> String {
        if !self.legal_id.trim().is_empty() {
            format!("legal:{}", self.legal_id.trim().to_uppercase())
        } else if !self.exchange.trim().is_empty() && !self.ticker.trim().is_empty() {
            format!(
                "market:{}/{}",
                exchange(&self.exchange),
                self.ticker.trim().to_uppercase()
            )
        } else {
            format!(
                "name:{}/{}",
                self.region.trim().to_lowercase(),
                self.name.trim().to_lowercase()
            )
        }
    }
}

pub fn exchange(value: &str) -> String {
    match value.trim().to_uppercase().as_str() {
        "XKRX" | "KRX" => "KRX".into(),
        "XKOS" | "KOSDAQ" => "KOSDAQ".into(),
        "KOSPI" => "KOSPI".into(),
        "XNAS" | "NASDAQ" => "NASDAQ".into(),
        "XNYS" | "NYSE" => "NYSE".into(),
        "XTKS" | "TSE" | "JPX" => "TSE".into(),
        other => other.into(),
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Source {
    pub title: String,
    pub url: String,
    pub page: String,
    pub published_at: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Fact {
    pub kind: String,
    pub text: String,
    pub source: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Estimate {
    pub company: Option<Company>,
    pub industry: String,
    pub metric: String,
    pub period: String,
    pub as_of: String,
    pub currency: String,
    pub unit: String,
    pub basis: String,
    pub kind: String,
    pub origin: String,
    pub source: String,
    pub value: Option<f64>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Thesis {
    pub id: String,
    pub title: String,
    pub assessment: String,
    pub evidence: String,
    pub counter_evidence: String,
    pub confidence: Option<u8>,
    pub figures: Vec<String>,
    pub checks: Vec<String>,
    pub valid_until: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Relation {
    pub subject: Company,
    pub object: Company,
    pub kind: String,
    pub note: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Discovery {
    pub company: Company,
    pub criteria: Vec<String>,
    pub reason: String,
    pub idea: String,
    pub business: String,
    pub overlooked: String,
    pub earnings: String,
    pub valuation: String,
    pub edge: String,
    pub catalysts: Vec<String>,
    pub failure: Vec<String>,
    pub checks: Vec<String>,
    pub sources: Vec<Source>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Research {
    pub report_id: String,
    pub title: String,
    #[serde(alias = "report_type")]
    pub kind: String,
    pub occurred_at: String,
    #[serde(alias = "published_date")]
    pub published_at: String,
    pub analyzed_at: String,
    pub provider: String,
    pub regions: Vec<String>,
    pub industries: Vec<String>,
    #[serde(deserialize_with = "companies")]
    pub companies: Vec<Company>,
    pub importance: Option<u8>,
    pub confidence: Option<u8>,
    pub relevance: Option<u8>,
    pub importance_reason: String,
    pub impact: String,
    pub horizon: String,
    pub keywords: Vec<String>,
    pub facts: Vec<Fact>,
    pub figures: Vec<Estimate>,
    pub previous_outlook: String,
    pub revised_outlook: String,
    pub change_reason: String,
    pub risks: Vec<String>,
    pub implications: Vec<String>,
    pub checks: Vec<String>,
    pub sources: Vec<Source>,
    pub event_type: String,
    pub event_id: String,
    pub event_title: String,
    pub event_date: String,
    pub theses: Vec<Thesis>,
    pub relations: Vec<Relation>,
    pub discovery: Vec<Discovery>,
    pub charts: Vec<Value>,
    #[serde(alias = "markdown", alias = "analysis")]
    pub body: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
fn companies<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Company>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Company(Company),
        Name(String),
    }
    Vec::<Entry>::deserialize(d).map(|values| {
        values
            .into_iter()
            .map(|e| match e {
                Entry::Company(value) => value,
                Entry::Name(name) => Company {
                    name,
                    ..Default::default()
                },
            })
            .collect()
    })
}
impl Research {
    pub fn resolve_title(&mut self) {
        if self.title.trim().is_empty() {
            self.title = self
                .body
                .lines()
                .find_map(|line| line.trim().strip_prefix("# "))
                .or_else(|| self.body.lines().find(|line| !line.trim().is_empty()))
                .map(|line| line.trim().chars().take(120).collect())
                .unwrap_or_default();
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty(),
            "리포트 제목 또는 Markdown 본문을 입력하세요."
        );
        ensure!(
            self.title.chars().count() <= 300,
            "제목을 300자 이내로 입력하세요."
        );
        ensure!(self.report_id.len() <= 200, "report_id가 너무 깁니다.");
        for (key, date) in [
            ("occurred_at", &self.occurred_at),
            ("published_at", &self.published_at),
            ("analyzed_at", &self.analyzed_at),
            ("event_date", &self.event_date),
        ] {
            ensure!(
                date.is_empty() || NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok(),
                "{key} 날짜는 YYYY-MM-DD 형식이어야 합니다."
            );
        }
        for (key, score) in [
            ("importance", self.importance),
            ("confidence", self.confidence),
            ("relevance", self.relevance),
        ] {
            ensure!(
                score.is_none_or(|v| v <= 100),
                "{key} 점수 범위는 0~100입니다."
            );
        }
        ensure!(
            self.industries.iter().all(|x| industry_path(x).is_ok()),
            "산업은 비어 있지 않은 대/중/소분류 경로여야 합니다."
        );
        ensure!(
            self.companies.iter().all(|c| !c.name.trim().is_empty()
                || !c.legal_id.trim().is_empty()
                || (!c.ticker.trim().is_empty() && !c.exchange.trim().is_empty())),
            "기업명, 법인 식별자 또는 거래소와 종목코드를 넣으세요."
        );
        ensure!(
            self.companies.len() <= 100 && self.figures.len() <= 300 && self.relations.len() <= 150,
            "기업·수치·관계 목록이 크기 한도를 초과했습니다."
        );
        Ok(())
    }

    pub fn rendered_body(&self) -> String {
        use std::fmt::Write;
        let mut body = self.body.clone();
        for (index, chart) in self.charts.iter().enumerate() {
            let _ = write!(
                body,
                "\n\n```echarts id=import-chart-{}\n{chart}\n```\n",
                index + 1
            );
        }
        body
    }
}

#[derive(Debug)]
pub struct Parsed {
    pub external_id: String,
    pub reports: Vec<Candidate>,
}
#[derive(Debug)]
pub struct Candidate {
    pub research: Research,
    pub error: String,
}
impl Candidate {
    pub fn from_research(mut research: Research) -> Self {
        research.resolve_title();
        let error = research
            .validate()
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        Self { research, error }
    }

    pub(super) fn invalid(body: &str, error: String) -> Self {
        Self {
            research: Research {
                body: body.into(),
                ..Default::default()
            },
            error,
        }
    }

    pub(super) fn decode(value: Value) -> Self {
        let raw = value.to_string();
        match serde_json::from_value(value) {
            Ok(value) => Self::from_research(value),
            Err(error) => Self::invalid(&raw, format!("필드 형식 오류 · {error}")),
        }
    }
}
pub fn digest(raw: &str) -> String {
    format!("{:x}", Sha256::digest(raw.as_bytes()))
}
pub fn industry_path(value: &str) -> Result<String> {
    let parts: Vec<_> = value.split('/').map(str::trim).collect();
    ensure!(
        parts.len() <= 3
            && parts
                .iter()
                .all(|x| !x.is_empty() && x.chars().count() <= 80),
        "산업은 대/중/소 3단계까지 입력하세요."
    );
    Ok(parts.join("/"))
}
pub fn parse(raw: &str, json_only: bool) -> Result<Parsed> {
    super::import::parse(raw, json_only)
}

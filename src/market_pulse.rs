//! 투자 환경 지표: NAVER 증권과 FRED의 공개 자료로 금리·환율·유동성·시장·업종 흐름을 받아
//! 데이터 폴더의 캐시에 두고, 정해진 기준으로 주식 투자 환경 신호를 계산한다.
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Days, NaiveDate, Utc};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};

/// How long fetched indicators stay current before the home screen asks again.
const REFRESH: Duration = Duration::from_secs(30 * 60);
/// Wait before retrying after a fetch that returned nothing.
const RETRY: Duration = Duration::from_secs(5 * 60);
const WORKERS: usize = 4;
const LIMIT: usize = 256 * 1024;
const TIMEOUT: u32 = 15;
/// History requested from FRED; enough for a three-month line and a one-month change.
const FRED_DAYS: u64 = 150;
/// Look-back for "one month" changes.
pub(crate) const MONTH: u64 = 30;
/// Look-back for weekly liquidity series.
const FOUR_WEEKS: u64 = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    /// Percent yield; changes in basis points.
    Yield,
    /// Difference between yields in percentage points; changes in basis points.
    Spread,
    /// Won price of a currency; changes in percent.
    Won,
    /// Index level; changes in percent.
    Index,
    /// Dollar price; changes in percent.
    Dollar,
    /// Millions of dollars shown in trillions; changes in trillions.
    Trillions,
    /// Billions of dollars (component only).
    Billions,
    /// Plain level such as the VIX; changes as a difference.
    Level,
    /// Index around zero with three decimals.
    Score,
}

#[derive(Clone, Copy, Debug)]
enum Feed {
    /// `m.stock.naver.com` market index (category, Reuters code).
    Market(&'static str, &'static str),
    /// Domestic stock index on `m.stock.naver.com`.
    Domestic(&'static str),
    /// Foreign stock index on `api.stock.naver.com`.
    World(&'static str),
    /// FRED series identifier.
    Fred(&'static str),
    /// Computed from other series.
    Derived,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Indicator {
    pub id: &'static str,
    pub name: &'static str,
    pub english: &'static str,
    pub unit: Unit,
    feed: Feed,
    /// One-line meaning shown on hover.
    pub hint: &'static str,
}

impl Indicator {
    pub fn label(&self, english: bool) -> &'static str {
        if english {
            self.english
        } else {
            self.name
        }
    }

    pub fn source(&self) -> &'static str {
        match self.feed {
            Feed::Fred(_) => "FRED",
            Feed::Derived => "NAVER · FRED",
            _ => "NAVER 증권",
        }
    }
}

const fn indicator(
    id: &'static str,
    name: &'static str,
    english: &'static str,
    unit: Unit,
    feed: Feed,
    hint: &'static str,
) -> Indicator {
    Indicator {
        id,
        name,
        english,
        unit,
        feed,
        hint,
    }
}

pub(crate) static INDICATORS: [Indicator; 24] = [
    indicator(
        "us2y",
        "미국 2년물",
        "US 2Y",
        Unit::Yield,
        Feed::Market("bond", "US2YT=RR"),
        "통화정책 기대를 가장 빨리 반영하는 금리입니다.",
    ),
    indicator(
        "us10y",
        "미국 10년물",
        "US 10Y",
        Unit::Yield,
        Feed::Market("bond", "US10YT=RR"),
        "주식 가치 평가의 기준 금리입니다. 오르면 성장주에 부담입니다.",
    ),
    indicator(
        "us_curve",
        "미 장단기 금리차",
        "US 10Y−2Y",
        Unit::Spread,
        Feed::Derived,
        "10년물 − 2년물. 음수(역전)는 경기 둔화 신호로 읽힙니다.",
    ),
    indicator(
        "kr3y",
        "국고채 3년",
        "Korea 3Y",
        Unit::Yield,
        Feed::Market("bond", "KR3YT=RR"),
        "한국은행 기준금리 기대를 반영하는 국내 대표 금리입니다.",
    ),
    indicator(
        "kr10y",
        "국고채 10년",
        "Korea 10Y",
        Unit::Yield,
        Feed::Market("bond", "KR10YT=RR"),
        "국내 장기 금리입니다.",
    ),
    indicator(
        "kr_us",
        "한미 10년 금리차",
        "Korea−US 10Y",
        Unit::Spread,
        Feed::Derived,
        "국고채 10년 − 미국 10년물. 음수 폭이 커지면 원화와 외국인 자금에 부담입니다.",
    ),
    indicator(
        "fed",
        "미 기준금리 상단",
        "Fed funds upper",
        Unit::Yield,
        Feed::Fred("DFEDTARU"),
        "연방기금금리 목표 범위의 상단입니다.",
    ),
    indicator(
        "usdkrw",
        "원/달러",
        "USD/KRW",
        Unit::Won,
        Feed::Market("exchange", "FX_USDKRW"),
        "오르면 원화 약세입니다. 외국인 자금 흐름과 수출 기업 이익에 영향을 줍니다.",
    ),
    indicator(
        "dxy",
        "달러 인덱스",
        "Dollar index",
        Unit::Index,
        Feed::Market("exchange", ".DXY"),
        "주요 통화 대비 달러 가치입니다. 오르면 신흥국 자산에 부담입니다.",
    ),
    indicator(
        "jpykrw",
        "원/100엔",
        "JPY/KRW (100)",
        Unit::Won,
        Feed::Market("exchange", "FX_JPYKRW"),
        "엔화 대비 원화 가치입니다. 일본과 경쟁하는 수출 업종에 영향을 줍니다.",
    ),
    indicator(
        "eurkrw",
        "원/유로",
        "EUR/KRW",
        Unit::Won,
        Feed::Market("exchange", "FX_EURKRW"),
        "유로 대비 원화 가치입니다.",
    ),
    indicator(
        "net_liquidity",
        "미 순유동성",
        "US net liquidity",
        Unit::Trillions,
        Feed::Derived,
        "연준 총자산 − 재무부 일반계정(TGA) − 역레포. 늘면 위험 자산에 우호적입니다.",
    ),
    indicator(
        "walcl",
        "연준 총자산",
        "Fed balance sheet",
        Unit::Trillions,
        Feed::Fred("WALCL"),
        "연준의 대차대조표 규모입니다. 매주 수요일 기준입니다.",
    ),
    indicator(
        "tga",
        "재무부 일반계정",
        "Treasury General Account",
        Unit::Trillions,
        Feed::Fred("WTREGEN"),
        "늘면 시중 유동성을 흡수합니다.",
    ),
    indicator(
        "rrp",
        "역레포 잔액",
        "Reverse repo",
        Unit::Billions,
        Feed::Fred("RRPONTSYD"),
        "연준 역레포에 묶인 자금입니다. 줄면 시중으로 풀린 것으로 봅니다.",
    ),
    indicator(
        "hy",
        "하이일드 스프레드",
        "High-yield spread",
        Unit::Yield,
        Feed::Fred("BAMLH0A0HYM2"),
        "투기등급 회사채의 국채 대비 가산금리입니다. 벌어지면 신용 위험 경계입니다.",
    ),
    indicator(
        "vix",
        "VIX 변동성",
        "VIX",
        Unit::Level,
        Feed::Fred("VIXCLS"),
        "S&P 500 옵션의 기대 변동성입니다. 20 위는 불안, 30 위는 공포 구간입니다.",
    ),
    indicator(
        "nfci",
        "금융여건지수",
        "Financial conditions",
        Unit::Score,
        Feed::Fred("NFCI"),
        "시카고 연은 NFCI. 0보다 낮으면 평균보다 완화된 금융 여건입니다.",
    ),
    indicator(
        "kospi",
        "코스피",
        "KOSPI",
        Unit::Index,
        Feed::Domestic("KOSPI"),
        "유가증권시장 대표 지수입니다.",
    ),
    indicator(
        "kosdaq",
        "코스닥",
        "KOSDAQ",
        Unit::Index,
        Feed::Domestic("KOSDAQ"),
        "중소·성장 기업 중심의 지수입니다.",
    ),
    indicator(
        "spx",
        "S&P 500",
        "S&P 500",
        Unit::Index,
        Feed::World(".INX"),
        "미국 대형주 지수입니다.",
    ),
    indicator(
        "nasdaq",
        "나스닥",
        "Nasdaq",
        Unit::Index,
        Feed::World(".IXIC"),
        "미국 기술·성장주 중심 지수입니다.",
    ),
    indicator(
        "wti",
        "WTI 유가",
        "WTI crude",
        Unit::Dollar,
        Feed::Market("energy", "CLcv1"),
        "국제 유가입니다. 물가와 기업 비용에 영향을 줍니다.",
    ),
    indicator(
        "gold",
        "금",
        "Gold",
        Unit::Dollar,
        Feed::Market("metals", "GCcv1"),
        "안전자산 수요와 실질 금리를 함께 반영합니다.",
    ),
];

pub(crate) fn indicator_by_id(id: &str) -> Option<&'static Indicator> {
    INDICATORS.iter().find(|indicator| indicator.id == id)
}

/// Daily or weekly observations in date order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Series {
    pub points: Vec<(NaiveDate, f64)>,
}

impl Series {
    fn from_points(mut points: Vec<(NaiveDate, f64)>) -> Result<Self> {
        points.retain(|(_, value)| value.is_finite());
        // Providers list newest first; a stable sort keeps that order inside a day.
        points.sort_by_key(|(day, _)| *day);
        let mut unique: Vec<(NaiveDate, f64)> = Vec::with_capacity(points.len());
        for (day, value) in points {
            match unique.last_mut() {
                // Keep the first value seen for a day, which is the provider's latest.
                Some((last, _)) if *last == day => {}
                _ => unique.push((day, value)),
            }
        }
        ensure!(!unique.is_empty(), "No observations");
        Ok(Self { points: unique })
    }

    pub fn last(&self) -> Option<(NaiveDate, f64)> {
        self.points.last().copied()
    }

    pub fn previous(&self) -> Option<(NaiveDate, f64)> {
        self.points.iter().rev().nth(1).copied()
    }

    /// Latest value on or before `day`.
    pub fn at(&self, day: NaiveDate) -> Option<f64> {
        let index = self.points.partition_point(|(date, _)| *date <= day);
        index.checked_sub(1).map(|index| self.points[index].1)
    }

    /// Change from the value `days` calendar days before the latest observation.
    pub fn change_over(&self, days: u64) -> Option<f64> {
        let (day, value) = self.last()?;
        let start = day.checked_sub_days(Days::new(days))?;
        // Require history that actually reaches back to the start.
        if self.points.first()?.0 > start {
            return None;
        }
        Some(value - self.at(start)?)
    }

    /// Percent change over `days` calendar days.
    pub fn percent_over(&self, days: u64) -> Option<f64> {
        let (_, value) = self.last()?;
        let change = self.change_over(days)?;
        let base = value - change;
        (base.abs() > f64::EPSILON).then(|| change / base * 100.)
    }

    /// Change since the previous observation.
    pub fn change(&self) -> Option<f64> {
        Some(self.last()?.1 - self.previous()?.1)
    }

    pub fn percent(&self) -> Option<f64> {
        let previous = self.previous()?.1;
        let change = self.change()?;
        (previous.abs() > f64::EPSILON).then(|| change / previous * 100.)
    }

    /// Mean of the latest `count` observations.
    pub fn average(&self, count: usize) -> Option<f64> {
        let tail = &self.points[self.points.len().saturating_sub(count)..];
        (!tail.is_empty())
            .then(|| tail.iter().map(|(_, value)| value).sum::<f64>() / tail.len() as f64)
    }

    /// Values of `self` combined with the latest value of `other` on or before each day.
    fn combine(&self, other: &Self, f: impl Fn(f64, f64) -> f64) -> Option<Self> {
        let points = self
            .points
            .iter()
            .filter_map(|&(day, value)| Some((day, f(value, other.at(day)?))))
            .collect::<Vec<_>>();
        (!points.is_empty()).then_some(Self { points })
    }
}

/// Investor net purchases (hundred million won) and advancing issues for one market.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Flow {
    pub market: String,
    pub day: Option<NaiveDate>,
    pub individual: f64,
    pub foreign: f64,
    pub institution: f64,
    pub rise: u32,
    pub fall: u32,
    pub steady: u32,
}

impl Flow {
    pub fn label(&self) -> &str {
        match self.market.as_str() {
            "KOSPI" => "코스피",
            "KOSDAQ" => "코스닥",
            other => other,
        }
    }
}

/// One industry group's move today.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Industry {
    pub name: String,
    pub change: f64,
    pub rise: u32,
    pub fall: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Snapshot {
    pub series: BTreeMap<String, Series>,
    pub flows: Vec<Flow>,
    pub industries: Vec<Industry>,
    /// Whether the domestic market was open when industries were read.
    pub market_open: bool,
    pub fetched: Option<DateTime<Utc>>,
}

impl Snapshot {
    /// A stored or computed series.
    pub fn get(&self, id: &str) -> Option<Cow<'_, Series>> {
        let stored = |id: &str| self.series.get(id);
        let derived = match id {
            "us_curve" => stored("us10y")?.combine(stored("us2y")?, |long, short| long - short),
            "kr_us" => stored("kr10y")?.combine(stored("us10y")?, |korea, us| korea - us),
            "net_liquidity" => {
                let assets = stored("walcl")?;
                let after_tga = assets.combine(stored("tga")?, |assets, tga| assets - tga)?;
                // Reverse repo is reported in billions; the others in millions.
                after_tga.combine(stored("rrp")?, |rest, rrp| rest - rrp * 1000.)
            }
            _ => return stored(id).map(Cow::Borrowed),
        };
        derived.map(Cow::Owned)
    }

    fn has_data(&self) -> bool {
        !self.series.is_empty() || !self.flows.is_empty() || !self.industries.is_empty()
    }

    pub fn climate(&self) -> Climate {
        Climate::read(self)
    }
}

// ---------------------------------------------------------------------------
// Signals

/// How a variable bears on holding stocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Burden,
    Neutral,
    Support,
}

impl Tone {
    fn from_points(points: i32) -> Self {
        match points.signum() {
            1 => Self::Support,
            -1 => Self::Burden,
            _ => Self::Neutral,
        }
    }

    pub fn value(self) -> i32 {
        match self {
            Self::Burden => -1,
            Self::Neutral => 0,
            Self::Support => 1,
        }
    }

    pub fn label(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Burden, false) => "부담",
            (Self::Neutral, false) => "중립",
            (Self::Support, false) => "우호",
            (Self::Burden, true) => "Headwind",
            (Self::Neutral, true) => "Neutral",
            (Self::Support, true) => "Tailwind",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pillar {
    Rates,
    Currency,
    Liquidity,
    Risk,
    Trend,
    Breadth,
}

impl Pillar {
    pub const ALL: [Self; 6] = [
        Self::Rates,
        Self::Currency,
        Self::Liquidity,
        Self::Risk,
        Self::Trend,
        Self::Breadth,
    ];

    pub fn label(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Rates, false) => "금리",
            (Self::Currency, false) => "환율·달러",
            (Self::Liquidity, false) => "유동성",
            (Self::Risk, false) => "위험 심리",
            (Self::Trend, false) => "지수 추세",
            (Self::Breadth, false) => "업종·종목 흐름",
            (Self::Rates, true) => "Rates",
            (Self::Currency, true) => "Dollar & FX",
            (Self::Liquidity, true) => "Liquidity",
            (Self::Risk, true) => "Risk appetite",
            (Self::Trend, true) => "Index trend",
            (Self::Breadth, true) => "Breadth",
        }
    }

    /// The rule behind the signal, shown on hover.
    pub fn rule(self) -> &'static str {
        match self {
            Self::Rates => "미 10년물과 국고채 3년의 1개월 변화 평균이 −10bp 이하면 우호, +10bp 이상이면 부담",
            Self::Currency => "원/달러 1개월 변화가 −1.5% 이하(원화 강세)면 우호, +1.5% 이상(원화 약세)이면 부담",
            Self::Liquidity => "미 순유동성 4주 변화 ±1%와 금융여건지수 4주 변화 ±0.05를 합산",
            Self::Risk => "VIX 16 이하 우호·24 이상 부담, 하이일드 스프레드 1개월 −25bp 이하 우호·+40bp 이상 부담을 합산",
            Self::Trend => "코스피와 S&P 500이 최근 60거래일 평균보다 높으면 우호, 낮으면 부담으로 합산",
            Self::Breadth => "오늘 오른 업종 비율과 코스피·코스닥 상승 종목 비율이 60% 이상이면 우호, 40% 이하면 부담으로 합산",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Signal {
    pub pillar: Pillar,
    /// `None` when the data it needs is missing.
    pub tone: Option<Tone>,
    pub summary: String,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Band {
    StrongBurden,
    Burden,
    Neutral,
    Support,
    StrongSupport,
}

impl Band {
    pub const ALL: [Self; 5] = [
        Self::StrongBurden,
        Self::Burden,
        Self::Neutral,
        Self::Support,
        Self::StrongSupport,
    ];

    fn from_score(score: i32) -> Self {
        match score {
            ..=-4 => Self::StrongBurden,
            -3..=-2 => Self::Burden,
            -1..=1 => Self::Neutral,
            2..=3 => Self::Support,
            _ => Self::StrongSupport,
        }
    }

    pub fn label(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::StrongBurden, false) => "매우 부담",
            (Self::Burden, false) => "부담",
            (Self::Neutral, false) => "중립",
            (Self::Support, false) => "우호",
            (Self::StrongSupport, false) => "매우 우호",
            (Self::StrongBurden, true) => "Strong headwind",
            (Self::Burden, true) => "Headwind",
            (Self::Neutral, true) => "Neutral",
            (Self::Support, true) => "Tailwind",
            (Self::StrongSupport, true) => "Strong tailwind",
        }
    }
}

/// The six signals and their sum.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Climate {
    pub signals: Vec<Signal>,
    pub score: i32,
    pub counted: usize,
}

/// Minimum readable signals before an overall band is shown.
pub(crate) const MIN_SIGNALS: usize = 3;

impl Climate {
    fn read(snapshot: &Snapshot) -> Self {
        let signals = Pillar::ALL
            .iter()
            .map(|&pillar| signal(snapshot, pillar))
            .collect::<Vec<_>>();
        let counted = signals
            .iter()
            .filter(|signal| signal.tone.is_some())
            .count();
        let score = signals
            .iter()
            .filter_map(|signal| signal.tone)
            .map(Tone::value)
            .sum();
        Self {
            signals,
            score,
            counted,
        }
    }

    pub fn band(&self) -> Option<Band> {
        (self.counted >= MIN_SIGNALS).then(|| Band::from_score(self.score))
    }

    pub fn count(&self, tone: Tone) -> usize {
        self.signals
            .iter()
            .filter(|signal| signal.tone == Some(tone))
            .count()
    }
}

/// Points for a value against a supportive and a burdensome threshold.
fn points(value: f64, support: impl Fn(f64) -> bool, burden: impl Fn(f64) -> bool) -> i32 {
    if support(value) {
        1
    } else if burden(value) {
        -1
    } else {
        0
    }
}

pub(crate) fn signed(value: f64, decimals: usize) -> String {
    let text = format!("{:+.*}", decimals, value);
    text.replace('-', "−")
}

fn bp(change: f64) -> String {
    format!("{}bp", signed(change * 100., 0))
}

/// Notes and points gathered for one signal.
#[derive(Default)]
struct Tally {
    notes: Vec<String>,
    total: i32,
    readable: usize,
}

impl Tally {
    fn note(&mut self, text: String) {
        self.notes.push(text);
    }

    fn score(&mut self, text: String, value: i32) {
        self.notes.push(text);
        self.total += value;
        self.readable += 1;
    }

    /// Add the period the numbers cover after the last note.
    fn period(&mut self, text: &str) {
        if let Some(last) = self.notes.last_mut() {
            last.push_str(&format!(" ({text})"));
        }
    }
}

fn signal(snapshot: &Snapshot, pillar: Pillar) -> Signal {
    let get = |id: &str| snapshot.get(id);
    let mut tally = Tally::default();
    let summary: [&str; 3] = match pillar {
        Pillar::Rates => {
            let changes = [("미 10년", "us10y"), ("국고 3년", "kr3y")]
                .into_iter()
                .filter_map(|(name, id)| Some((name, get(id)?.change_over(MONTH)?)))
                .collect::<Vec<_>>();
            for (name, change) in &changes {
                tally.note(format!("{name} {}", bp(*change)));
            }
            if !changes.is_empty() {
                let mean =
                    changes.iter().map(|(_, change)| change).sum::<f64>() / changes.len() as f64;
                tally.total += points(mean, |v| v <= -0.10, |v| v >= 0.10);
                tally.readable += 1;
                tally.period("1개월");
            }
            [
                "금리 상승 · 주식 가치 평가에 부담",
                "금리 변화가 크지 않음",
                "금리 하락 · 주식 가치 평가에 우호",
            ]
        }
        Pillar::Currency => {
            if let Some(change) = get("usdkrw").and_then(|s| s.percent_over(MONTH)) {
                tally.score(
                    format!("원/달러 {}%", signed(change, 1)),
                    points(change, |v| v <= -1.5, |v| v >= 1.5),
                );
            }
            if let Some(change) = get("dxy").and_then(|s| s.percent_over(MONTH)) {
                tally.note(format!("달러 인덱스 {}%", signed(change, 1)));
            }
            tally.period("1개월");
            [
                "원화 약세 · 외국인 자금 이탈 부담",
                "환율이 안정적인 편",
                "원화 강세 · 외국인 자금 유입에 우호",
            ]
        }
        Pillar::Liquidity => {
            if let Some(change) = get("net_liquidity").and_then(|s| s.percent_over(FOUR_WEEKS)) {
                tally.score(
                    format!("미 순유동성 {}%", signed(change, 1)),
                    points(change, |v| v >= 1., |v| v <= -1.),
                );
            }
            if let Some(change) = get("nfci").and_then(|s| s.change_over(FOUR_WEEKS)) {
                tally.score(
                    format!("금융여건지수 {}", signed(change, 2)),
                    points(change, |v| v <= -0.05, |v| v >= 0.05),
                );
            }
            tally.period("4주");
            [
                "유동성 여건이 위축되는 중",
                "유동성 여건 변화가 제한적",
                "유동성 여건이 개선되는 중",
            ]
        }
        Pillar::Risk => {
            if let Some((_, vix)) = get("vix").and_then(|s| s.last()) {
                tally.score(
                    format!("VIX {vix:.1}"),
                    points(vix, |v| v <= 16., |v| v >= 24.),
                );
            }
            if let Some(change) = get("hy").and_then(|s| s.change_over(MONTH)) {
                tally.score(
                    format!("하이일드 스프레드 {}", bp(change)),
                    points(change, |v| v <= -0.25, |v| v >= 0.40),
                );
                tally.period("1개월");
            }
            [
                "변동성 확대 · 신용 위험 경계",
                "위험 심리가 보통 수준",
                "변동성과 신용 위험이 낮은 편",
            ]
        }
        Pillar::Trend => {
            for (name, id) in [("코스피", "kospi"), ("S&P 500", "spx")] {
                let Some(series) = get(id) else { continue };
                let (Some((_, last)), Some(mean)) = (series.last(), series.average(60)) else {
                    continue;
                };
                if mean.abs() <= f64::EPSILON {
                    continue;
                }
                let gap = (last / mean - 1.) * 100.;
                tally.score(
                    format!("{name} {}%", signed(gap, 1)),
                    if gap >= 0. { 1 } else { -1 },
                );
            }
            tally.period("60거래일 평균 대비");
            [
                "주요 지수가 3개월 평균 아래",
                "지수 흐름이 엇갈림",
                "주요 지수가 3개월 평균 위",
            ]
        }
        Pillar::Breadth => {
            let industries = &snapshot.industries;
            if !industries.is_empty() {
                let up = industries.iter().filter(|row| row.change > 0.).count();
                let share = up as f64 / industries.len() as f64;
                tally.score(
                    format!("상승 업종 {up}/{}", industries.len()),
                    points(share, |v| v >= 0.6, |v| v <= 0.4),
                );
            }
            let (rise, fall) = snapshot
                .flows
                .iter()
                .fold((0u32, 0u32), |(rise, fall), flow| {
                    (rise + flow.rise, fall + flow.fall)
                });
            if rise + fall > 0 {
                let share = f64::from(rise) / f64::from(rise + fall);
                tally.score(
                    format!("상승 종목 {:.0}%", share * 100.),
                    points(share, |v| v >= 0.6, |v| v <= 0.4),
                );
            }
            [
                "오늘 하락 업종·종목이 우세",
                "오늘 업종 흐름이 엇갈림",
                "오늘 상승 업종·종목이 우세",
            ]
        }
    };
    let tone = (tally.readable > 0).then(|| Tone::from_points(tally.total));
    Signal {
        pillar,
        tone,
        summary: match tone {
            Some(Tone::Burden) => summary[0],
            Some(Tone::Neutral) => summary[1],
            Some(Tone::Support) => summary[2],
            None => "자료 부족",
        }
        .into(),
        detail: tally.notes.join(" · "),
    }
}

// ---------------------------------------------------------------------------
// Parsing

fn number(text: &str) -> Option<f64> {
    let cleaned = text.trim().replace(',', "");
    let cleaned = cleaned.trim_start_matches('+');
    let value = cleaned.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()
}

#[derive(Deserialize)]
struct Price {
    #[serde(rename = "localTradedAt")]
    traded: String,
    #[serde(rename = "closePrice")]
    close: String,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "isSuccess", default)]
    success: bool,
    result: Vec<Price>,
}

fn prices(rows: Vec<Price>) -> Result<Series> {
    let points = rows
        .iter()
        .filter_map(|row| Some((date(&row.traded)?, number(&row.close)?)))
        .collect();
    Series::from_points(points)
}

fn parse_market(bytes: &[u8]) -> Result<Series> {
    let envelope: Envelope = serde_json::from_slice(bytes).context("market index response")?;
    ensure!(envelope.success, "Provider reported a failure");
    prices(envelope.result)
}

fn parse_index(bytes: &[u8]) -> Result<Series> {
    let rows: Vec<Price> = serde_json::from_slice(bytes).context("index response")?;
    prices(rows)
}

fn parse_fred(bytes: &[u8], id: &str) -> Result<Series> {
    let text = std::str::from_utf8(bytes).context("FRED response is not text")?;
    let mut lines = text.lines();
    let header = lines.next().unwrap_or_default();
    ensure!(
        header.trim().ends_with(id) && header.contains(','),
        "Unexpected FRED header"
    );
    let points = lines
        .filter_map(|line| {
            let (day, value) = line.split_once(',')?;
            Some((
                NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?,
                number(value)?,
            ))
        })
        .collect();
    Series::from_points(points)
}

#[derive(Deserialize)]
struct Integration {
    #[serde(rename = "dealTrendInfo")]
    deal: Option<Deal>,
    #[serde(rename = "upDownStockInfo")]
    breadth: Option<UpDown>,
}

#[derive(Deserialize)]
struct Deal {
    bizdate: String,
    #[serde(rename = "personalValue")]
    individual: String,
    #[serde(rename = "foreignValue")]
    foreign: String,
    #[serde(rename = "institutionalValue")]
    institution: String,
}

#[derive(Deserialize)]
struct UpDown {
    #[serde(rename = "riseCount")]
    rise: String,
    #[serde(rename = "upperCount", default)]
    upper: String,
    #[serde(rename = "fallCount")]
    fall: String,
    #[serde(rename = "lowerCount", default)]
    lower: String,
    #[serde(rename = "steadyCount")]
    steady: String,
}

fn count(text: &str) -> u32 {
    number(text).map_or(0, |value| value.max(0.) as u32)
}

fn parse_flow(bytes: &[u8], market: &str) -> Result<Flow> {
    let data: Integration = serde_json::from_slice(bytes).context("integration response")?;
    let deal = data.deal.context("No investor trend")?;
    let breadth = data.breadth;
    Ok(Flow {
        market: market.into(),
        day: NaiveDate::parse_from_str(&deal.bizdate, "%Y%m%d").ok(),
        individual: number(&deal.individual).context("individual")?,
        foreign: number(&deal.foreign).context("foreign")?,
        institution: number(&deal.institution).context("institution")?,
        // Limit-up and limit-down issues are counted with the rest.
        rise: breadth
            .as_ref()
            .map_or(0, |b| count(&b.rise) + count(&b.upper)),
        fall: breadth
            .as_ref()
            .map_or(0, |b| count(&b.fall) + count(&b.lower)),
        steady: breadth.as_ref().map_or(0, |b| count(&b.steady)),
    })
}

#[derive(Deserialize)]
struct Groups {
    groups: Vec<Group>,
    #[serde(rename = "marketStatus", default)]
    status: String,
}

#[derive(Deserialize)]
struct Group {
    name: String,
    #[serde(rename = "changeRate")]
    change: String,
    #[serde(rename = "riseCount", default)]
    rise: u32,
    #[serde(rename = "fallCount", default)]
    fall: u32,
    #[serde(rename = "totalCount", default)]
    total: u32,
}

fn parse_industries(bytes: &[u8]) -> Result<(Vec<Industry>, bool)> {
    let data: Groups = serde_json::from_slice(bytes).context("industry response")?;
    let mut rows = data
        .groups
        .into_iter()
        .filter_map(|group| {
            Some(Industry {
                name: group.name.trim().to_owned(),
                change: number(&group.change)?,
                rise: group.rise,
                fall: group.fall,
                total: group.total,
            })
        })
        .filter(|row| !row.name.is_empty())
        .collect::<Vec<_>>();
    ensure!(!rows.is_empty(), "No industries");
    rows.sort_by(|a, b| b.change.total_cmp(&a.change));
    Ok((rows, data.status.eq_ignore_ascii_case("OPEN")))
}

// ---------------------------------------------------------------------------
// Fetching

#[derive(Clone, Copy)]
enum Job {
    Series(&'static Indicator),
    Flow(&'static str),
    Industries,
}

enum Part {
    Series(&'static str, Series),
    Flow(Flow),
    Industries(Vec<Industry>, bool),
}

fn jobs() -> Vec<Job> {
    INDICATORS
        .iter()
        .filter(|indicator| !matches!(indicator.feed, Feed::Derived))
        .map(Job::Series)
        .chain([Job::Flow("KOSPI"), Job::Flow("KOSDAQ"), Job::Industries])
        .collect()
}

fn url(job: Job, today: NaiveDate) -> String {
    match job {
        Job::Series(indicator) => match indicator.feed {
            Feed::Market(category, code) => format!(
                "https://m.stock.naver.com/front-api/marketIndex/prices?category={category}&reutersCode={}&page=1&pageSize=60",
                code.replace('=', "%3D")
            ),
            Feed::Domestic(code) => {
                format!("https://m.stock.naver.com/api/index/{code}/price?pageSize=60&page=1")
            }
            Feed::World(code) => {
                format!("https://api.stock.naver.com/index/{code}/price?page=1&pageSize=60")
            }
            Feed::Fred(id) => {
                let since = today
                    .checked_sub_days(Days::new(FRED_DAYS))
                    .unwrap_or(today);
                format!("https://fred.stlouisfed.org/graph/fredgraph.csv?id={id}&cosd={since}")
            }
            Feed::Derived => unreachable!("derived series are not fetched"),
        },
        Job::Flow(market) => format!("https://m.stock.naver.com/api/index/{market}/integration"),
        Job::Industries => "https://m.stock.naver.com/api/stocks/industry?page=1&pageSize=100".into(),
    }
}

fn run(job: Job, today: NaiveDate) -> Result<Part> {
    let bytes = crate::public_data::download(&url(job, today), LIMIT, TIMEOUT)?;
    Ok(match job {
        Job::Series(indicator) => Part::Series(
            indicator.id,
            match indicator.feed {
                Feed::Market(..) => parse_market(&bytes)?,
                Feed::Domestic(_) | Feed::World(_) => parse_index(&bytes)?,
                Feed::Fred(id) => parse_fred(&bytes, id)?,
                Feed::Derived => unreachable!("derived series are not fetched"),
            },
        ),
        Job::Flow(market) => Part::Flow(parse_flow(&bytes, market)?),
        Job::Industries => {
            let (rows, open) = parse_industries(&bytes)?;
            Part::Industries(rows, open)
        }
    })
}

fn job_label(job: Job) -> &'static str {
    match job {
        Job::Series(indicator) => indicator.name,
        Job::Flow("KOSPI") => "코스피 수급",
        Job::Flow(_) => "코스닥 수급",
        Job::Industries => "업종 등락",
    }
}

/// Fetch every feed with a few workers. Feeds that fail keep their previous values.
fn fetch_all(previous: Option<Snapshot>) -> Update {
    let today = Utc::now().date_naive();
    let queue = Mutex::new(jobs().into_iter().collect::<VecDeque<_>>());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                // The guard is dropped inside the closure, so fetching runs unlocked.
                while let Some(job) = queue.lock().ok().and_then(|mut queue| queue.pop_front()) {
                    let result = run(job, today);
                    if let Ok(mut results) = results.lock() {
                        results.push((job, result));
                    }
                }
            });
        }
    });
    let mut snapshot = previous.unwrap_or_default();
    let mut failed = Vec::new();
    let mut flows = Vec::new();
    let mut succeeded = 0;
    for (job, result) in results.into_inner().unwrap_or_default() {
        match result {
            Ok(Part::Series(id, series)) => {
                snapshot.series.insert(id.into(), series);
                succeeded += 1;
            }
            Ok(Part::Flow(flow)) => {
                flows.push(flow);
                succeeded += 1;
            }
            Ok(Part::Industries(rows, open)) => {
                snapshot.industries = rows;
                snapshot.market_open = open;
                succeeded += 1;
            }
            Err(error) => {
                tracing::warn!("Market pulse {}: {error:#}", job_label(job));
                failed.push(job_label(job).to_owned());
            }
        }
    }
    if !flows.is_empty() {
        for flow in flows {
            snapshot.flows.retain(|old| old.market != flow.market);
            snapshot.flows.push(flow);
        }
        snapshot.flows.sort_by_key(|flow| flow.market != "KOSPI");
    }
    if succeeded > 0 {
        snapshot.fetched = Some(Utc::now());
    }
    failed.sort();
    Update {
        snapshot,
        failed,
        succeeded,
    }
}

struct Update {
    snapshot: Snapshot,
    failed: Vec<String>,
    succeeded: usize,
}

fn load(path: &Path) -> Option<Snapshot> {
    let raw = fs::read(path).ok()?;
    let snapshot: Snapshot = serde_json::from_slice(&raw).ok()?;
    (snapshot.has_data() && snapshot.fetched.is_none_or(|time| time <= Utc::now()))
        .then_some(snapshot)
}

fn save(path: &Path, snapshot: &Snapshot) -> Result<()> {
    let folder = path.parent().context("cache folder")?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), snapshot)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

/// Indicators for the home screen: cached on disk, refreshed in the background.
pub(crate) struct Pulse {
    path: PathBuf,
    pub snapshot: Option<Snapshot>,
    read_cache: bool,
    pub loading: bool,
    last_attempt: Option<Instant>,
    /// Feeds that failed in the latest attempt; their previous values remain.
    pub failed: Vec<String>,
    /// The latest attempt returned nothing at all.
    pub offline: bool,
    force: bool,
    tx: mpsc::Sender<Update>,
    rx: mpsc::Receiver<Update>,
}

impl Pulse {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            path: root.join("cache/market-pulse-v1.json"),
            snapshot: None,
            read_cache: false,
            loading: false,
            last_attempt: None,
            failed: Vec::new(),
            offline: false,
            force: false,
            tx,
            rx,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(update) = self.rx.try_recv() {
            self.loading = false;
            self.offline = update.succeeded == 0;
            self.failed = update.failed;
            if update.snapshot.has_data() {
                self.snapshot = Some(update.snapshot);
            }
        }
    }

    /// Ask for fresh values on the next frame the home screen is shown.
    pub fn refresh(&mut self) {
        self.force = true;
    }

    /// Load the cache and start a fetch when the data is old. Call while the home screen shows.
    pub fn ensure(&mut self, ctx: &egui::Context) {
        if !self.read_cache {
            self.read_cache = true;
            if self.snapshot.is_none() {
                self.snapshot = load(&self.path);
            }
        }
        if self.loading || crate::ui_audit::worker_active() {
            return;
        }
        let fresh = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.fetched)
            .and_then(|time| (Utc::now() - time).to_std().ok())
            .is_some_and(|age| age < REFRESH);
        let waiting = self
            .last_attempt
            .is_some_and(|time| time.elapsed() < if self.offline { RETRY } else { REFRESH });
        if !std::mem::take(&mut self.force) && (fresh || waiting) {
            return;
        }
        self.loading = true;
        self.last_attempt = Some(Instant::now());
        let previous = self.snapshot.clone();
        let path = self.path.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let update = fetch_all(previous);
            if update.succeeded > 0 {
                if let Err(error) = save(&path, &update.snapshot) {
                    tracing::warn!("Market pulse cache: {error:#}");
                }
            }
            let _ = tx.send(update);
            ctx.request_repaint();
        });
    }

    /// Fixed values for the UI audit, which never touches the network.
    #[cfg(feature = "ui-audit")]
    pub fn install(&mut self, snapshot: Snapshot) {
        self.snapshot = Some(snapshot);
        self.read_cache = true;
        self.failed.clear();
        self.offline = false;
    }
}

/// Synthetic, deterministic indicators for tests and the UI audit.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample(today: NaiveDate) -> Snapshot {
    let wave = |start: f64, drift: f64, swing: f64, count: usize, step: u64| {
        let points = (0..count)
            .map(|index| {
                let back = (count - 1 - index) as u64 * step;
                let day = today.checked_sub_days(Days::new(back)).unwrap_or(today);
                let t = index as f64;
                (day, start + drift * t + swing * (t / 4.).sin())
            })
            .collect();
        Series { points }
    };
    let mut series = BTreeMap::new();
    for (id, start, drift, swing, count, step) in [
        ("us2y", 4.95, -0.0030, 0.03, 60, 1),
        ("us10y", 5.25, -0.0045, 0.04, 60, 1),
        ("kr3y", 3.82, -0.0040, 0.02, 60, 1),
        ("kr10y", 3.98, -0.0016, 0.02, 60, 1),
        ("fed", 4.25, -0.0025, 0., 60, 1),
        ("usdkrw", 1338., -0.42, 4.5, 60, 1),
        ("dxy", 106.1, -0.025, 0.35, 60, 1),
        ("jpykrw", 905., -1.4, 5., 60, 1),
        ("eurkrw", 1452., -0.35, 6., 60, 1),
        ("walcl", 6_690_000., 3_000., 4_000., 18, 7),
        ("tga", 880_000., 4_500., 18_000., 18, 7),
        ("rrp", 3.2, -0.045, 0.6, 60, 1),
        ("hy", 3.30, 0.0045, 0.05, 60, 1),
        ("vix", 17.5, 0.06, 1.4, 60, 1),
        ("nfci", -0.46, 0.0035, 0.01, 18, 7),
        ("kospi", 4_890., 5.6, 45., 60, 1),
        ("kosdaq", 905., 0.8, 9., 60, 1),
        ("spx", 6_980., 4.1, 55., 60, 1),
        ("nasdaq", 23_600., 15., 210., 60, 1),
        ("wti", 76.4, 0.09, 1.6, 60, 1),
        ("gold", 3_520., 4.1, 28., 60, 1),
    ] {
        series.insert(id.to_owned(), wave(start, drift, swing, count, step));
    }
    let industries = [
        ("철강", 4.21),
        ("조선", 3.08),
        ("전기제품", 2.64),
        ("은행", 1.92),
        ("화학", 1.55),
        ("증권", 1.21),
        ("건설", 0.94),
        ("자동차", 0.71),
        ("반도체와반도체장비", 0.48),
        ("IT서비스", 0.33),
        ("식품", 0.12),
        ("통신장비", -0.08),
        ("디스플레이패널", -0.26),
        ("게임엔터테인먼트", -0.41),
        ("제약", -0.63),
        ("소프트웨어", -0.88),
        ("화장품", -1.12),
        ("생물공학", -1.47),
        ("항공사", -2.05),
        ("방송과엔터테인먼트", -2.74),
    ]
    .into_iter()
    .map(|(name, change)| Industry {
        name: name.into(),
        change,
        rise: 20,
        fall: 10,
        total: 32,
    })
    .collect();
    Snapshot {
        series,
        flows: vec![
            Flow {
                market: "KOSPI".into(),
                day: Some(today),
                individual: -1_826.,
                foreign: 2_415.,
                institution: -431.,
                rise: 512,
                fall: 341,
                steady: 52,
            },
            Flow {
                market: "KOSDAQ".into(),
                day: Some(today),
                individual: 904.,
                foreign: -612.,
                institution: -207.,
                rise: 801,
                fall: 853,
                steady: 98,
            },
        ],
        industries,
        market_open: false,
        fetched: Some(Utc::now()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn indicator_ids_are_unique_and_derived_inputs_are_fetched() {
        let mut ids = INDICATORS.iter().map(|i| i.id).collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), INDICATORS.len());
        for input in ["us10y", "us2y", "kr10y", "walcl", "tga", "rrp"] {
            assert!(matches!(
                indicator_by_id(input).unwrap().feed,
                Feed::Fred(_) | Feed::Market(..)
            ));
        }
        assert_eq!(jobs().len(), INDICATORS.len() - 3 + 3);
    }

    #[test]
    fn naver_market_prices_are_ordered_and_deduplicated() {
        let body = br#"{"isSuccess":true,"detailCode":"","message":"","result":[
            {"localTradedAt":"2026-12-07T17:05:00-05:00","closePrice":"5.0040","fluctuations":"-0.0180"},
            {"localTradedAt":"2026-12-07T09:00:00-05:00","closePrice":"5.0100"},
            {"localTradedAt":"2026-12-04T17:05:00-05:00","closePrice":"5.0220"},
            {"localTradedAt":"2026-12-03","closePrice":"1,314.30"}]}"#;
        let series = parse_market(body).unwrap();
        assert_eq!(series.points.len(), 3);
        assert_eq!(series.points[0], (day("2026-12-03"), 1314.3));
        assert_eq!(series.last(), Some((day("2026-12-07"), 5.004)));
        assert!(parse_market(br#"{"isSuccess":false,"result":[]}"#).is_err());
        assert!(parse_market(br#"{"detailCode":"","result":"pageSize must be less"}"#).is_err());
    }

    #[test]
    fn index_and_fred_responses_parse() {
        let body = br#"[{"localTradedAt":"2026-12-08","closePrice":"5,211.82","fluctuationsRatio":"-0.23"},
            {"localTradedAt":"2026-12-07","closePrice":"5,223.94"}]"#;
        let series = parse_index(body).unwrap();
        assert_eq!(series.last(), Some((day("2026-12-08"), 5211.82)));
        assert!((series.percent().unwrap() + 0.232).abs() < 0.001);

        let csv = b"observation_date,DGS10\n2026-12-01,5.06\n2026-12-02,\n2026-12-03,.\n2026-12-04,5.01\n";
        let series = parse_fred(csv, "DGS10").unwrap();
        assert_eq!(series.points.len(), 2);
        assert!(parse_fred(csv, "WALCL").is_err());
        assert!(parse_fred(b"PK\x03\x04zip", "DGS10").is_err());
    }

    #[test]
    fn flows_and_industries_parse() {
        let body = br#"{"dealTrendInfo":{"bizdate":"20261208","personalValue":"+826","foreignValue":"-4,175","institutionalValue":"+1,441"},
            "upDownStockInfo":{"upperCount":"1","riseCount":"563","lowerCount":"0","fallCount":"298","steadyCount":"45"}}"#;
        let flow = parse_flow(body, "KOSPI").unwrap();
        assert_eq!(flow.day, Some(day("2026-12-08")));
        assert_eq!(
            (flow.individual, flow.foreign, flow.institution),
            (826., -4175., 1441.)
        );
        assert_eq!((flow.rise, flow.fall, flow.steady), (564, 298, 45));

        let body = r#"{"groups":[{"no":1,"name":"화학","changeRate":"4.38","riseCount":80,"fallCount":36,"totalCount":122},
            {"no":2,"name":"철강","changeRate":"6.71","riseCount":38,"fallCount":12,"totalCount":56},
            {"no":3,"name":"항공사","changeRate":"-5.40"}],"marketStatus":"OPEN"}"#;
        let (rows, open) = parse_industries(body.as_bytes()).unwrap();
        assert!(open);
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["철강", "화학", "항공사"]
        );
    }

    #[test]
    fn changes_need_history_that_reaches_back() {
        let series = Series {
            points: vec![
                (day("2026-11-01"), 4.0),
                (day("2026-11-20"), 4.2),
                (day("2026-12-01"), 4.5),
            ],
        };
        assert!((series.change_over(30).unwrap() - 0.5).abs() < 1e-9);
        assert!((series.change_over(10).unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(series.change_over(60), None);
        assert!((series.percent_over(30).unwrap() - 12.5).abs() < 1e-9);
        assert_eq!(series.at(day("2026-10-01")), None);
    }

    #[test]
    fn derived_series_align_on_the_latest_earlier_value() {
        let mut snapshot = Snapshot::default();
        let put = |snapshot: &mut Snapshot, id: &str, points: &[(&str, f64)]| {
            snapshot.series.insert(
                id.into(),
                Series {
                    points: points.iter().map(|(d, v)| (day(d), *v)).collect(),
                },
            );
        };
        put(
            &mut snapshot,
            "walcl",
            &[("2026-11-25", 6_700_000.), ("2026-12-02", 6_740_000.)],
        );
        put(
            &mut snapshot,
            "tga",
            &[("2026-11-25", 900_000.), ("2026-12-02", 960_000.)],
        );
        put(
            &mut snapshot,
            "rrp",
            &[("2026-11-24", 1.0), ("2026-12-01", 0.5)],
        );
        let net = snapshot.get("net_liquidity").unwrap();
        assert_eq!(
            net.last(),
            Some((day("2026-12-02"), 6_740_000. - 960_000. - 500.))
        );
        put(&mut snapshot, "us10y", &[("2026-12-04", 5.0)]);
        put(&mut snapshot, "us2y", &[("2026-12-04", 4.8)]);
        assert!((snapshot.get("us_curve").unwrap().last().unwrap().1 - 0.2).abs() < 1e-9);
        assert!(snapshot.get("kr_us").is_none());
    }

    #[test]
    fn climate_needs_three_signals_and_sums_tones() {
        let empty = Snapshot::default().climate();
        assert_eq!((empty.counted, empty.band()), (0, None));
        assert!(empty
            .signals
            .iter()
            .all(|s| s.tone.is_none() && s.summary == "자료 부족"));

        let snapshot = sample(day("2026-12-08"));
        let climate = snapshot.climate();
        assert_eq!(climate.counted, Pillar::ALL.len());
        let rates = &climate.signals[0];
        // Both sample yields fall by more than 10bp over a month.
        assert_eq!(rates.tone, Some(Tone::Support));
        assert!(rates.detail.contains("미 10년") && rates.detail.ends_with("(1개월)"));
        assert_eq!(climate.band(), Some(Band::from_score(climate.score)));
        assert_eq!(
            climate.count(Tone::Support)
                + climate.count(Tone::Neutral)
                + climate.count(Tone::Burden),
            6
        );
    }

    #[test]
    fn bands_cover_every_score() {
        assert_eq!(Band::from_score(-6), Band::StrongBurden);
        assert_eq!(Band::from_score(-2), Band::Burden);
        assert_eq!(Band::from_score(0), Band::Neutral);
        assert_eq!(Band::from_score(3), Band::Support);
        assert_eq!(Band::from_score(6), Band::StrongSupport);
        assert_eq!(signed(-0.123, 1), "−0.1");
        assert_eq!(bp(0.153), "+15bp");
    }

    #[test]
    fn cache_round_trip_keeps_values() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cache/market-pulse-v1.json");
        let mut snapshot = sample(day("2026-12-08"));
        // Short decimals, as the sources publish them, parse back exactly.
        for series in snapshot.series.values_mut() {
            for (_, value) in &mut series.points {
                *value = (*value * 1e4).round() / 1e4;
            }
        }
        save(&path, &snapshot).unwrap();
        assert_eq!(load(&path), Some(snapshot));
        fs::write(&path, b"{not json").unwrap();
        assert_eq!(load(&path), None);
    }
}

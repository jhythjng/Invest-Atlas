//! 테마·업종별 등락률. NAVER 증권 모바일의 공개 시세(테마 약 260개, 업종 약 80개)를
//! 받아 데이터 폴더의 `cache/naver-themes-v1`에 둔다. 요청 주소에는 묶음 종류와
//! 번호, 쪽 번호만 들어가며 사용자의 종목이나 기록은 보내지 않는다.
//!
//! 테마는 NAVER가 고른 종목만 담는다(상장 보통주의 약 86%). 업종은 코스피·코스닥
//! 전 종목을 빠짐없이 나누므로, 테마에 없는 종목은 업종 보기에서 찾는다.
//! **전체 종목**은 NAVER의 시가총액 순 목록(코스피·코스닥, ETF·ETN 제외)이다.
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Datelike, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex, PoisonError,
    },
    time::{Duration, Instant},
};

const HOST: &str = "https://m.stock.naver.com/api/stocks";
/// NAVER refuses page sizes above 100.
const PAGE: usize = 100;
const MAX_PAGES: usize = 20;
/// The whole-market lists run to about 25 pages each, funds included.
const MARKET_PAGES: usize = 40;
/// Whole-market pages read at the same time: one at a time took almost a
/// minute for the 44 pages.
const MARKET_WORKERS: usize = 4;
const PAGE_BYTES: usize = 1_048_576;
const CACHE_BYTES: u64 = 8 * 1_048_576;
/// While the market trades the rates move by the minute.
const OPEN_REFRESH: Duration = Duration::from_secs(120);
const CLOSED_REFRESH: Duration = Duration::from_secs(1800);
/// The whole market is some 45 pages, so it is read less often.
const MARKET_OPEN_REFRESH: Duration = Duration::from_secs(600);
const MARKET_CLOSED_REFRESH: Duration = Duration::from_secs(3600);
const RETRY: Duration = Duration::from_secs(60);
/// Which industry a company is in changes rarely, and reading it takes some
/// 90 pages.
const INDUSTRY_REFRESH: Duration = Duration::from_secs(24 * 3600);
const WHAT: &str = "Theme prices";
const MAX_JOBS: usize = 2;
const NAME_CHARS: usize = 80;
const REASON_CHARS: usize = 400;
const ABOUT_CHARS: usize = 2000;

/// Which grouping a screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Board {
    #[default]
    Theme,
    Industry,
    /// Every KOSPI and KOSDAQ stock in one table, read as one group (no 0).
    Market,
}

impl Board {
    /// The tabs of the theme screen.
    pub const TABS: [Self; 3] = [Self::Theme, Self::Industry, Self::Market];

    fn path(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Industry => "industry",
            Self::Market => "market",
        }
    }

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Theme, false) => "테마",
            (Self::Theme, true) => "Themes",
            (Self::Industry, false) => "업종",
            (Self::Industry, true) => "Industries",
            (Self::Market, false) => "전체 종목",
            (Self::Market, true) => "All stocks",
        }
    }
}

/// One theme or industry and how its members moved today.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Group {
    pub no: u32,
    pub name: String,
    /// Average change of the members in percent.
    pub rate: f64,
    pub rise: u32,
    pub fall: u32,
    pub steady: u32,
    pub total: u32,
}

/// Every group of one board, as last received.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Overview {
    pub board: Board,
    pub groups: Vec<Group>,
    /// Whether the market was trading when this was read.
    pub open: bool,
    pub fetched: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Market {
    Kospi,
    Kosdaq,
    Konex,
}

impl Market {
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Kospi, false) => "코스피",
            (Self::Kosdaq, false) => "코스닥",
            (Self::Konex, false) => "코넥스",
            (Self::Kospi, true) => "KOSPI",
            (Self::Kosdaq, true) => "KOSDAQ",
            (Self::Konex, true) => "KONEX",
        }
    }

    /// The exchange name saved on a company.
    pub fn exchange(self) -> &'static str {
        match self {
            Self::Kospi => "KOSPI",
            Self::Kosdaq => "KOSDAQ",
            Self::Konex => "KONEX",
        }
    }
}

/// One listed company inside a group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Member {
    pub code: String,
    pub name: String,
    pub market: Market,
    pub price: Option<u64>,
    /// Change from the previous close in KRW.
    pub change: Option<i64>,
    pub rate: Option<f64>,
    /// Today's traded value in KRW.
    pub value: Option<u64>,
    /// Market capitalisation in KRW.
    pub cap: Option<u64>,
    /// Why NAVER put the company in this theme.
    pub reason: String,
}

/// A group with its members.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Detail {
    pub board: Board,
    pub group: Group,
    /// NAVER's description of a theme; empty for an industry.
    pub about: String,
    pub members: Vec<Member>,
    pub open: bool,
    pub fetched: DateTime<Utc>,
}

/// Which NAVER industry each KOSPI and KOSDAQ company is in, for the
/// whole-market table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Industries {
    /// Company code to industry name.
    pub names: HashMap<String, String>,
    pub fetched: DateTime<Utc>,
}

impl Industries {
    pub fn of(&self, code: &str) -> Option<&str> {
        self.names.get(code).map(String::as_str)
    }
}

// ---------------------------------------------------------------------------
// Parsing

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGroup {
    no: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    change_rate: Value,
    #[serde(default)]
    rise_count: u32,
    #[serde(default)]
    fall_count: u32,
    #[serde(default)]
    steady_count: u32,
    #[serde(default)]
    total_count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawList {
    #[serde(default)]
    groups: Vec<RawGroup>,
    #[serde(default)]
    total_count: usize,
    #[serde(default)]
    market_status: String,
}

#[derive(Deserialize, Default)]
struct RawExchange {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct RawCompare {
    #[serde(default)]
    code: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMember {
    #[serde(default)]
    item_code: String,
    #[serde(default)]
    stock_name: String,
    #[serde(default)]
    stock_end_type: String,
    #[serde(default)]
    sosok: String,
    #[serde(default)]
    stock_exchange_type: Option<RawExchange>,
    #[serde(default)]
    close_price_raw: Value,
    #[serde(default)]
    compare_to_previous_close_price_raw: Value,
    #[serde(default)]
    compare_to_previous_price: Option<RawCompare>,
    #[serde(default)]
    fluctuations_ratio: Value,
    #[serde(default)]
    accumulated_trading_value_raw: Value,
    #[serde(default)]
    market_value_raw: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    #[serde(default)]
    stocks: Vec<RawMember>,
    #[serde(default)]
    group_info: Option<RawGroup>,
    #[serde(default)]
    theme_description: Option<String>,
    #[serde(default)]
    theme_item_info_map: Option<HashMap<String, String>>,
    #[serde(default)]
    total_count: usize,
    #[serde(default)]
    market_status: String,
}

fn number(value: &Value) -> Option<f64> {
    let parsed = match value {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => {
            let cleaned = s.trim().replace(',', "");
            cleaned.trim_start_matches('+').parse::<f64>().ok()?
        }
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

fn whole(value: &Value) -> Option<u64> {
    number(value)
        .filter(|v| *v >= 0. && *v < 1e19)
        .map(|v| v.round() as u64)
}

/// Trimmed text without control characters, cut to `limit` characters.
pub(crate) fn clean(text: &str, limit: usize) -> String {
    let joined = text
        .split(|c: char| c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = joined.trim();
    match trimmed.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", trimmed[..cut].trim_end()),
        None => trimmed.to_owned(),
    }
}

fn group(raw: RawGroup) -> Option<Group> {
    let name = clean(&raw.name, NAME_CHARS);
    if name.is_empty() {
        return None;
    }
    Some(Group {
        no: raw.no,
        name,
        rate: number(&raw.change_rate)?,
        rise: raw.rise_count,
        fall: raw.fall_count,
        steady: raw.steady_count,
        total: raw.total_count,
    })
}

pub(crate) fn valid_code(code: &str) -> bool {
    code.len() == 6
        && code.as_bytes()[0].is_ascii_digit()
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

fn member(raw: RawMember, reasons: &HashMap<String, String>) -> Option<Member> {
    // Funds (ETF, ETN) are not companies.
    if !(raw.stock_end_type.is_empty() || raw.stock_end_type.eq_ignore_ascii_case("stock")) {
        return None;
    }
    let code = raw.item_code.trim().to_ascii_uppercase();
    let name = clean(&raw.stock_name, NAME_CHARS);
    if !valid_code(&code) || name.is_empty() {
        return None;
    }
    let exchange = raw.stock_exchange_type.unwrap_or_default().name;
    let market = match (exchange.to_ascii_uppercase().as_str(), raw.sosok.as_str()) {
        ("KOSPI", _) | ("", "0") => Market::Kospi,
        ("KOSDAQ", _) | ("", "1") => Market::Kosdaq,
        ("KONEX", _) | ("", "2") => Market::Konex,
        _ => return None,
    };
    // NAVER signs falling moves, but a lower-limit or falling code wins if it
    // ever does not.
    let falling = raw
        .compare_to_previous_price
        .is_some_and(|c| matches!(c.code.as_str(), "4" | "5"));
    let sign = |v: f64| if falling { -v.abs() } else { v };
    let change = number(&raw.compare_to_previous_close_price_raw)
        .map(sign)
        .filter(|v| v.abs() < 1e15)
        .map(|v| v.round() as i64);
    let rate = number(&raw.fluctuations_ratio).map(sign);
    let reason = reasons
        .get(&code)
        .map(|r| clean(r, REASON_CHARS))
        .unwrap_or_default();
    Some(Member {
        price: whole(&raw.close_price_raw).filter(|p| *p > 0),
        change,
        rate,
        value: whole(&raw.accumulated_trading_value_raw),
        cap: whole(&raw.market_value_raw),
        code,
        name,
        market,
        reason,
    })
}

fn list_url(board: Board, page: usize) -> String {
    format!("{HOST}/{}?page={page}&pageSize={PAGE}", board.path())
}

fn detail_url(board: Board, no: u32, page: usize) -> String {
    format!("{HOST}/{}/{no}?page={page}&pageSize={PAGE}", board.path())
}

fn market_url(market: &str, page: usize) -> String {
    format!("{HOST}/marketValue/{market}?page={page}&pageSize={PAGE}")
}

/// Reads every page of a board through `get` (a URL to bytes).
fn read_list(
    board: Board,
    mut get: impl FnMut(&str) -> Result<Vec<u8>>,
    now: DateTime<Utc>,
) -> Result<Overview> {
    let mut groups = Vec::new();
    let mut seen = HashSet::new();
    let mut open = false;
    for page in 1..=MAX_PAGES {
        let bytes = get(&list_url(board, page))?;
        let raw: RawList = serde_json::from_slice(&bytes).context("theme list response")?;
        open |= raw.market_status.eq_ignore_ascii_case("OPEN");
        let received = raw.groups.len();
        for item in raw.groups {
            let Some(item) = group(item) else { continue };
            // NAVER's industry "기타" holds only funds (ETF, ETN).
            if board == Board::Industry && item.name == "기타" {
                continue;
            }
            if seen.insert(item.no) {
                groups.push(item);
            }
        }
        if received < PAGE || page * PAGE >= raw.total_count {
            break;
        }
    }
    ensure!(!groups.is_empty(), "No theme groups");
    Ok(Overview {
        board,
        groups,
        open,
        fetched: now,
    })
}

/// Reads one group and every page of its members through `get`.
fn read_detail(
    board: Board,
    no: u32,
    mut get: impl FnMut(&str) -> Result<Vec<u8>>,
    now: DateTime<Utc>,
) -> Result<Detail> {
    let mut found = None;
    let mut about = String::new();
    let mut members = Vec::new();
    let mut seen = HashSet::new();
    let mut open = false;
    for page in 1..=MAX_PAGES {
        let bytes = get(&detail_url(board, no, page))?;
        let raw: RawDetail = serde_json::from_slice(&bytes).context("theme detail response")?;
        open |= raw.market_status.eq_ignore_ascii_case("OPEN");
        if found.is_none() {
            found = raw.group_info.and_then(group);
        }
        if about.is_empty() {
            about = clean(raw.theme_description.as_deref().unwrap_or(""), ABOUT_CHARS);
        }
        let reasons = raw.theme_item_info_map.unwrap_or_default();
        let received = raw.stocks.len();
        for item in raw.stocks {
            if let Some(item) = member(item, &reasons) {
                if seen.insert(item.code.clone()) {
                    members.push(item);
                }
            }
        }
        if received < PAGE || page * PAGE >= raw.total_count {
            break;
        }
    }
    let group = found.context("No theme information")?;
    ensure!(group.no == no, "Theme number mismatch");
    Ok(Detail {
        board,
        group,
        about,
        members,
        open,
        fetched: now,
    })
}

/// Reads the given pages a few at a time and answers in the order asked.
/// The first failure stops the rest and is the answer.
fn read_pages<W: Copy + Sync, T: Send>(
    wanted: &[W],
    read: &(impl Fn(W) -> Result<T> + Sync),
) -> Result<Vec<T>> {
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Result<T>>>> = wanted.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..MARKET_WORKERS.min(wanted.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(&page) = wanted.get(at) else {
                    break;
                };
                let result = read(page);
                if result.is_err() {
                    next.store(wanted.len(), Ordering::Relaxed);
                }
                *slots[at].lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
            });
        }
    });
    let mut pages = Vec::with_capacity(wanted.len());
    let mut skipped = false;
    for slot in slots {
        match slot.into_inner().unwrap_or_else(PoisonError::into_inner) {
            Some(Ok(page)) => pages.push(page),
            Some(Err(error)) => return Err(error),
            None => skipped = true,
        }
    }
    ensure!(!skipped, "Page not read");
    Ok(pages)
}

/// Reads every KOSPI and KOSDAQ stock, largest first, as one group. The
/// first page of each market gives its size; the rest come a few at a time.
fn read_market(get: impl Fn(&str) -> Result<Vec<u8>> + Sync, now: DateTime<Utc>) -> Result<Detail> {
    const MARKETS: [&str; 2] = ["KOSPI", "KOSDAQ"];
    let read = |(market, page): (&str, usize)| -> Result<RawDetail> {
        let bytes = get(&market_url(market, page))?;
        serde_json::from_slice(&bytes).context("market list response")
    };
    let firsts = read_pages(&MARKETS.map(|market| (market, 1)), &read)?;
    let mut wanted = Vec::new();
    for (market, first) in MARKETS.into_iter().zip(&firsts) {
        let pages = if first.stocks.len() < PAGE {
            1
        } else {
            first.total_count.div_ceil(PAGE).clamp(1, MARKET_PAGES)
        };
        wanted.extend((2..=pages).map(|page| (market, page)));
    }
    let mut rest = read_pages(&wanted, &read)?.into_iter();
    let mut members: Vec<Member> = Vec::new();
    let mut seen = HashSet::new();
    let mut open = false;
    let none = HashMap::new();
    for (market, first) in MARKETS.into_iter().zip(firsts) {
        let before = members.len();
        let later = wanted.iter().filter(|(m, _)| *m == market).count();
        for raw in std::iter::once(first).chain(rest.by_ref().take(later)) {
            open |= raw.market_status.eq_ignore_ascii_case("OPEN");
            for item in raw.stocks {
                if let Some(item) = member(item, &none) {
                    if seen.insert(item.code.clone()) {
                        members.push(item);
                    }
                }
            }
        }
        ensure!(members.len() > before, "No {market} stocks");
    }
    let rates: Vec<f64> = members.iter().filter_map(|m| m.rate).collect();
    let count = |keep: fn(f64) -> bool| rates.iter().filter(|&&r| keep(r)).count() as u32;
    let group = Group {
        no: 0,
        name: Board::Market.label(false).into(),
        rate: if rates.is_empty() {
            0.
        } else {
            rates.iter().sum::<f64>() / rates.len() as f64
        },
        rise: count(|r| r > 0.),
        fall: count(|r| r < 0.),
        steady: count(|r| r == 0.),
        total: members.len() as u32,
    };
    Ok(Detail {
        board: Board::Market,
        group,
        about: String::new(),
        members,
        open,
        fetched: now,
    })
}

/// Reads which industry every company is in: the industry list, then the
/// first page of every industry, then the further pages of the large ones.
fn read_industries(
    get: impl Fn(&str) -> Result<Vec<u8>> + Sync,
    now: DateTime<Utc>,
) -> Result<Industries> {
    let list = read_list(Board::Industry, &get, now)?;
    let read = |(no, page): (u32, usize)| -> Result<RawDetail> {
        let bytes = get(&detail_url(Board::Industry, no, page))?;
        serde_json::from_slice(&bytes).context("industry response")
    };
    let firsts: Vec<(u32, usize)> = list.groups.iter().map(|g| (g.no, 1)).collect();
    let firsts = read_pages(&firsts, &read)?;
    let mut wanted = Vec::new();
    for (group, first) in list.groups.iter().zip(&firsts) {
        if first.stocks.len() >= PAGE {
            let pages = first.total_count.div_ceil(PAGE).clamp(1, MAX_PAGES);
            wanted.extend((2..=pages).map(|page| (group.no, page)));
        }
    }
    let rest = read_pages(&wanted, &read)?;
    let named: HashMap<u32, &str> = list
        .groups
        .iter()
        .map(|g| (g.no, g.name.as_str()))
        .collect();
    let pages = list
        .groups
        .iter()
        .map(|g| g.no)
        .zip(firsts)
        .chain(wanted.iter().map(|&(no, _)| no).zip(rest));
    let none = HashMap::new();
    let mut names = HashMap::new();
    for (no, raw) in pages {
        let Some(&name) = named.get(&no) else {
            continue;
        };
        for item in raw.stocks {
            if let Some(item) = member(item, &none) {
                names.entry(item.code).or_insert_with(|| name.to_owned());
            }
        }
    }
    ensure!(!names.is_empty(), "No industry members");
    Ok(Industries {
        names,
        fetched: now,
    })
}

fn download(url: &str) -> Result<Vec<u8>> {
    crate::public_data::download(url, PAGE_BYTES, 20)
}

// ---------------------------------------------------------------------------
// Cache

fn list_file(folder: &Path, board: Board) -> PathBuf {
    folder.join(format!("{}.json", board.path()))
}

fn detail_file(folder: &Path, board: Board, no: u32) -> PathBuf {
    folder.join(format!("{}-{no}.json", board.path()))
}

fn industries_file(folder: &Path) -> PathBuf {
    folder.join("industries.json")
}

fn read_cache<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > CACHE_BYTES {
        return None;
    }
    serde_json::from_reader(std::io::BufReader::new(file)).ok()
}

fn write_cache<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let folder = path.parent().context("Missing cache folder")?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), value)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn cached_list(folder: &Path, board: Board) -> Option<Overview> {
    let list: Overview = read_cache(&list_file(folder, board))?;
    (list.board == board && !list.groups.is_empty() && list.fetched <= Utc::now()).then_some(list)
}

fn cached_detail(folder: &Path, board: Board, no: u32) -> Option<Detail> {
    let detail: Detail = read_cache(&detail_file(folder, board, no))?;
    (detail.board == board && detail.group.no == no && detail.fetched <= Utc::now())
        .then_some(detail)
}

fn cached_industries(folder: &Path) -> Option<Industries> {
    let map: Industries = read_cache(&industries_file(folder))?;
    (!map.names.is_empty() && map.fetched <= Utc::now()).then_some(map)
}

// ---------------------------------------------------------------------------
// Refresh

/// Weekday trading hours in Seoul, with margin for the opening auction and
/// the closing prices.
fn trading_hours(now: DateTime<Utc>) -> bool {
    let local = now.with_timezone(&crate::quotes::seoul());
    let minutes = local.hour() * 60 + local.minute();
    !matches!(local.weekday(), Weekday::Sat | Weekday::Sun)
        && (8 * 60 + 30..=16 * 60).contains(&minutes)
}

/// Whether data read at `fetched` should be read again at `now`. `slow`
/// is for the whole market, which is read less often.
fn stale(fetched: DateTime<Utc>, open: bool, now: DateTime<Utc>, slow: bool) -> bool {
    let wait = match (open || trading_hours(now), slow) {
        (true, false) => OPEN_REFRESH,
        (false, false) => CLOSED_REFRESH,
        (true, true) => MARKET_OPEN_REFRESH,
        (false, true) => MARKET_CLOSED_REFRESH,
    };
    (now - fetched).to_std().is_ok_and(|age| age >= wait)
}

/// One thing read in the background: what was last received, whether a
/// read is under way and when the last one failed. Stock news uses it too.
pub(crate) struct Slot<T> {
    data: Option<Arc<T>>,
    loading: bool,
    failed_at: Option<Instant>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            data: None,
            loading: false,
            failed_at: None,
        }
    }
}

impl<T> Slot<T> {
    /// A slot holding what an earlier run left in the cache, if anything.
    pub(crate) fn cached(data: Option<T>) -> Self {
        Self {
            data: data.map(Arc::new),
            ..Self::default()
        }
    }

    pub(crate) fn state(&self) -> State<T> {
        State {
            data: self.data.clone(),
            loading: self.loading,
            failed: self.failed_at.is_some(),
        }
    }

    pub(crate) fn data(&self) -> Option<&Arc<T>> {
        self.data.as_ref()
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading
    }

    pub(crate) fn start(&mut self) {
        self.loading = true;
    }

    /// Takes a finished read. A failure keeps what was there and is logged
    /// as `what`.
    pub(crate) fn finish(&mut self, result: Result<T>, what: &str) {
        self.loading = false;
        match result {
            Ok(value) => {
                self.data = Some(Arc::new(value));
                self.failed_at = None;
            }
            Err(error) => {
                tracing::warn!("{what}: {error:#}");
                self.failed_at = Some(Instant::now());
            }
        }
    }

    /// Marks the last read as failed now, for the screen audit and tests.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn fail(&mut self, keep: bool) {
        if !keep {
            self.data = None;
        }
        self.loading = false;
        self.failed_at = Some(Instant::now());
    }

    /// Whether to read again: never while a read runs, always when forced,
    /// not within a minute of a failure, and otherwise when nothing was
    /// received or `stale` says what was is too old.
    pub(crate) fn due_by(&self, force: bool, stale: impl Fn(&T) -> bool) -> bool {
        if self.loading {
            return false;
        }
        if force {
            return true;
        }
        if self.failed_at.is_some_and(|t| t.elapsed() < RETRY) {
            return false;
        }
        self.data.as_deref().is_none_or(stale)
    }

    fn due(&self, force: bool, slow: bool, read: impl Fn(&T) -> (DateTime<Utc>, bool)) -> bool {
        self.due_by(force, |data| {
            let (fetched, open) = read(data);
            stale(fetched, open, Utc::now(), slow)
        })
    }
}

/// What a screen shows for one list or group.
pub(crate) struct State<T> {
    pub data: Option<Arc<T>>,
    pub loading: bool,
    /// The last refresh failed; `data` is from an earlier one.
    pub failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    List(Board),
    Detail(Board, u32),
    Industries,
}

enum Reply {
    List(Board, Result<Overview>),
    Detail(Board, u32, Result<Detail>),
    Industries(Result<Industries>),
}

/// Theme and industry prices with their cache. The screen registers what it
/// shows each frame; `fetch` then reads whatever is due in the background.
pub(crate) struct Book {
    folder: PathBuf,
    lists: HashMap<Board, Slot<Overview>>,
    details: HashMap<(Board, u32), Slot<Detail>>,
    /// Read from the cache the first time the whole market asks for it.
    industries: Option<Slot<Industries>>,
    wanted: Vec<Key>,
    force: bool,
    busy: usize,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
}

impl Book {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            folder: root.join("cache/naver-themes-v1"),
            lists: HashMap::new(),
            details: HashMap::new(),
            industries: None,
            wanted: Vec::new(),
            force: false,
            busy: 0,
            tx,
            rx,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(reply) = self.rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            match reply {
                Reply::List(board, result) => {
                    self.lists.entry(board).or_default().finish(result, WHAT);
                }
                Reply::Detail(board, no, result) => {
                    self.details
                        .entry((board, no))
                        .or_default()
                        .finish(result, WHAT);
                }
                Reply::Industries(result) => {
                    self.industry_slot().finish(result, "Industry names");
                }
            }
        }
    }

    fn want(&mut self, key: Key) {
        if !self.wanted.contains(&key) {
            self.wanted.push(key);
        }
    }

    fn list_slot(&mut self, board: Board) -> &mut Slot<Overview> {
        let folder = &self.folder;
        self.lists.entry(board).or_insert_with(|| Slot {
            data: cached_list(folder, board).map(Arc::new),
            ..Slot::default()
        })
    }

    /// The groups of `board` for a visible screen.
    pub fn list(&mut self, board: Board) -> State<Overview> {
        self.want(Key::List(board));
        self.list_slot(board).state()
    }

    /// How many groups `board` had (stocks, for the whole market) when last
    /// received, without reading it again.
    pub fn count(&mut self, board: Board) -> Option<usize> {
        if board == Board::Market {
            return self
                .detail_slot(board, 0)
                .data
                .as_ref()
                .map(|d| d.members.len());
        }
        self.list_slot(board)
            .data
            .as_ref()
            .map(|list| list.groups.len())
    }

    fn detail_slot(&mut self, board: Board, no: u32) -> &mut Slot<Detail> {
        let folder = &self.folder;
        self.details.entry((board, no)).or_insert_with(|| Slot {
            data: cached_detail(folder, board, no).map(Arc::new),
            ..Slot::default()
        })
    }

    /// One group and its members for a visible screen.
    pub fn detail(&mut self, board: Board, no: u32) -> State<Detail> {
        self.want(Key::Detail(board, no));
        self.detail_slot(board, no).state()
    }

    /// Every KOSPI and KOSDAQ stock for a visible screen.
    pub fn market(&mut self) -> State<Detail> {
        self.detail(Board::Market, 0)
    }

    fn industry_slot(&mut self) -> &mut Slot<Industries> {
        let folder = &self.folder;
        self.industries
            .get_or_insert_with(|| Slot::cached(cached_industries(folder)))
    }

    /// Which industry each company is in, for the whole-market table. Read
    /// once a day, after the market list.
    pub fn industries(&mut self) -> Option<Arc<Industries>> {
        self.want(Key::Industries);
        self.industry_slot().data.clone()
    }

    /// The industry of each company as last received, without asking for it.
    pub fn known_industries(&mut self) -> Option<Arc<Industries>> {
        self.industry_slot().data.clone()
    }

    /// The last received group of a list, before its members arrive.
    pub fn known_group(&self, board: Board, no: u32) -> Option<Group> {
        self.lists
            .get(&board)?
            .data
            .as_ref()?
            .groups
            .iter()
            .find(|g| g.no == no)
            .cloned()
    }

    /// The name of a group as last received, without asking for it.
    pub fn group_name(&self, board: Board, no: u32) -> Option<String> {
        self.details
            .get(&(board, no))
            .and_then(|slot| slot.data.as_ref())
            .map(|d| d.group.name.clone())
            .or_else(|| self.known_group(board, no).map(|g| g.name))
    }

    /// Why NAVER puts a company in each theme read so far, as (theme,
    /// reason), the given group first and then by theme name.
    pub fn reasons(&self, code: &str, first: Option<(Board, u32)>) -> Vec<(String, String)> {
        let mut found: Vec<(bool, String, String)> = self
            .details
            .iter()
            .filter(|((board, _), _)| *board == Board::Theme)
            .filter_map(|(key, slot)| {
                let detail = slot.data.as_ref()?;
                let member = detail
                    .members
                    .iter()
                    .find(|m| m.code.eq_ignore_ascii_case(code) && !m.reason.is_empty())?;
                Some((
                    Some(*key) != first,
                    detail.group.name.clone(),
                    member.reason.clone(),
                ))
            })
            .collect();
        found.sort();
        found
            .into_iter()
            .map(|(_, theme, reason)| (theme, reason))
            .collect()
    }

    /// Reads what is on screen again now, even if it is recent or failed.
    pub fn refresh(&mut self) {
        self.force = true;
    }

    /// Starts background reads for the lists and groups shown this frame.
    pub fn fetch(&mut self, ctx: &eframe::egui::Context) {
        let wanted = std::mem::take(&mut self.wanted);
        let force = std::mem::take(&mut self.force);
        for key in wanted {
            if self.busy >= MAX_JOBS {
                break;
            }
            let due = match key {
                Key::List(board) => self
                    .lists
                    .get(&board)
                    .is_some_and(|s| s.due(force, false, |d| (d.fetched, d.open))),
                Key::Detail(board, no) => self
                    .details
                    .get(&(board, no))
                    .is_some_and(|s| s.due(force, board == Board::Market, |d| (d.fetched, d.open))),
                // Not forced by Refresh, and not while the market list loads:
                // the two together would be some 140 pages at once.
                Key::Industries => {
                    !self
                        .details
                        .get(&(Board::Market, 0))
                        .is_some_and(|s| s.loading)
                        && self.industries.as_ref().is_some_and(|s| {
                            s.due_by(false, |d| {
                                (Utc::now() - d.fetched)
                                    .to_std()
                                    .is_ok_and(|age| age >= INDUSTRY_REFRESH)
                            })
                        })
                }
            };
            if !due {
                continue;
            }
            match key {
                Key::List(board) => self.lists.entry(board).or_default().loading = true,
                Key::Detail(board, no) => {
                    self.details.entry((board, no)).or_default().loading = true;
                }
                Key::Industries => self.industry_slot().loading = true,
            }
            self.busy += 1;
            let folder = self.folder.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let reply = match key {
                    Key::List(board) => {
                        let result = read_list(board, download, Utc::now()).inspect(|list| {
                            if let Err(error) = write_cache(&list_file(&folder, board), list) {
                                tracing::warn!("Theme cache: {error:#}");
                            }
                        });
                        Reply::List(board, result)
                    }
                    Key::Detail(board, no) => {
                        let result = if board == Board::Market {
                            read_market(download, Utc::now())
                        } else {
                            read_detail(board, no, download, Utc::now())
                        };
                        let result = result.inspect(|d| {
                            if let Err(error) = write_cache(&detail_file(&folder, board, no), d) {
                                tracing::warn!("Theme cache: {error:#}");
                            }
                        });
                        Reply::Detail(board, no, result)
                    }
                    Key::Industries => {
                        let result = read_industries(download, Utc::now()).inspect(|map| {
                            if let Err(error) = write_cache(&industries_file(&folder), map) {
                                tracing::warn!("Theme cache: {error:#}");
                            }
                        });
                        Reply::Industries(result)
                    }
                };
                let _ = tx.send(reply);
                ctx.request_repaint();
            });
        }
    }

    /// Puts fixed lists and groups in place of NAVER for the screen audit.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install(&mut self, lists: Vec<Overview>, details: Vec<Detail>) {
        self.lists.clear();
        self.details.clear();
        self.industries = Some(Slot::default());
        self.wanted.clear();
        for list in lists {
            self.lists.insert(
                list.board,
                Slot {
                    data: Some(Arc::new(list)),
                    ..Slot::default()
                },
            );
        }
        for detail in details {
            self.details.insert(
                (detail.board, detail.group.no),
                Slot {
                    data: Some(Arc::new(detail)),
                    ..Slot::default()
                },
            );
        }
    }

    /// Puts fixed industry names in place of NAVER's for the screen audit.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install_industries(&mut self, industries: Option<Industries>) {
        self.industries = Some(Slot::cached(industries));
    }

    /// Marks a board's last read as failed, keeping or dropping its groups,
    /// for the screen audit.
    #[cfg(feature = "ui-audit")]
    pub(crate) fn install_failure(&mut self, board: Board, keep: bool) {
        let slot = self.lists.entry(board).or_default();
        if !keep {
            slot.data = None;
        }
        slot.failed_at = Some(Instant::now());
    }
}

// ---------------------------------------------------------------------------
// Sample for the screen audit and tests

/// Invented themes and companies; no real prices.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample(now: DateTime<Utc>) -> (Vec<Overview>, Vec<Detail>) {
    const THEMES: [(&str, f64, u32); 18] = [
        ("가상 로봇 부품", 6.84, 14),
        ("가상 전력 설비", 4.12, 22),
        ("가상 우주 항공", 3.05, 9),
        ("가상 반도체 장비", 2.31, 41),
        ("가상 원자력 발전과 소형 모듈 원전 관련 부품", 1.62, 18),
        ("가상 게임", 1.08, 27),
        ("가상 조선 기자재", 0.74, 16),
        ("가상 화장품", 0.31, 33),
        ("가상 음식료", 0.0, 25),
        ("가상 은행", -0.18, 11),
        ("가상 건설", -0.52, 30),
        ("가상 해운", -0.97, 8),
        ("가상 2차전지 소재", -1.44, 52),
        ("가상 바이오 신약", -1.86, 77),
        ("가상 엔터테인먼트", -2.47, 19),
        ("가상 항공 여행", -3.35, 12),
        ("가상 메타버스", -4.71, 21),
        ("가상 수소 연료전지", -7.2, 15),
    ];
    const INDUSTRIES: [(&str, f64, u32); 8] = [
        ("가상 반도체", 1.92, 174),
        ("가상 소프트웨어", 0.85, 77),
        ("가상 자동차부품", 0.42, 152),
        ("가상 제약", -0.3, 174),
        ("가상 화학", -0.66, 122),
        ("가상 IT서비스", -1.1, 119),
        ("가상 건설", -1.58, 64),
        ("가상 운송", -2.9, 31),
    ];
    let groups = |rows: &[(&str, f64, u32)], first: u32| -> Vec<Group> {
        rows.iter()
            .enumerate()
            .map(|(index, &(name, rate, total))| {
                let rise = ((rate + 8.) / 16. * total as f64)
                    .round()
                    .clamp(0., total as f64) as u32;
                let steady = u32::from(total > 10);
                Group {
                    no: first + index as u32,
                    name: name.into(),
                    rate,
                    rise,
                    fall: total.saturating_sub(rise + steady),
                    steady,
                    total,
                }
            })
            .collect()
    };
    let themes = groups(&THEMES, 900);
    let industries = groups(&INDUSTRIES, 700);
    const COMPANIES: [(&str, &str, Market, u64, f64, u64, u64); 9] = [
        (
            "한빛로보틱스",
            "900010",
            Market::Kosdaq,
            48_350,
            29.97,
            182_400,
            1_250_000,
        ),
        (
            "새솔정밀",
            "900020",
            Market::Kosdaq,
            12_870,
            14.2,
            64_100,
            318_000,
        ),
        (
            "가람모션 가상 액추에이터 주식회사",
            "900030",
            Market::Kospi,
            231_500,
            8.35,
            99_800,
            4_812_000,
        ),
        (
            "누리센서",
            "900040",
            Market::Kosdaq,
            6_120,
            3.03,
            8_700,
            97_000,
        ),
        (
            "다온기계",
            "900050",
            Market::Kospi,
            88_900,
            1.6,
            21_300,
            2_140_000,
        ),
        (
            "미르감속기",
            "900060",
            Market::Kosdaq,
            15_400,
            0.0,
            2_100,
            154_000,
        ),
        (
            "바름제어",
            "90007K",
            Market::Kosdaq,
            3_455,
            -1.84,
            1_250,
            61_000,
        ),
        ("솔빛전장", "900080", Market::Konex, 9_800, -4.2, 40, 23_000),
        (
            "아라비전",
            "900090",
            Market::Kospi,
            27_150,
            -6.9,
            15_600,
            802_000,
        ),
    ];
    let members = COMPANIES
        .iter()
        .enumerate()
        .map(|(index, &(name, code, market, price, rate, value, cap))| {
            let change = (price as f64 * rate / (100. + rate)).round() as i64;
            Member {
                code: code.into(),
                name: name.into(),
                market,
                price: Some(price),
                change: Some(change),
                rate: Some(rate),
                value: Some(value * 1_000_000),
                cap: Some(cap * 100_000_000),
                reason: if index == 2 {
                    "가상 설명: 로봇 관절에 들어가는 감속기와 액추에이터를 만들며, 협동로봇 업체에 공급 계약을 맺었다는 내용의 연습용 문장입니다. 길게 써서 한 줄을 넘는지 확인합니다.".into()
                } else if index == 7 {
                    String::new()
                } else {
                    format!("가상 설명: {name}의 연습용 편입 사유")
                },
            }
        })
        .collect::<Vec<_>>();
    let first = themes[0].clone();
    let detail = Detail {
        board: Board::Theme,
        group: Group {
            total: members.len() as u32,
            rise: 5,
            steady: 1,
            fall: 3,
            ..first
        },
        about: "화면 점검용 가상 테마입니다. 실제 종목, 시세, 설명이 아니며 테마 설명이 두세 줄로 길어질 때 머리말이 어떻게 접히는지 보려고 넣은 문장입니다.".into(),
        members,
        open: false,
        fetched: now,
    };
    // The whole market: the same invented companies with a few more, and
    // no reasons, as NAVER's market list has none.
    let mut everything: Vec<Member> = detail
        .members
        .iter()
        .filter(|m| m.market != Market::Konex)
        .map(|m| Member {
            reason: String::new(),
            ..m.clone()
        })
        .collect();
    for (index, (name, market, rate)) in [
        ("가온소재", Market::Kospi, 0.42),
        ("나래바이오", Market::Kosdaq, -2.15),
        ("단비식품", Market::Kospi, 0.0),
        ("라온게임즈", Market::Kosdaq, 5.6),
    ]
    .into_iter()
    .enumerate()
    {
        let price = 10_000 + index as u64 * 7_350;
        everything.push(Member {
            code: format!("9001{index}0"),
            name: name.into(),
            market,
            price: Some(price),
            change: Some((price as f64 * rate / (100. + rate)).round() as i64),
            rate: Some(rate),
            value: Some((index as u64 + 1) * 3_100_000_000),
            cap: Some((index as u64 + 2) * 41_000_000_000),
            reason: String::new(),
        });
    }
    let rates: Vec<f64> = everything.iter().filter_map(|m| m.rate).collect();
    let market = Detail {
        board: Board::Market,
        group: Group {
            no: 0,
            name: Board::Market.label(false).into(),
            rate: rates.iter().sum::<f64>() / rates.len() as f64,
            rise: rates.iter().filter(|r| **r > 0.).count() as u32,
            fall: rates.iter().filter(|r| **r < 0.).count() as u32,
            steady: rates.iter().filter(|r| **r == 0.).count() as u32,
            total: everything.len() as u32,
        },
        about: String::new(),
        members: everything,
        open: false,
        fetched: now,
    };
    (
        vec![
            Overview {
                board: Board::Theme,
                groups: themes,
                open: false,
                fetched: now,
            },
            Overview {
                board: Board::Industry,
                groups: industries,
                open: false,
                fetched: now,
            },
        ],
        vec![detail, market],
    )
}

/// Invented industries for the invented whole market; one company has none
/// yet, as when NAVER has not sorted a new listing.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample_industries(now: DateTime<Utc>) -> Industries {
    let names = [
        ("900010", "가상 기계·장비"),
        ("900020", "가상 기계·장비"),
        ("900030", "가상 전기장비와 정밀 부품"),
        ("900040", "가상 전자부품"),
        ("900050", "가상 기계·장비"),
        ("900060", "가상 기계·장비"),
        ("90007K", "가상 자동차부품"),
        ("900090", "가상 디스플레이"),
        ("900100", "가상 화학"),
        ("900110", "가상 제약"),
        ("900120", "가상 식품"),
    ]
    .into_iter()
    .map(|(code, name)| (code.to_owned(), name.to_owned()))
    .collect();
    Industries {
        names,
        fetched: now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        crate::quotes::seoul()
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn list_page(groups: &str, total: usize, status: &str) -> Vec<u8> {
        format!(r#"{{"groups":[{groups}],"totalCount":{total},"page":1,"pageSize":100,"marketStatus":"{status}"}}"#)
            .into_bytes()
    }

    fn group_json(no: u32, name: &str, rate: &str) -> String {
        format!(
            r#"{{"no":{no},"name":"{name}","totalCount":9,"changeRate":"{rate}","riseCount":5,"fallCount":4,"steadyCount":0}}"#
        )
    }

    #[test]
    fn theme_list_reads_every_page_and_skips_bad_rows() {
        let first: Vec<String> = (1..=100)
            .map(|no| group_json(no, &format!("테마 {no}"), "1.5"))
            .collect();
        let pages = [
            list_page(&first.join(","), 103, "CLOSE"),
            list_page(
                &[
                    group_json(101, "약세 테마", "-2.40"),
                    group_json(102, " ", "1.0"),
                    group_json(103, "숫자 없음", "N/A"),
                    group_json(1, "중복", "9.9"),
                ]
                .join(","),
                103,
                "OPEN",
            ),
        ];
        let mut asked = Vec::new();
        let list = read_list(
            Board::Theme,
            |url| {
                asked.push(url.to_owned());
                Ok(pages[asked.len() - 1].clone())
            },
            Utc::now(),
        )
        .unwrap();
        assert_eq!(
            asked,
            [
                "https://m.stock.naver.com/api/stocks/theme?page=1&pageSize=100",
                "https://m.stock.naver.com/api/stocks/theme?page=2&pageSize=100",
            ]
        );
        assert_eq!(list.groups.len(), 101);
        assert!(list.open);
        let weak = list.groups.iter().find(|g| g.no == 101).unwrap();
        assert_eq!(
            (weak.rate, weak.rise, weak.fall, weak.total),
            (-2.4, 5, 4, 9)
        );
        assert_eq!(
            list.groups.iter().find(|g| g.no == 1).unwrap().name,
            "테마 1"
        );
    }

    #[test]
    fn industry_list_leaves_out_the_fund_group_and_fails_when_empty() {
        let page = list_page(
            &[
                group_json(25, "기타", "0.1"),
                group_json(287, "소프트웨어", "12.82"),
            ]
            .join(","),
            2,
            "CLOSE",
        );
        let list = read_list(Board::Industry, |_| Ok(page.clone()), Utc::now()).unwrap();
        assert_eq!(list.groups.len(), 1);
        assert_eq!(list.groups[0].name, "소프트웨어");
        let empty = list_page("", 0, "CLOSE");
        assert!(read_list(Board::Theme, |_| Ok(empty.clone()), Utc::now()).is_err());
        assert!(read_list(Board::Theme, |_| Ok(b"<html>".to_vec()), Utc::now()).is_err());
    }

    fn stock(
        code: &str,
        name: &str,
        kind: &str,
        market: &str,
        change: &str,
        rate: &str,
        cmp: &str,
    ) -> String {
        format!(
            r#"{{"itemCode":"{code}","stockName":"{name}","stockEndType":"{kind}","sosok":"0","stockExchangeType":{{"name":"{market}"}},"closePriceRaw":"9710","compareToPreviousClosePriceRaw":"{change}","compareToPreviousPrice":{{"code":"{cmp}"}},"fluctuationsRatio":"{rate}","accumulatedTradingValueRaw":"20484000000","marketValueRaw":"783023964350"}}"#
        )
    }

    #[test]
    fn theme_detail_keeps_companies_signs_reasons_and_every_page() {
        let mut first: Vec<String> = (0..99)
            .map(|i| {
                stock(
                    &format!("{:06}", 100_000 + i),
                    &format!("회사 {i}"),
                    "stock",
                    "KOSDAQ",
                    "10",
                    "0.10",
                    "2",
                )
            })
            .collect();
        first.push(stock(
            "089590",
            "가상 항공",
            "stock",
            "KOSPI",
            "-930",
            "-8.74",
            "5",
        ));
        let second = [
            stock("0000J0", "가상 코넥스", "stock", "KONEX", "5", "1.0", "2"),
            stock("000001", "가상 상한", "stock", "", "930", "29.97", "1"),
            stock(
                "000002",
                "가상 표기 누락",
                "stock",
                "KOSPI",
                "930",
                "10.59",
                "5",
            ),
            stock("500001", "가상 ETF", "etf", "KOSPI", "1", "1.0", "2"),
            stock("12345", "짧은 코드", "stock", "KOSPI", "1", "1.0", "2"),
            stock("089590", "중복", "stock", "KOSPI", "1", "1.0", "2"),
        ];
        let page = |stocks: &[String], extra: &str| {
            format!(
                r#"{{"stocks":[{}],"groupInfo":{},"totalCount":106,"marketStatus":"CLOSE"{extra}}}"#,
                stocks.join(","),
                group_json(166, "가상 항공 테마", "1.56")
            )
            .into_bytes()
        };
        let pages = [
            page(
                &first,
                r#","themeDescription":"설명\n둘째 줄","themeItemInfoMap":{"089590":"저가 항공사"}"#,
            ),
            page(
                &second,
                r#","themeDescription":null,"themeItemInfoMap":null"#,
            ),
        ];
        let mut count = 0;
        let detail = read_detail(
            Board::Theme,
            166,
            |url| {
                count += 1;
                assert!(url.ends_with(&format!("theme/166?page={count}&pageSize=100")));
                Ok(pages[count - 1].clone())
            },
            Utc::now(),
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(detail.about, "설명 둘째 줄");
        assert_eq!(detail.group.name, "가상 항공 테마");
        assert_eq!(detail.members.len(), 103);
        let air = detail.members.iter().find(|m| m.code == "089590").unwrap();
        assert_eq!(
            (air.change, air.rate, air.market),
            (Some(-930), Some(-8.74), Market::Kospi)
        );
        assert_eq!(air.reason, "저가 항공사");
        assert_eq!(
            (air.price, air.value, air.cap),
            (Some(9710), Some(20_484_000_000), Some(783_023_964_350))
        );
        let konex = detail.members.iter().find(|m| m.code == "0000J0").unwrap();
        assert_eq!(konex.market, Market::Konex);
        // No exchange name: the market number decides.
        assert_eq!(
            detail
                .members
                .iter()
                .find(|m| m.code == "000001")
                .unwrap()
                .market,
            Market::Kospi
        );
        // A falling code wins over an unsigned move.
        let unsigned = detail.members.iter().find(|m| m.code == "000002").unwrap();
        assert_eq!((unsigned.change, unsigned.rate), (Some(-930), Some(-10.59)));
        assert!(!detail
            .members
            .iter()
            .any(|m| m.name.contains("ETF") || m.name == "짧은 코드"));
        // A different group's answer is refused.
        assert!(read_detail(Board::Theme, 7, |_| Ok(pages[1].clone()), Utc::now()).is_err());
    }

    #[test]
    fn whole_market_reads_both_markets_every_page_and_leaves_out_funds() {
        let page = |rows: &[String], total: usize| -> Vec<u8> {
            format!(
                r#"{{"stocks":[{}],"totalCount":{total},"page":1,"pageSize":100,"marketStatus":"CLOSE"}}"#,
                rows.join(",")
            )
            .into_bytes()
        };
        let mut kospi_first: Vec<String> = (0..99)
            .map(|i| {
                stock(
                    &format!("{:06}", 200_000 + i),
                    &format!("코스피 {i}"),
                    "stock",
                    "KOSPI",
                    "10",
                    "0.50",
                    "2",
                )
            })
            .collect();
        kospi_first.push(stock(
            "069500",
            "가상 ETF",
            "etf",
            "KOSPI",
            "0",
            "0.00",
            "3",
        ));
        let kospi_second: Vec<String> = (0..50)
            .map(|i| {
                stock(
                    &format!("{:06}", 300_000 + i),
                    &format!("코스피 뒤 {i}"),
                    "stock",
                    "KOSPI",
                    "-10",
                    "-1.00",
                    "5",
                )
            })
            .collect();
        let kosdaq = [
            stock("400001", "코스닥 하나", "stock", "KOSDAQ", "0", "0.00", "3"),
            stock("400002", "코스닥 둘", "stock", "KOSDAQ", "5", "2.00", "2"),
            stock("570001", "가상 ETN", "etn", "KOSDAQ", "1", "0.10", "2"),
        ];
        let pages = [
            (market_url("KOSPI", 1), page(&kospi_first, 150)),
            (market_url("KOSPI", 2), page(&kospi_second, 150)),
            (market_url("KOSDAQ", 1), page(&kosdaq, 3)),
        ];
        let asked = Mutex::new(Vec::new());
        let market = read_market(
            |url| {
                asked.lock().unwrap().push(url.to_owned());
                pages
                    .iter()
                    .find(|(u, _)| u == url)
                    .map(|(_, body)| body.clone())
                    .context("unexpected page")
            },
            Utc::now(),
        )
        .unwrap();
        assert_eq!(
            asked.lock().unwrap().len(),
            3,
            "stops at the last page of each market"
        );
        assert_eq!(market.board, Board::Market);
        assert_eq!(market.group.no, 0);
        assert_eq!(market.members.len(), 99 + 50 + 2);
        assert!(!market
            .members
            .iter()
            .any(|m| m.name.contains("ETF") || m.name.contains("ETN")));
        assert_eq!(
            (market.group.rise, market.group.steady, market.group.fall),
            (100, 1, 50)
        );
        assert_eq!(market.group.total, 151);
        assert!(market.members.iter().any(|m| m.market == Market::Kosdaq));
        // A market with no stocks at all is a failed read, not an empty table.
        let empty = read_market(
            |url| {
                if url.contains("KOSDAQ") {
                    Ok(page(&[], 0))
                } else {
                    Ok(page(&kospi_second, 50))
                }
            },
            Utc::now(),
        );
        assert!(empty.is_err());
        // One page that fails fails the whole read; no half table is kept.
        let broken = read_market(
            |url| {
                if url == market_url("KOSPI", 2) {
                    anyhow::bail!("offline")
                }
                pages
                    .iter()
                    .find(|(u, _)| u == url)
                    .map(|(_, body)| body.clone())
                    .context("unexpected page")
            },
            Utc::now(),
        );
        assert_eq!(broken.unwrap_err().to_string(), "offline");
    }

    #[test]
    fn industries_come_from_every_page_of_every_industry() {
        let page = |rows: &[String], total: usize| -> Vec<u8> {
            format!(
                r#"{{"stocks":[{}],"groupInfo":null,"totalCount":{total},"marketStatus":"CLOSE"}}"#,
                rows.join(",")
            )
            .into_bytes()
        };
        let row = |code: String, name: &str| stock(&code, name, "stock", "KOSPI", "1", "0.1", "2");
        let big_first: Vec<String> = (0..100)
            .map(|i| row(format!("{:06}", 100_000 + i), "큰 업종 종목"))
            .collect();
        let big_second = vec![
            row("100100".into(), "큰 업종 끝"),
            stock("069500", "가상 ETF", "etf", "KOSPI", "0", "0.0", "3"),
        ];
        let small = vec![
            row("200001".into(), "작은 업종"),
            // A company NAVER lists twice keeps the first industry.
            row("100000".into(), "중복"),
        ];
        let pages = [
            (
                list_url(Board::Industry, 1),
                list_page(
                    &[
                        group_json(1, "반도체", "1.0"),
                        group_json(2, "은행", "-0.5"),
                        group_json(3, "기타", "0.0"),
                    ]
                    .join(","),
                    3,
                    "CLOSE",
                ),
            ),
            (detail_url(Board::Industry, 1, 1), page(&big_first, 101)),
            (detail_url(Board::Industry, 1, 2), page(&big_second, 101)),
            (detail_url(Board::Industry, 2, 1), page(&small, 2)),
        ];
        let asked = Mutex::new(Vec::new());
        let get = |url: &str| -> Result<Vec<u8>> {
            asked.lock().unwrap().push(url.to_owned());
            pages
                .iter()
                .find(|(u, _)| u == url)
                .map(|(_, body)| body.clone())
                .context("unexpected page")
        };
        let map = read_industries(get, Utc::now()).unwrap();
        assert_eq!(map.names.len(), 102);
        assert_eq!(map.of("100100"), Some("반도체"));
        assert_eq!(map.of("200001"), Some("은행"));
        assert_eq!(map.of("100000"), Some("반도체"));
        assert_eq!(map.of("069500"), None);
        // The fund group "기타" is never read.
        let read = asked.lock().unwrap().clone();
        assert_eq!(read.len(), 4, "{read:?}");
        assert!(!read.iter().any(|u| u.contains("/industry/3")));
        // One failed page fails the whole read, so a half map is never kept.
        let broken = read_industries(
            |url: &str| {
                if url == detail_url(Board::Industry, 1, 2) {
                    anyhow::bail!("offline")
                }
                get(url)
            },
            Utc::now(),
        );
        assert!(broken.is_err());
    }

    #[test]
    fn industries_are_cached_and_read_again_once_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache/naver-themes-v1");
        let fresh = sample_industries(Utc::now());
        write_cache(&industries_file(&folder), &fresh).unwrap();
        let mut book = Book::new(dir.path());
        assert_eq!(book.industries().as_deref(), Some(&fresh));
        let slot = book.industries.as_ref().unwrap();
        let old = |d: &Industries| {
            (Utc::now() - d.fetched)
                .to_std()
                .is_ok_and(|age| age >= INDUSTRY_REFRESH)
        };
        assert!(!slot.due_by(false, old));
        let mut day_old = fresh.clone();
        day_old.fetched = Utc::now() - chrono::Duration::hours(25);
        assert!(Slot::cached(Some(day_old)).due_by(false, old));
        // A broken or empty cache is left for a new read.
        fs::write(industries_file(&folder), b"{broken").unwrap();
        assert!(Book::new(dir.path()).industries().is_none());
        let empty = Industries {
            names: HashMap::new(),
            fetched: Utc::now(),
        };
        write_cache(&industries_file(&folder), &empty).unwrap();
        assert!(Book::new(dir.path()).industries().is_none());
    }

    #[test]
    fn pages_read_together_come_back_in_the_order_asked() {
        let wanted: Vec<(&'static str, usize)> = (1..=9).map(|page| ("KOSPI", page)).collect();
        let read = |(_, page): (&str, usize)| -> Result<usize> {
            // Later pages answer first.
            std::thread::sleep(Duration::from_millis(20 - 2 * page as u64));
            Ok(page)
        };
        assert_eq!(
            read_pages(&wanted, &read).unwrap(),
            (1..=9).collect::<Vec<_>>()
        );
        assert!(read_pages::<(&str, usize), _>(&[], &read)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn refresh_waits_two_minutes_in_trading_hours_and_half_an_hour_otherwise() {
        // Thursday 10:00 in Seoul.
        let trading = at(2026, 12, 10, 10, 0);
        assert!(trading_hours(trading));
        assert!(!stale(
            trading - chrono::Duration::seconds(100),
            false,
            trading,
            false
        ));
        assert!(stale(
            trading - chrono::Duration::seconds(121),
            false,
            trading,
            false
        ));
        // The whole market waits ten minutes, then an hour after the close.
        assert!(!stale(
            trading - chrono::Duration::minutes(9),
            false,
            trading,
            true
        ));
        assert!(stale(
            trading - chrono::Duration::minutes(10),
            false,
            trading,
            true
        ));
        // Saturday and late evening.
        let weekend = at(2026, 12, 12, 10, 0);
        let evening = at(2026, 12, 10, 20, 0);
        for now in [weekend, evening] {
            assert!(!trading_hours(now));
            assert!(!stale(
                now - chrono::Duration::minutes(20),
                false,
                now,
                false
            ));
            assert!(stale(
                now - chrono::Duration::minutes(31),
                false,
                now,
                false
            ));
            // A reading taken while the market was open goes stale quickly.
            assert!(stale(now - chrono::Duration::minutes(3), true, now, false));
            assert!(!stale(
                now - chrono::Duration::minutes(59),
                false,
                now,
                true
            ));
            assert!(stale(now - chrono::Duration::minutes(61), false, now, true));
        }
        // A reading from the future (clock moved back) is not refetched in a loop.
        assert!(!stale(
            evening + chrono::Duration::minutes(5),
            false,
            evening,
            false
        ));
    }

    #[test]
    fn cache_round_trip_survives_restart_and_rejects_other_groups() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache/naver-themes-v1");
        let (lists, details) = sample(Utc::now());
        write_cache(&list_file(&folder, Board::Theme), &lists[0]).unwrap();
        let no = details[0].group.no;
        write_cache(&detail_file(&folder, Board::Theme, no), &details[0]).unwrap();
        let mut book = Book::new(dir.path());
        let shown = book.list(Board::Theme);
        assert_eq!(shown.data.as_deref(), Some(&lists[0]));
        assert!(!shown.loading && !shown.failed);
        assert_eq!(
            book.detail(Board::Theme, no).data.as_deref(),
            Some(&details[0])
        );
        assert!(book.list(Board::Industry).data.is_none());
        // A file renamed onto another group's path is not trusted.
        fs::copy(
            detail_file(&folder, Board::Theme, no),
            detail_file(&folder, Board::Theme, no + 1),
        )
        .unwrap();
        assert!(book.detail(Board::Theme, no + 1).data.is_none());
        assert_eq!(
            book.known_group(Board::Theme, no).unwrap().name,
            lists[0].groups[0].name
        );
        fs::write(list_file(&folder, Board::Industry), b"{broken").unwrap();
        assert!(Book::new(dir.path()).list(Board::Industry).data.is_none());
    }

    #[test]
    fn a_failed_refresh_keeps_the_last_prices_and_waits_before_retrying() {
        let mut slot = Slot::<Overview>::default();
        assert!(slot.due(false, false, |d| (d.fetched, d.open)));
        let (lists, _) = sample(Utc::now());
        slot.loading = true;
        assert!(!slot.due(true, false, |d| (d.fetched, d.open)));
        slot.finish(Ok(lists[0].clone()), WHAT);
        assert!(!slot.due(false, false, |d| (d.fetched, d.open)));
        slot.loading = true;
        slot.finish(Err(anyhow::anyhow!("offline")), WHAT);
        let state = slot.state();
        assert!(state.failed && !state.loading);
        assert_eq!(state.data.as_deref(), Some(&lists[0]));
        let mut empty = Slot::<Overview> {
            failed_at: Some(Instant::now()),
            ..Slot::default()
        };
        assert!(!empty.due(false, false, |d| (d.fetched, d.open)));
        assert!(empty.due(true, false, |d| (d.fetched, d.open)));
        empty.failed_at = Instant::now().checked_sub(RETRY);
        assert!(empty.due(false, false, |d| (d.fetched, d.open)));
    }

    #[test]
    fn text_from_the_provider_is_trimmed_and_capped() {
        assert_eq!(clean("  a\u{7}b\r\nc  ", 10), "a b c");
        let long = "가".repeat(500);
        let cut = clean(&long, REASON_CHARS);
        assert_eq!(cut.chars().count(), REASON_CHARS + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(number(&Value::String("+1,234.5".into())), Some(1234.5));
        assert_eq!(number(&Value::String("N/A".into())), None);
        assert_eq!(whole(&Value::String("-5".into())), None);
    }

    #[test]
    fn reasons_come_from_the_themes_read_with_the_open_one_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new(dir.path());
        let (lists, details) = sample(Utc::now());
        let theme = details[0].clone();
        let code = theme.members[1].code.clone();
        let other = |no: u32, name: &str, reason: &str| {
            let mut d = theme.clone();
            d.group.no = no;
            d.group.name = name.into();
            d.members[1].reason = reason.into();
            d
        };
        let mut all = details.clone();
        all.push(other(901, "가 테마", "다른 테마의 사유"));
        all.push(other(902, "빈 사유 테마", ""));
        book.install(lists, all);
        let names = |first| -> Vec<String> {
            book.reasons(&code, first)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        // By name, leaving out themes without a reason and the market board.
        assert_eq!(names(None), ["가 테마", theme.group.name.as_str()]);
        assert_eq!(
            names(Some((Board::Theme, theme.group.no))),
            [theme.group.name.as_str(), "가 테마"]
        );
        assert!(book.reasons("000000", None).is_empty());
    }

    #[test]
    #[ignore = "reads NAVER over the network"]
    fn live_theme_and_industry_lists() {
        let list = read_list(Board::Theme, download, Utc::now()).unwrap();
        assert!(list.groups.len() > 150, "{}", list.groups.len());
        let detail = read_detail(Board::Theme, list.groups[0].no, download, Utc::now()).unwrap();
        assert!(!detail.members.is_empty());
        let industries = read_list(Board::Industry, download, Utc::now()).unwrap();
        let covered: u32 = industries.groups.iter().map(|g| g.total).sum();
        assert!(covered > 2500, "{covered}");
        let market = read_market(download, Utc::now()).unwrap();
        assert!(market.members.len() > 2500, "{}", market.members.len());
        let map = read_industries(download, Utc::now()).unwrap();
        let named = market
            .members
            .iter()
            .filter(|m| map.of(&m.code).is_some())
            .count();
        assert!(named * 10 > market.members.len() * 9, "{named}");
        assert!(market.members.iter().any(|m| m.code == "005930"));
        assert!(market.members.iter().all(|m| m.code.len() == 6));
    }
}

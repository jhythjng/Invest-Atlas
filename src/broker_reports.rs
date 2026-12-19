//! 증권사 리포트. NAVER 증권 모바일의 공개 리서치 목록(종목별 리포트와, 시장 전체의
//! 종목 · 산업 · 경제 · 투자전략 · 시황 · 채권 리포트)과 리포트 상세(투자의견, 목표주가,
//! 요약, PDF 주소)를 받는다. 목록은 데이터 폴더의 `cache/naver-research-v1`에 두며
//! 백업에 들어가지 않는다. 요청 주소에는 종목 코드, 분류, 리포트 번호, 쪽 번호만
//! 들어가며 사용자의 기록은 보내지 않는다.
//!
//! NAVER에는 증권사가 올린 리포트만 있어, 일부 증권사의 리포트는 없다.
use crate::stock_news::{filing_text, text};
use crate::themes::{valid_code, Slot, State};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

const HOST: &str = "https://m.stock.naver.com/api/research";
/// NAVER's own page of a report, kept as the saved report's source.
const PAGE_HOST: &str = "https://m.stock.naver.com/research";
/// Where NAVER keeps the PDFs; any other address is not followed.
const PDF_HOST: &str = "https://stock.pstatic.net/";
/// Reports NAVER gives per page of one company; a year or more for most.
const STOCK_PAGE: usize = 20;
/// Reports per page of a market-wide list; about a day of company reports.
const MARKET_PAGE: usize = 30;
const MAX_ITEMS: usize = 300;
const PAGE_BYTES: usize = 2 * 1_048_576;
const DETAIL_BYTES: usize = 2 * 1_048_576;
/// Broker PDFs run from a few hundred kilobytes to a few megabytes.
const PDF_BYTES: usize = 64 * 1_048_576;
const CACHE_BYTES: u64 = 4 * 1_048_576;
/// A list read less than ten minutes ago is shown as it is.
const REFRESH: Duration = Duration::from_secs(600);
const MAX_JOBS: usize = 3;
/// Report details held in memory; they are read again when asked after that.
const MAX_DETAILS: usize = 40;
const TITLE_CHARS: usize = 200;
const BROKER_CHARS: usize = 40;
const NAME_CHARS: usize = 60;
const PREVIEW_CHARS: usize = 400;
const OPINION_CHARS: usize = 30;

/// NAVER's research boards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Category {
    Company,
    Industry,
    Economy,
    Invest,
    Market,
    Debenture,
}

impl Category {
    /// The market's boards as the research library lists them: the macro
    /// boards first, then industry and company.
    pub const BOARDS: [Self; 6] = [
        Self::Market,
        Self::Invest,
        Self::Economy,
        Self::Debenture,
        Self::Industry,
        Self::Company,
    ];

    fn path(self) -> &'static str {
        match self {
            Self::Company => "company",
            Self::Industry => "industry",
            Self::Economy => "economy",
            Self::Invest => "invest",
            Self::Market => "market",
            Self::Debenture => "debenture",
        }
    }

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Company, false) => "종목분석",
            (Self::Company, true) => "Company",
            (Self::Industry, false) => "산업분석",
            (Self::Industry, true) => "Industry",
            (Self::Economy, false) => "경제분석",
            (Self::Economy, true) => "Economy",
            (Self::Invest, false) => "투자전략",
            (Self::Invest, true) => "Strategy",
            (Self::Market, false) => "시황",
            (Self::Market, true) => "Market",
            (Self::Debenture, false) => "채권분석",
            (Self::Debenture, true) => "Bonds",
        }
    }

    pub fn field(self) -> Field {
        match self {
            Self::Company => Field::Company,
            Self::Industry => Field::Industry,
            Self::Economy | Self::Invest | Self::Market | Self::Debenture => Field::Macro,
        }
    }
}

/// What a board's reports are about: the type a saved report gets in the
/// report archive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Field {
    #[default]
    Macro,
    Industry,
    Company,
}

impl Field {
    /// The report type a saved report gets, as the report archive names it.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Macro => "매크로",
            Self::Industry => "산업",
            Self::Company => "종목",
        }
    }
}

/// One report in a list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Report {
    pub category: Category,
    /// NAVER's number, counted per board.
    pub id: u64,
    pub title: String,
    pub broker: String,
    pub date: NaiveDate,
    /// The company of a company report: its KRX code and name.
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub name: String,
    /// NAVER's industry of an industry report; empty when it says 기타.
    #[serde(default)]
    pub sector: String,
    /// The opening lines NAVER shows on a company's list; empty elsewhere.
    #[serde(default)]
    pub preview: String,
}

impl Report {
    /// NAVER's page of the report, which is also how a saved copy is known.
    pub fn url(&self) -> String {
        format!("{PAGE_HOST}/{}/{}", self.category.path(), self.id)
    }
}

/// Which list: one company's reports, or one board of the whole market.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Source {
    Stock(String),
    Market(Category),
}

impl Source {
    fn size(&self) -> usize {
        match self {
            Self::Stock(_) => STOCK_PAGE,
            Self::Market(_) => MARKET_PAGE,
        }
    }

    fn page_url(&self, page: usize) -> String {
        let size = self.size();
        match self {
            Self::Stock(code) => format!("{HOST}/stock/{code}?pageSize={size}&page={page}"),
            Self::Market(category) => {
                format!("{HOST}/{}?pageSize={size}&page={page}", category.path())
            }
        }
    }

    fn file(&self) -> String {
        match self {
            Self::Stock(code) => format!("stock-{code}.json"),
            Self::Market(category) => format!("market-{}.json", category.path()),
        }
    }

    /// The board every report of this list comes from.
    fn category(&self) -> Category {
        match self {
            Self::Stock(_) => Category::Company,
            Self::Market(category) => *category,
        }
    }

    fn valid(&self) -> bool {
        match self {
            Self::Stock(code) => valid_code(code),
            Self::Market(_) => true,
        }
    }
}

/// The reports of one list, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Listing {
    pub source: Source,
    pub items: Vec<Report>,
    /// Pages read so far, for "more".
    pub pages: usize,
    /// Whether the last page read was full, so an older one may follow.
    pub more: bool,
    /// When the first page was last read.
    pub fetched: DateTime<Utc>,
}

/// What a report's own page adds to its list row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Detail {
    /// The broker's rating as written (Buy, 매수, Trading Buy …); empty when
    /// the report gives none.
    pub opinion: String,
    /// Target price and the price on the day it was written, in won.
    pub target: Option<u64>,
    pub price: Option<u64>,
    /// The broker's summary as text, paragraphs on their own lines.
    pub summary: String,
    /// The PDF on NAVER's file server, if the report has one.
    pub pdf: Option<String>,
}

impl Detail {
    /// How far the target is above (or below) the price of the day, in percent.
    pub fn upside(&self) -> Option<f64> {
        let (target, price) = (self.target? as f64, self.price? as f64);
        (price > 0.).then(|| (target / price - 1.) * 100.)
    }
}

// ---------------------------------------------------------------------------
// Parsing

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSummary {
    #[serde(default)]
    research_id: Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    broker_name: String,
    #[serde(default)]
    write_date: String,
    #[serde(default)]
    item_code: String,
    #[serde(default)]
    item_name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    preview_content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    research_content: RawContent,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawContent {
    #[serde(default)]
    attach_url: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    opinion: String,
    #[serde(default)]
    goal_price: Value,
    #[serde(default)]
    price_at_write_date: Value,
}

/// A whole number given as a number or as digits, commas allowed.
fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => {
            let digits: String = s.trim().chars().filter(|c| *c != ',').collect();
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| digits.parse().ok())
                .flatten()
        }
        _ => None,
    }
}

fn report(raw: RawSummary, category: Category) -> Option<Report> {
    let id = number(&raw.research_id).filter(|id| *id > 0)?;
    let title = text(&raw.title, TITLE_CHARS);
    let date = NaiveDate::parse_from_str(raw.write_date.trim(), "%Y-%m-%d").ok()?;
    if title.is_empty() {
        return None;
    }
    let (code, name) = match category {
        Category::Company => {
            let code = raw.item_code.trim().to_ascii_uppercase();
            if !valid_code(&code) {
                return None;
            }
            (code, text(&raw.item_name, NAME_CHARS))
        }
        _ => (String::new(), String::new()),
    };
    let sector = match category {
        Category::Industry => text(&raw.category, NAME_CHARS),
        _ => String::new(),
    };
    Some(Report {
        category,
        id,
        title,
        broker: text(&raw.broker_name, BROKER_CHARS),
        date,
        code,
        name,
        sector: if sector == "기타" {
            String::new()
        } else {
            sector
        },
        preview: text(&raw.preview_content, PREVIEW_CHARS),
    })
}

/// The reports of one page and whether it was full.
fn parse_page(source: &Source, bytes: &[u8]) -> Result<(Vec<Report>, bool)> {
    let raw: Vec<RawSummary> = serde_json::from_slice(bytes).context("research response")?;
    let received = raw.len();
    let category = source.category();
    let items = raw
        .into_iter()
        .filter_map(|row| report(row, category))
        .filter(|item| match source {
            Source::Stock(code) => item.code == *code,
            Source::Market(_) => true,
        })
        .collect();
    Ok((items, received >= source.size()))
}

/// A PDF address on NAVER's file server, or nothing.
fn pdf_url(raw: &str) -> Option<String> {
    let url = raw.trim();
    let tail = url.strip_prefix(PDF_HOST)?;
    (url.len() <= 400
        && !tail.is_empty()
        && tail
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
        && !tail.contains("..")
        && tail.to_ascii_lowercase().ends_with(".pdf"))
    .then(|| url.to_owned())
}

fn parse_detail(bytes: &[u8]) -> Result<Detail> {
    let raw: RawDetail = serde_json::from_slice(bytes).context("report response")?;
    let raw = raw.research_content;
    let opinion = text(&raw.opinion, OPINION_CHARS);
    Ok(Detail {
        opinion: if opinion == "-" {
            String::new()
        } else {
            opinion
        },
        target: number(&raw.goal_price).filter(|n| *n > 0),
        price: number(&raw.price_at_write_date).filter(|n| *n > 0),
        summary: filing_text(&raw.content),
        pdf: pdf_url(&raw.attach_url),
    })
}

fn detail_url(category: Category, id: u64) -> String {
    format!("{HOST}/{}/{id}", category.path())
}

/// New reports first, then the older ones not among them, newest first and
/// capped. Within a day a higher number is newer.
fn merge(fresh: Vec<Report>, old: &[Report]) -> Vec<Report> {
    let mut seen = HashSet::new();
    let mut items: Vec<Report> = fresh
        .into_iter()
        .chain(old.iter().cloned())
        .filter(|item| seen.insert((item.category, item.id)))
        .collect();
    sort(&mut items);
    items.truncate(MAX_ITEMS);
    items
}

/// Newest day first; within a day by board, then newest first.
pub(crate) fn sort(items: &mut [Report]) {
    items.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then(a.category.cmp(&b.category))
            .then(b.id.cmp(&a.id))
    });
}

/// Reads the first page again and keeps what "more" added before.
fn read_first(
    source: &Source,
    previous: Option<&Listing>,
    get: impl Fn(&str) -> Result<Vec<u8>>,
    now: DateTime<Utc>,
) -> Result<Listing> {
    ensure!(source.valid(), "Not a KRX code");
    let (items, full) = parse_page(source, &get(&source.page_url(1))?)?;
    let (old, pages, more) = match previous {
        Some(list) if list.pages > 1 => (list.items.as_slice(), list.pages, list.more),
        _ => (&[][..], 1, full),
    };
    Ok(Listing {
        source: source.clone(),
        items: merge(items, old),
        pages,
        more,
        fetched: now,
    })
}

/// Reads the next older page onto `previous`.
fn read_more(previous: &Listing, get: impl Fn(&str) -> Result<Vec<u8>>) -> Result<Listing> {
    let page = previous.pages + 1;
    let (items, full) = parse_page(&previous.source, &get(&previous.source.page_url(page))?)?;
    let before = previous.items.len();
    let items = merge(items, &previous.items);
    // A page with nothing new ends the list, so "more" cannot loop.
    let grew = items.len() > before;
    Ok(Listing {
        items,
        pages: page,
        more: full && grew && previous.items.len() < MAX_ITEMS,
        ..previous.clone()
    })
}

pub(crate) fn read_detail(
    category: Category,
    id: u64,
    get: impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<Detail> {
    parse_detail(&get(&detail_url(category, id))?)
}

fn download(url: &str) -> Result<Vec<u8>> {
    crate::public_data::download(url, PAGE_BYTES, 20)
}

pub(crate) fn download_detail(url: &str) -> Result<Vec<u8>> {
    crate::public_data::download(url, DETAIL_BYTES, 20)
}

/// The PDF of a report, from NAVER's file server only.
pub(crate) fn download_pdf(url: &str) -> Result<Vec<u8>> {
    let url = pdf_url(url).context("Not a NAVER research PDF")?;
    let bytes = crate::public_data::download(&url, PDF_BYTES, 120)?;
    ensure!(
        bytes.windows(5).take(1024).any(|w| w == b"%PDF-"),
        "Not a PDF"
    );
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Cache

fn cached_list(folder: &Path, source: &Source) -> Option<Listing> {
    let file = fs::File::open(folder.join(source.file())).ok()?;
    if file.metadata().ok()?.len() > CACHE_BYTES {
        return None;
    }
    let list: Listing = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    (list.source == *source && list.fetched <= Utc::now()).then_some(list)
}

fn write_list(folder: &Path, list: &Listing) -> Result<()> {
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), list)?;
    file.as_file().sync_all()?;
    file.persist(folder.join(list.source.file()))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Store

#[derive(Clone, PartialEq, Eq)]
enum Job {
    First(Source),
    More(Source),
    Detail(Category, u64),
}

enum Reply {
    List(Source, Result<Listing>),
    Detail(Category, u64, Result<Detail>),
}

/// Report lists by company or board and the details opened, with the list
/// cache. Screens register what they show each frame; `fetch` then reads
/// whatever is due in the background.
pub(crate) struct Research {
    folder: PathBuf,
    lists: HashMap<Source, Slot<Listing>>,
    details: HashMap<(Category, u64), Slot<Detail>>,
    wanted: Vec<Job>,
    /// Asked for with "more" or "try again"; kept until a worker is free.
    asked: Vec<Job>,
    force: bool,
    busy: usize,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
}

impl Research {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            folder: root.join("cache/naver-research-v1"),
            lists: HashMap::new(),
            details: HashMap::new(),
            wanted: Vec::new(),
            asked: Vec::new(),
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
                Reply::List(source, result) => {
                    self.list_slot(&source).finish(result, "Broker reports");
                }
                Reply::Detail(category, id, result) => {
                    self.details
                        .entry((category, id))
                        .or_default()
                        .finish(result, "Broker report");
                }
            }
        }
    }

    fn list_slot(&mut self, source: &Source) -> &mut Slot<Listing> {
        let folder = &self.folder;
        self.lists
            .entry(source.clone())
            .or_insert_with(|| Slot::cached(cached_list(folder, source)))
    }

    fn want(&mut self, job: Job) {
        if !self.wanted.contains(&job) {
            self.wanted.push(job);
        }
    }

    /// A list for a visible screen.
    pub fn list(&mut self, source: &Source) -> State<Listing> {
        self.want(Job::First(source.clone()));
        self.list_slot(source).state()
    }

    /// Reads the next older page of a list shown now.
    pub fn more(&mut self, source: &Source) {
        let job = Job::More(source.clone());
        if !self.asked.contains(&job) {
            self.asked.push(job);
        }
    }

    /// The page of one report for a visible screen.
    pub fn detail(&mut self, category: Category, id: u64) -> State<Detail> {
        let key = (category, id);
        if !self.details.contains_key(&key) && self.details.len() >= MAX_DETAILS {
            self.details.retain(|_, slot| slot.loading());
        }
        self.want(Job::Detail(category, id));
        self.details.entry(key).or_default().state()
    }

    /// Reads what is on screen again now, even if it is recent or failed.
    pub fn refresh(&mut self) {
        self.force = true;
    }

    fn due(&self, job: &Job, force: bool) -> bool {
        match job {
            Job::First(source) => self.lists.get(source).is_some_and(|slot| {
                slot.due_by(force, |list| {
                    (Utc::now() - list.fetched)
                        .to_std()
                        .is_ok_and(|age| age >= REFRESH)
                })
            }),
            Job::More(source) => self
                .lists
                .get(source)
                .is_some_and(|slot| !slot.loading() && slot.data().is_some_and(|list| list.more)),
            Job::Detail(category, id) => self
                .details
                .get(&(*category, *id))
                .is_some_and(|slot| slot.due_by(force, |_| false)),
        }
    }

    /// Starts background reads for what was shown or asked for this frame.
    pub fn fetch(&mut self, ctx: &eframe::egui::Context) {
        let wanted = std::mem::take(&mut self.wanted);
        let force = std::mem::take(&mut self.force);
        let asked = std::mem::take(&mut self.asked);
        let mut waiting = Vec::new();
        for (job, forced) in asked
            .into_iter()
            .map(|job| (job, true))
            .chain(wanted.into_iter().map(|job| (job, force)))
        {
            if !self.due(&job, forced) {
                continue;
            }
            if self.busy >= MAX_JOBS {
                if matches!(job, Job::More(..)) {
                    waiting.push(job);
                }
                continue;
            }
            let previous = match &job {
                Job::First(source) | Job::More(source) => {
                    let slot = self.list_slot(source);
                    slot.start();
                    slot.data().cloned()
                }
                Job::Detail(category, id) => {
                    self.details.entry((*category, *id)).or_default().start();
                    None
                }
            };
            self.busy += 1;
            let folder = self.folder.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let save = |list: &Listing| {
                    if let Err(error) = write_list(&folder, list) {
                        tracing::warn!("Research cache: {error:#}");
                    }
                };
                let reply = match job {
                    Job::First(source) => {
                        let result = read_first(&source, previous.as_deref(), download, Utc::now())
                            .inspect(save);
                        Reply::List(source, result)
                    }
                    Job::More(source) => {
                        let result = previous
                            .context("No list to extend")
                            .and_then(|list| read_more(&list, download))
                            .inspect(save);
                        Reply::List(source, result)
                    }
                    Job::Detail(category, id) => {
                        let result = read_detail(category, id, download_detail);
                        Reply::Detail(category, id, result)
                    }
                };
                let _ = tx.send(reply);
                ctx.request_repaint();
            });
        }
        self.asked = waiting;
    }

    /// Puts fixed lists and details in place of NAVER's for the screen audit.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install(&mut self, lists: Vec<Listing>) {
        self.lists.clear();
        self.details.clear();
        self.wanted.clear();
        self.asked.clear();
        for list in lists {
            for item in &list.items {
                self.details.insert(
                    (item.category, item.id),
                    Slot::cached(Some(sample_detail(item))),
                );
            }
            self.lists
                .insert(list.source.clone(), Slot::cached(Some(list)));
        }
    }

    /// Marks a list's last read as failed, keeping or dropping what it had,
    /// for the screen audit and tests.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install_failure(&mut self, source: &Source, keep: bool) {
        self.list_slot(source).fail(keep);
    }
}

// ---------------------------------------------------------------------------
// Sample for the screen audit and tests

/// Invented reports; no real broker, company or report.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample(code: &str, name: &str, now: DateTime<Utc>) -> Vec<Listing> {
    let today = now.with_timezone(&crate::quotes::seoul()).date_naive();
    let day = |n: i64| today - chrono::Duration::days(n);
    let row = |category: Category, id: u64, title: &str, broker: &str, age: i64| Report {
        category,
        id,
        title: title.into(),
        broker: broker.into(),
        date: day(age),
        code: String::new(),
        name: String::new(),
        sector: String::new(),
        preview: String::new(),
    };
    let company = |id: u64, title: String, broker: &str, age: i64, preview: &str| Report {
        code: code.into(),
        name: name.into(),
        preview: preview.into(),
        ..row(Category::Company, id, &title, broker, age)
    };
    let own = vec![
        company(
            90_003,
            format!("{name}, 가상 수주가 이끄는 이익 개선"),
            "가상증권",
            1,
            "목표주가 48,000원으로 상향. 화면 점검용 가상 리포트로, 실제 증권사나 회사의 의견이 아닙니다. 요약이 두 줄을 넘을 때 접히는지 보려고 길게 썼습니다.",
        ),
        company(
            90_002,
            format!("{name} 3분기 가상 실적 점검"),
            "연습투자증권",
            20,
            "연습용 요약: 분기 실적을 점검한 가상 리포트입니다.",
        ),
        company(90_001, format!("{name} 가상 커버리지 개시"), "가상증권", 90, ""),
    ];
    let mut market_company = own.clone();
    market_company.insert(
        0,
        Report {
            code: "900030".into(),
            name: "가상전자".into(),
            ..row(
                Category::Company,
                90_004,
                "가상전자, 메모리 가격 반등의 첫 신호",
                "모의증권",
                0,
            )
        },
    );
    let industry = vec![
        Report {
            sector: "반도체".into(),
            ..row(
                Category::Industry,
                40_002,
                "가상 반도체 업황: 재고 조정의 끝",
                "가상증권",
                0,
            )
        },
        row(
            Category::Industry,
            40_001,
            "가상 지주회사 할인율 점검",
            "연습투자증권",
            2,
        ),
    ];
    let macro_reports = [
        (
            Category::Economy,
            10_001,
            "가상 11월 물가: 근원 압력은 여전",
            "모의증권",
            0,
        ),
        (
            Category::Invest,
            20_001,
            "가상 주간 전략: 실적 시즌 대비",
            "가상증권",
            1,
        ),
        (
            Category::Market,
            30_001,
            "가상 마켓 브리핑 (장 마감)",
            "연습투자증권",
            0,
        ),
        (
            Category::Debenture,
            50_001,
            "가상 채권 데일리",
            "모의증권",
            3,
        ),
    ];
    let list = |source: Source, items: Vec<Report>, more: bool| Listing {
        source,
        items,
        pages: 1,
        more,
        fetched: now,
    };
    let mut lists = vec![
        list(Source::Stock(code.into()), own, false),
        list(Source::Market(Category::Company), market_company, true),
        list(Source::Market(Category::Industry), industry, false),
    ];
    for (category, id, title, broker, age) in macro_reports {
        lists.push(list(
            Source::Market(category),
            vec![row(category, id, title, broker, age)],
            false,
        ));
    }
    lists
}

/// An invented page for a sample report.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample_detail(report: &Report) -> Detail {
    let company = report.category == Category::Company;
    Detail {
        opinion: if company { "Buy".into() } else { String::new() },
        target: company.then_some(48_000),
        price: company.then_some(36_500),
        summary: format!(
            "{}\n화면 점검용 가상 요약입니다. 실제 증권사의 리포트나 의견이 아닙니다.\n둘째 문단은 줄바꿈이 그대로 보이는지 확인합니다.",
            report.title
        ),
        pdf: Some(format!(
            "{PDF_HOST}stock-research/{}/00/20261201_{}_{}.pdf",
            report.category.path(),
            report.category.path(),
            report.id
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock_row(id: u64, code: &str, title: &str, date: &str) -> String {
        format!(
            r#"{{"researchCategory":"종목분석","category":"종목분석","itemCode":"{code}","itemName":"가온소재","researchId":{id},"title":"{title}","brokerName":"가상증권","writeDate":"{date}","readCount":"10","previewContent":"목표주가&nbsp;48,000원"}}"#
        )
    }

    fn page(rows: &[String]) -> Vec<u8> {
        format!("[{}]", rows.join(",")).into_bytes()
    }

    #[test]
    fn a_company_list_keeps_good_rows_of_that_company_only() {
        let source = Source::Stock("900010".into());
        let rows = vec![
            stock_row(3, "900010", "가상 수주 점검", "2026-12-11"),
            // Another company, no title, a bad date and no number are left out.
            stock_row(4, "900020", "다른 회사", "2026-12-11"),
            stock_row(5, "900010", "", "2026-12-11"),
            stock_row(6, "900010", "날짜 오류", "12/11"),
            r#"{"itemCode":"900010","title":"번호 없음","writeDate":"2026-12-11"}"#.into(),
            r#"{"itemCode":"900010","researchId":"7","title":"글자 번호","brokerName":"연습증권","writeDate":"2026-12-10"}"#.into(),
        ];
        let (items, full) = parse_page(&source, &page(&rows)).unwrap();
        assert!(!full);
        let ids: Vec<u64> = items.iter().map(|r| r.id).collect();
        assert_eq!(ids, [3, 7]);
        assert_eq!(items[0].preview, "목표주가 48,000원");
        assert_eq!(items[0].name, "가온소재");
        assert_eq!(
            items[0].url(),
            "https://m.stock.naver.com/research/company/3"
        );
        let full_page: Vec<String> = (1..=20)
            .map(|i| stock_row(i, "900010", "가상", "2026-12-01"))
            .collect();
        assert!(parse_page(&source, &page(&full_page)).unwrap().1);
    }

    #[test]
    fn market_rows_take_their_board_and_industry() {
        let industry = r#"[
            {"researchCategory":"산업분석","category":"반도체","researchId":40,"title":"가상 업황","brokerName":"가상증권","writeDate":"2026-12-11"},
            {"researchCategory":"산업분석","category":"기타","researchId":41,"title":"가상 지주","brokerName":"가상증권","writeDate":"2026-12-11"}
        ]"#.as_bytes();
        let (items, _) = parse_page(&Source::Market(Category::Industry), industry).unwrap();
        assert_eq!(items[0].category, Category::Industry);
        assert_eq!(items[0].sector, "반도체");
        assert_eq!(items[1].sector, "", "기타 says nothing");
        assert!(items[0].code.is_empty());
        let economy =
            r#"[{"researchId":9,"title":"가상 물가","brokerName":"모의증권","writeDate":"2026-12-11"}]"#.as_bytes();
        let (items, _) = parse_page(&Source::Market(Category::Economy), economy).unwrap();
        assert_eq!(items[0].category.field(), Field::Macro);
        assert_eq!(
            items[0].url(),
            "https://m.stock.naver.com/research/economy/9"
        );
        // A company board row without a code cannot be linked and is left out.
        let company =
            r#"[{"researchId":1,"title":"코드 없음","writeDate":"2026-12-11"}]"#.as_bytes();
        assert!(parse_page(&Source::Market(Category::Company), company)
            .unwrap()
            .0
            .is_empty());
    }

    #[test]
    fn details_read_ratings_numbers_text_and_only_naver_pdfs() {
        let detail = parse_detail(
            r#"{"researchContent":{"attachUrl":"https://stock.pstatic.net/stock-research/company/61/20261104_company_507672000.pdf","content":"<p><strong>목표주가 4.8만원</strong></p><p><br>투자의견 Buy&nbsp;유지.<br>둘째 줄</p>","opinion":"Buy","goalPrice":"48,000","priceAtWriteDate":36500}}"#.as_bytes(),
        )
        .unwrap();
        assert_eq!(detail.opinion, "Buy");
        assert_eq!(detail.target, Some(48_000));
        assert_eq!(detail.price, Some(36_500));
        assert!(detail.upside().is_some_and(|u| (u - 31.5).abs() < 0.1));
        // The empty line NAVER opens a paragraph with stays as one blank line.
        assert_eq!(
            detail.summary,
            "목표주가 4.8만원\n\n투자의견 Buy 유지.\n둘째 줄"
        );
        assert!(detail.pdf.is_some());
        let plain = parse_detail(
            r#"{"researchContent":{"attachUrl":"https://example.com/x.pdf","content":"","opinion":"-","goalPrice":"0"}}"#.as_bytes(),
        )
        .unwrap();
        assert_eq!(plain.opinion, "");
        assert_eq!(plain.target, None);
        assert_eq!(plain.upside(), None);
        assert_eq!(plain.pdf, None, "only NAVER's file server");
        for bad in [
            "https://stock.pstatic.net/",
            "https://stock.pstatic.net/a/../b.pdf",
            "https://stock.pstatic.net/a b.pdf",
            "https://stock.pstatic.net/report.exe",
            "http://stock.pstatic.net/report.pdf",
        ] {
            assert_eq!(pdf_url(bad), None, "{bad}");
        }
        assert!(download_pdf("https://example.com/report.pdf").is_err());
    }

    #[test]
    fn a_refresh_keeps_older_pages_and_more_reads_the_next_one() {
        let source = Source::Stock("900010".into());
        let first: Vec<String> = (21..=40)
            .rev()
            .map(|i| stock_row(i, "900010", "가상", "2026-12-10"))
            .collect();
        let second: Vec<String> = (11..=20)
            .rev()
            .map(|i| stock_row(i, "900010", "가상", "2026-11-10"))
            .collect();
        let get = |url: &str| -> Result<Vec<u8>> {
            assert!(url.starts_with("https://m.stock.naver.com/api/research/stock/900010?"));
            Ok(if url.ends_with("page=1") {
                page(&first)
            } else {
                page(&second)
            })
        };
        let now = Utc::now();
        let list = read_first(&source, None, get, now).unwrap();
        assert!(list.more && list.pages == 1 && list.items.len() == 20);
        let more = read_more(&list, get).unwrap();
        assert_eq!(more.items.len(), 30);
        assert!(!more.more, "a short page ends the list");
        assert_eq!(more.items.last().unwrap().id, 11);
        let again = read_first(&source, Some(&more), get, now).unwrap();
        assert_eq!(again.items.len(), 30, "a refresh keeps the older page");
        assert!(read_first(&Source::Stock("bad".into()), None, get, now).is_err());
    }

    #[test]
    fn merged_boards_sort_by_day_then_board_then_number() {
        let date = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        let mut sample = sample("900010", "가온소재", Utc::now());
        let mut all: Vec<Report> = sample.drain(3..).flat_map(|list| list.items).collect();
        all[0].date = date("2026-12-01");
        all[1].date = date("2026-12-03");
        all[2].date = date("2026-12-03");
        all[3].date = date("2026-12-02");
        sort(&mut all);
        let order: Vec<Category> = all.iter().map(|r| r.category).collect();
        assert_eq!(order[0], Category::Invest);
        assert_eq!(order[1], Category::Market);
        assert_eq!(all.last().unwrap().date, date("2026-12-01"));
    }

    #[test]
    fn lists_are_cached_per_source_and_read_again_after_ten_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let mut research = Research::new(dir.path());
        let source = Source::Market(Category::Industry);
        assert!(research.list(&source).data.is_none());
        let list = Listing {
            source: source.clone(),
            items: sample("900010", "가온소재", Utc::now())[2].items.clone(),
            pages: 1,
            more: false,
            fetched: Utc::now() - chrono::Duration::minutes(11),
        };
        write_list(&research.folder, &list).unwrap();
        let mut again = Research::new(dir.path());
        let state = again.list(&source);
        assert_eq!(state.data.as_deref(), Some(&list));
        assert!(again.due(&Job::First(source.clone()), false));
        let other = Source::Market(Category::Economy);
        assert!(cached_list(&again.folder, &other).is_none());
        again.lists.insert(
            source.clone(),
            Slot::cached(Some(Listing {
                fetched: Utc::now(),
                ..list
            })),
        );
        assert!(!again.due(&Job::First(source.clone()), false));
        assert!(again.due(&Job::First(source.clone()), true));
        again.install_failure(&source, true);
        let state = again.list(&source);
        assert!(state.failed && state.data.is_some());
        assert!(
            !again.due(&Job::First(source), false),
            "a failure waits a minute"
        );
    }

    /// Reads NAVER for real; run with `cargo test -- --ignored live_research`.
    #[test]
    #[ignore]
    fn live_research() {
        let list = read_first(
            &Source::Market(Category::Company),
            None,
            download,
            Utc::now(),
        )
        .unwrap();
        let first = &list.items[0];
        let detail = read_detail(first.category, first.id, download_detail).unwrap();
        // The PDF is read in memory only, through the same checks a save uses.
        let bytes = download_pdf(detail.pdf.as_deref().unwrap()).unwrap();
        let prepared =
            crate::library::store::Prepared::from_bytes("live.pdf".into(), bytes).unwrap();
        assert!(!prepared.index.pages.is_empty());
    }
}

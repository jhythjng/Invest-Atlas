//! 종목 뉴스와 공시. NAVER 증권 모바일의 공개 목록(종목별 뉴스, 공시)을 받아
//! 데이터 폴더의 `cache/naver-news-v1`에 둔다. 요청 주소에는 6자리 종목 코드와
//! 쪽 번호, 공시 번호만 들어가며 사용자의 기록은 보내지 않는다. 캐시는 백업에
//! 들어가지 않는다.
//!
//! 뉴스는 기사 원문 주소(NAVER 뉴스)로 열고, 공시는 NAVER가 함께 주는 본문을
//! 글자로 바꿔 앱 안에서 보여 준다.
use crate::themes::{clean, valid_code, Slot, State};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

const NEWS_HOST: &str = "https://m.stock.naver.com/api/news/stock";
const STOCK_HOST: &str = "https://m.stock.naver.com/api/stock";
/// Items NAVER gives per page; about two weeks of news for a mid-sized company.
const PAGE: usize = 20;
/// What one company's list keeps across "more" pages.
const MAX_ITEMS: usize = 200;
const PAGE_BYTES: usize = 2 * 1_048_576;
/// A filing's body is a few dozen kilobytes; long tables run larger.
const BODY_BYTES: usize = 4 * 1_048_576;
const CACHE_BYTES: u64 = 4 * 1_048_576;
/// A list read less than ten minutes ago is shown as it is.
const REFRESH: Duration = Duration::from_secs(600);
const MAX_JOBS: usize = 3;
/// Filing bodies held in memory; they are read again when asked after that.
const MAX_BODIES: usize = 40;
const TITLE_CHARS: usize = 200;
const SUMMARY_CHARS: usize = 400;
const SOURCE_CHARS: usize = 60;
const BODY_CHARS: usize = 100_000;

/// News or filings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Part {
    #[default]
    News,
    Filings,
}

impl Part {
    pub const ALL: [Self; 2] = [Self::News, Self::Filings];

    fn path(self) -> &'static str {
        match self {
            Self::News => "news",
            Self::Filings => "filings",
        }
    }

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::News, false) => "뉴스",
            (Self::News, true) => "News",
            (Self::Filings, false) => "공시",
            (Self::Filings, true) => "Filings",
        }
    }
}

/// One article or filing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Item {
    /// Press and article number for news, NAVER's filing number for filings.
    pub id: String,
    pub title: String,
    /// The press for news; who sent the filing for filings.
    pub source: String,
    /// NAVER's opening lines of an article; empty for filings.
    #[serde(default)]
    pub summary: String,
    pub published: DateTime<Utc>,
    /// The article on NAVER News; empty for filings, which open in the app.
    #[serde(default)]
    pub url: String,
}

/// The news or filings of one company, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct List {
    pub code: String,
    pub part: Part,
    pub items: Vec<Item>,
    /// Pages read so far, for "more".
    pub pages: usize,
    /// Whether the last page read was full, so an older one may follow.
    pub more: bool,
    /// When the first page was last read.
    pub fetched: DateTime<Utc>,
}

// ---------------------------------------------------------------------------
// Parsing

#[derive(Deserialize)]
struct RawCluster {
    #[serde(default)]
    items: Vec<RawArticle>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawArticle {
    #[serde(default)]
    office_id: String,
    #[serde(default)]
    article_id: String,
    #[serde(default)]
    office_name: String,
    #[serde(default)]
    datetime: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    title_full: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    mobile_news_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFiling {
    #[serde(default)]
    disclosure_id: Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    datetime: String,
    #[serde(default)]
    author: String,
}

#[derive(Deserialize)]
struct RawBody {
    disclosure: RawBodyInner,
}

#[derive(Deserialize)]
struct RawBodyInner {
    #[serde(default)]
    contents: String,
}

/// Decodes the HTML entities NAVER leaves in titles and summaries; anything
/// that is not an entity stays as written, `<` and `>` included.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest[1..]
            .find(';')
            .filter(|&end| end > 0 && end <= 8)
            .and_then(|end| {
                let name = &rest[1..=end];
                let c = match name {
                    "quot" => '"',
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "apos" => '\'',
                    "nbsp" => ' ',
                    "middot" => '·',
                    "hellip" => '…',
                    "lsquo" => '‘',
                    "rsquo" => '’',
                    "ldquo" => '“',
                    "rdquo" => '”',
                    _ => {
                        let number = name.strip_prefix('#')?;
                        let code = match number.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                            None => number.parse().ok()?,
                        };
                        char::from_u32(code)?
                    }
                };
                Some((c, end + 2))
            });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn text(raw: &str, limit: usize) -> String {
    clean(&entities(raw), limit)
}

/// A time NAVER writes in Seoul time, in the given format.
fn seoul_time(raw: &str, format: &str) -> Option<DateTime<Utc>> {
    let naive = NaiveDateTime::parse_from_str(raw.trim(), format).ok()?;
    crate::quotes::seoul()
        .from_local_datetime(&naive)
        .single()
        .map(|t| t.with_timezone(&Utc))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn article(raw: RawArticle) -> Option<Item> {
    let title = if raw.title_full.trim().is_empty() {
        text(&raw.title, TITLE_CHARS)
    } else {
        text(&raw.title_full, TITLE_CHARS)
    };
    let published = seoul_time(&raw.datetime, "%Y%m%d%H%M")?;
    let office = raw.office_id.trim();
    let number = raw.article_id.trim();
    let given = raw.mobile_news_url.trim();
    let url = if given.starts_with("https://") && !given.contains(char::is_whitespace) {
        given.to_owned()
    } else if digits(office) && digits(number) {
        format!("https://n.news.naver.com/mnews/article/{office}/{number}")
    } else {
        return None;
    };
    if title.is_empty() {
        return None;
    }
    let id = if digits(office) && digits(number) {
        format!("{office}-{number}")
    } else {
        url.clone()
    };
    Some(Item {
        id,
        title,
        source: text(&raw.office_name, SOURCE_CHARS),
        summary: text(&raw.body, SUMMARY_CHARS),
        published,
        url,
    })
}

fn filing(raw: RawFiling) -> Option<Item> {
    let id = match &raw.disclosure_id {
        Value::Number(n) => n.as_u64()?.to_string(),
        Value::String(s) if digits(s.trim()) => s.trim().to_owned(),
        _ => return None,
    };
    let title = text(&raw.title, TITLE_CHARS);
    if title.is_empty() {
        return None;
    }
    Some(Item {
        id,
        title,
        source: text(&raw.author, SOURCE_CHARS),
        summary: String::new(),
        published: seoul_time(&raw.datetime, "%Y-%m-%dT%H:%M:%S")?,
        url: String::new(),
    })
}

/// The items of one page and whether it was full.
fn parse_page(part: Part, bytes: &[u8]) -> Result<(Vec<Item>, bool)> {
    let (items, received): (Vec<Item>, usize) = match part {
        Part::News => {
            let raw: Vec<RawCluster> = serde_json::from_slice(bytes).context("news response")?;
            let received = raw.len();
            (
                raw.into_iter()
                    .flat_map(|c| c.items)
                    .filter_map(article)
                    .collect(),
                received,
            )
        }
        Part::Filings => {
            let raw: Vec<RawFiling> = serde_json::from_slice(bytes).context("filing response")?;
            let received = raw.len();
            (raw.into_iter().filter_map(filing).collect(), received)
        }
    };
    Ok((items, received >= PAGE))
}

fn page_url(code: &str, part: Part, page: usize) -> String {
    match part {
        Part::News => format!("{NEWS_HOST}/{code}?pageSize={PAGE}&page={page}"),
        Part::Filings => format!("{STOCK_HOST}/{code}/disclosure?pageSize={PAGE}&page={page}"),
    }
}

fn body_url(code: &str, id: &str) -> String {
    format!("{STOCK_HOST}/{code}/disclosure/{id}")
}

/// New items first, then the older ones not among them, newest first and
/// capped.
fn merge(fresh: Vec<Item>, old: &[Item]) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut items: Vec<Item> = fresh
        .into_iter()
        .chain(old.iter().cloned())
        .filter(|item| seen.insert(item.id.clone()))
        .collect();
    items.sort_by_key(|item| std::cmp::Reverse(item.published));
    items.truncate(MAX_ITEMS);
    items
}

/// Reads the first page again and keeps what "more" added before.
fn read_first(
    code: &str,
    part: Part,
    previous: Option<&List>,
    get: impl Fn(&str) -> Result<Vec<u8>>,
    now: DateTime<Utc>,
) -> Result<List> {
    let (items, full) = parse_page(part, &get(&page_url(code, part, 1))?)?;
    let (old, pages, more) = match previous {
        Some(list) if list.pages > 1 => (list.items.as_slice(), list.pages, list.more),
        _ => (&[][..], 1, full),
    };
    Ok(List {
        code: code.into(),
        part,
        items: merge(items, old),
        pages,
        more,
        fetched: now,
    })
}

/// Reads the next older page onto `previous`.
fn read_more(previous: &List, get: impl Fn(&str) -> Result<Vec<u8>>) -> Result<List> {
    let page = previous.pages + 1;
    let (items, full) = parse_page(
        previous.part,
        &get(&page_url(&previous.code, previous.part, page))?,
    )?;
    let before = previous.items.len();
    let items = merge(items, &previous.items);
    // A page with nothing new ends the list, so "more" cannot loop.
    let grew = items.len() > before;
    Ok(List {
        items,
        pages: page,
        more: full && grew && previous.items.len() < MAX_ITEMS,
        ..previous.clone()
    })
}

/// Appends the words of a text node with runs of white space as one space.
fn push_words(out: &mut String, text: &str) {
    let mut spaced = out.is_empty() || out.ends_with([' ', '\n', '\t']);
    for c in text.chars() {
        if c.is_whitespace() {
            if !spaced {
                out.push(' ');
                spaced = true;
            }
        } else {
            out.push(c);
            spaced = false;
        }
    }
}

/// Plain text of a filing's HTML: a table row on one line with its cells
/// between dots, and the source's own line breaks ignored. Walks the tree
/// without recursion, since the HTML comes from outside.
pub(crate) fn filing_text(html: &str) -> String {
    use ego_tree::iter::Edge;
    let fragment = scraper::Html::parse_fragment(html);
    let mut out = String::new();
    let mut skip = None;
    for edge in fragment.root_element().traverse() {
        match edge {
            Edge::Open(node) if skip.is_none() => match node.value() {
                scraper::Node::Text(t) => push_words(&mut out, t),
                scraper::Node::Element(tag) => {
                    let hidden = tag
                        .attr("style")
                        .is_some_and(|s| s.replace(' ', "").contains("display:none"));
                    if hidden
                        || matches!(
                            tag.name(),
                            "script" | "style" | "noscript" | "template" | "svg" | "head"
                        )
                    {
                        skip = Some(node.id());
                    } else if tag.name() == "br" {
                        out.push('\n');
                    }
                }
                _ => {}
            },
            Edge::Open(_) => {}
            Edge::Close(node) => {
                if skip == Some(node.id()) {
                    skip = None;
                } else if skip.is_none() {
                    if let scraper::Node::Element(tag) = node.value() {
                        match tag.name() {
                            "td" | "th" => out.push('\t'),
                            // Nested blocks end one line, not several.
                            "p" | "div" | "li" | "tr" | "table" | "blockquote" | "pre" | "h1"
                            | "h2" | "h3" | "h4" | "h5" | "h6"
                                if !out.is_empty() && !out.ends_with('\n') =>
                            {
                                out.push('\n');
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    let lines: Vec<String> = out
        .lines()
        .map(|line| {
            line.split('\t')
                .map(|cell| cell.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|cell| !cell.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .collect();
    let text = crate::feeds::tidy(&lines.join("\n"));
    match text.char_indices().nth(BODY_CHARS) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

fn read_body(code: &str, id: &str, get: impl Fn(&str) -> Result<Vec<u8>>) -> Result<String> {
    let raw: RawBody =
        serde_json::from_slice(&get(&body_url(code, id))?).context("filing body response")?;
    let text = filing_text(&raw.disclosure.contents);
    ensure!(!text.is_empty(), "Empty filing");
    Ok(text)
}

fn download(url: &str) -> Result<Vec<u8>> {
    crate::public_data::download(url, PAGE_BYTES, 20)
}

fn download_body(url: &str) -> Result<Vec<u8>> {
    crate::public_data::download(url, BODY_BYTES, 30)
}

// ---------------------------------------------------------------------------
// Cache

fn list_file(folder: &Path, code: &str, part: Part) -> PathBuf {
    folder.join(format!("{code}-{}.json", part.path()))
}

fn cached_list(folder: &Path, code: &str, part: Part) -> Option<List> {
    let file = fs::File::open(list_file(folder, code, part)).ok()?;
    if file.metadata().ok()?.len() > CACHE_BYTES {
        return None;
    }
    let list: List = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    (list.code == code && list.part == part && list.fetched <= Utc::now()).then_some(list)
}

fn write_list(folder: &Path, list: &List) -> Result<()> {
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), list)?;
    file.as_file().sync_all()?;
    file.persist(list_file(folder, &list.code, list.part))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Store

/// Whether a company code can be asked for: six characters, as on KRX.
pub(crate) fn supported(code: &str) -> bool {
    valid_code(code)
}

#[derive(Clone, PartialEq, Eq)]
enum Job {
    First(String, Part),
    More(String, Part),
    Body(String, String),
}

enum Reply {
    List(String, Part, Result<List>),
    Body(String, String, Result<String>),
}

/// News and filings by company, with their cache. Screens register what
/// they show each frame; `fetch` then reads whatever is due in the
/// background.
pub(crate) struct News {
    folder: PathBuf,
    lists: HashMap<(String, Part), Slot<List>>,
    bodies: HashMap<(String, String), Slot<String>>,
    wanted: Vec<Job>,
    /// Asked for with "more" or "try again"; kept until a worker is free.
    asked: Vec<Job>,
    force: bool,
    busy: usize,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
}

impl News {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            folder: root.join("cache/naver-news-v1"),
            lists: HashMap::new(),
            bodies: HashMap::new(),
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
                Reply::List(code, part, result) => {
                    self.list_slot(&code, part).finish(result, "Stock news");
                }
                Reply::Body(code, id, result) => {
                    self.bodies
                        .entry((code, id))
                        .or_default()
                        .finish(result, "Filing body");
                }
            }
        }
    }

    fn list_slot(&mut self, code: &str, part: Part) -> &mut Slot<List> {
        let folder = &self.folder;
        self.lists
            .entry((code.to_owned(), part))
            .or_insert_with(|| Slot::cached(cached_list(folder, code, part)))
    }

    /// The news or filings of `code` for a visible screen.
    pub fn list(&mut self, code: &str, part: Part) -> State<List> {
        let job = Job::First(code.to_owned(), part);
        if !self.wanted.contains(&job) {
            self.wanted.push(job);
        }
        self.list_slot(code, part).state()
    }

    /// Reads the next older page of a list shown now.
    pub fn more(&mut self, code: &str, part: Part) {
        let job = Job::More(code.to_owned(), part);
        if !self.asked.contains(&job) {
            self.asked.push(job);
        }
    }

    /// The text of one filing for a visible screen.
    pub fn body(&mut self, code: &str, id: &str) -> State<String> {
        let key = (code.to_owned(), id.to_owned());
        if !self.bodies.contains_key(&key) && self.bodies.len() >= MAX_BODIES {
            self.bodies.retain(|_, slot| slot.loading());
        }
        let job = Job::Body(code.to_owned(), id.to_owned());
        if !self.wanted.contains(&job) {
            self.wanted.push(job);
        }
        self.bodies.entry(key).or_default().state()
    }

    /// Reads what is on screen again now, even if it is recent or failed.
    pub fn refresh(&mut self) {
        self.force = true;
    }

    fn due(&self, job: &Job, force: bool) -> bool {
        match job {
            Job::First(code, part) => self.lists.get(&(code.clone(), *part)).is_some_and(|slot| {
                slot.due_by(force, |list| {
                    (Utc::now() - list.fetched)
                        .to_std()
                        .is_ok_and(|age| age >= REFRESH)
                })
            }),
            Job::More(code, part) => self
                .lists
                .get(&(code.clone(), *part))
                .is_some_and(|slot| !slot.loading() && slot.data().is_some_and(|list| list.more)),
            Job::Body(code, id) => self
                .bodies
                .get(&(code.clone(), id.clone()))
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
                Job::First(code, part) | Job::More(code, part) => {
                    let slot = self.list_slot(code, *part);
                    slot.start();
                    slot.data().cloned()
                }
                Job::Body(code, id) => {
                    self.bodies
                        .entry((code.clone(), id.clone()))
                        .or_default()
                        .start();
                    None
                }
            };
            self.busy += 1;
            let folder = self.folder.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let save = |list: &List| {
                    if let Err(error) = write_list(&folder, list) {
                        tracing::warn!("News cache: {error:#}");
                    }
                };
                let reply = match job {
                    Job::First(code, part) => {
                        let result =
                            read_first(&code, part, previous.as_deref(), download, Utc::now())
                                .inspect(save);
                        Reply::List(code, part, result)
                    }
                    Job::More(code, part) => {
                        let result = previous
                            .context("No list to extend")
                            .and_then(|list| read_more(&list, download))
                            .inspect(save);
                        Reply::List(code, part, result)
                    }
                    Job::Body(code, id) => {
                        let result = read_body(&code, &id, download_body);
                        Reply::Body(code, id, result)
                    }
                };
                let _ = tx.send(reply);
                ctx.request_repaint();
            });
        }
        self.asked = waiting;
    }

    /// Puts fixed lists in place of NAVER's for the screen audit.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install(&mut self, lists: Vec<List>) {
        self.lists.clear();
        self.bodies.clear();
        self.wanted.clear();
        self.asked.clear();
        for list in lists {
            self.lists
                .insert((list.code.clone(), list.part), Slot::cached(Some(list)));
        }
    }

    /// Marks a list's last read as failed, keeping or dropping what it had,
    /// for the screen audit.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install_failure(&mut self, code: &str, part: Part, keep: bool) {
        self.list_slot(code, part).fail(keep);
    }

    /// Puts a filing's text in place for the screen audit.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install_body(&mut self, code: &str, id: &str, text: &str) {
        self.bodies.insert(
            (code.to_owned(), id.to_owned()),
            Slot::cached(Some(text.to_owned())),
        );
    }
}

// ---------------------------------------------------------------------------
// Sample for the screen audit and tests

/// Invented news and filings for `code`; no real articles or companies.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample(code: &str, name: &str, now: DateTime<Utc>) -> Vec<List> {
    let hours = |h: i64| now - chrono::Duration::hours(h);
    let news = [
        (
            format!("{name}, 가상 협동로봇 감속기 공급 계약 체결"),
            "가상경제",
            "화면 점검용 가상 기사입니다. 실제 회사나 계약이 아니며 요약이 두 줄을 넘을 때 어떻게 접히는지 보려고 길게 쓴 문장입니다.",
            2,
        ),
        (
            "가상 로봇 부품주 일제히 강세…수요 회복 기대".to_owned(),
            "가상일보",
            "연습용 요약: 업종 전반의 흐름을 다룬 기사로, 제목에 종목명이 없는 경우를 보여 줍니다.",
            9,
        ),
        (
            format!("[가상 특징주] {name} 장중 신고가"),
            "가상투데이",
            "",
            30,
        ),
        (
            format!("{name} 3분기 가상 실적 발표 \"영업이익 개선\""),
            "가상경제",
            "따옴표와 기호가 들어간 제목을 확인하는 가상 기사입니다.",
            80,
        ),
    ];
    let articles = news
        .into_iter()
        .enumerate()
        .map(|(index, (title, source, summary, age))| Item {
            id: format!("900-{index:010}"),
            title,
            source: source.into(),
            summary: summary.into(),
            published: hours(age),
            url: format!("https://n.news.naver.com/mnews/article/900/{index:010}"),
        })
        .collect();
    let filings = [
        (format!("{name} 단일판매ㆍ공급계약체결(가상)"), 5),
        (format!("{name} 주식등의대량보유상황보고서(가상)"), 50),
        (format!("{name} 분기보고서 (2026.09)(가상)"), 400),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (title, age))| Item {
        id: format!("{}", 900_000 + index),
        title,
        source: "가상 공시 제공처".into(),
        summary: String::new(),
        published: hours(age),
        url: String::new(),
    })
    .collect();
    vec![
        List {
            code: code.into(),
            part: Part::News,
            items: articles,
            pages: 1,
            more: true,
            fetched: now,
        },
        List {
            code: code.into(),
            part: Part::Filings,
            items: filings,
            pages: 1,
            more: false,
            fetched: now,
        },
    ]
}

/// Invented filing text for the screen audit.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) const SAMPLE_BODY: &str = "단일판매ㆍ공급계약체결 (가상)\n1. 판매ㆍ공급계약 내용 · 가상 협동로봇용 감속기\n2. 계약금액 · 12,000,000,000원\n3. 계약기간 · 2026-12-01 ~ 2027-11-30\n\n화면 점검용 가상 공시입니다. 실제 회사나 계약이 아닙니다.";

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;
    use std::cell::RefCell;

    fn article_json(id: u32, title: &str, when: &str) -> String {
        format!(
            r#"{{"total":1,"items":[{{"id":"x","officeId":"001","articleId":"{id:010}","officeName":"가상 &amp; 언론","datetime":"{when}","type":1,"title":"짧은 제목","body":"요약 &quot;인용&quot; 문장","titleFull":"{title}","mobileNewsUrl":"https://n.news.naver.com/mnews/article/001/{id:010}"}}]}}"#
        )
    }

    fn news_page(rows: &[String]) -> Vec<u8> {
        format!("[{}]", rows.join(",")).into_bytes()
    }

    fn filing_json(id: &str, title: &str, when: &str) -> String {
        format!(
            r#"{{"itemCode":"900010","disclosureId":{id},"title":"{title}","datetime":"{when}","author":"가상 제공처"}}"#
        )
    }

    #[test]
    fn news_keeps_titles_links_and_seoul_times_and_skips_bad_rows() {
        let rows = vec![
            article_json(1, "가상 &quot;계약&quot; &lt;속보&gt; &#39;단독&#39; &bogus; R&D", "202612121257"),
            // No time.
            article_json(2, "시간 없는 기사", "어제"),
            // No full title: the short one stands in.
            article_json(3, " ", "202612121200"),
            r#"{"total":1,"items":[{"officeId":"002","articleId":"0000000004","datetime":"202612111000","title":"주소 없는 기사","mobileNewsUrl":"http://example.com/a b"}]}"#.to_owned(),
            r#"{"total":1,"items":[{"officeId":"","articleId":"","datetime":"202612111000","title":"번호도 주소도 없음"}]}"#.to_owned(),
            r#"{"total":1,"items":[{"officeId":"003","articleId":"0000000005","datetime":"202612111000","title":" ","titleFull":""}]}"#.to_owned(),
            r#"{"unexpected":true}"#.to_owned(),
        ];
        let (items, full) = parse_page(Part::News, &news_page(&rows)).unwrap();
        assert!(!full);
        assert_eq!(items.len(), 3, "{items:?}");
        assert_eq!(items[1].title, "짧은 제목");
        let first = &items[0];
        assert_eq!(first.title, "가상 \"계약\" <속보> '단독' &bogus; R&D");
        assert_eq!(first.source, "가상 & 언론");
        assert_eq!(first.summary, "요약 \"인용\" 문장");
        assert_eq!(first.id, "001-0000000001");
        assert_eq!(
            first.url,
            "https://n.news.naver.com/mnews/article/001/0000000001"
        );
        // 12:57 in Seoul is 03:57 UTC.
        assert_eq!((first.published.hour(), first.published.minute()), (3, 57));
        // A link that is not HTTPS is rebuilt from the press and article.
        assert_eq!(
            items[2].url,
            "https://n.news.naver.com/mnews/article/002/0000000004"
        );
        assert!(parse_page(Part::News, b"{\"broken\"").is_err());
        let full_page: Vec<String> = (0..PAGE as u32)
            .map(|i| article_json(i, "기사", "202612101000"))
            .collect();
        assert!(parse_page(Part::News, &news_page(&full_page)).unwrap().1);
    }

    #[test]
    fn filings_take_numbers_as_numbers_or_text() {
        let body = format!(
            "[{},{},{},{}]",
            filing_json(
                "157241901",
                "(주)가상 타법인 주식 취득결정",
                "2026-10-15T06:51:53"
            ),
            filing_json("\"8812711\"", "문자 번호 공시", "2026-05-26T06:53:16"),
            filing_json("\"abc\"", "번호가 이상한 공시", "2026-05-26T06:53:16"),
            filing_json("1", "시간이 이상한 공시", "2026/05/26"),
        );
        let (items, _) = parse_page(Part::Filings, body.as_bytes()).unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["157241901", "8812711"]);
        assert_eq!(items[0].source, "가상 제공처");
        assert!(items[0].url.is_empty());
        assert_eq!(items[0].published.hour(), 21);
    }

    #[test]
    fn a_refresh_keeps_older_pages_and_more_reads_the_next_one() {
        let now = Utc::now();
        let pages = RefCell::new(vec![news_page(
            &(0..PAGE as u32)
                .map(|i| {
                    article_json(
                        100 - i,
                        "1쪽 기사",
                        &format!("202612{:02}1000", 12 - i / 10),
                    )
                })
                .collect::<Vec<_>>(),
        )]);
        let asked = RefCell::new(Vec::new());
        let get = |url: &str| -> Result<Vec<u8>> {
            asked.borrow_mut().push(url.to_owned());
            Ok(pages.borrow_mut().remove(0))
        };
        let first = read_first("900010", Part::News, None, get, now).unwrap();
        assert_eq!((first.items.len(), first.pages, first.more), (20, 1, true));
        assert_eq!(
            asked.borrow()[0],
            "https://m.stock.naver.com/api/news/stock/900010?pageSize=20&page=1"
        );
        // Page 2: five older articles and one already shown.
        let mut second: Vec<String> = (0..5)
            .map(|i| article_json(50 - i, "2쪽 기사", "202611201000"))
            .collect();
        second.push(article_json(100, "1쪽 기사", "202612121000"));
        pages.borrow_mut().push(news_page(&second));
        let more = read_more(&first, get).unwrap();
        assert_eq!((more.items.len(), more.pages, more.more), (25, 2, false));
        assert!(asked.borrow()[1].ends_with("&page=2"));
        assert_eq!(more.fetched, first.fetched);
        // Newest first.
        assert!(more
            .items
            .windows(2)
            .all(|w| w[0].published >= w[1].published));
        // A later refresh reads page 1 only and keeps the older articles.
        pages
            .borrow_mut()
            .push(news_page(&[article_json(200, "새 기사", "202612121500")]));
        let again = read_first("900010", Part::News, Some(&more), get, now).unwrap();
        assert_eq!(again.items.len(), 26);
        assert_eq!(again.items[0].title, "새 기사");
        assert_eq!((again.pages, again.more), (2, false));
        // A page with nothing new stops "more".
        pages.borrow_mut().push(news_page(
            &(0..PAGE as u32)
                .map(|i| {
                    article_json(
                        100 - i,
                        "1쪽 기사",
                        &format!("202612{:02}1000", 12 - i / 10),
                    )
                })
                .collect::<Vec<_>>(),
        ));
        let same = read_more(&first, get).unwrap();
        assert!(!same.more);
    }

    #[test]
    fn filing_text_puts_table_rows_on_lines_and_drops_hidden_parts() {
        let html = r#"<div class="xforms"> <span class="noprint" style="display:none;">숨김</span>
            <div class="xforms_title"><div><span>타법인 주식 및 출자증권 취득결정</span></div></div>
            <table><tbody>
              <tr><td rowspan="2"> <span>1. 발행회사</span> </td>
                  <td> 회사명 </td><td>가상
                  전자</td></tr>
              <tr><td>자본금(원)</td><td>1,000,000</td></tr>
            </tbody></table>
            <script>alert(1)</script>
            <p>※ 관련공시<br>2026-12-07 &amp; 답변</p></div>"#;
        assert_eq!(
            filing_text(html),
            "타법인 주식 및 출자증권 취득결정\n1. 발행회사 · 회사명 · 가상 전자\n자본금(원) · 1,000,000\n※ 관련공시\n2026-12-07 & 답변"
        );
        let body = format!(
            r#"{{"itemCode":"900010","disclosure":{{"contents":{}}},"disclosureSummaries":[]}}"#,
            serde_json::to_string(html).unwrap()
        );
        let text = read_body("900010", "1", |url| {
            assert_eq!(
                url,
                "https://m.stock.naver.com/api/stock/900010/disclosure/1"
            );
            Ok(body.clone().into_bytes())
        })
        .unwrap();
        assert!(text.starts_with("타법인"));
        let empty = r#"{"disclosure":{"contents":"<div> </div>"}}"#;
        assert!(read_body("900010", "1", |_| Ok(empty.as_bytes().to_vec())).is_err());
    }

    #[test]
    fn lists_are_cached_per_company_and_read_again_after_ten_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc::now();
        let lists = sample("900010", "가상기업", now);
        let folder = dir.path().join("cache/naver-news-v1");
        write_list(&folder, &lists[0]).unwrap();
        let mut news = News::new(dir.path());
        assert_eq!(
            news.list("900010", Part::News).data.as_deref(),
            Some(&lists[0])
        );
        assert!(news.list("900010", Part::Filings).data.is_none());
        let job = Job::First("900010".into(), Part::News);
        assert!(!news.due(&job, false));
        assert!(news.due(&job, true));
        assert!(news.due(&Job::First("900010".into(), Part::Filings), false));
        // Ten minutes later it is read again.
        let mut old = lists[0].clone();
        old.fetched = now - chrono::Duration::minutes(11);
        write_list(&folder, &old).unwrap();
        let mut later = News::new(dir.path());
        later.list("900010", Part::News);
        assert!(later.due(&job, false));
        // Another company's file or a broken one is not used.
        fs::copy(
            list_file(&folder, "900010", Part::News),
            list_file(&folder, "900020", Part::News),
        )
        .unwrap();
        assert!(News::new(dir.path())
            .list("900020", Part::News)
            .data
            .is_none());
        fs::write(list_file(&folder, "900010", Part::News), b"{broken").unwrap();
        assert!(News::new(dir.path())
            .list("900010", Part::News)
            .data
            .is_none());
    }

    #[test]
    fn a_failed_read_keeps_the_last_list_and_more_waits_for_a_full_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut news = News::new(dir.path());
        news.install(sample("900010", "가상기업", Utc::now()));
        news.install_failure("900010", Part::News, true);
        let state = news.list("900010", Part::News);
        assert!(state.failed && state.data.is_some());
        // Within a minute of the failure only "try again" reads.
        let job = Job::First("900010".into(), Part::News);
        assert!(!news.due(&job, false) && news.due(&job, true));
        // The sample news has more; its filings do not.
        assert!(news.due(&Job::More("900010".into(), Part::News), true));
        assert!(!news.due(&Job::More("900010".into(), Part::Filings), true));
        news.install_failure("900010", Part::Filings, false);
        let state = news.list("900010", Part::Filings);
        assert!(state.failed && state.data.is_none());
        assert!(supported("90007K") && !supported("AAPL") && !supported("12345"));
    }

    #[test]
    #[ignore = "reads NAVER over the network"]
    fn live_news_and_filings() {
        let news = read_first("005930", Part::News, None, download, Utc::now()).unwrap();
        assert!(!news.items.is_empty());
        assert!(news.items.iter().all(|i| i.url.starts_with("https://")));
        let more = read_more(&news, download).unwrap();
        assert!(more.items.len() > news.items.len());
        let filings = read_first("005930", Part::Filings, None, download, Utc::now()).unwrap();
        assert!(!filings.items.is_empty());
        let text = read_body("005930", &filings.items[0].id, download_body).unwrap();
        assert!(text.chars().count() > 20, "{text}");
    }
}

//! 투자 서한: 앱에 들어 있는 버크셔 해서웨이 주주 서한(원문과 번역, 1977–2024)과 사용자가
//! 가져온 서한(HTML · 텍스트 · PDF · Markdown), 그리고 읽으며 남긴 메모 · 소감 · 밑줄 ·
//! 책갈피와 읽은 자리.
//!
//! 서한은 묶음(`Collection`) → 한 편(`Letter`) → 조각(`Block`)이다. 조각의 모양은 처음 받은
//! HTML 파일 안의 데이터와 같다(`t`가 `p` 문단 · `h` 소제목 · `tbl` 고정폭 표 · `sep` 구분선,
//! `en` 원문 · `ko` 번역). 내장 묶음은 실행 파일의 압축 자산에서 읽고 데이터베이스에 넣지
//! 않는다. 가져온 묶음과 메모는 `letter_*` 표에 두어 전체 백업에 그대로 들어간다.

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// The collection that ships with the app.
pub(crate) const BUILTIN: &str = "berkshire-hathaway";
const BERKSHIRE: &[u8] = include_bytes!("../assets/letters/berkshire-hathaway.json.gz");
/// The largest file an import reads.
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// The most letters one import may hold.
const MAX_LETTERS: usize = 400;
/// The most pieces one letter may hold.
const MAX_BLOCKS: usize = 20_000;

/// One piece of a letter, in the shape of the original file's data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub(crate) enum Block {
    /// A paragraph: its sentences in the original and in translation.
    #[serde(rename = "p")]
    Para {
        #[serde(default)]
        en: Vec<String>,
        #[serde(default)]
        ko: Vec<String>,
    },
    #[serde(rename = "h")]
    Heading {
        #[serde(default)]
        en: String,
        #[serde(default)]
        ko: String,
    },
    /// A table set in fixed-width type, and what the translation says of it.
    #[serde(rename = "tbl")]
    Table {
        #[serde(default)]
        code: String,
        #[serde(default)]
        ko: Vec<String>,
    },
    #[serde(rename = "sep")]
    Rule,
}

impl Block {
    /// The original text of the piece, sentences joined by a space.
    pub(crate) fn original(&self) -> String {
        match self {
            Self::Para { en, .. } => en.join(" "),
            Self::Heading { en, .. } => en.clone(),
            Self::Table { code, .. } => code.clone(),
            Self::Rule => String::new(),
        }
    }

    pub(crate) fn translation(&self) -> String {
        match self {
            Self::Para { ko, .. } | Self::Table { ko, .. } => ko.join(" "),
            Self::Heading { ko, .. } => ko.clone(),
            Self::Rule => String::new(),
        }
    }

    fn translated(&self) -> bool {
        match self {
            Self::Para { ko, .. } | Self::Table { ko, .. } => {
                ko.iter().any(|s| !s.trim().is_empty())
            }
            Self::Heading { ko, .. } => !ko.trim().is_empty(),
            Self::Rule => false,
        }
    }
}

/// One letter of a collection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Letter {
    /// Stable within its collection: notes and the reading place point here.
    #[serde(default)]
    pub id: String,
    #[serde(rename = "y")]
    pub year: i32,
    #[serde(default)]
    pub title: String,
    /// A date more exact than the year, when the source gives one.
    #[serde(default)]
    pub date: String,
    /// Where the original is published.
    #[serde(default)]
    pub src: String,
    #[serde(rename = "b")]
    pub blocks: Vec<Block>,
}

impl Letter {
    /// What a list or heading calls the letter.
    pub(crate) fn label(&self, en: bool) -> String {
        if !self.title.trim().is_empty() {
            self.title.clone()
        } else if en {
            format!("{} letter", self.year)
        } else {
            format!("{}년 서한", self.year)
        }
    }

    pub(crate) fn translated(&self) -> bool {
        self.blocks.iter().any(Block::translated)
    }

    /// Paragraphs, for the list's length mark.
    pub(crate) fn paragraphs(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| matches!(b, Block::Para { .. }))
            .count()
    }
}

/// A shelf of letters by one writer or company.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Collection {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub note: String,
    /// The site or file the letters came from.
    #[serde(default)]
    pub source: String,
    #[serde(skip)]
    pub builtin: bool,
    pub letters: Vec<Letter>,
}

impl Collection {
    pub(crate) fn translated(&self) -> bool {
        self.letters.iter().any(Letter::translated)
    }

    /// The first and last year, as a list shows them.
    pub(crate) fn years(&self) -> String {
        let first = self.letters.iter().map(|l| l.year).min();
        let last = self.letters.iter().map(|l| l.year).max();
        match (first, last) {
            (Some(a), Some(b)) if a == b => a.to_string(),
            (Some(a), Some(b)) => format!("{a}–{b}"),
            _ => String::new(),
        }
    }

    pub(crate) fn letter(&self, id: &str) -> Option<(usize, &Letter)> {
        self.letters.iter().enumerate().find(|(_, l)| l.id == id)
    }

    fn sort(&mut self) {
        self.letters.sort_by(|a, b| {
            (a.year, &a.date, &a.title, &a.id).cmp(&(b.year, &b.date, &b.title, &b.id))
        });
    }
}

/// The Berkshire Hathaway letters that ship with the app.
pub(crate) fn builtin() -> Result<Collection> {
    let mut json = Vec::with_capacity(8 * 1024 * 1024);
    flate2::read::GzDecoder::new(BERKSHIRE)
        .read_to_end(&mut json)
        .context("내장 서한 압축 풀기")?;
    let mut letters: Vec<Letter> = serde_json::from_slice(&json).context("내장 서한 읽기")?;
    for letter in &mut letters {
        if letter.id.is_empty() {
            letter.id = letter.year.to_string();
        }
    }
    let mut collection = Collection {
        id: BUILTIN.into(),
        title: "버크셔 해서웨이 주주 서한".into(),
        author: "워런 버핏".into(),
        note: "버크셔 해서웨이 연차 보고서의 주주 서한 원문과 한국어 번역입니다.".into(),
        source: "https://www.berkshirehathaway.com/letters/letters.html".into(),
        builtin: true,
        letters,
    };
    collection.sort();
    Ok(collection)
}

// ---------------------------------------------------------------------------
// Reading files

/// What a file held, before it joins a collection.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Parsed {
    /// The file's name, for the import dialog.
    pub file: String,
    pub letters: Vec<Letter>,
    /// A title the file suggests for a new collection.
    pub title: String,
}

/// Reads one file: the letters data inside an HTML page like the bundled one
/// (many letters), or one letter from any HTML page, text, Markdown or PDF.
pub(crate) fn read_file(path: &Path) -> Result<Parsed> {
    let size = std::fs::metadata(path)?.len();
    ensure!(size <= MAX_FILE, "파일이 너무 큽니다(64MB까지)");
    let bytes = std::fs::read(path)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let blocks = match extension.as_str() {
        "pdf" => {
            let index = crate::library::pdf::index(&bytes).context("PDF 글자 읽기")?;
            let text = index.pages.join("\n\n");
            ensure!(
                !text.trim().is_empty(),
                "PDF에서 글자를 찾지 못했습니다(스캔한 그림 PDF일 수 있습니다)"
            );
            from_pdf_text(&text)
        }
        "html" | "htm" => {
            let text = decode(&bytes);
            if let Some(letters) = data_script(&text)? {
                return Ok(Parsed {
                    file: name,
                    title: html_title(&text).unwrap_or(stem),
                    letters,
                });
            }
            from_html(&text)
        }
        "json" => {
            let letters = letters_json(&decode(&bytes))?;
            return Ok(Parsed {
                file: name,
                title: stem,
                letters,
            });
        }
        "md" | "markdown" => from_markdown(&decode(&bytes)),
        "txt" | "text" | "" => from_text(&decode(&bytes)),
        other => bail!("읽을 수 없는 형식입니다: .{other} (HTML · 텍스트 · PDF · Markdown)"),
    };
    one_letter(name, &stem, blocks)
}

fn one_letter(file: String, stem: &str, blocks: Vec<Block>) -> Result<Parsed> {
    ensure!(
        blocks.iter().any(|b| !b.original().trim().is_empty()),
        "파일에서 글을 찾지 못했습니다"
    );
    ensure!(blocks.len() <= MAX_BLOCKS, "글이 너무 깁니다");
    let first_heading = blocks.iter().find_map(|b| match b {
        Block::Heading { en, .. } if !en.trim().is_empty() => Some(en.trim().to_owned()),
        _ => None,
    });
    let text: String = blocks
        .iter()
        .take(40)
        .map(Block::original)
        .collect::<Vec<_>>()
        .join(" ");
    let year = year_in(stem).or_else(|| year_in(&text)).unwrap_or_else(|| {
        chrono::Utc::now()
            .format("%Y")
            .to_string()
            .parse()
            .unwrap_or(2000)
    });
    let title = first_heading
        .filter(|h| h.chars().count() <= 80)
        .unwrap_or_else(|| tidy_stem(stem));
    Ok(Parsed {
        file,
        title: title.clone(),
        letters: vec![Letter {
            id: String::new(),
            year,
            title,
            date: String::new(),
            src: String::new(),
            blocks,
        }],
    })
}

fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        // Older Korean text files are often in EUC-KR (CP949).
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    }
}

/// The letters data an HTML page like the bundled one keeps in
/// `<script id="data" type="application/json">`. Only read, never run.
fn data_script(html: &str) -> Result<Option<Vec<Letter>>> {
    let document = scraper::Html::parse_document(html);
    let selector = scraper::Selector::parse(r#"script#data[type="application/json"]"#)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let Some(script) = document.select(&selector).next() else {
        return Ok(None);
    };
    let json: String = script.text().collect();
    letters_json(&json).map(Some)
}

fn letters_json(json: &str) -> Result<Vec<Letter>> {
    let mut letters: Vec<Letter> =
        serde_json::from_str(json).context("서한 데이터 형식이 맞지 않습니다")?;
    ensure!(!letters.is_empty(), "서한이 없습니다");
    ensure!(letters.len() <= MAX_LETTERS, "서한이 너무 많습니다");
    for letter in &mut letters {
        ensure!(
            letter.blocks.len() <= MAX_BLOCKS,
            "서한 한 편이 너무 깁니다"
        );
        ensure!(
            (1800..=2200).contains(&letter.year),
            "연도가 맞지 않습니다: {}",
            letter.year
        );
        if letter.id.is_empty() {
            letter.id = letter.year.to_string();
        }
        for block in &mut letter.blocks {
            clean_block(block);
        }
    }
    Ok(letters)
}

fn html_title(html: &str) -> Option<String> {
    let document = scraper::Html::parse_document(html);
    let selector = scraper::Selector::parse("title").ok()?;
    let title: String = document.select(&selector).next()?.text().collect();
    let title = title
        .split(['·', '|'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    (!title.is_empty()).then_some(title)
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}

fn clean_block(block: &mut Block) {
    match block {
        Block::Para { en, ko } => {
            for s in en.iter_mut().chain(ko.iter_mut()) {
                *s = clean(s);
            }
        }
        Block::Heading { en, ko } => {
            *en = clean(en);
            *ko = clean(ko);
        }
        Block::Table { code, ko } => {
            *code = clean(code);
            for s in ko {
                *s = clean(s);
            }
        }
        Block::Rule => {}
    }
}

/// A file name made readable: separators to spaces.
fn tidy_stem(stem: &str) -> String {
    let words: Vec<&str> = stem
        .split(|c: char| c == '_' || c == '-' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        "서한".into()
    } else {
        words.join(" ")
    }
}

/// The first year between 1900 and 2100 standing on its own in `text`.
fn year_in(text: &str) -> Option<i32> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i + 4 <= chars.len() {
        let window = &chars[i..i + 4];
        let before = i.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i + 4).copied();
        if window.iter().all(char::is_ascii_digit)
            && !before.is_some_and(|c| c.is_ascii_digit())
            && !after.is_some_and(|c| c.is_ascii_digit())
        {
            let year: i32 = window.iter().collect::<String>().parse().ok()?;
            if (1900..=2100).contains(&year) {
                return Some(year);
            }
        }
        i += 1;
    }
    None
}

/// Splits a paragraph into sentences: after `.`, `?`, `!` or `。` and a
/// space, when what follows does not start in lower case. Numbers like
/// "3.5" and "U.S. companies" stay whole.
pub(crate) fn sentences(text: &str) -> Vec<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let end = matches!(c, '.' | '?' | '!' | '。')
            || (matches!(c, '"' | '”' | '’' | ')')
                && i > 0
                && matches!(chars[i - 1], '.' | '?' | '!'));
        if end && chars.get(i + 1) == Some(&' ') {
            let next = chars.get(i + 2).copied().unwrap_or(' ');
            let word_before: String = chars[start..i]
                .iter()
                .rev()
                .take_while(|c| !c.is_whitespace())
                .collect();
            // "U.S." or "Mr." keep going; so do single capitals like "A."
            let abbreviation = c == '.'
                && (word_before.contains('.')
                    || [
                        "Mr", "Mrs", "Ms", "Dr", "St", "Inc", "Co", "Corp", "vs", "No",
                    ]
                    .contains(&word_before.chars().rev().collect::<String>().as_str())
                    || word_before.chars().count() == 1
                        && word_before.chars().all(char::is_uppercase));
            if !next.is_lowercase() && !abbreviation {
                let sentence: String = chars[start..=i].iter().collect();
                out.push(sentence.trim().to_owned());
                start = i + 2;
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    let rest: String = chars[start.min(chars.len())..].iter().collect();
    if !rest.trim().is_empty() {
        out.push(rest.trim().to_owned());
    }
    out
}

fn para(text: &str) -> Option<Block> {
    let en = sentences(text);
    (!en.is_empty()).then_some(Block::Para { en, ko: vec![] })
}

/// Whether lines are laid out in columns (several runs of spaces), so they
/// keep their spacing as a fixed-width table.
fn tabular(lines: &[&str]) -> bool {
    lines.len() >= 2
        && lines
            .iter()
            .filter(|line| line.contains("   ") || line.contains('\t'))
            .count()
            * 2
            >= lines.len()
}

/// Plain text: blank lines part paragraphs; a short line on its own without
/// an ending stop is a heading; column-like lines stay a table.
pub(crate) fn from_text(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = vec![];
    for chunk in text.split("\n\n") {
        let lines: Vec<&str> = chunk.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        if lines.iter().all(|l| {
            let t = l.trim();
            t.len() >= 3 && t.chars().all(|c| matches!(c, '-' | '*' | '_' | '=' | ' '))
        }) {
            blocks.push(Block::Rule);
            continue;
        }
        if tabular(&lines) {
            blocks.push(Block::Table {
                code: lines.join("\n"),
                ko: vec![],
            });
            continue;
        }
        let joined = lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
        let heading = lines.len() == 1
            && joined.chars().count() <= 80
            && !joined.ends_with(['.', '?', '!', ':', ',', '。'])
            && !joined.ends_with("다");
        if heading {
            blocks.push(Block::Heading {
                en: joined,
                ko: String::new(),
            });
        } else if let Some(block) = para(&joined) {
            blocks.push(block);
        }
    }
    blocks
}

/// Text taken from a PDF comes a line at a time with few blank lines. A
/// line ends its paragraph when it stops well short of the usual width
/// after a sentence's end.
fn from_pdf_text(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let mut widths: Vec<usize> = lines
        .iter()
        .map(|l| l.trim().chars().count())
        .filter(|n| *n > 20)
        .collect();
    widths.sort_unstable();
    let usual = widths.get(widths.len() * 3 / 4).copied().unwrap_or(60);
    let mut paragraphs: Vec<String> = vec![];
    let mut current: Vec<String> = vec![];
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
            continue;
        }
        // A page number on its own is dropped.
        if trimmed.chars().all(|c| c.is_ascii_digit()) && trimmed.len() <= 4 {
            continue;
        }
        let ends = trimmed.ends_with(['.', '?', '!', ':', '。', '"', '”']);
        current.push(trimmed.to_owned());
        if ends && trimmed.chars().count() * 10 < usual * 8 {
            paragraphs.push(current.join(" "));
            current.clear();
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    from_text(&paragraphs.join("\n\n"))
}

/// Markdown: headings, paragraphs and list items, code blocks as tables,
/// rules. Links and emphasis keep their words.
pub(crate) fn from_markdown(text: &str) -> Vec<Block> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut blocks = vec![];
    let mut buffer = String::new();
    let mut code = false;
    let mut table_rows: Vec<String> = vec![];
    let mut row: Vec<String> = vec![];
    let mut in_table = false;
    for event in Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                buffer.clear();
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                let body = buffer.trim_end_matches('\n').to_owned();
                if !body.trim().is_empty() {
                    blocks.push(Block::Table {
                        code: body,
                        ko: vec![],
                    });
                }
                buffer.clear();
            }
            Event::Start(Tag::Table(_)) => {
                in_table = true;
                table_rows.clear();
            }
            Event::End(TagEnd::Table) => {
                in_table = false;
                if !table_rows.is_empty() {
                    blocks.push(Block::Table {
                        code: table_rows.join("\n"),
                        ko: vec![],
                    });
                }
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                table_rows.push(row.join("  |  "));
                row.clear();
            }
            Event::End(TagEnd::TableCell) => {
                row.push(buffer.trim().to_owned());
                buffer.clear();
            }
            Event::Start(Tag::Heading { .. } | Tag::Paragraph | Tag::Item) if !in_table => {
                flush_para(&mut buffer, &mut blocks);
            }
            Event::End(TagEnd::Heading(_)) => {
                let heading = buffer.split_whitespace().collect::<Vec<_>>().join(" ");
                if !heading.is_empty() {
                    blocks.push(Block::Heading {
                        en: heading,
                        ko: String::new(),
                    });
                }
                buffer.clear();
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) if !in_table => {
                flush_para(&mut buffer, &mut blocks);
            }
            Event::Rule => {
                flush_para(&mut buffer, &mut blocks);
                blocks.push(Block::Rule);
            }
            Event::Text(t) | Event::Code(t) => buffer.push_str(&t),
            Event::SoftBreak | Event::HardBreak => {
                buffer.push(if code { '\n' } else { ' ' });
            }
            _ => {}
        }
    }
    flush_para(&mut buffer, &mut blocks);
    blocks
}

fn flush_para(buffer: &mut String, blocks: &mut Vec<Block>) {
    if let Some(block) = para(buffer) {
        blocks.push(block);
    }
    buffer.clear();
}

/// Any other HTML page: its headings, paragraphs, list items and
/// preformatted text in order. Scripts and styles are left out.
fn from_html(html: &str) -> Vec<Block> {
    let document = scraper::Html::parse_document(html);
    let Ok(selector) = scraper::Selector::parse("h1, h2, h3, h4, p, li, pre, blockquote > p, hr")
    else {
        return vec![];
    };
    let mut blocks = vec![];
    for element in document.select(&selector) {
        let name = element.value().name();
        // A paragraph inside a list item is read with the item.
        if name == "p"
            && element
                .ancestors()
                .any(|a| a.value().as_element().is_some_and(|e| e.name() == "li"))
        {
            continue;
        }
        let text: String = element.text().collect();
        match name {
            "hr" => blocks.push(Block::Rule),
            "pre" => {
                if !text.trim().is_empty() {
                    blocks.push(Block::Table {
                        code: text.trim_end().to_owned(),
                        ko: vec![],
                    });
                }
            }
            "h1" | "h2" | "h3" | "h4" => {
                let heading = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !heading.is_empty() {
                    blocks.push(Block::Heading {
                        en: heading,
                        ko: String::new(),
                    });
                }
            }
            _ => {
                if let Some(block) = para(&text) {
                    blocks.push(block);
                }
            }
        }
    }
    if blocks.is_empty() {
        let body = scraper::Selector::parse("body").ok();
        let text: String = body
            .and_then(|s| document.select(&s).next().map(|b| b.text().collect()))
            .unwrap_or_default();
        return from_text(&text);
    }
    blocks
}

// ---------------------------------------------------------------------------
// Search

/// Where a search found its words.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hit {
    pub collection: String,
    pub letter: String,
    pub year: i32,
    pub block: usize,
    /// The words around the find, from the side that holds it.
    pub snippet: String,
    pub translation: bool,
}

/// Lower-cased text of every piece, made once per collection.
#[derive(Default)]
pub(crate) struct Index {
    pieces: Vec<(usize, usize, String, String)>,
}

impl Index {
    pub(crate) fn new(collection: &Collection) -> Self {
        let mut pieces = vec![];
        for (l, letter) in collection.letters.iter().enumerate() {
            for (b, block) in letter.blocks.iter().enumerate() {
                let original = block.original().to_lowercase();
                let translation = block.translation().to_lowercase();
                if !original.is_empty() || !translation.is_empty() {
                    pieces.push((l, b, original, translation));
                }
            }
        }
        Self { pieces }
    }

    /// Pieces holding every word of `query`, in reading order, at most
    /// `limit`; and how many there are in all.
    pub(crate) fn search(
        &self,
        collection: &Collection,
        query: &str,
        limit: usize,
    ) -> (Vec<Hit>, usize) {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return (vec![], 0);
        }
        let mut hits = vec![];
        let mut total = 0;
        for (l, b, original, translation) in &self.pieces {
            let in_original = words.iter().all(|w| original.contains(w.as_str()));
            let in_translation = words.iter().all(|w| translation.contains(w.as_str()));
            if !in_original && !in_translation {
                continue;
            }
            total += 1;
            if hits.len() >= limit {
                continue;
            }
            let letter = &collection.letters[*l];
            let block = &letter.blocks[*b];
            let text = if in_original {
                block.original()
            } else {
                block.translation()
            };
            hits.push(Hit {
                collection: collection.id.clone(),
                letter: letter.id.clone(),
                year: letter.year,
                block: *b,
                snippet: snippet(&text, &words[0]),
                translation: !in_original,
            });
        }
        (hits, total)
    }
}

/// About 120 characters of `text` around the first `word`.
pub(crate) fn snippet(text: &str, word: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let lower: Vec<char> = flat.to_lowercase().chars().collect();
    let target: Vec<char> = word.chars().collect();
    let at = (0..lower.len().saturating_sub(target.len().saturating_sub(1)))
        .find(|&i| lower.len() == chars.len() && lower[i..].starts_with(&target))
        .unwrap_or(0);
    let start = at.saturating_sub(40);
    let end = (start + 120).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    if start > 0 {
        out = format!("…{out}");
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

// ---------------------------------------------------------------------------
// Notes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NoteKind {
    /// What the reader felt about one paragraph.
    Memo,
    /// What the reader took from a whole letter.
    Reflection,
    /// A sentence marked while reading.
    Underline,
    Bookmark,
}

impl NoteKind {
    pub(crate) const ALL: [NoteKind; 4] = [
        NoteKind::Memo,
        NoteKind::Reflection,
        NoteKind::Underline,
        NoteKind::Bookmark,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Memo => "memo",
            Self::Reflection => "reflection",
            Self::Underline => "underline",
            Self::Bookmark => "bookmark",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    pub(crate) fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Memo, false) => "메모",
            (Self::Memo, true) => "Note",
            (Self::Reflection, false) => "소감",
            (Self::Reflection, true) => "Reflection",
            (Self::Underline, false) => "밑줄",
            (Self::Underline, true) => "Underline",
            (Self::Bookmark, false) => "책갈피",
            (Self::Bookmark, true) => "Bookmark",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Note {
    pub id: String,
    pub collection: String,
    pub letter: String,
    /// The piece the note sits on; a reflection has none.
    pub block: Option<usize>,
    /// The sentence an underline marks.
    pub sentence: Option<usize>,
    pub kind: NoteKind,
    pub body: String,
    /// The words the note was made on, kept for the notes list.
    pub quote: String,
    pub created: String,
    pub updated: String,
}

impl Note {
    pub(crate) fn new(
        kind: NoteKind,
        collection: &str,
        letter: &str,
        block: Option<usize>,
        sentence: Option<usize>,
    ) -> Self {
        let now = crate::domain::now();
        Self {
            id: crate::domain::id(),
            collection: collection.into(),
            letter: letter.into(),
            block,
            sentence,
            kind,
            body: String::new(),
            quote: String::new(),
            created: now.clone(),
            updated: now,
        }
    }
}

/// Where each collection was left and which letters are read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Progress {
    #[serde(default)]
    pub places: BTreeMap<String, Place>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Place {
    #[serde(default)]
    pub letter: String,
    #[serde(default)]
    pub block: usize,
    #[serde(default)]
    pub read: Vec<String>,
}

const PROGRESS_KEY: &str = "letters-progress";

// ---------------------------------------------------------------------------
// Storage

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS letter_collections(
           id TEXT PRIMARY KEY, title TEXT NOT NULL, author TEXT NOT NULL DEFAULT '',
           note TEXT NOT NULL DEFAULT '', source TEXT NOT NULL DEFAULT '',
           created TEXT NOT NULL, updated TEXT NOT NULL,
           deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0,1)));
         CREATE TABLE IF NOT EXISTS letter_items(
           collection TEXT NOT NULL REFERENCES letter_collections(id), id TEXT NOT NULL,
           year INTEGER NOT NULL, title TEXT NOT NULL DEFAULT '', date TEXT NOT NULL DEFAULT '',
           source TEXT NOT NULL DEFAULT '', blocks TEXT NOT NULL, created TEXT NOT NULL,
           PRIMARY KEY(collection,id));
         CREATE TABLE IF NOT EXISTS letter_notes(
           id TEXT PRIMARY KEY, collection TEXT NOT NULL, letter TEXT NOT NULL,
           block INTEGER, sentence INTEGER,
           kind TEXT NOT NULL CHECK(kind IN ('memo','reflection','underline','bookmark')),
           body TEXT NOT NULL DEFAULT '', quote TEXT NOT NULL DEFAULT '',
           created TEXT NOT NULL, updated TEXT NOT NULL,
           deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0,1)));
         CREATE INDEX IF NOT EXISTS letter_notes_place
           ON letter_notes(deleted,collection,letter);",
    )?;
    Ok(())
}

/// The collections imported so far, not deleted, letters in order.
pub(crate) fn imported(conn: &Connection) -> Result<Vec<Collection>> {
    let mut select = conn.prepare(
        "SELECT id,title,author,note,source FROM letter_collections
         WHERE deleted=0 ORDER BY created,id",
    )?;
    let mut collections: Vec<Collection> = select
        .query_map([], |r| {
            Ok(Collection {
                id: r.get(0)?,
                title: r.get(1)?,
                author: r.get(2)?,
                note: r.get(3)?,
                source: r.get(4)?,
                builtin: false,
                letters: vec![],
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut items = conn
        .prepare("SELECT id,year,title,date,source,blocks FROM letter_items WHERE collection=?")?;
    for collection in &mut collections {
        let rows = items.query_map([&collection.id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i32>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (id, year, title, date, src, blocks) = row?;
            collection.letters.push(Letter {
                id,
                year,
                title,
                date,
                src,
                blocks: serde_json::from_str(&blocks).context("서한 본문 읽기")?,
            });
        }
        collection.sort();
    }
    Ok(collections)
}

/// Where imported letters go: a new collection, or one already made.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    New { title: String, author: String },
    Existing(String),
}

/// Stores `letters` and returns the collection's id. A letter whose id or
/// whose year and title match one already there replaces it; notes on it
/// stay.
pub(crate) fn import(
    conn: &mut Connection,
    target: &Target,
    letters: Vec<Letter>,
) -> Result<String> {
    ensure!(!letters.is_empty(), "가져올 서한이 없습니다");
    let now = crate::domain::now();
    let tx = conn.transaction()?;
    let id = match target {
        Target::New { title, author } => {
            let title = title.trim();
            ensure!(!title.is_empty(), "묶음 이름을 입력하세요");
            let id = crate::domain::id();
            tx.execute(
                "INSERT INTO letter_collections(id,title,author,created,updated) VALUES(?,?,?,?,?)",
                params![id, title, author.trim(), now, now],
            )?;
            id
        }
        Target::Existing(id) => {
            let found: Option<i64> = tx
                .query_row(
                    "SELECT deleted FROM letter_collections WHERE id=?",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            ensure!(found == Some(0), "가져온 묶음을 찾지 못했습니다");
            tx.execute(
                "UPDATE letter_collections SET updated=? WHERE id=?",
                params![now, id],
            )?;
            id.clone()
        }
    };
    for mut letter in letters {
        if letter.id.is_empty() {
            letter.id = tx
                .query_row(
                    "SELECT id FROM letter_items WHERE collection=? AND year=? AND title=?",
                    params![id, letter.year, letter.title],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_else(crate::domain::id);
        }
        tx.execute(
            "INSERT INTO letter_items(collection,id,year,title,date,source,blocks,created)
             VALUES(?,?,?,?,?,?,?,?)
             ON CONFLICT(collection,id) DO UPDATE SET year=excluded.year,title=excluded.title,
               date=excluded.date,source=excluded.source,blocks=excluded.blocks",
            params![
                id,
                letter.id,
                letter.year,
                letter.title,
                letter.date,
                letter.src,
                serde_json::to_string(&letter.blocks)?,
                now
            ],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

/// Moves an imported collection to the bin, or back. Its notes stay.
pub(crate) fn set_collection_deleted(conn: &Connection, id: &str, deleted: bool) -> Result<()> {
    ensure!(id != BUILTIN, "내장 서한은 지울 수 없습니다");
    let changed = conn.execute(
        "UPDATE letter_collections SET deleted=?,updated=? WHERE id=?",
        params![deleted as i64, crate::domain::now(), id],
    )?;
    ensure!(changed == 1, "묶음을 찾지 못했습니다");
    Ok(())
}

pub(crate) fn notes(conn: &Connection) -> Result<Vec<Note>> {
    let mut select = conn.prepare(
        "SELECT id,collection,letter,block,sentence,kind,body,quote,created,updated
         FROM letter_notes WHERE deleted=0 ORDER BY updated DESC,id",
    )?;
    let rows = select.query_map([], |r| {
        Ok((
            Note {
                id: r.get(0)?,
                collection: r.get(1)?,
                letter: r.get(2)?,
                block: r.get::<_, Option<i64>>(3)?.map(|b| b as usize),
                sentence: r.get::<_, Option<i64>>(4)?.map(|s| s as usize),
                kind: NoteKind::Memo,
                body: r.get(6)?,
                quote: r.get(7)?,
                created: r.get(8)?,
                updated: r.get(9)?,
            },
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = vec![];
    for row in rows {
        let (mut note, kind) = row?;
        let Some(kind) = NoteKind::from_key(&kind) else {
            continue;
        };
        note.kind = kind;
        out.push(note);
    }
    Ok(out)
}

pub(crate) fn save_note(conn: &Connection, note: &Note) -> Result<()> {
    ensure!(note.body.chars().count() <= 100_000, "메모가 너무 깁니다");
    conn.execute(
        "INSERT INTO letter_notes(id,collection,letter,block,sentence,kind,body,quote,created,updated,deleted)
         VALUES(?,?,?,?,?,?,?,?,?,?,0)
         ON CONFLICT(id) DO UPDATE SET body=excluded.body,quote=excluded.quote,
           updated=excluded.updated,deleted=0",
        params![
            note.id,
            note.collection,
            note.letter,
            note.block.map(|b| b as i64),
            note.sentence.map(|s| s as i64),
            note.kind.key(),
            note.body,
            note.quote,
            note.created,
            note.updated
        ],
    )?;
    Ok(())
}

/// Moves a note to the bin, or back.
pub(crate) fn set_note_deleted(conn: &Connection, id: &str, deleted: bool) -> Result<()> {
    conn.execute(
        "UPDATE letter_notes SET deleted=?,updated=? WHERE id=?",
        params![deleted as i64, crate::domain::now(), id],
    )?;
    Ok(())
}

pub(crate) fn progress(conn: &Connection) -> Result<Progress> {
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?",
            [PROGRESS_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default())
}

pub(crate) fn save_progress(conn: &Connection, progress: &Progress) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?,?)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![PROGRESS_KEY, serde_json::to_string(progress)?],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_letters_read_as_48_years_with_translation() {
        let collection = builtin().unwrap();
        assert_eq!(collection.letters.len(), 48);
        assert_eq!(collection.years(), "1977–2024");
        assert_eq!(collection.letters[0].id, "1977");
        assert!(collection.translated());
        let first = &collection.letters[0];
        assert!(first
            .src
            .starts_with("https://www.berkshirehathaway.com/letters/"));
        assert!(matches!(&first.blocks[0], Block::Para { en, ko }
            if en[0] == "BERKSHIRE HATHAWAY INC." && ko[0].starts_with("버크셔")));
        let tables = collection
            .letters
            .iter()
            .flat_map(|l| &l.blocks)
            .filter(|b| matches!(b, Block::Table { .. }))
            .count();
        assert_eq!(tables, 273);
    }

    #[test]
    fn sentences_split_at_stops_but_not_inside_numbers_or_abbreviations() {
        assert_eq!(
            sentences(
                "We earned 3.5% in 1977. U.S. companies did well. Mr. Smith agreed!  Then what?"
            ),
            [
                "We earned 3.5% in 1977.",
                "U.S. companies did well.",
                "Mr. Smith agreed!",
                "Then what?"
            ]
        );
        assert_eq!(
            sentences("가치는 가격과 다르다. 기다린다."),
            ["가치는 가격과 다르다.", "기다린다."]
        );
        assert_eq!(sentences("   "), Vec::<String>::new());
    }

    #[test]
    fn text_parts_paragraphs_headings_tables_and_rules() {
        let blocks = from_text(
            "Annual Letter\n\nWe bought a business.\nIt was cheap.\n\n---\n\nYear   Gain\n1977   10%\n1978   12%\n",
        );
        assert_eq!(
            blocks,
            [
                Block::Heading {
                    en: "Annual Letter".into(),
                    ko: String::new()
                },
                Block::Para {
                    en: vec!["We bought a business.".into(), "It was cheap.".into()],
                    ko: vec![]
                },
                Block::Rule,
                Block::Table {
                    code: "Year   Gain\n1977   10%\n1978   12%".into(),
                    ko: vec![]
                },
            ]
        );
    }

    #[test]
    fn markdown_keeps_headings_items_code_and_tables() {
        let blocks = from_markdown(
            "# 2019 Memo\n\nPrices are **high**. Be careful.\n\n- one point\n- two\n\n```\nA   B\n1   2\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n***\n",
        );
        assert_eq!(
            blocks[0],
            Block::Heading {
                en: "2019 Memo".into(),
                ko: String::new()
            }
        );
        assert_eq!(
            blocks[1],
            Block::Para {
                en: vec!["Prices are high.".into(), "Be careful.".into()],
                ko: vec![]
            }
        );
        assert!(matches!(&blocks[2], Block::Para { en, .. } if en[0] == "one point"));
        assert!(matches!(&blocks[4], Block::Table { code, .. } if code == "A   B\n1   2"));
        assert!(matches!(&blocks[5], Block::Table { code, .. } if code == "a  |  b\n1  |  2"));
        assert_eq!(blocks.last(), Some(&Block::Rule));
    }

    #[test]
    fn pdf_lines_join_into_paragraphs_at_short_lines_after_a_stop() {
        let long = "x".repeat(70);
        let text = format!(
            "{long} first line runs on\nand ends here.\n{long} second paragraph line\nstill going and done.\n12\n"
        );
        let blocks = from_pdf_text(&text);
        assert_eq!(blocks.len(), 2, "{blocks:?}");
    }

    #[test]
    fn html_reads_the_data_script_without_running_it_or_the_page_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("letters.html");
        std::fs::write(
            &path,
            r#"<html><head><title>가상 서한 · 원문</title></head><body><p>ignored</p>
            <script id="data" type="application/json">[{"y":2001,"src":"https://example.com/2001","b":[{"t":"h","en":"Intro","ko":"머리말"},{"t":"p","en":["One.","Two."],"ko":["하나.","둘."]},{"t":"sep"},{"t":"tbl","code":"a  b","ko":["표"]}]}]</script>
            <script>alert(1)</script></body></html>"#,
        )
        .unwrap();
        let parsed = read_file(&path).unwrap();
        assert_eq!(parsed.title, "가상 서한");
        assert_eq!(parsed.letters.len(), 1);
        assert_eq!(parsed.letters[0].id, "2001");
        assert_eq!(parsed.letters[0].blocks.len(), 4);
        assert!(parsed.letters[0].translated());
    }

    #[test]
    fn a_plain_page_or_text_file_becomes_one_letter_with_a_guessed_year() {
        let dir = tempfile::tempdir().unwrap();
        let page = dir.path().join("memo_2016-fund.html");
        std::fs::write(
            &page,
            "<html><body><script>var x=1;</script><h1>On Risk</h1><p>Risk means more things can happen. Few know it.</p><ul><li>Point</li></ul></body></html>",
        )
        .unwrap();
        let parsed = read_file(&page).unwrap();
        let letter = &parsed.letters[0];
        assert_eq!((letter.year, letter.title.as_str()), (2016, "On Risk"));
        assert_eq!(letter.blocks.len(), 3);
        assert!(!letter.translated());
        let text = dir.path().join("note.txt");
        std::fs::write(&text, "1998년 주주에게\n\n가치를 산다.").unwrap();
        assert_eq!(read_file(&text).unwrap().letters[0].year, 1998);
        let other = dir.path().join("x.docx");
        std::fs::write(&other, "x").unwrap();
        assert!(read_file(&other).is_err());
    }

    #[test]
    fn search_needs_every_word_on_one_side_and_counts_all() {
        let collection = builtin().unwrap();
        let index = Index::new(&collection);
        let (hits, total) = index.search(&collection, "See's Candies", 3);
        assert_eq!(hits.len(), 3);
        assert!(total > 3);
        assert!(hits[0].snippet.to_lowercase().contains("see's"));
        let (korean, _) = index.search(&collection, "내재 가치", 1);
        assert!(korean[0].translation);
        assert_eq!(index.search(&collection, "   ", 5).1, 0);
    }

    #[test]
    fn a_full_backup_brings_back_imported_letters_notes_and_the_reading_place() {
        let root = tempfile::tempdir().unwrap();
        let backups = tempfile::tempdir().unwrap();
        let mut db = crate::database::Database::open(root.path()).unwrap();
        let letter = Letter {
            id: String::new(),
            year: 2011,
            title: "가상 서한".into(),
            date: String::new(),
            src: String::new(),
            blocks: from_text("가상 회사는 길게 본다."),
        };
        let target = Target::New {
            title: "가상 묶음".into(),
            author: String::new(),
        };
        let id = import(&mut db.conn, &target, vec![letter]).unwrap();
        let letter_id = imported(&db.conn).unwrap()[0].letters[0].id.clone();
        let mut note = Note::new(NoteKind::Reflection, &id, &letter_id, None, None);
        note.body = "백업 전 소감".into();
        save_note(&db.conn, &note).unwrap();
        let mut progress = Progress::default();
        progress.places.insert(
            id.clone(),
            Place {
                letter: letter_id.clone(),
                block: 0,
                read: vec![letter_id.clone()],
            },
        );
        save_progress(&db.conn, &progress).unwrap();
        let snapshot = crate::backup::create(&db, backups.path(), 2).unwrap();
        set_collection_deleted(&db.conn, &id, true).unwrap();
        set_note_deleted(&db.conn, &note.id, true).unwrap();
        save_progress(&db.conn, &Progress::default()).unwrap();
        crate::backup::restore(&mut db, &snapshot.path, backups.path()).unwrap();
        assert_eq!(imported(&db.conn).unwrap()[0].title, "가상 묶음");
        assert_eq!(notes(&db.conn).unwrap()[0].body, "백업 전 소감");
        assert_eq!(progress_of(&db), progress);
    }

    fn progress_of(db: &crate::database::Database) -> Progress {
        super::progress(&db.conn).unwrap()
    }

    #[test]
    fn imports_notes_and_progress_round_trip_and_survive_reimport() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .unwrap();
        migrate(&conn).unwrap();
        let letter = |title: &str, text: &str| Letter {
            id: String::new(),
            year: 2010,
            title: title.into(),
            date: String::new(),
            src: String::new(),
            blocks: from_text(text),
        };
        let id = import(
            &mut conn,
            &Target::New {
                title: "가상 메모".into(),
                author: "가상 저자".into(),
            },
            vec![letter("첫 메모", "가격을 본다.")],
        )
        .unwrap();
        let shelf = imported(&conn).unwrap();
        assert_eq!(shelf[0].title, "가상 메모");
        let letter_id = shelf[0].letters[0].id.clone();
        let mut note = Note::new(NoteKind::Memo, &id, &letter_id, Some(0), None);
        note.body = "다시 읽을 것".into();
        save_note(&conn, &note).unwrap();
        // The same letter again replaces its text and keeps its id and notes.
        import(
            &mut conn,
            &Target::Existing(id.clone()),
            vec![letter("첫 메모", "가격과 가치를 본다.")],
        )
        .unwrap();
        let shelf = imported(&conn).unwrap();
        assert_eq!(shelf[0].letters.len(), 1);
        assert_eq!(shelf[0].letters[0].id, letter_id);
        assert_eq!(notes(&conn).unwrap()[0].body, "다시 읽을 것");
        set_note_deleted(&conn, &note.id, true).unwrap();
        assert!(notes(&conn).unwrap().is_empty());
        set_note_deleted(&conn, &note.id, false).unwrap();
        assert_eq!(notes(&conn).unwrap().len(), 1);
        set_collection_deleted(&conn, &id, true).unwrap();
        assert!(imported(&conn).unwrap().is_empty());
        assert!(set_collection_deleted(&conn, BUILTIN, true).is_err());
        let mut progress = Progress::default();
        progress.places.insert(
            BUILTIN.into(),
            Place {
                letter: "1987".into(),
                block: 12,
                read: vec!["1977".into()],
            },
        );
        save_progress(&conn, &progress).unwrap();
        assert_eq!(self::progress(&conn).unwrap(), progress);
    }
}

//! Public Telegram channels and Naver blogs the user follows.
//!
//! Subscriptions live in the preferences (and so in every backup); fetched posts are a
//! disposable cache under `cache/feeds-v1`. Pages are read as plain text only: no script,
//! image or embedded content from a channel is ever executed or loaded.
use crate::feeds_topics::Topic;
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use eframe::egui;
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

/// Posts are fetched again after this long while the page is open.
const REFRESH: Duration = Duration::from_secs(30 * 60);
/// A failed source waits this long before the next automatic attempt.
const RETRY: Duration = Duration::from_secs(5 * 60);
/// Posts kept per source; older ones drop out of the cache.
const KEEP: usize = 200;
const LIMIT: usize = 4 * 1024 * 1024;
const TIMEOUT: u32 = 20;
/// Longest headline taken from a message's first line.
const HEADLINE: usize = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Platform {
    #[default]
    Telegram,
    Naver,
}

impl Platform {
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Telegram, false) => "텔레그램 채널",
            (Self::Telegram, true) => "Telegram channel",
            (Self::Naver, false) => "네이버 블로그",
            (Self::Naver, true) => "Naver blog",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Naver => "naver",
        }
    }
}

/// One followed channel or blog.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub platform: Platform,
    /// Normalized channel username or blog ID.
    pub handle: String,
    /// Name shown by the channel or blog when it was last fetched.
    pub title: String,
    pub added: Option<DateTime<Utc>>,
    /// Newest post the user has seen; later posts count as new.
    pub seen: Option<DateTime<Utc>>,
    /// Topic the source is filed under; `None` until it is first judged.
    #[serde(
        default,
        deserialize_with = "crate::feeds_topics::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub topic: Option<Topic>,
    /// The user chose the topic, by hand or in an imported list: judging leaves it alone.
    #[serde(skip_serializing_if = "is_false")]
    pub chosen: bool,
    /// Rules that judged the topic (`feeds_topics::RULES`); 0 means never judged.
    #[serde(skip_serializing_if = "is_zero")]
    pub judged: u32,
    /// The user keeps the source among the favourites.
    #[serde(skip_serializing_if = "is_false")]
    pub pinned: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl Source {
    pub fn key(&self) -> String {
        format!("{}-{}", self.platform.key(), self.handle)
    }

    pub fn name(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.handle
        } else {
            self.title.trim()
        }
    }

    /// Public address of the channel or blog.
    pub fn home(&self) -> String {
        match self.platform {
            Platform::Telegram => format!("https://t.me/s/{}", self.handle),
            Platform::Naver => format!("https://blog.naver.com/{}", self.handle),
        }
    }

    /// Display form of the handle, such as `@channel` or `blog.naver.com/id`.
    pub fn address(&self) -> String {
        match self.platform {
            Platform::Telegram => format!("@{}", self.handle),
            Platform::Naver => format!("blog.naver.com/{}", self.handle),
        }
    }

    pub fn unread(&self, feed: Option<&Feed>) -> usize {
        let Some(seen) = self.seen else {
            return 0;
        };
        // Posts are kept newest first, so counting stops at the first one already seen.
        feed.map_or(0, |feed| {
            feed.posts
                .iter()
                .take_while(|post| post.time.is_some_and(|time| time > seen))
                .count()
        })
    }
}

/// Subscriptions and view choices, stored with the other preferences.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub sources: Vec<Source>,
    /// 0 all, 1 Telegram channels, 2 Naver blogs.
    pub filter: usize,
    /// Key of the source shown alone, if any.
    pub selected: Option<String>,
    /// Channels the user unfollowed: a Telegram import does not add them again.
    pub dismissed: Vec<String>,
    /// Topic shown alone, if any.
    #[serde(
        default,
        deserialize_with = "crate::feeds_topics::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub topic: Option<Topic>,
    /// Version of the bundled blog list an earlier release followed. No list is bundled any
    /// more; the field stays so older settings read and write back unchanged.
    #[serde(skip_serializing_if = "is_zero")]
    pub starter: u32,
    /// The post list shows only posts that are new on this visit.
    #[serde(skip_serializing_if = "is_false")]
    pub fresh_only: bool,
    /// Posts kept to read later, newest kept first. Each holds its own copy, so it stays
    /// after it drops out of the cache or its source is unfollowed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saved: Vec<Saved>,
    /// Posts opened in the reader, by source key; the last [`KEEP`] of each source.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub read: BTreeMap<String, Vec<String>>,
    /// The post list shows titles alone.
    #[serde(skip_serializing_if = "is_false")]
    pub titles_only: bool,
    /// Order of the source list: 0 as added, 1 most new posts first, 2 by name.
    #[serde(skip_serializing_if = "is_zero")]
    pub order: u32,
}

/// A post kept to read later, with the source it came from.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub source: Source,
    pub post: Post,
    pub at: Option<DateTime<Utc>>,
}

/// Posts kept to read later at most; the oldest make room.
pub const SAVED: usize = 300;
/// Longest full text, in bytes, stored with a kept post.
const BODY: usize = 24 * 1024;

impl Preferences {
    pub fn is_read(&self, key: &str, id: &str) -> bool {
        self.read
            .get(key)
            .is_some_and(|read| read.iter().any(|known| known == id))
    }

    /// Records an opened post. Returns true when it was not read before.
    pub fn mark_read(&mut self, key: &str, id: &str) -> bool {
        if self.is_read(key, id) {
            return false;
        }
        let read = self.read.entry(key.to_owned()).or_default();
        read.push(id.to_owned());
        if read.len() > KEEP {
            read.remove(0);
        }
        true
    }

    pub fn kept(&self, key: &str, id: &str) -> Option<&Saved> {
        self.saved
            .iter()
            .find(|saved| saved.post.id == id && saved.source.key() == key)
    }

    /// Stores a full text read after its post was kept. Returns true when it was added.
    pub fn keep_body(&mut self, key: &str, post: &Post) -> bool {
        let Some(body) = post.body.as_ref().filter(|body| body.len() <= BODY) else {
            return false;
        };
        let kept = self.saved.iter_mut().find(|saved| {
            saved.post.body.is_none() && saved.post.id == post.id && saved.source.key() == key
        });
        match kept {
            Some(saved) => {
                saved.post.body = Some(body.clone());
                true
            }
            None => false,
        }
    }

    /// Keeps a post to read later, or lets go of one already kept. Returns true when kept.
    pub fn toggle_saved(&mut self, source: &Source, post: &Post) -> bool {
        let key = source.key();
        let before = self.saved.len();
        self.saved
            .retain(|saved| saved.post.id != post.id || saved.source.key() != key);
        if self.saved.len() != before {
            return false;
        }
        let mut post = post.clone();
        // The settings are written whole each time, so a very long text is read again instead.
        if post.body.as_ref().is_some_and(|body| body.len() > BODY) {
            post.body = None;
        }
        self.saved.insert(
            0,
            Saved {
                source: source.clone(),
                post,
                at: Some(Utc::now()),
            },
        );
        self.saved.truncate(SAVED);
        true
    }
}

/// The card a channel shows for a shared link.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preview {
    pub site: String,
    pub title: String,
    pub description: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Post {
    /// Message number or blog post number.
    pub id: String,
    pub url: String,
    pub time: Option<DateTime<Utc>>,
    /// Blog post title. Channel messages have none.
    pub title: String,
    /// Message text, or the blog's excerpt.
    pub text: String,
    pub preview: Option<Preview>,
    /// Photos and videos attached to the post (never downloaded).
    pub media: usize,
    pub views: String,
    pub forwarded: String,
    pub category: String,
    pub tags: Vec<String>,
    /// Full blog text, read on request.
    pub body: Option<String>,
}

impl Post {
    /// One line naming the post: its title, else its first line of text.
    fn first_line(&self) -> &str {
        self.text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("")
    }

    pub fn headline(&self) -> String {
        let line = [
            self.title.as_str(),
            self.first_line(),
            self.preview
                .as_ref()
                .map_or("", |preview| preview.title.as_str()),
        ]
        .into_iter()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
        let mut out: String = line.chars().take(HEADLINE).collect();
        if line.chars().count() > HEADLINE {
            out.push('…');
        }
        out
    }

    /// The text without the line already shown whole as the headline.
    pub fn rest(&self) -> &str {
        let text = self.text.trim();
        if !self.title.trim().is_empty() || self.first_line().chars().count() > HEADLINE {
            return text;
        }
        text.split_once('\n').map_or("", |(_, rest)| rest).trim()
    }

    /// The rest of the text on one line, for the list excerpt.
    pub fn excerpt(&self) -> String {
        self.rest().split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Whether every word of a search is in the post or its source's name: the headline,
    /// text, full text once read, board, tags and link card. Latin letters match in either
    /// case. Nothing is copied, so thousands of posts can be searched on every keystroke.
    pub fn matches(&self, source: &str, words: &[String]) -> bool {
        let preview = self.preview.as_ref();
        let fields = [
            source,
            self.title.as_str(),
            self.text.as_str(),
            self.body.as_deref().unwrap_or(""),
            self.category.as_str(),
            preview.map_or("", |preview| preview.title.as_str()),
            preview.map_or("", |preview| preview.description.as_str()),
        ];
        words.iter().all(|word| {
            fields.iter().any(|field| holds(field, word))
                || self.tags.iter().any(|tag| holds(tag, word))
        })
    }

    /// The post as Markdown, for saving into the research library or a record.
    pub fn markdown(&self, source: &Source) -> String {
        let mut out = format!("# {}\n\n", self.headline());
        out.push_str(&format!("- 채널: {}\n", source.name()));
        if let Some(time) = self.time {
            out.push_str(&format!(
                "- 게시일: {}\n",
                time.with_timezone(&chrono::Local).format("%Y-%m-%d")
            ));
        }
        out.push_str(&format!("- 원문 링크: {}\n\n", self.url));
        let body = self.body.as_deref().unwrap_or(&self.text).trim();
        if !body.is_empty() {
            out.push_str(&hard_breaks(body));
            out.push_str("\n\n");
        }
        if let Some(preview) = &self.preview {
            out.push_str(&format!(
                "> [{}]({})\n",
                if preview.title.is_empty() {
                    &preview.url
                } else {
                    &preview.title
                },
                preview.url
            ));
            if !preview.description.is_empty() {
                out.push_str(&format!(">\n> {}\n", preview.description));
            }
        }
        if !self.tags.is_empty() {
            out.push_str(&format!("\n태그: {}\n", self.tags.join(", ")));
        }
        out.trim_end().to_owned() + "\n"
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Feed {
    pub title: String,
    pub description: String,
    /// Newest first.
    pub posts: Vec<Post>,
    pub fetched: Option<DateTime<Utc>>,
}

/// The words of a search box; posts must hold all of them.
pub fn search_words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_owned).collect()
}

/// Whether `text` holds `word`, with Latin letters in either case.
fn holds(text: &str, word: &str) -> bool {
    let (text, word) = (text.as_bytes(), word.as_bytes());
    word.is_empty()
        || text
            .windows(word.len())
            .any(|window| window.eq_ignore_ascii_case(word))
}

/// A source without new posts for this long is listed as quiet.
pub const QUIET_DAYS: i64 = 180;

/// Why a source may need looking after, in the order the list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trouble {
    /// The address held no public channel or blog.
    Missing,
    /// The channel or blog answered with no posts.
    Empty,
    /// The newest post is older than [`QUIET_DAYS`].
    Quiet,
    /// The last download failed; often passing, so it is only retried.
    Network,
}

impl Trouble {
    pub const ALL: [Self; 4] = [Self::Missing, Self::Empty, Self::Quiet, Self::Network];

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Missing, false) => "주소에 글이 없음",
            (Self::Missing, true) => "Not found",
            (Self::Empty, false) => "올라온 글이 없음",
            (Self::Empty, true) => "No posts",
            (Self::Quiet, false) => "6개월 넘게 새 글 없음",
            (Self::Quiet, true) => "Quiet for 6 months",
            (Self::Network, false) => "연결 실패",
            (Self::Network, true) => "Could not connect",
        }
    }
}

/// What, if anything, is wrong with a source: its last download, or the posts it gave.
pub fn trouble(feed: Option<&Feed>, error: Option<Failure>, now: DateTime<Utc>) -> Option<Trouble> {
    match error {
        Some(Failure::Missing) => return Some(Trouble::Missing),
        Some(Failure::Network) => return Some(Trouble::Network),
        None => {}
    }
    // Not downloaded yet: nothing is known.
    let feed = feed.filter(|feed| feed.fetched.is_some())?;
    let newest = feed.posts.iter().filter_map(|post| post.time).max();
    match newest {
        None if feed.posts.is_empty() => Some(Trouble::Empty),
        Some(time) if now - time > chrono::Duration::days(QUIET_DAYS) => Some(Trouble::Quiet),
        _ => None,
    }
}

/// The subscriptions as a list the add form reads back: `분류,주소,이름` lines, the topic only
/// where the user chose it, so a reimport files them the same way. Starts with a byte order
/// mark so spreadsheet programs read the Korean names.
pub fn export_list(sources: &[Source]) -> String {
    let mut out = String::from(
        "\u{feff}# Investment Atlas 구독 목록 · 분류,주소,이름 · 구독 추가의 파일 불러오기로 다시 읽습니다\n",
    );
    for source in sources {
        let address = match source.platform {
            Platform::Telegram => format!("https://t.me/{}", source.handle),
            Platform::Naver => format!("https://blog.naver.com/{}", source.handle),
        };
        // The name is only a note: nothing in it may read as a separator or another address.
        let name: String = source
            .name()
            .chars()
            .map(|c| match c {
                ',' | '\t' | '\r' | '\n' | ';' | '|' => ' ',
                '"' | '\'' | '<' | '>' | '`' | '(' | ')' | '[' | ']' | '{' | '}' => ' ',
                // Full-width look-alikes keep `@name` or `site.com/x` from reading as addresses.
                '@' => '＠',
                '/' => '／',
                '.' => '．',
                c => c,
            })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let line = match source.topic.filter(|_| source.chosen) {
            Some(topic) => format!("{},{address},{name}", topic.label(false)),
            None => format!("{address},{name}"),
        };
        out.push_str(line.trim_end_matches(','));
        out.push('\n');
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The page could not be downloaded.
    Network,
    /// The page held no public channel or blog.
    Missing,
}

impl Failure {
    pub fn message(self, platform: Platform, en: bool) -> &'static str {
        match (self, platform, en) {
            (Self::Network, _, false) => {
                "연결하지 못했습니다. 인터넷 연결을 확인한 뒤 다시 시도하세요."
            }
            (Self::Network, _, true) => "Could not connect. Check the connection and try again.",
            (Self::Missing, Platform::Telegram, false) => {
                "공개 채널을 찾지 못했습니다. 채널 주소가 맞는지, 웹 미리보기가 공개된 채널인지 확인하세요."
            }
            (Self::Missing, Platform::Telegram, true) => {
                "No public channel found. Check the address and that the channel has a public web preview."
            }
            (Self::Missing, Platform::Naver, false) => {
                "블로그를 찾지 못했습니다. 블로그 주소나 아이디, RSS 공개 여부를 확인하세요."
            }
            (Self::Missing, Platform::Naver, true) => {
                "No blog found. Check the address or ID and that its RSS feed is public."
            }
        }
    }
}

/// Keeps the post's line breaks in Markdown, where a single break would join the lines.
fn hard_breaks(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        out.push_str(line);
        if let Some(next) = lines.get(index + 1) {
            if !line.is_empty() && !next.is_empty() {
                out.push_str("  ");
            }
            out.push('\n');
        }
    }
    out
}

/// Blogs the user asked to follow, one `분류,주소,이름` line each; a line without a topic is
/// judged as usual. A `# 판 N` line starts the blogs added in version N of the list (lines before
/// the first one are version 1); other lines starting with `#` are notes.
/// Reads a channel or blog address in any common form and returns its handle.
pub fn normalize(platform: Platform, input: &str) -> Option<String> {
    let mut text = input.trim().trim_end_matches('/');
    for scheme in ["https://", "http://"] {
        if text.len() >= scheme.len() && text[..scheme.len()].eq_ignore_ascii_case(scheme) {
            text = &text[scheme.len()..];
        }
    }
    text = text.strip_prefix("www.").unwrap_or(text);
    let lower = text.to_ascii_lowercase();
    let handle = match platform {
        Platform::Telegram => {
            let path = ["t.me/", "telegram.me/", "telegram.dog/"]
                .iter()
                .find_map(|host| lower.strip_prefix(host))
                .unwrap_or(lower.as_str());
            let path = path.strip_prefix("s/").unwrap_or(path);
            let handle = path
                .trim_start_matches('@')
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("");
            let valid = (4..=32).contains(&handle.len())
                && handle.starts_with(|c: char| c.is_ascii_alphabetic())
                && handle
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                && handle != "joinchat";
            valid.then(|| handle.to_owned())?
        }
        Platform::Naver => {
            let handle = if let Some(rest) = lower.strip_prefix("rss.blog.naver.com/") {
                rest.split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(".xml")
            } else if let Some(rest) = ["m.blog.naver.com/", "blog.naver.com/"]
                .iter()
                .find_map(|host| lower.strip_prefix(host))
            {
                let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
                query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("blogid="))
                    .unwrap_or_else(|| path.split(['/', '#']).next().unwrap_or(""))
            } else if lower.contains(['/', '.', '?']) {
                return None;
            } else {
                lower.as_str()
            };
            let valid = (2..=40).contains(&handle.len())
                && handle
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
                && !handle.ends_with(".naver");
            valid.then(|| handle.to_owned())?
        }
    };
    Some(handle)
}

/// Every channel or blog address in pasted text or a file, in order and without repeats.
/// Links and @names count anywhere on a line; a bare ID counts only when it is alone on
/// its line, and then as an ID of `fallback`.
pub fn extract(text: &str, fallback: Platform) -> Vec<(Platform, String)> {
    extract_listed(text, fallback)
        .into_iter()
        .map(|(platform, handle, _)| (platform, handle))
        .collect()
}

/// Like [`extract`], and reads the topic of `분류,주소,이름` lines: a first field (before a
/// comma or tab) that names a topic files that line's address under it, and the address after
/// it may then be a bare ID. A line without a first field, or with one that names no known
/// topic, leaves its address to automatic judging.
pub fn extract_listed(text: &str, fallback: Platform) -> Vec<(Platform, String, Option<Topic>)> {
    let mut found: Vec<(Platform, String, Option<Topic>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}');
        let mut fields = line.split([',', '\t']);
        let first = fields.next().unwrap_or("");
        let topic = Topic::parse(first.trim().trim_matches(['"', '\'']));
        let mut items = Vec::new();
        if topic.is_some() {
            if let Some(address) = fields
                .next()
                .map(|field| field.trim().trim_matches(['"', '\'']))
            {
                let lower = address.to_ascii_lowercase();
                let platform = if address.starts_with('@') || lower.contains("t.me/") {
                    Platform::Telegram
                } else if lower.contains("blog.naver.com") {
                    Platform::Naver
                } else {
                    fallback
                };
                items.extend(normalize(platform, address).map(|handle| (platform, handle)));
            }
        }
        if items.is_empty() {
            items = line_addresses(line, fallback);
        }
        for (platform, handle) in items {
            match found
                .iter_mut()
                .find(|(known, name, _)| *known == platform && *name == handle)
            {
                Some(entry) => entry.2 = entry.2.or(topic),
                None => found.push((platform, handle, topic)),
            }
        }
    }
    found
}

/// The addresses on one line.
fn line_addresses(line: &str, fallback: Platform) -> Vec<(Platform, String)> {
    let mut found: Vec<(Platform, String)> = Vec::new();
    let tokens: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || "\"'<>,;()[]{}|`".contains(c))
        .filter(|token| !token.is_empty())
        .collect();
    let alone = tokens.len() == 1;
    for token in tokens {
        let token = token.trim_end_matches(['.', ':', '!']);
        let lower = token.to_ascii_lowercase();
        let platform = if ["t.me/", "telegram.me/", "telegram.dog/"]
            .iter()
            .any(|host| lower.contains(host))
            || token.starts_with('@')
        {
            Platform::Telegram
        } else if lower.contains("blog.naver.com") {
            Platform::Naver
        } else if alone {
            fallback
        } else {
            continue;
        };
        // `href=https://…` and similar: read from the link itself.
        let start = lower
            .find("https://")
            .or_else(|| lower.find("http://"))
            .unwrap_or(0);
        if let Some(handle) = normalize(platform, &token[start..]) {
            let item = (platform, handle);
            if !found.contains(&item) {
                found.push(item);
            }
        }
    }
    found
}

fn selector(text: &str) -> Selector {
    Selector::parse(text).expect("static selector")
}

/// Visible text of an element: `<br>` and block ends become line breaks.
/// Walks the tree without recursion, since pages come from outside.
fn text_of(element: ElementRef<'_>) -> String {
    use ego_tree::iter::Edge;
    let mut out = String::new();
    let mut skip = None;
    for edge in element.traverse() {
        match edge {
            Edge::Open(node) if skip.is_none() => match node.value() {
                scraper::Node::Text(text) => out.push_str(text),
                scraper::Node::Element(tag) => match tag.name() {
                    "br" => out.push('\n'),
                    "script" | "style" | "noscript" | "template" | "svg" => skip = Some(node.id()),
                    _ => {}
                },
                _ => {}
            },
            Edge::Open(_) => {}
            Edge::Close(node) => {
                if skip == Some(node.id()) {
                    skip = None;
                } else if skip.is_none() {
                    if let scraper::Node::Element(tag) = node.value() {
                        if matches!(
                            tag.name(),
                            "p" | "div" | "li" | "blockquote" | "tr" | "h1" | "h2" | "h3" | "h4"
                        ) {
                            out.push('\n');
                        }
                    }
                }
            }
        }
    }
    tidy(&out)
}

/// Decodes the entities some feeds leave in titles; text that is not valid markup stays as is.
fn unescape(text: String) -> String {
    match quick_xml::escape::unescape(&text) {
        Ok(decoded) => decoded.into_owned(),
        Err(_) => text,
    }
}

/// Drops invisible characters and runs of blank lines.
pub(crate) fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in text.replace(['\u{a0}', '\u{3000}'], " ").lines() {
        let line = line.replace(['\u{200b}', '\u{feff}'], "");
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(line);
    }
    out.trim().to_owned()
}

fn first_text(element: ElementRef<'_>, css: &str) -> String {
    element
        .select(&selector(css))
        .next()
        .map(text_of)
        .unwrap_or_default()
}

fn https(url: &str) -> String {
    if url.starts_with("https://") && !url.contains(char::is_whitespace) {
        url.to_owned()
    } else {
        String::new()
    }
}

/// Parses the public web preview of a Telegram channel (`t.me/s/<name>`).
pub fn parse_telegram(html: &str) -> Result<Feed> {
    let page = Html::parse_document(html);
    let root = page.root_element();
    let title = first_text(root, ".tgme_channel_info_header_title");
    let description = first_text(root, ".tgme_channel_info_description");
    let text = selector(".tgme_widget_message_bubble > .tgme_widget_message_text");
    let poll = selector(".tgme_widget_message_poll_question");
    let document = selector(".tgme_widget_message_document_title");
    let media = selector(
        ".tgme_widget_message_photo_wrap, .tgme_widget_message_video_player, .tgme_widget_message_roundvideo_player",
    );
    let date = selector(".tgme_widget_message_date time");
    let preview = selector("a.tgme_widget_message_link_preview");
    let mut posts = Vec::new();
    for message in page.select(&selector(".tgme_widget_message[data-post]")) {
        let reference = message.value().attr("data-post").unwrap_or_default();
        let Some((channel, id)) = reference.split_once('/') else {
            continue;
        };
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let mut body = message
            .select(&text)
            .next()
            .map(text_of)
            .unwrap_or_default();
        if body.is_empty() {
            body = [&poll, &document]
                .into_iter()
                .find_map(|css| message.select(css).next().map(text_of))
                .unwrap_or_default();
        }
        let preview = message.select(&preview).next().map(|card| Preview {
            site: first_text(card, ".link_preview_site_name"),
            title: first_text(card, ".link_preview_title"),
            description: first_text(card, ".link_preview_description"),
            url: https(card.value().attr("href").unwrap_or_default()),
        });
        let media = message.select(&media).count();
        if body.is_empty() && preview.is_none() && media == 0 {
            continue;
        }
        posts.push(Post {
            id: id.to_owned(),
            url: format!("https://t.me/{channel}/{id}"),
            time: message
                .select(&date)
                .next()
                .and_then(|time| time.value().attr("datetime"))
                .and_then(|time| DateTime::parse_from_rfc3339(time).ok())
                .map(|time| time.with_timezone(&Utc)),
            text: body,
            preview,
            media,
            views: first_text(message, ".tgme_widget_message_views"),
            forwarded: first_text(message, ".tgme_widget_message_forwarded_from_name"),
            ..Post::default()
        });
    }
    posts.reverse();
    ensure!(
        !title.is_empty() || !posts.is_empty(),
        "no public channel preview"
    );
    Ok(Feed {
        title,
        description,
        posts,
        fetched: None,
    })
}

/// Text of an HTML excerpt, on one line.
fn plain(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    let text = text_of(fragment.root_element());
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses a Naver blog RSS feed (`rss.blog.naver.com/<id>.xml`).
pub fn parse_naver(xml: &str) -> Result<Feed> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(xml);
    let mut feed = Feed::default();
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut item: Option<(Post, String)> = None;
    loop {
        match reader.read_event()? {
            Event::Start(tag) => {
                let name = String::from_utf8_lossy(tag.local_name().as_ref()).into_owned();
                if name == "item" {
                    item = Some((Post::default(), String::new()));
                }
                stack.push(name);
                text.clear();
            }
            Event::End(_) => {
                let name = stack.pop().unwrap_or_default();
                let value = std::mem::take(&mut text).trim().to_owned();
                match (stack.last().map(String::as_str), name.as_str()) {
                    (Some("channel"), "title") => feed.title = unescape(value),
                    (Some("channel"), "description") => feed.description = value,
                    (Some("item"), field) => {
                        if let Some((post, guid)) = &mut item {
                            match field {
                                "title" => post.title = unescape(value),
                                "link" => post.url = https(&value),
                                "guid" => *guid = value,
                                "description" => {
                                    post.media = value.matches("<img").count();
                                    let excerpt = plain(&value);
                                    post.text = excerpt.trim_end_matches(['.', '…']).to_owned();
                                }
                                "pubDate" => {
                                    post.time = DateTime::parse_from_rfc2822(&value)
                                        .ok()
                                        .map(|time| time.with_timezone(&Utc));
                                }
                                "category" => post.category = value,
                                "tag" => {
                                    post.tags = value
                                        .split(',')
                                        .map(str::trim)
                                        .filter(|tag| !tag.is_empty())
                                        .map(str::to_owned)
                                        .collect();
                                }
                                _ => {}
                            }
                        }
                    }
                    (_, "item") => {
                        if let Some((mut post, guid)) = item.take() {
                            let address = if guid.starts_with("https://") {
                                guid
                            } else {
                                post.url.clone()
                            };
                            let path = address.split(['?', '#']).next().unwrap_or("");
                            post.id = path
                                .rsplit('/')
                                .next()
                                .filter(|id| {
                                    !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())
                                })
                                .unwrap_or_default()
                                .to_owned();
                            if !post.id.is_empty() {
                                post.url = https(path);
                            }
                            if !post.title.is_empty() && !post.url.is_empty() {
                                feed.posts.push(post);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(part) => text.push_str(&part.decode()?),
            Event::CData(part) => text.push_str(&part.decode()?),
            Event::GeneralRef(entity) => {
                if let Some(character) = entity.resolve_char_ref()? {
                    text.push(character);
                } else if let Some(value) =
                    quick_xml::escape::resolve_predefined_entity(&entity.decode()?)
                {
                    text.push_str(value);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    ensure!(
        !feed.title.is_empty() || !feed.posts.is_empty(),
        "no blog in the feed"
    );
    feed.posts.sort_by_key(|post| std::cmp::Reverse(post.time));
    Ok(feed)
}

/// Reads the text of a Naver blog post from its mobile page.
pub fn parse_naver_body(html: &str) -> Result<String> {
    let page = Html::parse_document(html);
    let paragraphs: Vec<String> = page
        .select(&selector(".se-main-container .se-text-paragraph"))
        .map(text_of)
        .collect();
    let text = if paragraphs.iter().any(|line| !line.is_empty()) {
        // Empty paragraphs are the editor's spacing between blocks.
        tidy(&paragraphs.join("\n"))
    } else {
        page.select(&selector(
            ".se-main-container, #postViewArea, .post_ct, .se_component_wrap",
        ))
        .next()
        .map(text_of)
        .unwrap_or_default()
    };
    ensure!(!text.is_empty(), "no post text");
    Ok(text.chars().take(200_000).collect())
}

fn fetch(platform: Platform, handle: &str) -> std::result::Result<Feed, Failure> {
    let url = match platform {
        Platform::Telegram => format!("https://t.me/s/{handle}"),
        Platform::Naver => format!("https://rss.blog.naver.com/{handle}.xml"),
    };
    let bytes = crate::public_data::download(&url, LIMIT, TIMEOUT).map_err(|_| Failure::Network)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut feed = match platform {
        Platform::Telegram => parse_telegram(&text),
        Platform::Naver => parse_naver(&text),
    }
    .map_err(|_| Failure::Missing)?;
    feed.fetched = Some(Utc::now());
    Ok(feed)
}

fn fetch_body(handle: &str, id: &str) -> std::result::Result<String, Failure> {
    let valid = normalize(Platform::Naver, handle).as_deref() == Some(handle)
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_digit());
    if !valid {
        return Err(Failure::Missing);
    }
    let url = format!("https://m.blog.naver.com/{handle}/{id}");
    let bytes = crate::public_data::download(&url, LIMIT, TIMEOUT).map_err(|_| Failure::Network)?;
    parse_naver_body(&String::from_utf8_lossy(&bytes)).map_err(|_| Failure::Missing)
}

/// Joins a fresh fetch with the cached posts so history older than one page stays readable.
pub fn merge(previous: Option<&Feed>, mut fresh: Feed) -> Feed {
    if let Some(old) = previous {
        for post in &mut fresh.posts {
            if post.body.is_none() {
                post.body = old
                    .posts
                    .iter()
                    .find(|kept| kept.id == post.id)
                    .and_then(|kept| kept.body.clone());
            }
        }
        let known: HashSet<String> = fresh.posts.iter().map(|post| post.id.clone()).collect();
        fresh.posts.extend(
            old.posts
                .iter()
                .filter(|post| !known.contains(&post.id))
                .cloned(),
        );
    }
    let number = |post: &Post| post.id.parse::<u64>().unwrap_or(0);
    fresh
        .posts
        .sort_by(|a, b| b.time.cmp(&a.time).then_with(|| number(b).cmp(&number(a))));
    fresh.posts.truncate(KEEP);
    fresh
}

fn load(path: &Path) -> Option<Feed> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn save(path: &Path, feed: &Feed) -> Result<()> {
    let folder = path.parent().context("cache folder")?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), feed)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

enum Message {
    /// Cached posts read at start, with a topic for each source that waited for judging.
    Loaded(Vec<(String, Option<Feed>, Option<Topic>)>),
    Fetched(String, std::result::Result<Feed, Failure>, Option<Topic>),
    Added(Source, std::result::Result<Feed, Failure>),
    /// One source of a bulk add was checked.
    Checked(Source, std::result::Result<Feed, Failure>),
    Body(String, String, std::result::Result<String, Failure>),
}

/// Sources downloaded at the same time.
const WORKERS: usize = 4;
/// Cached feeds read before the window hears of them.
const BATCH: usize = 32;
/// The sources are looked over at most this often; Check now and new sources go at once.
const SCAN: Duration = Duration::from_secs(1);

/// Progress of adding several sources at once.
#[derive(Debug, Default)]
pub(crate) struct Bulk {
    pub total: usize,
    pub done: usize,
    /// Names of the sources that were added.
    pub added: Vec<String>,
    /// Addresses that could not be added, with the reason.
    pub failed: Vec<(Source, Failure)>,
    /// Addresses already followed, left as they were.
    pub known: usize,
    /// Followed addresses whose topic the list changed.
    pub retopic: usize,
}

impl Bulk {
    pub fn finished(&self) -> bool {
        self.done >= self.total
    }
}

/// The topic automatic judging gives a source, or `None` when the user chose it.
fn judged(source: &Source, feed: &Feed) -> Option<Topic> {
    if source.chosen {
        return None;
    }
    let name = if feed.title.trim().is_empty() {
        source.name()
    } else {
        feed.title.trim()
    };
    Some(crate::feeds_topics::judge(name, feed, source.topic))
}

/// Files a judged topic unless the user chose one. Returns true when it changed.
fn file(source: &mut Source, topic: Option<Topic>) -> bool {
    let Some(topic) = topic.filter(|_| !source.chosen) else {
        return false;
    };
    let changed = source.topic != Some(topic) || source.judged != crate::feeds_topics::RULES;
    source.topic = Some(topic);
    source.judged = crate::feeds_topics::RULES;
    changed
}

/// Runs jobs on a few threads; each finished job sends its message and wakes the window.
fn spread<J: Send + 'static>(
    jobs: Vec<J>,
    tx: &mpsc::Sender<Message>,
    ctx: &egui::Context,
    work: impl Fn(J) -> Message + Send + Sync + 'static,
) {
    let threads = jobs.len().min(WORKERS);
    let queue = Arc::new(Mutex::new(VecDeque::from(jobs)));
    let work = Arc::new(work);
    for _ in 0..threads {
        let (queue, work, tx, ctx) = (queue.clone(), work.clone(), tx.clone(), ctx.clone());
        std::thread::spawn(move || loop {
            let next = queue.lock().ok().and_then(|mut queue| queue.pop_front());
            let Some(job) = next else {
                return;
            };
            if tx.send(work(job)).is_err() {
                return;
            }
            ctx.request_repaint();
        });
    }
}

/// Downloads a source and joins it with the posts already kept.
fn renew(
    fetch: Fetcher,
    source: &Source,
    previous: Option<&Feed>,
    path: &Path,
) -> std::result::Result<Feed, Failure> {
    fetch(source.platform, &source.handle).map(|fresh| {
        let feed = merge(previous, fresh);
        if let Err(error) = save(path, &feed) {
            tracing::warn!("Feed cache: {error:#}");
        }
        feed
    })
}

/// Fetched posts and background work for the subscriptions page.
pub(crate) struct Feeds {
    folder: PathBuf,
    /// Shared with the download threads, so a refresh never copies the posts.
    pub feeds: HashMap<String, Arc<Feed>>,
    read: HashSet<String>,
    /// Sources whose cached posts are still being read; they wait before any download.
    caching: HashSet<String>,
    pub loading: HashSet<String>,
    pub errors: HashMap<String, Failure>,
    attempts: HashMap<String, Instant>,
    force: bool,
    /// When the sources were last looked over, and how many there were.
    scanned: Option<(Instant, usize)>,
    /// Goes up whenever posts or topics change, so the page can keep its sorted list.
    pub generation: u64,
    /// A source being checked before it is added.
    pub adding: Option<Source>,
    pub add_error: Option<(Platform, Failure)>,
    /// Several sources being checked and added one after another.
    pub bulk: Option<Bulk>,
    /// Blog posts whose full text is being read: (source key, post id).
    pub reading: HashSet<(String, String)>,
    pub body_errors: HashMap<(String, String), Failure>,
    /// Full texts of kept posts that are no longer in their source's cache.
    pub bodies: HashMap<(String, String), String>,
    /// When each source was last marked read on this visit; earlier posts show as new.
    pub marks: HashMap<String, Option<DateTime<Utc>>>,
    /// Sources sent for download since `loading` was last empty, for the progress count.
    pub round: usize,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
    /// Downloads one source; tests swap in a stand-in that never touches the network.
    pub(crate) fetcher: Fetcher,
}

pub(crate) type Fetcher = fn(Platform, &str) -> std::result::Result<Feed, Failure>;

impl Feeds {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            folder: root.join("cache/feeds-v1"),
            feeds: HashMap::new(),
            read: HashSet::new(),
            caching: HashSet::new(),
            loading: HashSet::new(),
            errors: HashMap::new(),
            attempts: HashMap::new(),
            force: false,
            scanned: None,
            generation: 0,
            adding: None,
            add_error: None,
            bulk: None,
            reading: HashSet::new(),
            body_errors: HashMap::new(),
            bodies: HashMap::new(),
            marks: HashMap::new(),
            round: 0,
            tx,
            rx,
            fetcher: fetch,
        }
    }

    fn path(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.json"))
    }

    /// Something the page lists changed: posts, sources or topics.
    pub fn touch(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Applies finished work. Returns true when the subscriptions changed.
    pub fn poll(&mut self, sources: &mut Vec<Source>) -> bool {
        let mut changed = false;
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Loaded(batch) => {
                    for (key, feed, topic) in batch {
                        self.caching.remove(&key);
                        if let Some(source) = sources.iter_mut().find(|s| s.key() == key) {
                            changed |= file(source, topic);
                        }
                        if let Some(feed) = feed {
                            self.feeds.entry(key).or_insert_with(|| Arc::new(feed));
                        }
                    }
                    self.touch();
                }
                Message::Fetched(key, result, topic) => {
                    self.loading.remove(&key);
                    match result {
                        Ok(feed) => {
                            self.errors.remove(&key);
                            if let Some(source) = sources.iter_mut().find(|s| s.key() == key) {
                                if !feed.title.is_empty() && source.title != feed.title {
                                    source.title.clone_from(&feed.title);
                                    changed = true;
                                }
                                changed |= file(source, topic);
                            }
                            self.feeds.insert(key, Arc::new(feed));
                            self.touch();
                        }
                        Err(failure) => {
                            self.errors.insert(key, failure);
                        }
                    }
                }
                Message::Added(source, result) => {
                    if self.adding.as_ref().map(Source::key) == Some(source.key()) {
                        self.adding = None;
                    }
                    match result {
                        Ok(feed) => changed |= self.accept(sources, source, feed),
                        Err(failure) => self.add_error = Some((source.platform, failure)),
                    }
                }
                Message::Checked(source, result) => {
                    let Some(bulk) = self.bulk.as_mut() else {
                        continue;
                    };
                    bulk.done += 1;
                    match result {
                        Ok(feed) => {
                            let name = if feed.title.is_empty() {
                                source.handle.clone()
                            } else {
                                feed.title.clone()
                            };
                            bulk.added.push(name);
                            changed |= self.accept(sources, source, feed);
                        }
                        Err(failure) => bulk.failed.push((source, failure)),
                    }
                }
                Message::Body(key, id, result) => {
                    let task = (key.clone(), id.clone());
                    self.reading.remove(&task);
                    match result {
                        Ok(body) => {
                            self.body_errors.remove(&task);
                            let cached = self
                                .feeds
                                .get(&key)
                                .is_some_and(|feed| feed.posts.iter().any(|p| p.id == id));
                            if !cached {
                                self.bodies.insert(task, body);
                            } else if let Some(shared) = self.feeds.get_mut(&key) {
                                let feed = Arc::make_mut(shared);
                                if let Some(post) = feed.posts.iter_mut().find(|p| p.id == id) {
                                    post.body = Some(body);
                                }
                                let feed = Arc::clone(shared);
                                let path = self.path(&key);
                                std::thread::spawn(move || {
                                    if let Err(error) = save(&path, &feed) {
                                        tracing::warn!("Feed cache: {error:#}");
                                    }
                                });
                            }
                        }
                        Err(failure) => {
                            self.body_errors.insert(task, failure);
                        }
                    }
                }
            }
        }
        changed
    }

    /// Adds a checked source with its first posts and its topic. Returns true when the list grew.
    fn accept(&mut self, sources: &mut Vec<Source>, mut source: Source, feed: Feed) -> bool {
        let key = source.key();
        source.title.clone_from(&feed.title);
        source.seen = feed.posts.iter().filter_map(|post| post.time).max();
        source.added = Some(Utc::now());
        let topic = judged(&source, &feed);
        file(&mut source, topic);
        self.read.insert(key.clone());
        self.errors.remove(&key);
        self.attempts.insert(key.clone(), Instant::now());
        self.marks.insert(key.clone(), source.seen);
        self.feeds.insert(key, Arc::new(feed));
        self.touch();
        if sources.iter().any(|known| known.key() == source.key()) {
            return false;
        }
        sources.push(source);
        true
    }

    /// Checks several new sources, a few at a time, and adds each that answers.
    /// `known` counts the addresses left out because they are already followed, and
    /// `retopic` those of them whose topic the list changed.
    pub fn add_many(
        &mut self,
        ctx: &egui::Context,
        fresh: Vec<Source>,
        known: usize,
        retopic: usize,
    ) {
        self.add_error = None;
        self.bulk = Some(Bulk {
            total: fresh.len(),
            known,
            retopic,
            ..Bulk::default()
        });
        let jobs: Vec<(Source, PathBuf)> = fresh
            .into_iter()
            .map(|source| {
                let path = self.path(&source.key());
                (source, path)
            })
            .collect();
        let fetch = self.fetcher;
        spread(jobs, &self.tx, ctx, move |(source, path)| {
            let result = if crate::ui_audit::worker_active() {
                Err(Failure::Network)
            } else {
                renew(fetch, &source, load(&path).as_ref(), &path)
            };
            Message::Checked(source, result)
        });
    }

    /// Adds channels found in the linked Telegram account. They are already known to exist,
    /// so posts are fetched by the usual checks; nothing before now counts as new.
    pub fn import(&mut self, sources: &mut Vec<Source>, found: Vec<Source>) -> usize {
        let mut added = 0;
        for mut source in found {
            let key = source.key();
            if sources.iter().any(|known| known.key() == key) {
                continue;
            }
            source.added = Some(Utc::now());
            source.seen = source.added;
            self.marks.insert(key, source.seen);
            sources.push(source);
            added += 1;
        }
        if added > 0 {
            self.touch();
        }
        added
    }

    /// Fetch every source on the next frame the page is shown.
    pub fn refresh(&mut self) {
        self.force = true;
    }

    /// Reads cached posts and fetches sources whose posts are old. Called every frame
    /// while the app runs, so the sidebar counts stay current on any page; the sources
    /// themselves are looked over at most once a second.
    pub fn ensure(&mut self, ctx: &egui::Context, sources: &[Source]) {
        if sources.is_empty() {
            return;
        }
        // Wake an idle window in time for the next check.
        ctx.request_repaint_after(RETRY);
        let recent = self
            .scanned
            .is_some_and(|(time, count)| count == sources.len() && time.elapsed() < SCAN);
        if recent && !self.force {
            return;
        }
        self.scanned = Some((Instant::now(), sources.len()));
        // Cached posts are read off the window's thread, a batch at a time.
        let mut unread = Vec::new();
        for source in sources {
            let key = source.key();
            if self.feeds.contains_key(&key) || !self.read.insert(key.clone()) {
                continue;
            }
            let wanted = (!source.chosen
                && (source.topic.is_none() || source.judged != crate::feeds_topics::RULES))
                .then(|| source.clone());
            self.caching.insert(key.clone());
            unread.push((self.path(&key), key, wanted));
        }
        if !unread.is_empty() {
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut jobs = unread.into_iter().peekable();
                while jobs.peek().is_some() {
                    let batch: Vec<_> = jobs
                        .by_ref()
                        .take(BATCH)
                        .map(|(path, key, wanted)| {
                            let feed = load(&path);
                            let topic = wanted
                                .zip(feed.as_ref())
                                .and_then(|(source, feed)| judged(&source, feed));
                            (key, feed, topic)
                        })
                        .collect();
                    if tx.send(Message::Loaded(batch)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        if crate::ui_audit::worker_active() {
            self.force = false;
            return;
        }
        let force = std::mem::take(&mut self.force);
        let now = Utc::now();
        let due: Vec<&Source> = sources
            .iter()
            .filter(|source| {
                let key = source.key();
                if self.loading.contains(&key) || self.caching.contains(&key) {
                    return false;
                }
                if force {
                    return true;
                }
                let fresh = self
                    .feeds
                    .get(&key)
                    .and_then(|feed| feed.fetched)
                    .and_then(|time| (now - time).to_std().ok())
                    .is_some_and(|age| age < REFRESH);
                let wait = if self.errors.contains_key(&key) {
                    RETRY
                } else {
                    REFRESH
                };
                let waiting = self
                    .attempts
                    .get(&key)
                    .is_some_and(|time| time.elapsed() < wait);
                !fresh && !waiting
            })
            .collect();
        if due.is_empty() {
            return;
        }
        if self.loading.is_empty() {
            self.round = 0;
        }
        self.round += due.len();
        let mut jobs = Vec::new();
        for source in due {
            let key = source.key();
            self.loading.insert(key.clone());
            self.attempts.insert(key.clone(), Instant::now());
            jobs.push((
                source.clone(),
                self.feeds.get(&key).cloned(),
                self.path(&key),
            ));
        }
        let fetch = self.fetcher;
        spread(jobs, &self.tx, ctx, move |(source, previous, path)| {
            let result = renew(fetch, &source, previous.as_deref(), &path);
            let topic = result.as_ref().ok().and_then(|feed| judged(&source, feed));
            Message::Fetched(source.key(), result, topic)
        });
    }

    /// Checks a new address in the background and adds it once its posts load. The source
    /// may already carry a topic chosen in a list.
    pub fn add(&mut self, ctx: &egui::Context, source: Source) {
        self.add_error = None;
        self.adding = Some(source.clone());
        let path = self.path(&source.key());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let fetch = self.fetcher;
        std::thread::spawn(move || {
            let result = renew(fetch, &source, load(&path).as_ref(), &path);
            let _ = tx.send(Message::Added(source, result));
            ctx.request_repaint();
        });
    }

    /// Reads the full text of a blog post in the background.
    pub fn read_body(&mut self, ctx: &egui::Context, source: &Source, id: &str) {
        let task = (source.key(), id.to_owned());
        if source.platform != Platform::Naver
            || crate::ui_audit::worker_active()
            || !self.reading.insert(task.clone())
        {
            return;
        }
        self.body_errors.remove(&task);
        let handle = source.handle.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = fetch_body(&handle, &task.1);
            let _ = tx.send(Message::Body(task.0, task.1, result));
            ctx.request_repaint();
        });
    }

    /// Forgets the cached posts of a removed source.
    pub fn forget(&mut self, key: &str) {
        self.feeds.remove(key);
        self.errors.remove(key);
        self.marks.remove(key);
        self.read.remove(key);
        self.touch();
        let _ = fs::remove_file(self.path(key));
    }

    /// Judges a source again from its cached posts, once the user hands it back to
    /// automatic judging. Returns true when its topic changed.
    pub fn rejudge(&mut self, source: &mut Source) -> bool {
        source.chosen = false;
        let topic = self
            .feeds
            .get(&source.key())
            .and_then(|feed| judged(source, feed));
        let changed = match topic {
            Some(topic) => file(source, Some(topic)),
            None => {
                // No posts yet: the next download judges it.
                source.judged = 0;
                false
            }
        };
        self.touch();
        changed
    }

    /// Starts a new visit: posts after the current marks show as new until the next visit.
    pub fn enter(&mut self) {
        self.marks.clear();
    }

    /// Fixed sources and posts for the UI audit, which never touches the network.
    #[cfg(feature = "ui-audit")]
    pub fn install(&mut self, feeds: Vec<(Source, Feed)>) {
        for (source, feed) in feeds {
            let key = source.key();
            self.read.insert(key.clone());
            self.feeds.insert(key, Arc::new(feed));
        }
        self.touch();
    }
}

/// Synthetic channels and blogs for tests and the UI audit.
#[cfg(any(test, feature = "ui-audit"))]
pub(crate) fn sample(now: DateTime<Utc>) -> Vec<(Source, Feed)> {
    let hours = |h: i64| Some(now - chrono::Duration::minutes(h * 60 + 7));
    let channel = Source {
        platform: Platform::Telegram,
        handle: "sample_macro".into(),
        title: "검토용 매크로 브리핑".into(),
        added: hours(400),
        seen: hours(5),
        topic: Some(Topic::Macro),
        judged: crate::feeds_topics::RULES,
        ..Source::default()
    };
    let channel_feed = Feed {
        title: channel.title.clone(),
        description: "검토용 합성 채널입니다.".into(),
        fetched: Some(now),
        posts: vec![
            Post {
                id: "1204".into(),
                url: "https://t.me/sample_macro/1204".into(),
                time: hours(1),
                text: "미국 10년물 금리 4.1% 하회\n고용 지표 둔화로 장기 금리가 이틀째 내렸습니다. 성장주 밸류에이션 부담이 줄어드는 구간인지 이번 주 물가 지표로 확인합니다.".into(),
                views: "12.4K".into(),
                media: 1,
                ..Post::default()
            },
            Post {
                id: "1203".into(),
                url: "https://t.me/sample_macro/1203".into(),
                time: hours(3),
                text: "반도체 수출 잠정치\n12월 1~10일 반도체 수출이 전년 대비 18% 늘었습니다. 메모리 가격 반등이 이어지는지 다음 발표를 기다립니다.".into(),
                views: "9.8K".into(),
                preview: Some(Preview {
                    site: "검토용 통계".into(),
                    title: "수출입 동향 잠정치".into(),
                    description: "품목별 수출 증감률과 국가별 동향을 정리했습니다.".into(),
                    url: "https://example.com/trade".into(),
                }),
                ..Post::default()
            },
            Post {
                id: "1199".into(),
                url: "https://t.me/sample_macro/1199".into(),
                time: hours(30),
                text: "주간 일정: FOMC 의사록, 국내 소비자물가, 중국 산업생산".into(),
                views: "7.1K".into(),
                ..Post::default()
            },
        ],
    };
    let blog = Source {
        platform: Platform::Naver,
        handle: "sample_value".into(),
        title: "검토용 가치투자 노트".into(),
        added: hours(300),
        seen: hours(20),
        topic: Some(Topic::Value),
        chosen: true,
        ..Source::default()
    };
    let blog_feed = Feed {
        title: blog.title.clone(),
        description: "검토용 합성 블로그입니다.".into(),
        fetched: Some(now),
        posts: vec![
            Post {
                id: "224500000002".into(),
                url: "https://blog.naver.com/sample_value/224500000002".into(),
                time: hours(8),
                title: "배당 성장주 점검: 현금흐름과 배당성향".into(),
                text: "최근 3년 동안 잉여현금흐름이 꾸준히 늘어난 기업을 골라 배당성향과 함께 비교했습니다. 이익이 줄어도 배당을 늘린 기업은 따로 표시했습니다. 가온소재는 다음 분기 현금흐름을 다시 봅니다".into(),
                category: "기업 분석".into(),
                tags: vec!["배당".into(), "현금흐름".into()],
                media: 2,
                ..Post::default()
            },
            Post {
                id: "224500000001".into(),
                url: "https://blog.naver.com/sample_value/224500000001".into(),
                time: hours(50),
                title: "12월 포트폴리오 리밸런싱 메모".into(),
                text: "목표 비중을 넘은 업종을 줄이고 현금 비중을 15%로 맞췄습니다".into(),
                category: "포트폴리오".into(),
                body: Some("목표 비중을 넘은 업종을 줄이고 현금 비중을 15%로 맞췄습니다.\n\n다음 점검일은 1월 둘째 주입니다.".into()),
                ..Post::default()
            },
        ],
    };
    vec![(channel, channel_feed), (blog, blog_feed)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const TELEGRAM: &str = r#"<html><body>
<div class="tgme_channel_info"><div class="tgme_channel_info_header_title"><span dir="auto">Sample &amp; Macro</span></div>
<div class="tgme_channel_info_description">Daily notes<br/>and charts</div></div>
<div class="tgme_widget_message_wrap"><div class="tgme_widget_message js-widget_message" data-post="sample/41">
<div class="tgme_widget_message_bubble">
<div class="tgme_widget_message_reply"><div class="tgme_widget_message_text">quoted reply</div></div>
<a class="tgme_widget_message_photo_wrap" href="https://t.me/sample/41"></a>
<div class="tgme_widget_message_text js-message_text"><b>Rates fall</b><br/>Yields eased&nbsp;today.<br/><br/><a href="https://t.me/sample/40">see 40</a></div>
<a class="tgme_widget_message_link_preview" href="https://example.com/a"><div class="link_preview_site_name">Example</div><div class="link_preview_title">Article</div><div class="link_preview_description">About rates</div></a>
<div class="tgme_widget_message_footer"><span class="tgme_widget_message_views">1.2K</span>
<a class="tgme_widget_message_date" href="https://t.me/sample/41"><time datetime="2026-12-01T09:30:00+00:00">09:30</time></a></div>
</div></div></div>
<div class="tgme_widget_message_wrap"><div class="tgme_widget_message" data-post="sample/42">
<div class="tgme_widget_message_bubble"><div class="tgme_widget_message_text">Second<script>alert(1)</script></div>
<a class="tgme_widget_message_date"><time datetime="2026-12-02T09:30:00+00:00">09:30</time></a></div></div></div>
<div class="tgme_widget_message" data-post="sample/43"><div class="tgme_widget_message_bubble"><div class="tgme_widget_message_service">Channel photo updated</div></div></div>
</body></html>"#;

    const NAVER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel>
<title><![CDATA[샘플 블로그]]></title><link>https://blog.naver.com/sample</link>
<description><![CDATA[투자 메모]]></description>
<image><title>ignored</title></image>
<item><author>sample</author><category><![CDATA[기업 분석]]></category>
<title><![CDATA[배당 &amp; 현금흐름]]></title>
<link><![CDATA[https://blog.naver.com/sample/224000000002?fromRss=true&trackingCode=rss]]></link>
<guid>https://blog.naver.com/sample/224000000002</guid>
<description><![CDATA[<p>첫 문단 <b>강조</b></p><img src="https://example.com/a.png"> 둘째.......]]></description>
<pubDate>Wed, 09 Dec 2026 08:02:22 +0900</pubDate><tag><![CDATA[배당,현금흐름, ]]></tag></item>
<item><title>Older &lt;post&gt; &#8211; one</title><link>https://blog.naver.com/sample/224000000001</link>
<description>plain</description><pubDate>Mon, 07 Dec 2026 10:00:00 +0900</pubDate></item>
</channel></rss>"#;

    #[test]
    fn addresses_normalize_to_handles() {
        let telegram = |text| normalize(Platform::Telegram, text);
        for input in [
            "@Sample_Macro",
            "sample_macro",
            "https://t.me/sample_macro",
            "t.me/s/sample_macro/",
            "https://t.me/sample_macro/1204",
            "http://telegram.me/sample_macro?x=1",
        ] {
            assert_eq!(telegram(input).as_deref(), Some("sample_macro"), "{input}");
        }
        for input in [
            "",
            "abc",
            "t.me/joinchat/XYZ",
            "t.me/+AbCdEf",
            "1channel",
            "a b c d",
        ] {
            assert_eq!(telegram(input), None, "{input}");
        }
        let naver = |text| normalize(Platform::Naver, text);
        for input in [
            "sample-id",
            "https://blog.naver.com/sample-id",
            "m.blog.naver.com/sample-id/224000000001",
            "https://blog.naver.com/PostList.naver?blogId=sample-id&from=x",
            "https://rss.blog.naver.com/sample-id.xml",
            "Sample-ID",
        ] {
            assert_eq!(naver(input).as_deref(), Some("sample-id"), "{input}");
        }
        for input in [
            "",
            "x",
            "https://example.com/blog",
            "blog.naver.com/",
            "a/b",
        ] {
            assert_eq!(naver(input), None, "{input}");
        }
    }

    #[test]
    fn telegram_preview_parses_messages_newest_first_without_markup() -> Result<()> {
        let feed = parse_telegram(TELEGRAM)?;
        assert_eq!(feed.title, "Sample & Macro");
        assert_eq!(feed.description, "Daily notes\nand charts");
        assert_eq!(feed.posts.len(), 2, "service messages are skipped");
        let second = &feed.posts[0];
        assert_eq!(second.id, "42");
        assert_eq!(second.text, "Second", "scripts are not text");
        let first = &feed.posts[1];
        assert_eq!(first.url, "https://t.me/sample/41");
        assert_eq!(first.text, "Rates fall\nYields eased today.\n\nsee 40");
        assert_eq!(first.headline(), "Rates fall");
        assert_eq!(first.excerpt(), "Yields eased today. see 40");
        let long = Post {
            text: format!("{}\nnext", "긴 첫 줄 ".repeat(30)),
            ..Post::default()
        };
        assert!(long.headline().ends_with('…'));
        assert!(
            long.rest().starts_with("긴 첫 줄"),
            "a cut headline keeps its line in the body"
        );
        assert_eq!(first.views, "1.2K");
        assert_eq!(first.media, 1);
        assert_eq!(
            first.time.map(|time| time.to_rfc3339()),
            Some("2026-12-01T09:30:00+00:00".into())
        );
        let preview = first.preview.as_ref().expect("preview");
        assert_eq!(
            (
                preview.site.as_str(),
                preview.title.as_str(),
                preview.url.as_str()
            ),
            ("Example", "Article", "https://example.com/a")
        );
        assert!(parse_telegram("<html><body>Redirect</body></html>").is_err());
        assert!(parse_telegram("").is_err());
        Ok(())
    }

    #[test]
    fn naver_rss_parses_posts_with_clean_links() -> Result<()> {
        let feed = parse_naver(NAVER)?;
        assert_eq!(feed.title, "샘플 블로그");
        assert_eq!(feed.description, "투자 메모");
        assert_eq!(feed.posts.len(), 2);
        let post = &feed.posts[0];
        assert_eq!(post.id, "224000000002");
        assert_eq!(post.url, "https://blog.naver.com/sample/224000000002");
        assert_eq!(post.title, "배당 & 현금흐름");
        assert_eq!(post.text, "첫 문단 강조 둘째");
        assert_eq!(post.media, 1);
        assert_eq!(post.category, "기업 분석");
        assert_eq!(post.tags, vec!["배당", "현금흐름"]);
        assert_eq!(
            post.time.map(|time| time.to_rfc3339()),
            Some("2026-12-08T23:02:22+00:00".into())
        );
        let older = &feed.posts[1];
        assert_eq!(older.title, "Older <post> – one");
        assert_eq!(older.id, "224000000001");
        assert!(parse_naver("<rss><channel><title/></channel></rss>").is_err());
        assert!(parse_naver("not xml <<").is_err());
        Ok(())
    }

    #[test]
    fn naver_body_reads_editor_paragraphs() -> Result<()> {
        let html = r#"<div class="se-main-container">
<div class="se-component se-text"><p class="se-text-paragraph"><span>안녕하세요,</span></p>
<p class="se-text-paragraph"><span>&#8203;</span></p><p class="se-text-paragraph"><span>둘째&nbsp;줄</span></p></div>
<div class="se-component se-image"><img src="x.png"></div></div>"#;
        assert_eq!(parse_naver_body(html)?, "안녕하세요,\n\n둘째 줄");
        assert_eq!(
            parse_naver_body(r#"<div id="postViewArea">옛 편집기<br>본문</div>"#)?,
            "옛 편집기\n본문"
        );
        assert!(parse_naver_body("<html></html>").is_err());
        Ok(())
    }

    #[test]
    fn merge_keeps_history_bodies_and_order() {
        let post = |id: &str, hour: u32, body: Option<&str>| Post {
            id: id.into(),
            time: chrono::NaiveDate::from_ymd_opt(2026, 12, 1)
                .and_then(|day| day.and_hms_opt(hour, 0, 0))
                .map(|time| time.and_utc()),
            body: body.map(str::to_owned),
            ..Post::default()
        };
        let old = Feed {
            posts: vec![post("2", 2, Some("full")), post("1", 1, None)],
            ..Feed::default()
        };
        let fresh = Feed {
            posts: vec![post("3", 3, None), post("2", 2, None)],
            ..Feed::default()
        };
        let merged = merge(Some(&old), fresh);
        let ids: Vec<_> = merged.posts.iter().map(|post| post.id.as_str()).collect();
        assert_eq!(ids, ["3", "2", "1"]);
        assert_eq!(merged.posts[1].body.as_deref(), Some("full"));
    }

    #[test]
    fn unread_counts_posts_after_the_mark_and_markdown_keeps_the_source() {
        let now = Utc::now();
        let samples = sample(now);
        let (channel, feed) = &samples[0];
        assert_eq!(channel.unread(Some(feed)), 2);
        let fresh = Source {
            seen: None,
            ..channel.clone()
        };
        assert_eq!(fresh.unread(Some(feed)), 0);
        let text = feed.posts[1].markdown(channel);
        let meta = crate::telegram::store::metadata(&text);
        assert_eq!(meta.title, "반도체 수출 잠정치");
        assert_eq!(meta.source, "https://t.me/sample_macro/1203");
        assert!(text.contains("[수출입 동향 잠정치](https://example.com/trade)"));
        assert!(
            text.contains("반도체 수출 잠정치  \n12월 1~10일"),
            "line breaks inside a paragraph stay as hard breaks"
        );
        assert_eq!(hard_breaks("a\nb\n\nc"), "a  \nb\n\nc");
    }

    #[test]
    fn extract_finds_every_address_in_pasted_text() {
        let text = "https://blog.naver.com/value_note\n\
                    blogpeople\n\
                    https://m.blog.naver.com/PostView.naver?blogId=macro_kr&logNo=1\n\
                    <outline xmlUrl=\"https://rss.blog.naver.com/rss_one.xml\"/>\n\
                    이 블로그도 추천 https://blog.naver.com/Value_Note/223 (중복)\n\
                    이름 메모\n\
                    메모\n\
                    t.me/s/econ_daily, @Macro_Notes, https://t.me/+invite\n";
        let naver = |handle: &str| (Platform::Naver, handle.to_owned());
        let telegram = |handle: &str| (Platform::Telegram, handle.to_owned());
        assert_eq!(
            extract(text, Platform::Naver),
            vec![
                naver("value_note"),
                naver("blogpeople"),
                naver("macro_kr"),
                naver("rss_one"),
                telegram("econ_daily"),
                telegram("macro_notes"),
            ]
        );
        // A bare name alone on its line is read for the platform being added.
        assert_eq!(
            extract("econ_daily\n", Platform::Telegram),
            vec![telegram("econ_daily")]
        );
        assert!(extract("메모 한 줄", Platform::Naver).is_empty());
    }

    #[test]
    fn old_preferences_without_feeds_still_load() {
        let prefs: crate::app::Preferences =
            serde_json::from_str(r#"{"dark":true,"font":15.0}"#).expect("old preferences");
        assert!(prefs.feeds.sources.is_empty());
        let saved = serde_json::to_string(&Preferences {
            sources: sample(Utc::now())
                .into_iter()
                .map(|(source, _)| source)
                .collect(),
            filter: 1,
            selected: Some("telegram-sample_macro".into()),
            dismissed: vec!["telegram-old_channel".into()],
            topic: Some(Topic::Macro),
            starter: 0,
            fresh_only: false,
            ..Preferences::default()
        })
        .expect("serialize");
        let back: Preferences = serde_json::from_str(&saved).expect("round trip");
        assert_eq!(back.sources.len(), 2);
        assert_eq!(back.filter, 1);
        assert_eq!(back.topic, Some(Topic::Macro));
        assert_eq!(back.sources[0].topic, Some(Topic::Macro));
        assert!(!back.sources[0].chosen && back.sources[1].chosen);
        assert_eq!(back.dismissed, vec!["telegram-old_channel".to_owned()]);
        // Subscriptions saved before the dismissed list existed still load.
        let earlier: Preferences =
            serde_json::from_str(r#"{"sources":[],"filter":2,"selected":null}"#)
                .expect("earlier feeds preferences");
        assert!(earlier.dismissed.is_empty() && earlier.filter == 2);
        // Older preferences have not followed the bundled list; until it is, nothing is saved.
        assert_eq!(earlier.starter, 0);
        assert!(!saved.contains("starter"));
        // The new-only view is off in older preferences and only saved once it is on.
        assert!(!earlier.fresh_only && !saved.contains("fresh_only"));
        let on = serde_json::to_string(&Preferences {
            fresh_only: true,
            ..Preferences::default()
        })
        .expect("serialize");
        assert!(
            serde_json::from_str::<Preferences>(&on)
                .expect("reopen")
                .fresh_only
        );
        // Subscriptions saved before topics existed load unjudged, and an unjudged source
        // is saved without any topic field, as before.
        let older: Preferences = serde_json::from_str(
            r#"{"sources":[{"platform":"Naver","handle":"value_note","title":"노트","added":null,"seen":null}]}"#,
        )
        .expect("subscriptions before topics");
        let source = &older.sources[0];
        assert_eq!(
            (source.topic, source.chosen, source.judged),
            (None, false, 0)
        );
        let again = serde_json::to_string(source).expect("serialize");
        assert!(!again.contains("topic") && !again.contains("chosen") && !again.contains("judged"));
    }

    /// Stand-in download: a chip blog for `chip_*` handles, a housing blog otherwise.
    fn stand_in(_: Platform, handle: &str) -> std::result::Result<Feed, Failure> {
        let titles: &[&str] = if handle.starts_with("chip") {
            &["HBM 메모리 업황", "파운드리 가동률", "반도체 장비 수주"]
        } else {
            &[
                "3기 신도시 청약 일정",
                "재건축 아파트 시세",
                "전세가율 정리",
            ]
        };
        Ok(Feed {
            title: format!("{handle} 블로그"),
            fetched: Some(Utc::now()),
            posts: titles
                .iter()
                .enumerate()
                .map(|(n, title)| Post {
                    id: format!("{}", 100 - n),
                    title: (*title).into(),
                    url: format!("https://blog.naver.com/{handle}/{}", 100 - n),
                    time: Some(Utc::now() - chrono::Duration::hours(n as i64 + 1)),
                    ..Post::default()
                })
                .collect(),
            ..Feed::default()
        })
    }

    fn naver(handle: &str) -> Source {
        Source {
            platform: Platform::Naver,
            handle: handle.into(),
            ..Source::default()
        }
    }

    /// Applies background work until `done` holds.
    fn settle(feeds: &mut Feeds, sources: &mut Vec<Source>, done: impl Fn(&Feeds) -> bool) {
        let limit = Instant::now() + Duration::from_secs(10);
        while !done(feeds) {
            feeds.poll(sources);
            assert!(Instant::now() < limit, "background work did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        feeds.poll(sources);
    }

    #[test]
    fn followed_sources_get_topics_from_saved_posts_and_chosen_ones_stay() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let mut feeds = Feeds::new(folder.path());
        feeds.fetcher = stand_in;
        let mut sources = vec![naver("chip_notes"), naver("homes"), naver("chip_mine")];
        // Followed before topics existed: posts are on disk, no topic yet. The third one
        // was filed by hand under bio and must stay there.
        sources[2].topic = Some(Topic::Bio);
        sources[2].chosen = true;
        for source in &sources {
            let feed = stand_in(source.platform, &source.handle).expect("feed");
            save(&feeds.path(&source.key()), &feed)?;
        }
        feeds.ensure(&ctx, &sources);
        // The posts are read in the background; nothing is downloaded while they load.
        assert!(feeds.loading.is_empty());
        settle(&mut feeds, &mut sources, |feeds| {
            feeds.caching.is_empty() && feeds.feeds.len() == 3
        });
        assert_eq!(sources[0].topic, Some(Topic::Semiconductor));
        assert_eq!(sources[1].topic, Some(Topic::RealEstate));
        assert_eq!(sources[0].judged, crate::feeds_topics::RULES);
        assert_eq!(
            (sources[2].topic, sources[2].chosen),
            (Some(Topic::Bio), true)
        );
        // Fresh posts are not downloaded again; a forced check judges again but keeps the choice.
        feeds.ensure(&ctx, &sources);
        assert!(feeds.loading.is_empty());
        feeds.refresh();
        feeds.ensure(&ctx, &sources);
        assert_eq!(feeds.loading.len(), 3);
        settle(&mut feeds, &mut sources, |feeds| feeds.loading.is_empty());
        assert_eq!(
            (sources[2].topic, sources[2].chosen),
            (Some(Topic::Bio), true)
        );
        assert_eq!(sources[0].topic, Some(Topic::Semiconductor));
        // Handing it back to automatic judging files it by its posts.
        assert!(feeds.rejudge(&mut sources[2]));
        assert_eq!(
            (sources[2].topic, sources[2].chosen),
            (Some(Topic::Semiconductor), false)
        );
        Ok(())
    }

    #[test]
    fn a_topic_from_a_list_is_kept_when_the_source_is_added() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let mut feeds = Feeds::new(folder.path());
        feeds.fetcher = stand_in;
        let mut sources = Vec::new();
        let listed = Source {
            topic: Some(Topic::Macro),
            chosen: true,
            ..naver("chip_list")
        };
        feeds.add_many(&ctx, vec![listed, naver("homes")], 0, 0);
        settle(&mut feeds, &mut sources, |feeds| {
            feeds.bulk.as_ref().is_some_and(Bulk::finished)
        });
        assert_eq!(sources.len(), 2);
        let listed = sources
            .iter()
            .find(|s| s.handle == "chip_list")
            .expect("added");
        assert_eq!((listed.topic, listed.chosen), (Some(Topic::Macro), true));
        let judged = sources.iter().find(|s| s.handle == "homes").expect("added");
        assert_eq!(
            (judged.topic, judged.chosen),
            (Some(Topic::RealEstate), false)
        );
        Ok(())
    }

    #[test]
    fn lists_name_topics_before_their_addresses() {
        let list = "분류,주소,이름\n반도체·IT,https://blog.naver.com/chip_a,칩 노트\n거시,chip_b\n중단 의심,https://blog.naver.com/old_one,Closed\nhttps://blog.naver.com/plain_one\n투자 외·기타,https://blog.naver.com/trip_log,여행, 맛집\n반도체·IT,https://blog.naver.com/plain_one,다시";
        assert_eq!(
            extract_listed(list, Platform::Naver),
            vec![
                (
                    Platform::Naver,
                    "chip_a".to_owned(),
                    Some(Topic::Semiconductor)
                ),
                (Platform::Naver, "chip_b".to_owned(), Some(Topic::Macro)),
                (Platform::Naver, "old_one".to_owned(), None),
                // Listed again with a topic: the later line's topic counts.
                (
                    Platform::Naver,
                    "plain_one".to_owned(),
                    Some(Topic::Semiconductor)
                ),
                (Platform::Naver, "trip_log".to_owned(), Some(Topic::Other)),
            ]
        );
    }

    #[test]
    fn kept_and_read_posts_survive_and_old_settings_still_load() -> Result<()> {
        let samples = sample(Utc::now());
        let (source, feed) = &samples[0];
        let key = source.key();
        let mut prefs: Preferences = serde_json::from_str(r#"{"filter":1}"#)?;
        // Nothing new is written until it is used, so older versions read the same settings.
        let plain = serde_json::to_string(&prefs)?;
        for field in ["saved", "read", "titles_only", "order"] {
            assert!(!plain.contains(field), "{field}");
        }
        assert!(prefs.mark_read(&key, "1204") && !prefs.mark_read(&key, "1204"));
        for id in 0..KEEP {
            prefs.mark_read(&key, &format!("n{id}"));
        }
        assert_eq!(prefs.read[&key].len(), KEEP);
        assert!(!prefs.is_read(&key, "1204") && prefs.is_read(&key, "n0"));
        assert!(prefs.toggle_saved(source, &feed.posts[0]));
        assert!(prefs.toggle_saved(source, &feed.posts[1]));
        let again: Preferences = serde_json::from_str(&serde_json::to_string(&prefs)?)?;
        assert_eq!(again, prefs);
        assert_eq!(again.saved[0].post, feed.posts[1]);
        let mut read = feed.posts[1].clone();
        assert!(!prefs.keep_body(&key, &read));
        read.body = Some("본문".into());
        assert!(prefs.keep_body(&key, &read) && !prefs.keep_body(&key, &read));
        assert_eq!(prefs.saved[0].post.body.as_deref(), Some("본문"));
        assert!(!prefs.toggle_saved(source, &feed.posts[1]));
        assert!(prefs.kept(&key, "1203").is_none() && prefs.kept(&key, "1204").is_some());
        Ok(())
    }

    #[test]
    fn a_search_needs_every_word_somewhere_in_the_post_or_its_name() {
        let post = Post {
            title: "HBM 증설 점검".into(),
            text: "삼성전자와 SK하이닉스의 Capex 계획".into(),
            category: "반도체".into(),
            tags: vec!["메모리".into()],
            preview: Some(Preview {
                title: "TSMC CoWoS".into(),
                ..Preview::default()
            }),
            ..Post::default()
        };
        let words = |query: &str| search_words(query);
        assert!(post.matches("칩 노트", &words("")));
        assert!(post.matches("칩 노트", &words("hbm")));
        assert!(post.matches("칩 노트", &words("  capex   하이닉스 ")));
        assert!(post.matches("칩 노트", &words("메모리 cowos")));
        assert!(post.matches("칩 노트", &words("칩 반도체")));
        assert!(!post.matches("칩 노트", &words("hbm 배터리")));
        // The full text, once read, is searched as well.
        let read = Post {
            body: Some("본문에만 있는 전력기기 이야기".into()),
            ..post.clone()
        };
        assert!(!post.matches("", &words("전력기기")));
        assert!(read.matches("", &words("전력기기")));
    }

    #[test]
    fn troubled_sources_are_told_apart() {
        let now = Utc::now();
        let posted = |days: i64| Feed {
            posts: vec![Post {
                time: Some(now - chrono::Duration::days(days)),
                ..Post::default()
            }],
            fetched: Some(now),
            ..Feed::default()
        };
        let empty = Feed {
            fetched: Some(now),
            ..Feed::default()
        };
        assert_eq!(
            trouble(None, Some(Failure::Missing), now),
            Some(Trouble::Missing)
        );
        assert_eq!(
            trouble(Some(&posted(1)), Some(Failure::Network), now),
            Some(Trouble::Network)
        );
        assert_eq!(trouble(Some(&empty), None, now), Some(Trouble::Empty));
        assert_eq!(
            trouble(Some(&posted(QUIET_DAYS + 1)), None, now),
            Some(Trouble::Quiet)
        );
        assert_eq!(trouble(Some(&posted(QUIET_DAYS - 1)), None, now), None);
        // Nothing is said of a source not downloaded yet.
        assert_eq!(trouble(None, None, now), None);
        let unfetched = Feed {
            fetched: None,
            ..Feed::default()
        };
        assert_eq!(trouble(Some(&unfetched), None, now), None);
    }

    #[test]
    fn an_exported_list_reads_back_with_the_same_topics() {
        let source = |platform, handle: &str, title: &str, topic, chosen| Source {
            platform,
            handle: handle.into(),
            title: title.into(),
            topic,
            chosen,
            ..Source::default()
        };
        let sources = vec![
            source(
                Platform::Naver,
                "chip_note",
                "칩 노트, 반도체",
                Some(Topic::Semiconductor),
                true,
            ),
            // An automatic topic is left for the next judging, as it was here.
            source(
                Platform::Naver,
                "auto_blog",
                "자동 블로그",
                Some(Topic::Macro),
                false,
            ),
            source(Platform::Telegram, "econ_daily", "Econ Daily", None, false),
            // Names that look like other addresses stay names.
            source(
                Platform::Naver,
                "tricky_name",
                "@fake_channel t.me/other blog.naver.com/someone \"따옴표\"",
                None,
                false,
            ),
            source(Platform::Naver, "no_title", "", Some(Topic::Bio), true),
        ];
        let text = export_list(&sources);
        assert!(text.starts_with('\u{feff}'));
        assert!(text.contains("반도체·IT,https://blog.naver.com/chip_note,칩 노트 반도체"));
        assert_eq!(
            extract_listed(&text, Platform::Naver),
            vec![
                (
                    Platform::Naver,
                    "chip_note".to_owned(),
                    Some(Topic::Semiconductor)
                ),
                (Platform::Naver, "auto_blog".to_owned(), None),
                (Platform::Telegram, "econ_daily".to_owned(), None),
                (Platform::Naver, "tricky_name".to_owned(), None),
                (Platform::Naver, "no_title".to_owned(), Some(Topic::Bio)),
            ]
        );
        assert_eq!(text.lines().count(), sources.len() + 1);
    }
}

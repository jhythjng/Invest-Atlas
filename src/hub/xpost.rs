//! X(구 트위터) 게시물 주소를 읽어 리서치 초안으로 바꾼다. 네트워크는 쓰지 않는다.

use crate::intelligence::model::{Research, Source};
use chrono::{DateTime, FixedOffset};
use serde_json::{json, Value};

const HOSTS: [&str; 5] = [
    "x.com",
    "www.x.com",
    "twitter.com",
    "www.twitter.com",
    "mobile.twitter.com",
];
/// Snowflake 시각의 기준점(2010-11-04T01:42:54.657Z, 밀리초).
const TWITTER_EPOCH_MS: i64 = 1_288_834_974_657;
/// Snowflake 이전의 순번 ID 중 가장 큰 값으로 알려진 수.
/// 출처: ODU WS-DL "TweetedAt: Finding Tweet Timestamps for Pre and Post Snowflake Tweet IDs"(2019).
/// 이 값 이하의 번호는 시각을 계산할 수 없어 게시일을 비워 둔다.
const LAST_SEQUENTIAL_ID: u64 = 29_700_859_247;
/// 본문 텍스트가 이보다 길면 게시물 붙여넣기가 아니라 리서치 원고로 본다.
const MAX_POST_TEXT: usize = 20_000;
pub const KIND: &str = "X 게시물";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XUrl {
    /// 비어 있으면 `/i/web/status/<n>`처럼 계정이 없는 주소다.
    pub handle: String,
    pub id: u64,
}

impl XUrl {
    pub fn canonical(&self) -> String {
        if self.handle.is_empty() {
            format!("https://x.com/i/web/status/{}", self.id)
        } else {
            format!("https://x.com/{}/status/{}", self.handle, self.id)
        }
    }
    pub fn external_id(&self) -> String {
        external_id(self.id)
    }
}

pub fn external_id(id: u64) -> String {
    format!("x:{id}")
}

fn valid_handle(handle: &str) -> bool {
    (1..=15).contains(&handle.len())
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !handle.eq_ignore_ascii_case("i")
}

fn status_id(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 19 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u64>().ok().filter(|id| *id > 0)
}

/// 주소 하나를 읽는다. 앞뒤 공백, 쿼리와 조각(#)은 버린다.
pub fn parse_url(raw: &str) -> Option<XUrl> {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &raw[8..]
    } else if lower.starts_with("http://") {
        &raw[7..]
    } else {
        raw
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    if !HOSTS.contains(&host.as_str()) {
        return None;
    }
    let parts = path.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        ["i", "web", "status", id, ..] => Some(XUrl {
            handle: String::new(),
            id: status_id(id)?,
        }),
        [handle, "status" | "statuses", id, ..] if valid_handle(handle) => Some(XUrl {
            handle: (*handle).to_owned(),
            id: status_id(id)?,
        }),
        _ => None,
    }
}

/// 텍스트 안의 X 게시물 주소를 나온 순서대로 찾는다.
pub fn find_urls(text: &str) -> Vec<XUrl> {
    let mut found = Vec::new();
    for token in text.split(|c: char| {
        c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']' | '`')
    }) {
        let token = token.trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_']);
        let lower = token.to_ascii_lowercase();
        let start = ["https://", "http://"]
            .iter()
            .filter_map(|p| lower.find(p))
            .min()
            .or_else(|| {
                HOSTS
                    .iter()
                    .filter_map(|h| lower.find(&format!("{h}/")))
                    .filter(|i| *i == 0)
                    .min()
            });
        if let Some(url) = start.and_then(|i| parse_url(&token[i..])) {
            if !found.contains(&url) {
                found.push(url);
            }
        }
    }
    found
}

/// Snowflake 번호에서 게시 시각을 계산한다(한국 시간). 계산할 수 없으면 `None`.
pub fn posted_at(id: u64) -> Option<DateTime<FixedOffset>> {
    if id <= LAST_SEQUENTIAL_ID {
        return None;
    }
    let ms = i64::try_from(id >> 22)
        .ok()?
        .checked_add(TWITTER_EPOCH_MS)?;
    let utc = DateTime::from_timestamp_millis(ms)?;
    Some(utc.with_timezone(&FixedOffset::east_opt(9 * 3600)?))
}

/// 게시일 추정값(YYYY-MM-DD). 계산할 수 없으면 빈 문자열.
pub fn posted_date(id: u64) -> String {
    posted_at(id)
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// 붙여 넣은 텍스트가 X 게시물 모음인지 본다. 머리말이나 제목(#)이 있는 원고는 아니다.
pub fn looks_like_posts(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() || text.len() > MAX_POST_TEXT || text.starts_with("---") {
        return false;
    }
    if text.starts_with(['{', '[']) || text.starts_with("```") {
        return false;
    }
    if text.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("# ") || line.starts_with("## ") || line.starts_with("### ")
    }) {
        return false;
    }
    !find_urls(text).is_empty()
}

struct Segment {
    urls: Vec<XUrl>,
    lines: Vec<String>,
}

fn segments(text: &str) -> Vec<Segment> {
    let lines = text.lines().collect::<Vec<_>>();
    let last = lines.iter().rev().find(|l| !l.trim().is_empty());
    // 마지막 줄이 주소면 "글 다음 주소" 형태, 아니면 "주소 다음 글" 형태로 읽는다.
    let url_closes = last.is_some_and(|l| !find_urls(l).is_empty());
    let mut out: Vec<Segment> = Vec::new();
    let mut current = Segment {
        urls: Vec::new(),
        lines: Vec::new(),
    };
    for line in lines {
        let urls = find_urls(line);
        if urls.is_empty() {
            current.lines.push(line.to_owned());
            continue;
        }
        if url_closes {
            current.lines.push(line.to_owned());
            current.urls.extend(urls);
            out.push(std::mem::replace(
                &mut current,
                Segment {
                    urls: Vec::new(),
                    lines: Vec::new(),
                },
            ));
        } else {
            if !current.urls.is_empty() {
                out.push(std::mem::replace(
                    &mut current,
                    Segment {
                        urls: Vec::new(),
                        lines: Vec::new(),
                    },
                ));
            }
            current.lines.push(line.to_owned());
            current.urls.extend(urls);
        }
    }
    if current.urls.is_empty() {
        // 주소 없는 꼬리 글은 바로 앞 게시물에 붙인다.
        match out.last_mut() {
            Some(previous) => previous.lines.extend(current.lines),
            None => return Vec::new(),
        }
    } else {
        out.push(current);
    }
    // 같은 계정이 이어지면 한 타래로 묶는다.
    let mut merged: Vec<Segment> = Vec::new();
    for segment in out {
        let handle = segment.urls[0].handle.to_ascii_lowercase();
        match merged.last_mut() {
            Some(previous)
                if !handle.is_empty() && previous.urls[0].handle.eq_ignore_ascii_case(&handle) =>
            {
                previous.urls.extend(segment.urls);
                previous.lines.extend(segment.lines);
            }
            _ => merged.push(segment),
        }
    }
    merged
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= limit {
        text
    } else {
        format!("{}…", text.chars().take(limit).collect::<String>())
    }
}

/// X 게시물 모음을 리서치 초안으로 바꾼다. 본문은 붙여 넣은 그대로 둔다.
pub fn research(text: &str) -> Vec<Research> {
    let text = text.trim_start_matches('\u{feff}');
    segments(text)
        .into_iter()
        .map(|segment| {
            let first = segment.urls[0].clone();
            let label = if first.handle.is_empty() {
                "X".to_owned()
            } else {
                format!("@{}", first.handle)
            };
            let summary = segment
                .lines
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.is_empty() && find_urls(l).is_empty())
                .map(|l| clip(l, 60))
                .unwrap_or_default();
            let title = if summary.is_empty() {
                format!("{label} {KIND}")
            } else {
                format!("{label} · {summary}")
            };
            let estimate = posted_date(first.id);
            let mut ids = Vec::new();
            for url in &segment.urls {
                if !ids.contains(&url.id) {
                    ids.push(url.id);
                }
            }
            let mut research = Research {
                report_id: first.external_id(),
                title,
                kind: KIND.into(),
                published_at: estimate.clone(),
                provider: if first.handle.is_empty() {
                    "X".into()
                } else {
                    format!("X @{}", first.handle)
                },
                sources: segment
                    .urls
                    .iter()
                    .map(|url| Source {
                        title: label.clone(),
                        url: url.canonical(),
                        page: String::new(),
                        published_at: posted_date(url.id),
                    })
                    .collect(),
                body: segment.lines.join("\n").trim().to_owned(),
                ..Research::default()
            };
            research
                .extra
                .insert("x_url".into(), json!(first.canonical()));
            research
                .extra
                .insert("x_handle".into(), json!(first.handle));
            research.extra.insert(
                "x_ids".into(),
                Value::Array(ids.iter().map(|id| json!(id.to_string())).collect()),
            );
            research
                .extra
                .insert("posted_estimate".into(), json!(estimate));
            research
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_supported_form() {
        let want = XUrl {
            handle: "Atlas_Desk".into(),
            id: 1741610183685046272,
        };
        for url in [
            "https://x.com/Atlas_Desk/status/1741610183685046272",
            "http://www.x.com/Atlas_Desk/status/1741610183685046272",
            "https://twitter.com/Atlas_Desk/status/1741610183685046272?s=20&t=abc",
            "https://www.twitter.com/Atlas_Desk/statuses/1741610183685046272#m",
            "https://mobile.twitter.com/Atlas_Desk/status/1741610183685046272/photo/1",
            "HTTPS://X.COM/Atlas_Desk/status/1741610183685046272",
            "x.com/Atlas_Desk/status/1741610183685046272",
            "  https://x.com/Atlas_Desk/status/1741610183685046272  ",
        ] {
            assert_eq!(parse_url(url).as_ref(), Some(&want), "{url}");
        }
        let web = parse_url("https://x.com/i/web/status/1741610183685046272").unwrap();
        assert_eq!(web.handle, "");
        assert_eq!(
            web.canonical(),
            "https://x.com/i/web/status/1741610183685046272"
        );
        assert_eq!(
            want.canonical(),
            "https://x.com/Atlas_Desk/status/1741610183685046272"
        );
        assert_eq!(want.external_id(), "x:1741610183685046272");
    }

    #[test]
    fn rejects_other_addresses() {
        for url in [
            "https://example.com/Atlas_Desk/status/1",
            "https://x.com.evil.example/Atlas_Desk/status/1",
            "https://evilx.com/Atlas_Desk/status/1",
            "https://x.com/Atlas_Desk",
            "https://x.com/Atlas_Desk/likes",
            "https://x.com/Atlas_Desk/status/",
            "https://x.com/Atlas_Desk/status/12ab",
            "https://x.com/Atlas_Desk/status/0",
            "https://x.com/Atlas_Desk/status/99999999999999999999",
            "https://x.com/this_handle_is_too_long/status/1",
            "https://x.com/bad-handle/status/1",
            "https://x.com/i/status/1",
            "https://x.com/search?q=status/1",
            "ftp://x.com/Atlas_Desk/status/1",
        ] {
            assert_eq!(parse_url(url), None, "{url}");
        }
    }

    #[test]
    fn finds_urls_in_text_and_drops_trailing_marks() {
        let text = "첫 글 (https://x.com/a_b/status/11111111111111111111).\n\
                    <https://twitter.com/c/status/42>, 다시 https://x.com/a_b/status/42?s=1";
        let found = find_urls(text);
        assert_eq!(
            found,
            vec![
                XUrl {
                    handle: "c".into(),
                    id: 42
                },
                XUrl {
                    handle: "a_b".into(),
                    id: 42
                }
            ]
        );
    }

    #[test]
    fn estimates_posting_time_from_snowflake() {
        // 2024-01-01T00:00:00Z: (1704067200000 - 1288834974657) << 22
        let t = posted_at(1_741_610_183_685_046_272).unwrap();
        assert_eq!(t.to_rfc3339(), "2024-01-01T09:00:00+09:00");
        // 2024-01-01T15:00:00Z는 한국 시간으로 다음 날이다.
        assert_eq!(posted_date(1_741_836_676_101_046_272), "2024-01-02");
        // 순번 ID 경계: 이하는 계산하지 않는다.
        assert_eq!(posted_at(LAST_SEQUENTIAL_ID), None);
        assert_eq!(posted_date(20), "");
        assert_eq!(
            posted_at(LAST_SEQUENTIAL_ID + 1).unwrap().to_rfc3339(),
            "2010-11-04T10:43:01.738+09:00"
        );
    }

    #[test]
    fn detects_post_pastes_only() {
        assert!(looks_like_posts(
            "금리 인하 기대가 커졌다\nhttps://x.com/a/status/1741610183685046272"
        ));
        assert!(!looks_like_posts("그냥 메모"));
        assert!(!looks_like_posts(
            "# 반도체 리서치\n\n근거: https://x.com/a/status/1741610183685046272"
        ));
        assert!(!looks_like_posts(
            "---\ntitle: 리서치\n---\nhttps://x.com/a/status/1741610183685046272"
        ));
    }

    #[test]
    fn groups_threads_and_splits_accounts() {
        let text = "HBM 공급이 빠듯하다\nhttps://x.com/alpha/status/1741610183685046272\n\
                    2/ 가격도 오른다\nhttps://x.com/alpha/status/1741836676101046272\n\
                    반대 의견\nhttps://twitter.com/beta/status/1741836676101046273";
        let items = research(text);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].report_id, "x:1741610183685046272");
        assert_eq!(items[0].provider, "X @alpha");
        assert_eq!(items[0].kind, KIND);
        assert_eq!(items[0].title, "@alpha · HBM 공급이 빠듯하다");
        assert_eq!(items[0].published_at, "2024-01-01");
        assert_eq!(items[0].sources.len(), 2);
        assert!(items[0].body.contains("2/ 가격도 오른다"));
        assert_eq!(items[1].report_id, "x:1741836676101046273");
        assert_eq!(items[1].provider, "X @beta");
        assert_eq!(
            items[1].extra["x_url"],
            "https://x.com/beta/status/1741836676101046273"
        );
        assert_eq!(items[1].extra["posted_estimate"], "2024-01-02");

        // 주소가 먼저 오고 글이 뒤따르는 형태
        let leading = research("https://x.com/gamma/status/42\n오래된 글\n추가 줄");
        assert_eq!(leading.len(), 1);
        assert_eq!(leading[0].title, "@gamma · 오래된 글");
        assert_eq!(leading[0].published_at, "");
        assert!(leading[0].validate().is_ok());
    }
}

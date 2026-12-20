use super::model::{industry_path, Candidate, Parsed, Research, MAX_REPORTS, MAX_SOURCE};
use anyhow::{ensure, Result};
use serde_json::{json, Map, Value};

pub(super) fn parse(raw: &str, json_only: bool) -> Result<Parsed> {
    parse_input(raw, json_only, false)
}

pub(super) fn parse_daily(raw: &str, json_only: bool) -> Result<Parsed> {
    parse_input(raw, json_only, true)
}

fn parse_input(raw: &str, json_only: bool, whole_markdown: bool) -> Result<Parsed> {
    ensure!(
        raw.len() <= MAX_SOURCE,
        "한 번에 12 MiB까지 가져올 수 있습니다."
    );
    ensure!(
        !raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .is_empty(),
        "가져올 내용이 비어 있습니다."
    );
    let normalized = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let clean = normalized.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (text, language) = unwrap_fence(clean).unwrap_or((&normalized, ""));
    let test = text.trim_start_matches('\u{feff}').trim_start();
    if json_only || language == "json" || test.starts_with(['{', '[']) {
        if let Ok(value) = serde_json::from_str::<Value>(test) {
            if let Some(result) = json_reports(&value, json_only) {
                return Ok(result);
            }
        } else if json_only && !test.contains("\n#") {
            return Ok(Parsed {
                external_id: String::new(),
                reports: vec![Candidate::invalid(raw, "파일 형식을 확인해 주세요.".into())],
            });
        }
    }
    let text = if language == "json" {
        &normalized
    } else {
        text
    };
    if whole_markdown && language.is_empty() && crate::hub::xpost::looks_like_posts(text) {
        let reports = crate::hub::xpost::research(text)
            .into_iter()
            .map(Candidate::from_research)
            .collect::<Vec<_>>();
        if !reports.is_empty() && reports.len() <= MAX_REPORTS {
            return Ok(Parsed {
                external_id: String::new(),
                reports,
            });
        }
    }
    let pieces = separate(text);
    let reports = if whole_markdown {
        vec![single_markdown(text, pieces)]
    } else if pieces.len() > MAX_REPORTS {
        vec![markdown(text, None)]
    } else {
        pieces
            .into_iter()
            .map(|(body, title)| markdown(body, title))
            .collect()
    };
    Ok(Parsed {
        external_id: String::new(),
        reports,
    })
}

fn single_markdown(text: &str, pieces: Vec<(&str, Option<&str>)>) -> Candidate {
    let mut report = markdown(text, None);
    if report.research.analyzed_at.is_empty() {
        report.research.analyzed_at = cover_date(text).unwrap_or_default();
    }
    if (2..=MAX_REPORTS).contains(&pieces.len()) {
        let mut industries = report
            .research
            .industries
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        let mut body = String::new();
        for (part, _) in pieces {
            let research = markdown(part, None).research;
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(research.body.trim_matches('\n'));
            industries.extend(research.industries);
            for company in research.companies {
                if report.research.companies.len() < 100
                    && !report.research.companies.contains(&company)
                {
                    report.research.companies.push(company);
                }
            }
        }
        // Section metadata is used for filters. Only the original source keeps its YAML.
        report.research.industries = industries.into_iter().take(100).collect();
        report.research.body = body;
    }
    report
}

fn cover_date(text: &str) -> Option<String> {
    text.lines()
        .take(28)
        .filter_map(|line| {
            let line = line.trim_start_matches([' ', '-', '*', '#']).trim();
            let normalized = line.to_lowercase();
            ([
                "작성일",
                "기준일",
                "분석일",
                "리서치 기준일",
                "분석 기준일",
                "date",
                "as of",
            ]
            .iter()
            .any(|key| normalized.starts_with(key))
                || line.contains("일간")
                || normalized.contains("daily"))
            .then_some(line)
        })
        .find_map(|line| {
            line.as_bytes().windows(10).find_map(|raw| {
                let date = std::str::from_utf8(raw).ok()?;
                chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .ok()
                    .filter(|parsed| parsed.format("%Y-%m-%d").to_string() == date)
                    .map(|_| date.into())
            })
        })
}

fn unwrap_fence(value: &str) -> Option<(&str, &str)> {
    let (first, tail) = value.split_once('\n')?;
    let (body, last) = tail.rsplit_once('\n')?;
    let (character, count, language) = fence(first)?;
    let language = language.trim();
    if !matches!(language, "" | "markdown" | "md" | "text" | "txt" | "json")
        || !closing_fence(last, character, count)
    {
        return None;
    }
    // Unwrap a single outer block, rather than treating two independent blocks as a wrapper.
    let mut nested = None;
    for line in body.lines() {
        if let Some((c, n)) = nested {
            if closing_fence(line, c, n) {
                nested = None;
            }
        } else if closing_fence(line, character, count) {
            return None;
        } else if let Some((c, n, info)) = fence(line) {
            if !info.trim().is_empty() || n < count || c != character {
                nested = Some((c, n));
            }
        }
    }
    Some((body, language))
}
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let character = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = line.bytes().take_while(|b| *b == character as u8).count();
    (count >= 3).then_some((character, count, &line[count..]))
}
fn closing_fence(line: &str, c: char, n: usize) -> bool {
    fence(line).is_some_and(|(end, count, rest)| c == end && count >= n && rest.trim().is_empty())
}

fn json_reports(value: &Value, strict: bool) -> Option<Parsed> {
    let reports = value.get("reports").unwrap_or(value);
    let recognized = |item: &Value| {
        item.is_object()
            && (item.get("title").is_some_and(Value::is_string)
                || ["body", "markdown", "analysis", "report_id"]
                    .iter()
                    .any(|k| item.get(*k).is_some()))
    };
    let items = match reports {
        Value::Array(items)
            if !items.is_empty()
                && items.len() <= MAX_REPORTS
                && (strict || value.get("reports").is_some() || items.iter().all(recognized)) =>
        {
            items.iter().collect::<Vec<_>>()
        }
        item if recognized(item) || (strict && item.is_object()) => vec![item],
        _ => return None,
    };
    let keep_metadata = value
        .get("schema_version")
        .is_none_or(|v| v.as_u64() == Some(1));
    let reports = items
        .into_iter()
        .map(|item| {
            let candidate = Candidate::decode(item.clone());
            if keep_metadata && candidate.error.is_empty() {
                return candidate;
            }
            if let Some(body) = ["body", "markdown", "analysis"]
                .iter()
                .find_map(|key| item.get(*key).and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
            {
                let metadata = if keep_metadata {
                    item.as_object().cloned().unwrap_or_default()
                } else {
                    Map::new()
                };
                let mut parsed = from_metadata(metadata, body);
                if let Some(title) = item.get("title").and_then(Value::as_str) {
                    parsed.research.title = title.chars().take(300).collect();
                }
                return parsed;
            }
            candidate
        })
        .collect();
    let external_id = value
        .get("batch_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(200)
        .collect();
    Some(Parsed {
        external_id,
        reports,
    })
}

enum Boundary {
    Explicit(usize, usize),
    Header(usize),
    Heading(usize, u8, &'static str),
}
fn separate(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut lines = Vec::new();
    let mut index = 0;
    for line in text.split_inclusive('\n') {
        lines.push((index, line.trim_end_matches('\n')));
        index += line.len();
    }
    let mut boundaries = Vec::new();
    let mut active = None;
    let mut row = 0;
    while row < lines.len() {
        let (at, line) = lines[row];
        let trimmed = line.trim();
        row += 1;
        if let Some((c, n)) = active {
            if closing_fence(line, c, n) {
                active = None;
            }
            continue;
        }
        if let Some((c, n, _)) = fence(line) {
            active = Some((c, n));
            continue;
        }
        if matches!(
            trimmed,
            "END_REPORT" | "<!-- END_REPORT -->" | "<!-- atlas:next -->"
        ) && !line.starts_with("    ")
        {
            boundaries.push(Boundary::Explicit(
                at,
                lines.get(row).map_or(text.len(), |l| l.0),
            ));
            continue;
        }
        if matches!(trimmed, "---" | "--- atlas") && !line.starts_with("    ") {
            if let Some(close) = metadata_end(&lines, row, trimmed == "--- atlas") {
                boundaries.push(Boundary::Header(at));
                row = close + 1;
                continue;
            }
        }
        let (level, title) = if let Some(rest) = line.strip_prefix("# ") {
            (1, rest)
        } else if let Some(rest) = line.strip_prefix("## ") {
            (2, rest)
        } else {
            continue;
        };
        let kind = if numbered(title) { "numbered" } else { "" };
        boundaries.push(Boundary::Heading(at, level, kind));
    }
    let mut cuts = Vec::new();
    for boundary in &boundaries {
        match *boundary {
            Boundary::Explicit(start, end) => cuts.push((start, end)),
            Boundary::Header(at) if !text[..at].trim().is_empty() => cuts.push((at, at)),
            _ => {}
        }
    }
    let pieces = cut(text, &cuts);
    pieces
        .into_iter()
        .flat_map(|(offset, part)| {
            let mut titles = boundaries
                .iter()
                .filter_map(|b| match *b {
                    Boundary::Heading(at, level, kind)
                        if at >= offset && at < offset + part.len() =>
                    {
                        Some((at - offset, level, kind))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let count_h1 = titles.iter().filter(|(_, level, _)| *level == 1).count();
            let daily_heading =
                titles
                    .iter()
                    .find(|(_, level, _)| *level == 1)
                    .is_some_and(|&(at, _, _)| {
                        let heading = part[at..].lines().next().unwrap_or_default().to_lowercase();
                        ["일간", "브리핑", "daily", "briefing"]
                            .iter()
                            .any(|label| heading.contains(label))
                    });
            // Numbered subheadings in a single company analysis remain in the same report.
            if count_h1 > 1 {
                titles.retain(|(_, l, _)| *l == 1);
            } else if daily_heading {
                titles.retain(|(_, l, k)| *l == 2 && *k == "numbered");
                if titles.len() < 3 {
                    titles.clear();
                }
            } else {
                titles.clear();
            }
            let heads = titles
                .iter()
                .skip(1)
                .map(|&(at, _, _)| (at, at))
                .collect::<Vec<_>>();
            cut(part, &heads)
                .into_iter()
                .enumerate()
                .map(|(i, (_, body))| {
                    let title = titles
                        .get(i)
                        .and_then(|&(at, _, _)| part[at..].lines().next())
                        .map(|l| l.trim_start_matches('#').trim());
                    (body, title)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn cut<'a>(text: &'a str, cuts: &[(usize, usize)]) -> Vec<(usize, &'a str)> {
    let mut start = 0;
    let mut result = Vec::new();
    for &(before, after) in cuts
        .iter()
        .chain(std::iter::once(&(text.len(), text.len())))
    {
        let piece = &text[start..before];
        if !piece.trim().is_empty() {
            result.push((start, piece));
        }
        start = after;
    }
    result
}
fn numbered(value: &str) -> bool {
    let input = value.trim_start_matches(['[', '(']);
    let count = input.bytes().take_while(u8::is_ascii_digit).count();
    count > 0 && input[count..].starts_with(['.', ')', ']', ':', '-'])
}
fn metadata_end(lines: &[(usize, &str)], from: usize, legacy: bool) -> Option<usize> {
    let first = lines
        .iter()
        .skip(from)
        .take(280)
        .map(|(_, line)| line.trim())
        .find(|line| !line.is_empty())?;
    let mapping_start = first.starts_with('{')
        || first.split_once(':').is_some_and(|(key, _)| {
            !key.trim().is_empty()
                && !key.contains(['#', '*', '/', '|', '['])
                && key.trim().chars().count() < 48
        });
    if !legacy && !mapping_start {
        return None;
    }
    lines
        .iter()
        .enumerate()
        .skip(from)
        .take(280)
        .take_while(|(_, (_, line))| !line.starts_with("# ") && !line.starts_with("## "))
        .find_map(|(i, (_, line))| matches!(line.trim(), "---" | "...").then_some(i))
}
fn markdown(raw: &str, headline: Option<&str>) -> Candidate {
    let text = raw.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let mut lines = Vec::new();
    let mut pos = 0;
    for line in text.split_inclusive('\n').take(282) {
        lines.push((pos, line.trim_end_matches('\n')));
        pos += line.len();
    }
    let frontmatter = lines
        .first()
        .map(|x| x.1.trim())
        .filter(|x| matches!(*x, "---" | "--- atlas"));
    let (body, metadata) = if let Some(close) =
        frontmatter.and_then(|tag| metadata_end(&lines, 1, tag == "--- atlas"))
    {
        let begin = lines[1].0;
        let end = lines[close].0;
        let body = lines.get(close + 1).map_or("", |l| &text[l.0..]);
        (body, read_metadata(&text[begin..end]))
    } else {
        (raw, Map::new())
    };
    let mut candidate = from_metadata(metadata, body);
    if candidate.research.title.is_empty()
        || (headline.is_some_and(|h| !h.is_empty())
            && candidate.research.extra.get("explicit_title").is_none())
    {
        candidate.research.title = headline
            .unwrap_or("가져온 리서치")
            .chars()
            .take(300)
            .collect();
        candidate.error.clear();
    }
    if body.trim().is_empty() && candidate.research.charts.is_empty() {
        candidate.research.body = raw.into();
    }
    candidate.research.extra.remove("explicit_title");
    candidate
}

fn read_metadata(value: &str) -> Map<String, Value> {
    if value.len() > 32 * 1024 {
        return Map::new();
    }
    if let Ok(map) = serde_json::from_str(value) {
        return map;
    }
    // A metadata block is a small mapping. Avoid alias expansion and explicit
    // YAML type tags in untrusted clipboard text.
    if value.split_whitespace().any(|token| {
        token.starts_with(['&', '*', '!']) || token.starts_with("[&") || token.starts_with("[*")
    }) {
        return Map::new();
    }
    serde_yaml_ng::from_str(value).unwrap_or_default()
}

fn from_metadata(mut fields: Map<String, Value>, body: &str) -> Candidate {
    let mut sanitized = Map::new();
    for (from, to) in [
        ("report_type", "kind"),
        ("category", "kind"),
        ("date", "published_at"),
        ("published_date", "published_at"),
        ("작성일", "published_at"),
        ("제목", "title"),
        ("industry", "industries"),
        ("sector", "industries"),
        ("sectors", "industries"),
        ("산업", "industries"),
        ("company", "companies"),
        ("tickers", "companies"),
        ("기업", "companies"),
        ("tags", "keywords"),
        ("region", "regions"),
    ] {
        if let Some(value) = fields.remove(from) {
            fields.entry(to).or_insert(value);
        }
    }
    for key in ["industries", "companies", "keywords", "regions"] {
        if let Some(entry @ Value::String(_)) = fields.get_mut(key) {
            let values = entry
                .as_str()
                .unwrap_or_default()
                .split([',', ';'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            *entry = json!(values);
        }
    }
    fields.remove("body");
    fields.remove("analysis");
    fields.remove("markdown");
    if fields
        .get("schema_version")
        .is_some_and(|v| v.as_u64() != Some(1))
    {
        fields.clear();
    }
    for (key, mut value) in fields {
        if matches!(
            key.as_str(),
            "occurred_at" | "published_at" | "analyzed_at" | "event_date"
        ) {
            let Some(date) = value
                .as_str()
                .and_then(|s| s.trim().get(..10))
                .filter(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
            else {
                continue;
            };
            value = json!(date);
        }
        if key == "industries" {
            if let Some(values) = value.as_array() {
                value = json!(values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|s| industry_path(s).ok())
                    .collect::<Vec<_>>());
            }
        }
        if let Some(s) = value.as_str() {
            if key == "title" {
                value = json!(s.trim().chars().take(300).collect::<String>());
            } else if key == "report_id" && s.len() > 200 {
                continue;
            }
        }
        let single = Value::Object(Map::from_iter([(key.clone(), value.clone())]));
        if serde_json::from_value::<Research>(single).is_ok() {
            sanitized.insert(key, value);
        }
    }
    let mut data: Research = serde_json::from_value(Value::Object(sanitized)).unwrap_or_default();
    if !data.title.is_empty() {
        data.extra
            .insert("explicit_title".into(), Value::Bool(true));
    }
    if data.published_at.is_empty() {
        data.published_at = body
            .lines()
            .take(16)
            .find_map(|line| {
                let plain = line.trim().trim_matches(['*', '_', '-', ' ']);
                let date = plain
                    .strip_prefix("작성일")
                    .or_else(|| plain.strip_prefix("Date"))
                    .or_else(|| plain.strip_prefix("발행일"))?;
                let value = date
                    .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '*' | '_'))
                    .get(..10)?;
                chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .ok()
                    .map(|d| d.to_string())
            })
            .unwrap_or_default();
    }
    data.body = body.into();
    data.importance = data.importance.filter(|n| *n <= 100);
    data.confidence = data.confidence.filter(|n| *n <= 100);
    data.relevance = data.relevance.filter(|n| *n <= 100);
    data.companies.retain(|c| {
        !c.name.trim().is_empty()
            || !c.legal_id.trim().is_empty()
            || (!c.exchange.trim().is_empty() && !c.ticker.trim().is_empty())
    });
    data.companies.truncate(100);
    data.figures.truncate(300);
    data.relations.truncate(150);
    Candidate::from_research(data)
}

pub(super) fn formatted_prompt(task: &str) -> String {
    format!(
        "{task}\n\n{}\n\n{}",
        include_str!("../../docs/intelligence/daily-prompt.txt").trim(),
        include_str!("../../docs/intelligence/daily-example.md").trim()
    )
}

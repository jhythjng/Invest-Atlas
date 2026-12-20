//! 연결 제안: 글에서 종목 · 기업을 찾아 "연결할까요?" 후보만 보여 준다. 자동으로 연결하지 않는다.
//!
//! 찾는 단서는 `$NVDA` 같은 달러 표기, 대문자 티커, 6자리 종목코드, 이름 · 별칭이다.
//! 일반 영단어와 겹치는 티커, 1 ~ 2자 티커, 여러 거래소에 있는 같은 티커는 오탐이 많아
//! 달러 표기나 거래소 표시가 함께 있을 때만 제안한다.

use super::items::{ItemKind, Target};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};

/// 제안을 계산할 본문 길이 상한(글자 수). 긴 글은 앞쪽만 본다.
pub const MAX_TEXT: usize = 200_000;
const MAX_SUGGESTIONS: usize = 30;

/// 연결할 수 있는 대상 하나: 앱 종목 또는 앱 종목이 아닌 인텔리전스 기업.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub target: Target,
    pub name: String,
    pub ticker: String,
    pub exchange: String,
    pub aliases: Vec<String>,
}

/// 체크 상태와 함께 보여 주는 제안 목록
pub type Checked = Vec<(Suggestion, bool)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub target: Target,
    pub name: String,
    /// 어떤 단서로 찾았는지
    pub reason: &'static str,
    /// 찾은 문장(잘라서 보여 줌)
    pub evidence: String,
}

/// 대문자로 쓰여도 티커로 보지 않는 흔한 낱말과 약어.
const COMMON: &[&str] = &[
    "AI", "ALL", "AND", "ANY", "APP", "ARE", "BIG", "BUY", "CAN", "CAPEX", "CEO", "CFO", "CPI",
    "CTO", "DRAM", "EPS", "ETF", "EU", "EV", "FED", "FOR", "FY", "GDP", "GPU", "HBM", "IPO", "IT",
    "KRW", "LLM", "NAND", "NEW", "NOT", "NOW", "ONE", "OUT", "PBR", "PER", "PMI", "QOQ", "ROE",
    "SEC", "SO", "THE", "TOP", "TSV", "UK", "US", "USA", "USD", "WAS", "YOY", "YTD",
];

/// 이름 뒤에 붙어도 이름의 끝으로 보는 조사.
const PARTICLES: &[&str] = &[
    "에서", "에게", "까지", "부터", "보다", "처럼", "으로", "이나", "이랑", "은", "는", "이", "가",
    "을", "를", "의", "와", "과", "도", "로", "에", "만", "나", "랑",
];

fn hangul(c: char) -> bool {
    ('가'..='힣').contains(&c) || ('ㄱ'..='ㆎ').contains(&c)
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 거래소 표기를 같은 묶음으로 맞춘다(한국 시장은 하나로 본다).
fn market(text: &str) -> String {
    let upper = text.trim().to_uppercase();
    match upper.as_str() {
        "KRX" | "KOSPI" | "KOSDAQ" | "KONEX" | "코스피" | "코스닥" | "유가증권" => {
            "KR".into()
        }
        "NASDAQ" | "NASDAQGS" | "NASDAQGM" | "NMS" => "NASDAQ".into(),
        _ => upper,
    }
}

const MARKET_WORDS: &[&str] = &[
    "NASDAQ",
    "NYSE",
    "AMEX",
    "KRX",
    "KOSPI",
    "KOSDAQ",
    "LSE",
    "TSE",
    "HKEX",
    "SSE",
    "SZSE",
    "TWSE",
    "코스피",
    "코스닥",
];

/// 티커 바로 앞(같은 줄, 몇 글자 안)에 쓰인 거래소.
fn market_hint(text: &str, start: usize) -> Option<String> {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let before: String = text[line_start..start]
        .chars()
        .rev()
        .take(16)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let upper = before.to_uppercase();
    MARKET_WORDS
        .iter()
        .filter_map(|word| upper.rfind(&word.to_uppercase()).map(|at| (at, *word)))
        .max_by_key(|(at, _)| *at)
        .filter(|(at, word)| {
            let rest = upper[at + word.to_uppercase().len()..].trim();
            rest.is_empty() || rest == ":" || rest == "-"
        })
        .map(|(_, word)| market(word))
}

/// 찾은 위치가 든 문장을 120자 안으로 자른다.
fn evidence(text: &str, start: usize, end: usize) -> String {
    let stops = ['\n', '.', '!', '?', '。'];
    let from = text[..start].rfind(|c| stops.contains(&c)).map_or(0, |i| {
        i + text[i..].chars().next().map_or(1, char::len_utf8)
    });
    let to = text[end..]
        .find(|c| stops.contains(&c))
        .map_or(text.len(), |i| end + i);
    let sentence = text[from..to].trim();
    let chars = sentence.chars().count();
    if chars <= 120 {
        return sentence.to_owned();
    }
    let offset = text[from..start].trim_start().chars().count();
    let skip = offset.saturating_sub(50);
    let clipped: String = sentence.chars().skip(skip).take(120).collect();
    format!(
        "{}{}{}",
        if skip > 0 { "…" } else { "" },
        clipped,
        if skip + 120 < chars { "…" } else { "" }
    )
}

struct Hit {
    start: usize,
    end: usize,
    known: usize,
    reason: &'static str,
    rank: u8,
}

/// 같은 티커를 가진 대상 중 거래소 표시로 하나를 고른다. 고를 수 없으면 제안하지 않는다.
fn by_ticker(known: &[Known], ticker: &str, hint: Option<&str>) -> Option<usize> {
    let matches = known
        .iter()
        .enumerate()
        .filter(|(_, k)| !k.ticker.is_empty() && k.ticker.eq_ignore_ascii_case(ticker))
        .collect::<Vec<_>>();
    match hint {
        Some(hint) => {
            let chosen = matches
                .iter()
                .filter(|(_, k)| market(&k.exchange) == hint)
                .collect::<Vec<_>>();
            (chosen.len() == 1).then(|| chosen[0].0)
        }
        None => (matches.len() == 1).then(|| matches[0].0),
    }
}

fn ticker_hits(text: &str, known: &[Known], hits: &mut Vec<Hit>) {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let c = bytes[index];
        let prev = text[..index].chars().next_back();
        let boundary = prev.is_none_or(|p| !word_char(p) && p != '$');
        // $NVDA, $BRK.B
        if c == b'$' && prev.is_none_or(|p| !word_char(p)) {
            let rest = &text[index + 1..];
            let len = rest
                .char_indices()
                .take_while(|(i, ch)| {
                    ch.is_ascii_alphabetic() || (*i > 0 && (ch.is_ascii_digit() || *ch == '.'))
                })
                .count();
            let symbol = rest[..len].trim_end_matches('.');
            if !symbol.is_empty() && symbol.len() <= 10 {
                let end = index + 1 + symbol.len();
                let hint = market_hint(text, index);
                if let Some(k) = by_ticker(known, symbol, hint.as_deref()) {
                    hits.push(Hit {
                        start: index,
                        end,
                        known: k,
                        reason: "$ 표기",
                        rank: 0,
                    });
                }
            }
            index += 1 + len;
            continue;
        }
        // 6자리 종목코드
        if c.is_ascii_digit() && boundary {
            let len = text[index..].bytes().take_while(u8::is_ascii_digit).count();
            let next = text[index + len..].chars().next();
            if len == 6 && next.is_none_or(|n| !word_char(n) || hangul(n)) {
                let code = &text[index..index + len];
                if let Some(k) = by_ticker(known, code, Some("KR")) {
                    hits.push(Hit {
                        start: index,
                        end: index + len,
                        known: k,
                        reason: "종목코드",
                        rank: 1,
                    });
                }
            }
            index += len;
            continue;
        }
        // 대문자 티커
        if c.is_ascii_uppercase() && boundary {
            let len = text[index..]
                .bytes()
                .take_while(|b| b.is_ascii_uppercase() || *b == b'.')
                .count();
            let symbol = text[index..index + len].trim_end_matches('.');
            let next = text[index + symbol.len()..].chars().next();
            let clean = next.is_none_or(|n| !n.is_ascii_alphanumeric() && n != '_');
            if clean && (1..=5).contains(&symbol.len()) {
                let hint = market_hint(text, index);
                let short = symbol.len() <= 2;
                let common = COMMON.contains(&symbol);
                // 짧은 티커와 흔한 낱말은 거래소 표시가 있을 때만
                if (!short && !common) || hint.is_some() {
                    if let Some(k) = by_ticker(known, symbol, hint.as_deref()) {
                        hits.push(Hit {
                            start: index,
                            end: index + symbol.len(),
                            known: k,
                            reason: if hint.is_some() {
                                "거래소 · 티커"
                            } else {
                                "티커"
                            },
                            rank: 3,
                        });
                    }
                }
            }
            index += len.max(1);
            continue;
        }
        index += text[index..].chars().next().map_or(1, char::len_utf8);
    }
}

/// 이름이 낱말로 끝나는지: 뒤가 끝 · 기호 · 공백이거나 조사 하나 뒤에 끝나면 된다.
fn ends_cleanly(rest: &str, name_is_ascii: bool) -> bool {
    let Some(next) = rest.chars().next() else {
        return true;
    };
    if name_is_ascii && next.is_ascii_alphanumeric() {
        return false;
    }
    if !hangul(next) {
        return !next.is_alphanumeric();
    }
    PARTICLES.iter().any(|particle| {
        rest.strip_prefix(particle).is_some_and(|after| {
            after
                .chars()
                .next()
                .is_none_or(|c| !hangul(c) && !c.is_alphanumeric())
        })
    })
}

fn name_hits(text: &str, lower: &str, known: &[Known], hits: &mut Vec<Hit>) {
    for (index, k) in known.iter().enumerate() {
        let mut names = vec![(k.name.as_str(), "이름")];
        names.extend(k.aliases.iter().map(|alias| (alias.as_str(), "별칭")));
        for (name, reason) in names {
            let name = name.trim();
            let ascii = name.is_ascii();
            let length = name.chars().count();
            // 너무 짧은 이름은 다른 낱말 안에서 자주 겹친다.
            if length < 2 || (ascii && length < 3) {
                continue;
            }
            let needle = name.to_lowercase();
            let haystack = if ascii { lower } else { text };
            let mut from = 0;
            while let Some(found) = haystack[from..].find(if ascii { &needle } else { name }) {
                let start = from + found;
                let end = start + name.len();
                from = end;
                let prev = text[..start].chars().next_back();
                let starts = prev.is_none_or(|p| !word_char(p));
                if starts && ends_cleanly(&text[end..], ascii) {
                    hits.push(Hit {
                        start,
                        end,
                        known: index,
                        reason,
                        rank: 2,
                    });
                    break;
                }
            }
        }
    }
}

/// 본문에서 연결 후보를 찾는다. `linked`에 있는 대상은 빼고, 본문 앞쪽부터 순서대로 낸다.
pub fn suggest(text: &str, known: &[Known], linked: &[Target]) -> Vec<Suggestion> {
    let cut = text
        .char_indices()
        .nth(MAX_TEXT)
        .map_or(text.len(), |(i, _)| i);
    let text = &text[..cut];
    let lower = text.to_lowercase();
    // 소문자로 바꾸면 길이가 바뀌는 글자가 있으면 이름 위치를 믿을 수 없으므로 원문만 쓴다.
    let lower = if lower.len() == text.len() {
        lower
    } else {
        text.to_owned()
    };
    let mut hits = Vec::new();
    ticker_hits(text, known, &mut hits);
    name_hits(text, &lower, known, &mut hits);
    // 다른 대상의 더 긴 이름 안에 든 짧은 이름(예: "삼성" ⊂ "삼성전자")은 버린다.
    let spans = hits
        .iter()
        .map(|h| (h.start, h.end, h.known))
        .collect::<Vec<_>>();
    hits.retain(|h| {
        !spans.iter().any(|(s, e, k)| {
            *k != h.known && *s <= h.start && h.end <= *e && (e - s) > (h.end - h.start)
        })
    });
    hits.sort_by_key(|h| (h.rank, h.start));
    let mut result: Vec<Suggestion> = Vec::new();
    let mut order = Vec::new();
    for hit in hits {
        let k = &known[hit.known];
        let target = k.target.clone();
        if linked.contains(&target) || result.iter().any(|s| s.target == target) {
            continue;
        }
        order.push(hit.start);
        result.push(Suggestion {
            target,
            name: if k.ticker.is_empty() {
                k.name.clone()
            } else {
                format!("{} ({})", k.name, k.ticker)
            },
            reason: hit.reason,
            evidence: evidence(text, hit.start, hit.end),
        });
    }
    let mut paired = order.into_iter().zip(result).collect::<Vec<_>>();
    paired.sort_by_key(|(start, _)| *start);
    paired
        .into_iter()
        .map(|(_, s)| s)
        .take(MAX_SUGGESTIONS)
        .collect()
}

/// 앱 종목과 앱 종목이 아닌 인텔리전스 기업.
pub fn known(conn: &Connection) -> Result<Vec<Known>> {
    let mut all = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT id,name,ticker,coalesce(json_extract(json,'$.exchange'),''),
           coalesce(json_extract(json,'$.english_name'),''),coalesce(json_extract(json,'$.aliases'),'')
         FROM stocks WHERE deleted=0",
    )?;
    let rows = stmt.query_map([], |r| {
        let english: String = r.get(4)?;
        let aliases: String = r.get(5)?;
        let mut names = aliases
            .split([',', '，', ';'])
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty())
            .collect::<Vec<_>>();
        if !english.trim().is_empty() {
            names.insert(0, english.trim().to_owned());
        }
        Ok(Known {
            target: Target::Stock(r.get(0)?),
            name: r.get(1)?,
            ticker: r.get(2)?,
            exchange: r.get(3)?,
            aliases: names,
        })
    })?;
    for row in rows {
        all.push(row?);
    }
    let mut stmt = conn
        .prepare("SELECT id,name,ticker,exchange,aliases FROM intel_company WHERE stock IS NULL")?;
    let rows = stmt.query_map([], |r| {
        let aliases: String = r.get(4)?;
        Ok(Known {
            target: Target::Company(r.get(0)?),
            name: r.get(1)?,
            ticker: r.get(2)?,
            exchange: r.get(3)?,
            aliases: serde_json::from_str::<Vec<String>>(&aliases).unwrap_or_default(),
        })
    })?;
    for row in rows {
        all.push(row?);
    }
    Ok(all)
}

/// 자료에 이미 연결된 대상(직접 연결과 저장소의 기존 연결).
pub fn linked(conn: &Connection, kind: ItemKind, id: &str) -> Result<Vec<Target>> {
    let mut sql =
        String::from("SELECT target_kind,target FROM hub_link WHERE item_kind=?2 AND item_id=?1");
    sql.push_str(match kind {
        ItemKind::Intel => {
            " UNION SELECT 'company',rc.company FROM intel_report_company rc WHERE rc.item=?1
              UNION SELECT 'stock',c.stock FROM intel_report_company rc JOIN intel_company c ON c.id=rc.company
                WHERE rc.item=?1 AND c.stock IS NOT NULL"
        }
        ItemKind::Library => " UNION SELECT 'stock',stock FROM research_companies WHERE report=?1",
        ItemKind::Document => " UNION SELECT 'stock',stock_id FROM entity_links WHERE document_id=?1",
        ItemKind::Telegram => "",
    });
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params![id, kind.key()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut targets = Vec::new();
    for row in rows {
        let (k, v) = row?;
        targets.push(match k.as_str() {
            "stock" => Target::Stock(v),
            "company" => Target::Company(v),
            _ => Target::Topic(v),
        });
    }
    Ok(targets)
}

/// 자료 한 건의 본문으로 제안을 만든다. 초안(가져오기 미리보기)도 받는다.
pub fn for_item(conn: &Connection, kind: ItemKind, id: &str) -> Result<Vec<Suggestion>> {
    let sql = match kind {
        ItemKind::Intel => "SELECT title||char(10)||coalesce(saved_body,body) FROM intel_report WHERE id=?1",
        ItemKind::Library => {
            "SELECT coalesce(json_extract(meta,'$.title'),'')||char(10)||analysis FROM research_reports WHERE id=?1"
        }
        ItemKind::Document => "SELECT title||char(10)||body FROM documents WHERE id=?1",
        ItemKind::Telegram => "SELECT title||char(10)||markdown FROM telegram_entries WHERE id=?1",
    };
    let text: String = conn
        .query_row(sql, [id], |r| r.get(0))
        .optional()?
        .unwrap_or_default();
    Ok(suggest(&text, &known(conn)?, &linked(conn, kind, id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(id: &str, name: &str, ticker: &str, exchange: &str, aliases: &[&str]) -> Known {
        Known {
            target: Target::Stock(id.into()),
            name: name.into(),
            ticker: ticker.into(),
            exchange: exchange.into(),
            aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
        }
    }

    fn sample() -> Vec<Known> {
        vec![
            k("nvda", "엔비디아", "NVDA", "NASDAQ", &["NVIDIA"]),
            k("ai", "C3.ai", "AI", "NYSE", &[]),
            k("arm-us", "Arm Holdings", "ARM", "NASDAQ", &[]),
            k("arm-uk", "Arm Holdings plc", "ARM", "LSE", &[]),
            k("on", "온세미", "ON", "NASDAQ", &[]),
            k("samsung", "삼성전자", "005930", "KRX", &[]),
            k("samsung-short", "삼성", "", "", &[]),
            k("lg", "LG", "003550", "KOSPI", &[]),
            k("lges", "LG에너지솔루션", "373220", "KOSPI", &[]),
            k("all", "올스테이트", "ALL", "NYSE", &[]),
        ]
    }

    fn ids(text: &str) -> Vec<String> {
        suggest(text, &sample(), &[])
            .into_iter()
            .map(|s| match s.target {
                Target::Stock(id) | Target::Company(id) | Target::Topic(id) => id,
            })
            .collect()
    }

    #[test]
    fn dollar_tickers_and_codes() {
        assert_eq!(ids("오늘 $NVDA 가 올랐다."), ["nvda"]);
        assert_eq!(ids("$100 이상"), Vec::<String>::new());
        assert_eq!(ids("005930 실적"), ["samsung"]);
        assert_eq!(ids("1005930 숫자"), Vec::<String>::new());
        let s = suggest(
            "메모리 업황.\n$NVDA 는 데이터센터 매출이 늘었다.",
            &sample(),
            &[],
        );
        assert_eq!(s[0].reason, "$ 표기");
        assert_eq!(s[0].evidence, "$NVDA 는 데이터센터 매출이 늘었다");
    }

    #[test]
    fn common_words_and_short_tickers_need_a_market() {
        assert!(ids("AI 수요가 늘고 IT 투자가 ON 상태다").is_empty());
        assert!(ids("ALL IN 전략").is_empty());
        assert_eq!(ids("(NYSE: AI) 실적 발표"), ["ai"]);
        assert_eq!(ids("$AI 급등"), ["ai"]);
        assert_eq!(ids("NASDAQ:ON 매수"), ["on"]);
        // 소문자 낱말은 티커가 아니다.
        assert!(ids("all in, on time").is_empty());
    }

    #[test]
    fn same_ticker_on_two_markets_needs_the_market() {
        assert!(ids("ARM 실적이 좋았다").is_empty());
        assert!(ids("$ARM 실적").is_empty());
        assert_eq!(ids("NASDAQ: ARM 실적"), ["arm-us"]);
        assert_eq!(ids("LSE:ARM 실적"), ["arm-uk"]);
        assert!(ids("NYSE: ARM 실적").is_empty());
    }

    #[test]
    fn names_must_not_be_part_of_a_longer_name() {
        assert_eq!(ids("삼성전자가 HBM을 공급한다"), ["samsung"]);
        assert_eq!(ids("삼성의 전략"), ["samsung-short"]);
        assert_eq!(ids("LG에너지솔루션은 배터리 회사다"), ["lges"]);
        assert!(ids("신삼성전자 같은 이름").is_empty());
        assert_eq!(ids("NVIDIA reported"), ["nvda"]);
        assert!(ids("NVIDIAN is not a word").is_empty());
    }

    #[test]
    fn linked_targets_are_left_out_and_order_follows_text() {
        let found = suggest(
            "삼성전자와 $NVDA",
            &sample(),
            &[Target::Stock("nvda".into())],
        );
        assert_eq!(found.len(), 1);
        let both = ids("$NVDA 그리고 삼성전자");
        assert_eq!(both, ["nvda", "samsung"]);
    }

    #[test]
    fn strange_input_does_not_panic() {
        let long = "가".repeat(MAX_TEXT + 10) + "$NVDA";
        assert!(ids(&long).is_empty());
        let _ = ids("$\u{0}💥 İSTANBUL ẞ $ $$ $.. 0000000 LG");
        let _ = ids("");
    }
}

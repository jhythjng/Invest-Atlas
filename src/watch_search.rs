//! 관심 종목 · 보유 종목에 담을 상장 종목 찾기.
//!
//! 검색 대상은 KRX KIND 상장사 목록뿐이다. 이미 담은 종목을 거르는 검색이
//! 아니라 새 종목을 찾아 담는 검색이다. 종목명 · 종목코드의 앞부분이나 일부,
//! 한글 초성(예: ㅅㅅㅈㅈ)으로 찾고, 쉼표나 줄바꿈으로 나눈 여러 이름 ·
//! 코드는 정확히 맞는 종목을 한꺼번에 찾는다.
use crate::kind_catalog::Listing;
use std::collections::HashSet;

pub(crate) const LIMIT: usize = 12;

const INITIALS: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

/// Lower case without spaces, so "sk 하이닉스" finds "SK하이닉스".
fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// First consonants of the Hangul syllables; other characters stay.
fn initials(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c as u32 {
            code @ 0xAC00..=0xD7A3 => INITIALS[((code - 0xAC00) / 588) as usize],
            _ => c.to_ascii_lowercase(),
        })
        .collect()
}

fn only_initials(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| INITIALS.contains(&c))
}

fn rank(value: &str, query: &str) -> Option<u8> {
    if value == query {
        Some(0)
    } else if value.starts_with(query) {
        Some(1)
    } else if value.contains(query) {
        Some(2)
    } else {
        None
    }
}

/// Listings that match one name or code, best first: exact, then
/// prefix, then any part; shorter names first within each.
pub(crate) fn find<'l>(listings: &'l [Listing], query: &str, limit: usize) -> Vec<&'l Listing> {
    let query = fold(query);
    if query.is_empty() {
        return Vec::new();
    }
    let by_initials = only_initials(&query);
    let mut hits: Vec<(u8, usize, &Listing)> = listings
        .iter()
        .filter_map(|listing| {
            let score = if by_initials {
                rank(&initials(&listing.name), &query)
            } else {
                rank(&fold(&listing.name), &query)
                    .into_iter()
                    .chain(rank(&listing.ticker.to_lowercase(), &query))
                    .min()
            }?;
            Some((score, listing.name.chars().count(), listing))
        })
        .collect();
    hits.sort_by(|a, b| {
        (a.0, a.1, &a.2.name, &a.2.ticker).cmp(&(b.0, b.1, &b.2.name, &b.2.ticker))
    });
    hits.into_iter()
        .map(|(_, _, listing)| listing)
        .take(limit)
        .collect()
}

/// Several names or codes typed or pasted at once.
pub(crate) struct Batch<'l> {
    pub found: Vec<&'l Listing>,
    pub missing: Vec<String>,
}

/// The parts of a query that holds several companies: anything split by
/// commas, semicolons, tabs or line breaks, or two or more codes split
/// by spaces. One name or code gives `None`.
fn parts(query: &str) -> Option<Vec<&str>> {
    let separated = query.contains([',', ';', '\n', '\t', '，', '、']);
    let parts: Vec<&str> = if separated {
        query
            .split([',', ';', '\n', '\t', '，', '、'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect()
    } else {
        let words: Vec<&str> = query.split_whitespace().collect();
        let codes = words.len() > 1
            && words
                .iter()
                .all(|w| w.len() == 6 && w.chars().all(|c| c.is_ascii_alphanumeric()));
        if !codes {
            return None;
        }
        words
    };
    (separated || parts.len() > 1).then_some(parts)
}

/// Exact matches for a query that names several companies.
pub(crate) fn batch<'l>(listings: &'l [Listing], query: &str) -> Option<Batch<'l>> {
    let parts = parts(query)?;
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for part in parts {
        let key = fold(part);
        let hit = listings
            .iter()
            .find(|l| l.ticker.eq_ignore_ascii_case(part))
            .or_else(|| listings.iter().find(|l| fold(&l.name) == key));
        match hit {
            Some(listing) => {
                if seen.insert(listing.ticker.as_str()) {
                    found.push(listing);
                }
            }
            None => {
                if !missing.iter().any(|m: &String| fold(m) == key) {
                    missing.push(part.to_owned());
                }
            }
        }
    }
    Some(Batch { found, missing })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(name: &str, ticker: &str) -> Listing {
        Listing {
            name: name.into(),
            ticker: ticker.into(),
            exchange: "KOSPI".into(),
            industry: String::new(),
        }
    }

    fn market() -> Vec<Listing> {
        vec![
            listing("삼성전자", "005930"),
            listing("삼성전기", "009150"),
            listing("삼성SDI", "006400"),
            listing("SK하이닉스", "000660"),
            listing("NAVER", "035420"),
            listing("카카오", "035720"),
        ]
    }

    fn names(hits: &[&Listing]) -> Vec<String> {
        hits.iter().map(|l| l.name.clone()).collect()
    }

    #[test]
    fn names_codes_and_initials_find_listings_best_first() {
        let market = market();
        assert_eq!(names(&find(&market, "삼성전자", LIMIT)), ["삼성전자"]);
        assert_eq!(
            names(&find(&market, "삼성", LIMIT)),
            ["삼성전기", "삼성전자", "삼성SDI"]
        );
        assert_eq!(names(&find(&market, "00593", LIMIT)), ["삼성전자"]);
        assert_eq!(names(&find(&market, "sk 하이", LIMIT)), ["SK하이닉스"]);
        assert_eq!(names(&find(&market, "ㅅㅅㅈㅈ", LIMIT)), ["삼성전자"]);
        assert_eq!(names(&find(&market, "ㅋㅋㅇ", LIMIT)), ["카카오"]);
        assert_eq!(names(&find(&market, "naver", LIMIT)), ["NAVER"]);
        assert!(find(&market, "  ", LIMIT).is_empty());
        assert_eq!(find(&market, "삼성", 2).len(), 2);
    }

    #[test]
    fn several_names_or_codes_resolve_exactly_and_report_the_rest() {
        let market = market();
        assert!(batch(&market, "삼성전자").is_none());
        assert!(batch(&market, "삼성 전자").is_none());
        let pasted = batch(&market, "삼성전자, 000660\n카카오; 삼성, 005930, 없는회사").unwrap();
        assert_eq!(names(&pasted.found), ["삼성전자", "SK하이닉스", "카카오"]);
        assert_eq!(pasted.missing, ["삼성", "없는회사"]);
        let codes = batch(&market, "005930 000660  035420").unwrap();
        assert_eq!(names(&codes.found), ["삼성전자", "SK하이닉스", "NAVER"]);
        let single = batch(&market, "naver,").unwrap();
        assert_eq!(names(&single.found), ["NAVER"]);
    }
}

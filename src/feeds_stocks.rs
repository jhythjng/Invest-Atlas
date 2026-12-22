//! 텔레 블로그 글에서 관심 · 보유 종목을 찾는다. 이 PC에서 글자만 견주며 아무것도 보내지 않는다.
use crate::{
    domain::Stock,
    feeds::{Feed, Post},
};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

/// 뒤에 붙어도 같은 종목을 가리키는 말.
const NOUNS: [&str; 9] = [
    "주가",
    "주식",
    "주주",
    "실적",
    "관련주",
    "공시",
    "목표가",
    "목표주가",
    "우선주",
];
/// 조사와 어미. 이 밖의 글자가 이어지면 다른 낱말이다 (`LG`와 `LG에너지솔루션`).
const PARTICLES: [&str; 52] = [
    "은",
    "는",
    "이",
    "가",
    "을",
    "를",
    "의",
    "에",
    "와",
    "과",
    "도",
    "로",
    "으로",
    "만",
    "랑",
    "이랑",
    "에서",
    "에게",
    "에도",
    "에는",
    "한테",
    "까지",
    "부터",
    "보다",
    "처럼",
    "같은",
    "마저",
    "조차",
    "이나",
    "나",
    "라는",
    "이라는",
    "라고",
    "란",
    "이란",
    "인",
    "다",
    "이다",
    "입니다",
    "였다",
    "며",
    "이며",
    "고",
    "이고",
    "및",
    "등",
    "측",
    "향",
    "외",
    "님",
    "이야",
    "야",
];
/// 흔한 낱말과 같은 종목 이름. `#대상` · `대상(001680)`처럼 종목으로 적었을 때만 센다.
const COMMON: [&str; 14] = [
    "대상",
    "전방",
    "남성",
    "한창",
    "선진",
    "국보",
    "동방",
    "신원",
    "화신",
    "서연",
    "진도",
    "삼천리",
    "미래",
    "사조",
];

struct Term {
    chars: Vec<char>,
    stock: u16,
    /// 대문자까지 같아야 한다 (티커와 짧은 영문 이름).
    exact: bool,
    common: bool,
}

/// 찾을 이름들. 첫 글자로 나눠 두고 긴 이름부터 견준다.
#[derive(Default)]
pub(crate) struct Names {
    terms: HashMap<char, Vec<Term>>,
    /// 첫 글자가 될 수 있는 글자의 비트. 대부분의 글자를 여기서 거른다.
    first: Vec<u64>,
    /// (종목 ID, 이름)
    pub stocks: Vec<(String, String)>,
    stamp: u64,
}

fn listed(stock: &Stock) -> bool {
    !stock.deleted && !stock.unlisted && !stock.name.trim().is_empty()
}

fn stamp(stocks: &[Stock]) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for stock in stocks.iter().filter(|stock| listed(stock)) {
        (
            &stock.id,
            &stock.name,
            &stock.ticker,
            &stock.aliases,
            &stock.english_name,
        )
            .hash(&mut hash);
    }
    // 0은 아직 만들지 않은 상태.
    hash.finish() | 1
}

fn hangul(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// `SK하이닉스`를 `SK 하이닉스`로도 찾게, 영문과 한글이 만나는 곳을 띄운 꼴.
fn spaced(name: &str) -> Option<String> {
    let mut out = String::new();
    let mut last = None;
    let mut split = false;
    for c in name.chars() {
        if last.is_some_and(|last: char| last.is_ascii_alphanumeric()) && hangul(c) {
            out.push(' ');
            split = true;
        }
        out.push(c);
        last = Some(c);
    }
    split.then_some(out)
}

/// `Tesla, Inc.` → `Tesla`.
fn company(name: &str) -> &str {
    let mut name = name.trim();
    loop {
        let trimmed = name.trim_end_matches([' ', ',', '.']);
        let cut = [
            " inc",
            " corp",
            " corporation",
            " co",
            " ltd",
            " limited",
            " plc",
            " company",
        ]
        .iter()
        .find_map(|tail| {
            let at = trimmed.len().checked_sub(tail.len())?;
            let end = trimmed.get(at..)?;
            end.eq_ignore_ascii_case(tail).then(|| &trimmed[..at])
        });
        match cut {
            Some(rest) => name = rest,
            None => return trimmed,
        }
    }
}

/// 이름 바로 뒤에 붙은 한글이 조사 · 어미뿐인지.
fn trailing(run: &str) -> bool {
    let particles = |run: &str| {
        run.is_empty()
            || PARTICLES.iter().any(|word| {
                run.strip_prefix(word)
                    .is_some_and(|rest| rest.is_empty() || PARTICLES.contains(&rest))
            })
    };
    particles(run)
        || NOUNS
            .iter()
            .any(|noun| run.strip_prefix(noun).is_some_and(particles))
}

impl Names {
    fn new(stocks: &[Stock], stamp: u64) -> Self {
        let mut names = Self {
            first: vec![0; 1024],
            stamp,
            ..Self::default()
        };
        for stock in stocks.iter().filter(|stock| listed(stock)) {
            let Ok(slot) = u16::try_from(names.stocks.len()) else {
                break;
            };
            names
                .stocks
                .push((stock.id.clone(), stock.name.trim().to_owned()));
            names.add(stock.name.trim(), slot, false);
            for alias in stock.aliases.split([',', ';', '/', '\n']) {
                names.add(alias.trim(), slot, false);
            }
            names.add(company(&stock.english_name), slot, false);
            // 005930, TSLA. 짧은 티커(`T`, `GE`)는 다른 말과 겹쳐 찾지 않는다.
            let ticker = stock.ticker.trim().split('.').next().unwrap_or("");
            let code = ticker.len() == 6 && ticker.bytes().any(|b| b.is_ascii_digit());
            let letters = ticker.len() >= 3 && ticker.bytes().all(|b| b.is_ascii_uppercase());
            if code || letters {
                names.add(ticker, slot, true);
            }
        }
        for terms in names.terms.values_mut() {
            terms.sort_by_key(|term| std::cmp::Reverse(term.chars.len()));
        }
        names
    }

    fn add(&mut self, name: &str, stock: u16, exact: bool) {
        let count = name.chars().count();
        if count < 2 {
            return;
        }
        let exact = exact || (count <= 3 && name.is_ascii());
        for form in [Some(name.to_owned()), spaced(name)].into_iter().flatten() {
            let chars: Vec<char> = form
                .chars()
                .map(|c| if exact { c } else { c.to_ascii_lowercase() })
                .collect();
            let first = chars[0];
            let mut starts = vec![first];
            if !exact && first.is_ascii_lowercase() {
                starts.push(first.to_ascii_uppercase());
            }
            for start in starts {
                let code = start as usize;
                if code < 65536 {
                    self.first[code / 64] |= 1 << (code % 64);
                }
                self.terms.entry(start).or_default().push(Term {
                    chars: chars.clone(),
                    stock,
                    exact,
                    common: COMMON.contains(&name),
                });
            }
        }
    }

    fn scan(&self, text: &str, found: &mut Vec<u16>) {
        let mut before = None;
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let code = c as usize;
            let start = code < 65536 && self.first[code / 64] & (1 << (code % 64)) != 0;
            // 낱말의 첫머리에서만 본다.
            let open = before.is_none_or(|b: char| !hangul(b) && !b.is_ascii_alphanumeric());
            if start && open {
                if let Some((stock, length)) = self.at(rest, before) {
                    if !found.contains(&stock) {
                        found.push(stock);
                    }
                    before = rest[..length].chars().next_back();
                    rest = &rest[length..];
                    continue;
                }
            }
            before = Some(c);
            rest = &rest[c.len_utf8()..];
        }
    }

    /// `text`의 첫머리에 있는 가장 긴 이름: 종목과 이름의 바이트 길이.
    fn at(&self, text: &str, before: Option<char>) -> Option<(u16, usize)> {
        let first = text.chars().next()?;
        self.terms.get(&first)?.iter().find_map(|term| {
            let mut length = 0;
            let mut chars = text.chars();
            for want in &term.chars {
                let c = chars.next()?;
                let same = if term.exact {
                    c == *want
                } else {
                    c.to_ascii_lowercase() == *want
                };
                if !same {
                    return None;
                }
                length += c.len_utf8();
            }
            let after = &text[length..];
            let next = after.chars().next();
            if next.is_some_and(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            if term.common && before != Some('#') && next != Some('(') {
                return None;
            }
            let end = after.find(|c| !hangul(c)).unwrap_or(after.len());
            trailing(&after[..end]).then_some((term.stock, length))
        })
    }

    /// 글에 나온 종목들, 나온 순서대로.
    pub fn find(&self, post: &Post) -> Vec<u16> {
        let mut found = Vec::new();
        if self.stocks.is_empty() {
            return found;
        }
        for text in [&post.title, &post.text, &post.category] {
            self.scan(text, &mut found);
        }
        for tag in &post.tags {
            self.scan(tag, &mut found);
        }
        if let Some(preview) = &post.preview {
            self.scan(&preview.title, &mut found);
            self.scan(&preview.description, &mut found);
        }
        found
    }
}

/// 한 구독에서 종목이 나온 글들: (글 자리, 종목들).
pub(crate) type Hits = Vec<(u32, Vec<u16>)>;

/// 받아 둔 글 전체에서 찾은 결과. 글이 바뀐 구독만 다시 읽는다.
#[derive(Default)]
pub(crate) struct Mentions {
    pub names: Names,
    seen: HashMap<String, (Arc<Feed>, Hits)>,
    /// 결과가 바뀔 때마다 오른다.
    pub version: u64,
    checked: Option<(u64, u64)>,
}

/// 한 프레임에 글을 읽는 시간. 처음 여는 수백 곳은 여러 프레임에 나눠 읽는다.
const BUDGET: Duration = Duration::from_millis(5);

impl Mentions {
    /// 바뀐 구독을 다시 읽는다. 아직 남았으면 참.
    pub fn update(
        &mut self,
        stocks: &[Stock],
        feeds: &HashMap<String, Arc<Feed>>,
        generation: u64,
    ) -> bool {
        let stamp = stamp(stocks);
        if self.checked == Some((stamp, generation)) {
            return false;
        }
        if self.names.stamp != stamp {
            self.names = Names::new(stocks, stamp);
            self.seen.clear();
            self.version += 1;
        }
        let before = self.seen.len();
        self.seen.retain(|key, _| feeds.contains_key(key));
        let mut changed = self.seen.len() != before;
        let mut left = false;
        if !self.names.stocks.is_empty() {
            let started = Instant::now();
            for (key, feed) in feeds {
                if self
                    .seen
                    .get(key)
                    .is_some_and(|(known, _)| Arc::ptr_eq(known, feed))
                {
                    continue;
                }
                if started.elapsed() > BUDGET {
                    left = true;
                    break;
                }
                let hits: Hits = feed
                    .posts
                    .iter()
                    .enumerate()
                    .filter_map(|(index, post)| {
                        let found = self.names.find(post);
                        (!found.is_empty()).then_some((index as u32, found))
                    })
                    .collect();
                changed |= !hits.is_empty() || self.seen.contains_key(key);
                self.seen.insert(key.clone(), (Arc::clone(feed), hits));
            }
        }
        if changed {
            self.version += 1;
        }
        if !left {
            self.checked = Some((stamp, generation));
        }
        left
    }

    /// 한 구독에서 종목이 나온 글들과, 그 자리가 가리키는 글 묶음.
    pub fn of(&self, key: &str) -> Option<(&Arc<Feed>, &Hits)> {
        self.seen
            .get(key)
            .filter(|(_, hits)| !hits.is_empty())
            .map(|(feed, hits)| (feed, hits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock(name: &str, ticker: &str) -> Stock {
        Stock {
            id: name.into(),
            name: name.into(),
            ticker: ticker.into(),
            ..Stock::default()
        }
    }

    fn found(stocks: &[Stock], text: &str) -> Vec<String> {
        let names = Names::new(stocks, 1);
        let post = Post {
            text: text.into(),
            ..Post::default()
        };
        names
            .find(&post)
            .into_iter()
            .map(|slot| names.stocks[usize::from(slot)].0.clone())
            .collect()
    }

    #[test]
    fn names_are_found_with_particles_but_not_inside_other_names() {
        let stocks = [
            stock("LG", "003550"),
            stock("삼성전자", "005930"),
            stock("SK하이닉스", "000660"),
            stock("대상", "001680"),
            stock("현대차", "005380"),
        ];
        assert_eq!(found(&stocks, "삼성전자는 오늘 올랐다"), ["삼성전자"]);
        assert_eq!(found(&stocks, "삼성전자주가가 어디까지"), ["삼성전자"]);
        assert_eq!(found(&stocks, "#삼성전자 (005930) 점검"), ["삼성전자"]);
        assert_eq!(found(&stocks, "종목코드 000660"), ["SK하이닉스"]);
        assert_eq!(
            found(&stocks, "SK 하이닉스와 sk하이닉스, 삼성전자"),
            ["SK하이닉스", "삼성전자"]
        );
        assert_eq!(found(&stocks, "LG의 지분"), ["LG"]);
        for text in [
            "LG에너지솔루션 수주",
            "LG전자 실적",
            "삼성전자우 배당",
            "현대차증권 리포트",
            "뉴삼성전자",
            "1000660원",
            "투자 대상으로 본다",
            "",
        ] {
            assert!(found(&stocks, text).is_empty(), "{text}");
        }
        assert_eq!(found(&stocks, "대상(001680) 목표가"), ["대상"]);
    }

    #[test]
    fn foreign_companies_are_found_by_name_and_ticker() {
        let mut tesla = stock("테슬라", "TSLA");
        tesla.english_name = "Tesla, Inc.".into();
        let stocks = [tesla, stock("AT&T", "T")];
        for text in ["TSLA 급등", "tesla deliveries", "테슬라가 반등"] {
            assert_eq!(found(&stocks, text), ["테슬라"], "{text}");
        }
        assert!(found(&stocks, "teslas T tsla").is_empty());
    }

    #[test]
    fn only_listed_stocks_and_changed_feeds_are_read() {
        let mut gone = stock("가상전자", "");
        gone.unlisted = true;
        let mut stocks = vec![stock("가온소재", ""), gone];
        let feed = |text: &str| {
            Arc::new(Feed {
                posts: vec![Post {
                    text: text.into(),
                    ..Post::default()
                }],
                ..Feed::default()
            })
        };
        let mut feeds = HashMap::from([
            ("a".to_owned(), feed("가온소재 수주")),
            ("b".to_owned(), feed("가상전자 수주")),
        ]);
        let mut mentions = Mentions::default();
        assert!(!mentions.update(&stocks, &feeds, 1));
        assert_eq!(*mentions.of("a").expect("found").1, [(0, vec![0])]);
        assert!(mentions.of("b").is_none());
        let version = mentions.version;
        mentions.update(&stocks, &feeds, 1);
        assert_eq!(mentions.version, version);
        stocks[1].unlisted = false;
        mentions.update(&stocks, &feeds, 1);
        assert!(mentions.of("b").is_some() && mentions.version > version);
        feeds.remove("b");
        mentions.update(&stocks, &feeds, 2);
        assert!(mentions.of("b").is_none());
    }
}

use super::store::{saved_sources, Filter};
use anyhow::Result;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use rusqlite::Connection;

pub(crate) const LABELS: [&str; 5] = ["매크로·시장", "산업", "기업", "투자 포인트", "기타 리서치"];

#[derive(Default)]
pub(crate) struct Briefing {
    pub date: String,
    pub batch: String,
    pub title: String,
    pub author: String,
    pub topics: [Option<Excerpt>; LABELS.len()],
}

pub(crate) struct Excerpt {
    pub batch: String,
    pub heading: String,
    pub text: String,
}

pub(crate) fn load(conn: &Connection) -> Result<Briefing> {
    let saved = saved_sources(conn, &Filter::default())?;
    let Some(latest) = saved.first() else {
        return Ok(Briefing::default());
    };
    let mut briefing = Briefing {
        date: latest.date.clone(),
        batch: latest.batch.clone(),
        title: latest.title.clone(),
        author: latest.author.clone(),
        ..Default::default()
    };
    let mut reports = conn.prepare(
        "SELECT title, substr(COALESCE(saved_body,body),1,100000) AS body
        FROM intel_report WHERE source=? AND state='saved' ORDER BY ordinal",
    )?;
    // Prefer the latest day's saved text. Read only enough to populate the briefing.
    for source in saved
        .iter()
        .take_while(|r| r.date == briefing.date)
        .take(12)
    {
        let bodies = reports.query_map([&source.batch], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for body in bodies {
            let (title, body) = body?;
            collect(&mut briefing.topics, &source.batch, &title, &body);
            if briefing.topics[..4].iter().all(Option::is_some) {
                return Ok(briefing);
            }
        }
    }
    Ok(briefing)
}

fn category(heading: &str) -> Option<usize> {
    let heading = heading.to_lowercase();
    if heading.contains("일간 종합 투자 리서치") || heading == "global investment intelligence"
    {
        return None;
    }
    [
        &[
            "매크로",
            "금리",
            "물가",
            "인플레이션",
            "환율",
            "중앙은행",
            "유동성",
            "경제",
            "시장",
            "증시",
            "macro",
            "rates",
        ][..],
        &[
            "산업",
            "공급망",
            "반도체",
            "배터리",
            "에너지",
            "정제",
            "업종",
            "sector",
            "industry",
        ][..],
        &[
            "기업",
            "종목",
            "주가",
            "실적",
            "기업별",
            "company",
            "equity",
            "earnings",
        ][..],
        &[
            "위험",
            "투자",
            "가설",
            "일정",
            "검증",
            "watchlist",
            "risk",
            "catalyst",
        ][..],
    ]
    .iter()
    .position(|words| words.iter().any(|word| heading.contains(word)))
}

fn ignored_section(heading: &str) -> bool {
    let heading = heading.to_lowercase();
    [
        "출처",
        "차트 데이터",
        "자료 규격",
        "sources",
        "references",
        "chart data",
    ]
    .iter()
    .any(|name| heading.starts_with(name))
}

pub(crate) fn collect(topics: &mut [Option<Excerpt>; 5], batch: &str, title: &str, body: &str) {
    enum Block {
        Heading(HeadingLevel),
        Paragraph,
        ListItem,
    }
    let mut capture = None;
    let mut buffer = String::new();
    let mut headings = Vec::<(HeadingLevel, String)>::new();
    for event in Parser::new_ext(body, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => capture = Some(Block::Heading(level)),
            Event::Start(Tag::Paragraph) if capture.is_none() => capture = Some(Block::Paragraph),
            Event::Start(Tag::Item) if capture.is_none() => capture = Some(Block::ListItem),
            Event::Text(value) | Event::Code(value) if capture.is_some() => {
                let remaining = 560_usize.saturating_sub(buffer.len());
                buffer.extend(value.chars().take(remaining));
            }
            Event::SoftBreak | Event::HardBreak if capture.is_some() => buffer.push(' '),
            Event::End(end) => {
                let done = matches!(
                    (&capture, end),
                    (Some(Block::Heading(_)), TagEnd::Heading(_))
                        | (Some(Block::Paragraph), TagEnd::Paragraph)
                        | (Some(Block::ListItem), TagEnd::Item)
                );
                if !done {
                    continue;
                }
                let value = buffer.split_whitespace().collect::<Vec<_>>().join(" ");
                buffer.clear();
                if let Some(Block::Heading(level)) = capture.take() {
                    headings.retain(|(ancestor, _)| *ancestor < level);
                    headings.push((level, value));
                    continue;
                }
                if value.chars().count() < 12
                    || value.starts_with("작성일")
                    || value.starts_with("분석 기준일")
                    || headings.iter().any(|(_, h)| ignored_section(h))
                {
                    continue;
                }
                let tagged = value
                    .split_once(':')
                    .filter(|(label, _)| label.chars().count() <= 22)
                    .and_then(|(label, _)| category(label).map(|i| (i, label)));
                let (index, heading) = tagged
                    .or_else(|| {
                        headings
                            .iter()
                            .rev()
                            .find_map(|(_, h)| category(h).map(|index| (index, h.as_str())))
                    })
                    .or_else(|| category(title).map(|index| (index, title)))
                    .unwrap_or((4, title));
                if topics[index].is_none() {
                    topics[index] = Some(Excerpt {
                        batch: batch.into(),
                        heading: heading.into(),
                        text: if value.chars().count() > 115 {
                            value
                                .chars()
                                .take(115)
                                .chain(std::iter::once('…'))
                                .collect()
                        } else {
                            value
                        },
                    });
                }
            }
            _ => {}
        }
    }
}

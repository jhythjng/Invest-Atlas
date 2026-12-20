use super::model::*;
use crate::{
    database::Database,
    domain::{id, now, Document, Kind, Stock},
    library::store as library,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::PathBuf};

pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version == 3 {
        let tx = conn.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        for path in TAXONOMY {
            add_industry(&tx, path)?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO schema_migrations VALUES (4,?1)",
            [now()],
        )?;
        tx.pragma_update(None, "user_version", 4)?;
        tx.commit()?;
    }
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version == 4 {
        let tx = conn.transaction()?;
        tx.execute_batch(include_str!("separate.sql"))?;
        tx.execute("INSERT INTO schema_migrations VALUES(5,?1)", [now()])?;
        tx.pragma_update(None, "user_version", 5)?;
        tx.commit()?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Input {
    pub name: String,
    pub text: String,
    pub json_only: bool,
}
pub fn stage(db: &mut Database, inputs: Vec<Input>) -> Result<Vec<String>> {
    stage_inputs(db, inputs, false)
}

pub fn stage_daily(db: &mut Database, inputs: Vec<Input>) -> Result<Vec<String>> {
    stage_inputs(db, inputs, true)
}

fn stage_inputs(
    db: &mut Database,
    inputs: Vec<Input>,
    retry_discarded: bool,
) -> Result<Vec<String>> {
    ensure!(
        !inputs.is_empty() && inputs.len() <= MAX_REPORTS,
        "한 번에 1~200개 파일을 가져올 수 있습니다."
    );
    ensure!(
        inputs.iter().map(|x| x.text.len()).sum::<usize>() <= MAX_SOURCE,
        "가져오기 합계가 12 MiB를 초과합니다."
    );
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut batches = Vec::new();
    let mut count = 0;
    for input in inputs {
        let hash = digest(&input.text);
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM intel_source WHERE digest=?1",
                [&hash],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            if !batches.contains(&existing) {
                count += tx.query_row(
                    "SELECT count(*) FROM intel_report WHERE source=?1",
                    [&existing],
                    |r| r.get::<_, usize>(0),
                )?;
                ensure!(
                    count <= MAX_REPORTS,
                    "한 번에 최대 200건을 가져올 수 있습니다."
                );
                if retry_discarded {
                    let discarded = tx
                        .prepare("SELECT id FROM intel_report WHERE source=?1 AND state='discarded' ORDER BY ordinal")?
                        .query_map([&existing], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    for item in discarded {
                        change_draft_state(&tx, &item, true)?;
                    }
                }
                repair_previous_drafts(&tx, &existing, &input, retry_discarded)?;
                batches.push(existing);
            }
            continue;
        }
        let parsed = parse_source(&input, retry_discarded)?;
        // 이미 저장한 X 게시물만 다시 붙여 넣었으면 새 행 없이 저장된 글을 연다.
        if !parsed.reports.is_empty() {
            let saved = parsed
                .reports
                .iter()
                .map(|c| crate::hub::store::saved_x_batch(&tx, &c.research.report_id))
                .collect::<Result<Vec<_>>>()?;
            if saved.iter().all(Option::is_some) {
                for batch in saved.into_iter().flatten() {
                    if !batches.contains(&batch) {
                        batches.push(batch);
                    }
                }
                continue;
            }
        }
        count += parsed.reports.len();
        ensure!(
            count <= MAX_REPORTS,
            "한 번에 최대 200건을 가져올 수 있습니다."
        );
        let batch = id();
        tx.execute("INSERT INTO intel_source (id,digest,name,original,external_id,created) VALUES (?1,?2,?3,?4,?5,?6)",
            params![batch,hash,input.name,input.text,parsed.external_id,now()])?;
        for (index, entry) in parsed.reports.into_iter().enumerate() {
            let item = id();
            let mut data = entry.research;
            if entry.error.is_empty() {
                classify_draft(&tx, &mut data)?;
            }
            tx.execute("INSERT INTO intel_report (id,source,ordinal,title,body,meta,digest,external_id,error,imported) VALUES (?1,?2,?3,?4,?5,'{}','',?6,?7,?8)",
                params![item,batch,index,data.title,data.body,data.report_id,entry.error,now()])?;
            write_draft(&tx, &item, data, &entry.error)?;
            log(&tx, &item, "수신", "")?;
        }
        batches.push(batch);
    }
    tx.commit()?;
    Ok(batches)
}
/// 저장 전 초안의 출처(종류, 계정, 모델, 프롬프트, 게시일)를 고친다.
pub fn update_draft_origin(
    db: &mut Database,
    item: &str,
    origin: &crate::hub::store::Origin,
) -> Result<()> {
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (state, error): (String, String) = tx.query_row(
        "SELECT state,error FROM intel_report WHERE id=?1",
        [item],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(
        state == "draft" && error.is_empty(),
        "저장 전 리서치만 출처를 고칠 수 있습니다."
    );
    let mut data = load_research(&tx, item)?;
    crate::hub::store::apply_origin(&mut data, origin);
    data.validate()?;
    write_draft(&tx, item, data, "")?;
    log(&tx, item, "출처 수정", "")?;
    tx.commit()?;
    Ok(())
}

fn parse_source(input: &Input, daily: bool) -> Result<Parsed> {
    if daily {
        super::import::parse_daily(&input.text, input.json_only)
    } else {
        parse(&input.text, input.json_only)
    }
}

fn repair_previous_drafts(
    conn: &Connection,
    batch: &str,
    input: &Input,
    daily: bool,
) -> Result<()> {
    let pending = conn.prepare("SELECT ordinal,id FROM intel_report WHERE source=?1 AND state='draft' AND error<>'' ORDER BY ordinal")?
        .query_map([batch],|r|Ok((r.get::<_,usize>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if pending.is_empty() {
        return Ok(());
    }
    let count = conn.query_row(
        "SELECT count(*) FROM intel_report WHERE source=?1",
        [batch],
        |r| r.get::<_, usize>(0),
    )?;
    let mut parsed = parse_source(input, daily && count == 1)?;
    if parsed.reports.len() != count {
        return Ok(());
    }
    for (position, id) in pending {
        if let Some(candidate) = parsed
            .reports
            .get_mut(position)
            .filter(|c| c.error.is_empty())
        {
            let mut data = std::mem::take(&mut candidate.research);
            classify_draft(conn, &mut data)?;
            write_draft(conn, &id, data, "")?;
        }
    }
    Ok(())
}

fn classify_draft(conn: &Connection, data: &mut Research) -> Result<()> {
    let stocks = stocks(conn)?;
    let records = all_companies(conn)?;
    let text = searchable_body(&data.title, &data.body);
    for company in &mut data.companies {
        if !company.exchange.is_empty() || !company.ticker.is_empty() {
            continue;
        }
        let raw = company.name.trim();
        let (market, ticker) = raw
            .split_once(':')
            .map_or(("", raw), |(market, ticker)| (market.trim(), ticker.trim()));
        let matches = stocks
            .iter()
            .filter(|stock| {
                !stock.ticker.is_empty()
                    && stock.ticker.eq_ignore_ascii_case(ticker)
                    && (market.is_empty() || exchange(&stock.exchange) == exchange(market))
            })
            .collect::<Vec<_>>();
        if let [stock] = matches.as_slice() {
            company.name.clone_from(&stock.name);
            company.ticker.clone_from(&stock.ticker);
            company.exchange.clone_from(&stock.exchange);
        } else if matches.len() > 1 {
            // Preserve the input label for inspection while preventing an ambiguous stock match.
            company.ticker = ticker.to_owned();
        }
    }
    if data.companies.is_empty() {
        for stock in &stocks {
            let code = stock.ticker.to_lowercase();
            let named = std::iter::once(stock.name.as_str())
                .chain(std::iter::once(stock.english_name.as_str()))
                .chain(stock.aliases.split([',', ';']))
                .map(|s| s.trim().to_lowercase())
                .any(|name| name.chars().count() >= 2 && contains_term(&text, &name));
            let exact_code = !code.is_empty()
                && (text.contains(&format!("(${code})"))
                    || text.contains(&format!("({code})"))
                    || text.contains(&format!("${code} "))
                    || text.contains(&format!("{}:{code}", stock.exchange.to_lowercase())))
                && stocks
                    .iter()
                    .filter(|s| s.ticker.eq_ignore_ascii_case(&code))
                    .count()
                    == 1;
            let unique_name = named
                && stocks
                    .iter()
                    .filter(|s| s.name.eq_ignore_ascii_case(&stock.name))
                    .count()
                    == 1
                && records
                    .iter()
                    .filter(|c| {
                        c.identity.name.eq_ignore_ascii_case(&stock.name)
                            && c.stock.as_deref() != Some(&stock.id)
                    })
                    .count()
                    == 0;
            if unique_name || exact_code {
                data.companies.push(Company {
                    name: stock.name.clone(),
                    exchange: stock.exchange.clone(),
                    ticker: stock.ticker.clone(),
                    ..Company::default()
                });
                if data.companies.len() == 100 {
                    break;
                }
            }
        }
    }
    if !data.industries.is_empty() {
        return Ok(());
    }
    let keys: BTreeSet<_> = data
        .keywords
        .iter()
        .map(|x| x.trim().to_lowercase())
        .collect();
    let mut paths = BTreeSet::new();
    let title = data.title.to_lowercase();
    let mut industries = conn.prepare("SELECT path FROM intel_industry")?;
    for result in industries.query_map([], |r| r.get::<_, String>(0))? {
        let path = result?;
        let keyword = path.rsplit('/').next().unwrap_or_default().to_lowercase();
        if keys.contains(&keyword)
            || (keyword.chars().count() >= 3 && contains_term(&title, &keyword))
        {
            paths.insert(path);
        }
    }
    for c in &data.companies {
        let paths_for_company = match company_match(c, &records, &stocks) {
            Match::Existing(r) => conn
                .prepare("SELECT path FROM intel_company_industry WHERE company=?1")?
                .query_map([&r.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
            Match::Stock(s) if industry_path(&s.industry).is_ok() => vec![s.industry.clone()],
            _ => Vec::new(),
        };
        paths.extend(paths_for_company);
    }
    if !paths.is_empty() {
        data.extra.insert(
            "classification_basis".into(),
            json!("정확히 일치한 키워드 또는 기존 기업 분류"),
        );
        data.industries = paths.into_iter().collect();
    }
    Ok(())
}
fn searchable_body(title: &str, body: &str) -> String {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let mut text = title.to_owned();
    let mut code = false;
    for event in Parser::new(body) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(fragment) if !code => {
                text.push(' ');
                text.push_str(&fragment);
            }
            _ => {}
        }
    }
    text.to_lowercase()
}
fn contains_term(text: &str, term: &str) -> bool {
    text.match_indices(term).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + term.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn item_digest(data: &Research) -> String {
    let body = data.rendered_body().replace("\r\n", "\n");
    if body.trim().is_empty() {
        let mut structured = data.clone();
        structured.report_id.clear();
        structured.extra.remove("batch_id");
        digest(&serde_json::to_string(&structured).expect("JSON research"))
    } else {
        let sources: BTreeSet<_> = data
            .sources
            .iter()
            .map(|s| source_key(&s.url))
            .filter(|s| !s.is_empty())
            .collect();
        if sources.is_empty() {
            digest(body.trim())
        } else {
            digest(&format!("{}\n{:?}", body.trim(), sources))
        }
    }
}
fn source_key(value: &str) -> String {
    let raw = value.trim().split('#').next().unwrap_or_default();
    let Some((scheme, rest)) = raw.split_once("://") else {
        return String::new();
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return String::new();
    }
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(split);
    if host.is_empty() {
        return String::new();
    }
    format!(
        "{}://{}{}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase(),
        path.trim_end_matches('/')
    )
}
pub(crate) fn title_tokens(title: &str) -> BTreeSet<[char; 3]> {
    let letters = title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<Vec<_>>();
    letters.windows(3).map(|w| [w[0], w[1], w[2]]).collect()
}
pub(crate) fn similar_title(a: &BTreeSet<[char; 3]>, b: &BTreeSet<[char; 3]>) -> bool {
    a.len() >= 4 && a.intersection(b).count() * 4 >= a.union(b).count() * 3
}
fn quality_notices(conn: &Connection, id: &str, data: &Research) -> Result<Vec<String>> {
    let urls: BTreeSet<_> = data
        .sources
        .iter()
        .map(|s| source_key(&s.url))
        .filter(|s| !s.is_empty())
        .collect();
    let title = title_tokens(&data.title);
    let mut warnings = Vec::new();
    let mut stmt = conn.prepare("SELECT r.title,r.meta FROM intel_report r
        WHERE r.id<>?1 AND r.state='saved'
        AND (?2='' OR r.published=?2 OR r.occurred=?2 OR r.event_key=?3) ORDER BY r.imported DESC LIMIT 160")?;
    let rows = stmt.query_map(params![id, data.published_at, event_key(data)], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (name, raw) = row?;
        let other: Research = serde_json::from_str(&raw)?;
        let same_source = other
            .sources
            .iter()
            .any(|x| urls.contains(&source_key(&x.url)));
        let related_title = title_tokens(&name);
        let similar = similar_title(&title, &related_title);
        if same_source || similar {
            let same_figures = !data.figures.is_empty()
                && data.figures.iter().all(|a| {
                    other.figures.iter().any(|b| {
                        a.value.is_some()
                            && a.value == b.value
                            && a.metric == b.metric
                            && a.period == b.period
                            && a.unit == b.unit
                    })
                });
            warnings.push(format!(
                "{} · {}{}",
                if same_source {
                    "같은 원문 URL"
                } else {
                    "유사 제목"
                },
                name,
                if same_figures {
                    " · 주요 수치가 같습니다. 재인용 또는 신규 근거인지 확인하세요."
                } else {
                    " · 새 정보와 출처를 확인하세요."
                }
            ));
            if warnings.len() == 5 {
                break;
            }
        }
    }
    Ok(warnings)
}
fn write_draft(conn: &Connection, item: &str, mut data: Research, error: &str) -> Result<()> {
    let hash = item_digest(&data);
    let event = event_key(&data);
    let body = std::mem::take(&mut data.body);
    conn.execute("UPDATE intel_report SET title=?2,body=?3,meta=?4,digest=?5,external_id=?6,error=?7,
        occurred=?8,published=?9,analyzed=?10,region=?11,kind=?12,provider=?13,impact=?14,importance=?15,confidence=?16,relevance=?17,
        event_key=?18 WHERE id=?1",
        params![item,data.title,body,serde_json::to_string(&data)?,hash,data.report_id,error,data.occurred_at,
            data.published_at,data.analyzed_at,data.regions.join(", "),data.kind,data.provider,data.impact,
            data.importance,data.confidence,data.relevance,event])?;
    Ok(())
}
fn event_key(data: &Research) -> String {
    if !data.event_id.trim().is_empty() {
        return format!("id:{}", data.event_id.trim().to_lowercase());
    }
    let date = if data.event_date.is_empty() {
        &data.occurred_at
    } else {
        &data.event_date
    };
    if date.is_empty() || data.event_type.trim().is_empty() || data.event_title.trim().is_empty() {
        return String::new();
    }
    let companies: BTreeSet<_> = data.companies.iter().map(Company::key).collect();
    digest(&format!(
        "{}|{}|{}|{:?}",
        date,
        data.event_type.trim(),
        data.event_title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
        companies
    ))
}
pub fn update_draft(db: &mut Database, item: &str, data: Research) -> Result<()> {
    let tx = db.conn.transaction()?;
    ensure!(
        state(&tx, item)? == "draft",
        "수정할 수 있는 수신 초안이 아닙니다."
    );
    ensure!(
        data.body.len() <= MAX_SOURCE && serde_json::to_string(&data)?.len() <= MAX_SOURCE,
        "리포트가 12 MiB를 초과합니다."
    );
    let candidate = Candidate::from_research(data);
    write_draft(&tx, item, candidate.research, &candidate.error)?;
    log(&tx, item, "초안 저장", &candidate.error)?;
    tx.commit()?;
    Ok(())
}
fn log(conn: &Connection, item: &str, action: &str, details: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO intel_history(item,action,at,details) VALUES (?1,?2,?3,?4)",
        params![item, action, now(), details],
    )?;
    Ok(())
}
fn state(conn: &Connection, item: &str) -> Result<String> {
    Ok(
        conn.query_row("SELECT state FROM intel_report WHERE id=?1", [item], |r| {
            r.get(0)
        })?,
    )
}
pub fn draft_action(db: &mut Database, item: &str, keep: bool) -> Result<()> {
    let tx = db.conn.transaction()?;
    change_draft_state(&tx, item, keep)?;
    tx.commit()?;
    Ok(())
}

fn change_draft_state(conn: &Connection, item: &str, keep: bool) -> Result<()> {
    let (from, to, action) = if keep {
        ("discarded", "draft", "수신함 복구")
    } else {
        ("draft", "discarded", "가져오기 취소")
    };
    ensure!(
        conn.execute(
            "UPDATE intel_report SET state=?2 WHERE id=?1 AND state=?3",
            params![item, to, from],
        )? == 1,
        "가져오기 상태가 바뀌었습니다."
    );
    log(conn, item, action, "")
}

pub fn discard_reading(db: &mut Database, batches: &[String]) -> Result<usize> {
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let unique: BTreeSet<_> = batches.iter().collect();
    let mut count = 0;
    for batch in unique {
        for item in batch_drafts(&tx, batch)? {
            change_draft_state(&tx, &item, false)?;
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}

pub fn batch_drafts(conn: &Connection, batch: &str) -> Result<Vec<String>> {
    Ok(conn
        .prepare("SELECT id FROM intel_report WHERE source=?1 AND state='draft' ORDER BY ordinal")?
        .query_map([batch], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn original(conn: &Connection, item: &str) -> Result<String> {
    Ok(conn.query_row(
        "SELECT s.original FROM intel_source s JOIN intel_report r ON r.source=s.id WHERE r.id=?1",
        [item],
        |r| r.get(0),
    )?)
}

pub struct Reading {
    pub rows: Vec<(Item, Research)>,
    pub images: Vec<(String, Vec<u8>)>,
}
pub fn reading_markdown(reading: &Reading, selected: Option<&str>) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for (row, data) in &reading.rows {
        if selected.is_some_and(|id| id != row.id) {
            continue;
        }
        let title = if row.title.is_empty() {
            "리서치"
        } else {
            &row.title
        };
        if !text.is_empty() {
            text.push_str("\n\n---\n\n");
        }
        let body = data.rendered_body();
        let heading = body
            .trim_start()
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("# "));
        if heading.is_none_or(|h| h.trim() != title.trim()) {
            let _ = writeln!(text, "# {}\n", title.replace(['\r', '\n'], " "));
        }
        let (title_line, rest) = body.split_once('\n').unwrap_or(("", body.as_str()));
        let inserted_summary = !data.implications.is_empty()
            && (heading.is_none_or(|h| h.trim() != title.trim()) || !body.contains("핵심 요약"));
        let inline_summary = inserted_summary
            && heading.is_some_and(|h| h.trim() == title.trim())
            && title_line.starts_with("# ");
        if inserted_summary && (heading.is_none_or(|h| h.trim() != title.trim()) || inline_summary)
        {
            if inline_summary {
                let _ = writeln!(text, "{title_line}\n");
            }
            let _ = writeln!(
                text,
                "> {}\n",
                data.implications
                    .iter()
                    .filter_map(|s| s.lines().next())
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        text.push_str(if inline_summary { rest } else { &body });
        if !data.sources.is_empty() {
            let _ = writeln!(text, "\n\n### 출처\n");
            for source in &data.sources {
                let _ = writeln!(
                    text,
                    "- {}  {}  {}",
                    source.title.replace(['\r', '\n'], " "),
                    source.url,
                    source.page
                );
            }
        }
    }
    text
}
pub fn reading(
    conn: &Connection,
    batches: &[String],
    single: Option<&str>,
    saved_only: bool,
) -> Result<Reading> {
    let mut rows = Vec::new();
    let mut stmt = conn.prepare(&format!(
        "SELECT {ROW} FROM intel_report r
        WHERE r.source=?1 AND (?2 IS NULL OR r.id=?2) AND r.state IN ('draft','saved')
          AND (?3=0 OR r.state='saved') ORDER BY r.ordinal"
    ))?;
    let mut images = Vec::new();
    let mut image_query = conn.prepare(
        "SELECT 'bytes://atlas-report-'||i.hash||'.'||i.extension,i.bytes
        FROM intel_note_images n JOIN research_images i ON i.hash=n.hash WHERE n.item=?",
    )?;
    let mut seen_images = BTreeSet::new();
    for batch in batches {
        for result in stmt.query_map(params![batch, single, saved_only], item)? {
            let row = result?;
            let research = load_research(conn, &row.id)?;
            let assets = image_query.query_map([&row.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?;
            for asset in assets {
                let (name, bytes) = asset?;
                if seen_images.insert(name.clone()) {
                    images.push((name, bytes));
                }
            }
            rows.push((row, research));
        }
    }
    Ok(Reading { rows, images })
}

pub(crate) fn saved_batch(conn: &Connection, item: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT source FROM intel_report WHERE id=? AND state='saved'",
            [item],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn saved_attachment(conn: &Connection, item: &str) -> Result<Option<(String, String)>> {
    Ok(conn.query_row("SELECT f.hash,f.original FROM intel_report r JOIN research_files f ON f.hash=r.pdf_hash
        WHERE r.id=? AND r.state='saved'",[item],|r| Ok((r.get(0)?,r.get(1)?))).optional()?)
}

pub fn save_reading(db: &mut Database, batches: &[String]) -> Result<Approval> {
    let mut items = Vec::new();
    for batch in batches {
        items.extend(
            batch_drafts(&db.conn, batch)?
                .into_iter()
                .map(|id| (id, None)),
        );
    }
    if items.is_empty() {
        return Ok(Approval::default());
    }
    approve(db, items)
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub batch: String,
    pub title: String,
    pub status: String,
    pub error: String,
    pub kind: String,
    pub date: String,
    pub imported: String,
    pub importance: Option<u8>,
    pub confidence: Option<u8>,
    pub relevance: Option<u8>,
    pub unread: bool,
    pub flagged: bool,
    pub bookmarked: bool,
    pub event: String,
    pub duplicate: bool,
    pub related_event: bool,
    pub has_pdf: bool,
}
const ROW: &str = "r.id,r.source,r.title,r.state,r.error,COALESCE(NULLIF(json_extract(r.meta,'$.event_type'),''),r.kind),
  COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'),''),r.imported,r.importance,r.confidence,r.relevance,r.unread,r.flagged,r.bookmarked,r.event_key,
  EXISTS(SELECT 1 FROM intel_report d WHERE d.state='saved' AND d.id<>r.id AND (r.digest=d.digest OR (r.external_id<>'' AND r.external_id=d.external_id))),
  EXISTS(SELECT 1 FROM intel_report e WHERE e.state='saved' AND e.id<>r.id AND e.event_key=r.event_key AND r.event_key<>''), r.pdf_hash IS NOT NULL";
fn item(r: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        batch: r.get(1)?,
        title: r.get(2)?,
        status: r.get(3)?,
        error: r.get(4)?,
        kind: r.get(5)?,
        date: r.get(6)?,
        imported: r.get(7)?,
        importance: r.get(8)?,
        confidence: r.get(9)?,
        relevance: r.get(10)?,
        unread: r.get(11)?,
        flagged: r.get(12)?,
        bookmarked: r.get(13)?,
        event: r.get(14)?,
        duplicate: r.get(15)?,
        related_event: r.get(16)?,
        has_pdf: r.get(17)?,
    })
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Filter {
    pub query: String,
    pub region: String,
    pub industry: String,
    pub company: String,
    pub kind: String,
    pub impact: String,
    pub source: String,
    pub min_importance: u8,
    pub min_confidence: u8,
    pub days: u16,
    pub from: String,
    pub until: String,
    pub unread: bool,
    pub flagged: bool,
    pub bookmarked: bool,
    pub batch: String,
    pub event: String,
    pub offset: usize,
}
const LIST_FILTERS: &str = "     WHERE ((?1='inbox' AND r.state IN ('draft','saved','discarded','undone')) OR (?1='history') OR r.state=?1)
     AND (?2='' OR (?3>=3 AND r.id IN (SELECT item FROM intel_fts WHERE intel_fts MATCH ?4))
         OR instr(lower(r.title),lower(?2))>0 OR instr(lower(r.meta),lower(?2))>0 OR (?3<3 AND instr(lower(COALESCE(r.saved_body,r.body)),lower(?2))>0))
     AND (?5='' OR instr(lower(r.region),lower(?5))>0)
     AND (?6='' OR EXISTS(SELECT 1 FROM intel_report_industry i WHERE i.item=r.id AND (i.path=?6 COLLATE NOCASE OR substr(i.path,1,length(?6)+1)=?6||'/' COLLATE NOCASE)))
     AND (?7='' OR EXISTS(SELECT 1 FROM intel_report_company rc JOIN intel_company c ON c.id=rc.company WHERE rc.item=r.id AND (instr(lower(c.name),lower(?7))>0 OR lower(c.ticker)=lower(?7) OR c.id=?7 OR instr(lower(c.aliases),lower(?7))>0)))
     AND (?8='' OR r.kind=?8 OR json_extract(r.meta,'$.event_type')=?8)
     AND (?9='' OR r.impact=?9)
     AND (?10='' OR instr(lower(r.provider),lower(?10))>0 OR EXISTS
        (SELECT 1 FROM json_each(r.meta,'$.sources') x WHERE instr(lower(COALESCE(json_extract(x.value,'$.title'),'')||' '||COALESCE(json_extract(x.value,'$.url'),'')),lower(?10))>0))
     AND (?11=0 OR r.importance>=?11) AND (?12=0 OR r.confidence>=?12)
     AND (?13=0 OR COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'))>=date('now', 'localtime', '-' || ?13 || ' days'))
     AND (?14='' OR COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'))>=?14)
     AND (?15='' OR COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'))<=?15)
     AND (?16=0 OR r.unread=1) AND (?17=0 OR r.flagged=1) AND (?18=0 OR r.bookmarked=1) AND (?19='' OR r.source=?19)
     AND (?20='' OR r.event_key=?20)
";

fn list_query<T>(
    conn: &Connection,
    status: &str,
    filter: &Filter,
    sql: &str,
    mapper: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let query = filter.query.trim();
    let fts = format!("\"{}\"", query.replace('"', "\"\""));
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(
        params![
            status,
            query,
            query.chars().count(),
            fts,
            filter.region,
            filter.industry,
            filter.company,
            filter.kind,
            filter.impact,
            filter.source,
            filter.min_importance,
            filter.min_confidence,
            filter.days,
            filter.from,
            filter.until,
            filter.unread,
            filter.flagged,
            filter.bookmarked,
            filter.batch,
            filter.event,
            filter.offset
        ],
        mapper,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn listing(conn: &Connection, status: &str, filter: &Filter) -> Result<Vec<Item>> {
    let sql = format!("SELECT {ROW} FROM intel_report r {LIST_FILTERS}
        ORDER BY CASE WHEN ?1='inbox' AND r.state='draft' THEN 0 ELSE 1 END, r.imported DESC, r.ordinal ASC
        LIMIT 100 OFFSET ?21");
    list_query(conn, status, filter, &sql, item)
}

#[derive(Clone, Debug)]
pub(crate) struct SavedSource {
    pub batch: String,
    pub title: String,
    pub date: String,
    pub author: String,
    pub source: String,
    pub items: Vec<String>,
}

fn explicit_byline(text: &str, keys: &[&str]) -> String {
    text.lines()
        .take(24)
        .map(str::trim)
        .take_while(|line| {
            !["## ", "```", "~~~"]
                .iter()
                .any(|prefix| line.starts_with(prefix))
        })
        .find_map(|line| {
            let (label, value) = line
                .trim_start_matches(['-', '+', ' '])
                .split_once([':', '：'])?;
            let label = label.trim().trim_matches(['*', '_', '`']);
            let value = value.trim().trim_matches(['*', '_', '`']).trim();
            (!value.is_empty() && keys.iter().any(|key| label.eq_ignore_ascii_case(key)))
                .then(|| value.chars().take(180).collect())
        })
        .unwrap_or_default()
}

fn bylines(details: &Value) -> (String, String) {
    fn add(names: &mut Vec<String>, value: &Value) {
        if let Some(text) = value.as_str() {
            let text = text.trim();
            if !text.is_empty() && !names.iter().any(|known| known == text) {
                names.push(text.to_owned());
            }
        } else if let Some(items) = value.as_array() {
            for item in items.iter().filter(|item| item.is_string()) {
                add(names, item);
            }
        }
    }
    fn label(mut names: Vec<String>) -> String {
        match names.len() {
            0 => String::new(),
            1 => names.pop().unwrap_or_default(),
            count => format!("{} 외 {}건", names[0], count - 1),
        }
    }
    let mut authors = Vec::new();
    let mut sources = Vec::new();
    let mut providers = Vec::new();
    for row in details.as_array().into_iter().flatten() {
        let body = row["body"].as_str().unwrap_or_default();
        let mut by = Vec::new();
        add(&mut by, &row["author"]);
        if by.is_empty() {
            by.push(explicit_byline(body, &["작성자", "Author"]));
        }
        for name in by {
            add(&mut authors, &Value::String(name));
        }
        add(&mut sources, &row["source"]);
        if let Some(items) = row["sources"].as_array() {
            for item in items {
                let text = item["title"].as_str().filter(|v| !v.trim().is_empty());
                add(
                    &mut sources,
                    &text.map_or_else(|| item["url"].clone(), |name| json!(name)),
                );
            }
        }
        let explicit = explicit_byline(body, &["출처", "자료 출처", "Source"]);
        add(&mut sources, &Value::String(explicit));
        add(&mut providers, &row["provider"]);
    }
    if sources.is_empty() {
        sources = providers;
    }
    (label(authors), label(sources))
}

pub(crate) fn saved_sources(conn: &Connection, filter: &Filter) -> Result<Vec<SavedSource>> {
    saved_sources_ordered(conn, filter, crate::telegram::store::Order::default())
}

pub(super) fn saved_sources_ordered(
    conn: &Connection,
    filter: &Filter,
    order: crate::telegram::store::Order,
) -> Result<Vec<SavedSource>> {
    use crate::telegram::store::Field;
    let column = match order.field {
        Field::Date => "g.day",
        Field::Title => "title COLLATE NOCASE",
        Field::Channel => "COALESCE(NULLIF(json_extract(attribution,'$[0].author'),''),json_extract(attribution,'$[0].provider'),'') COLLATE NOCASE",
    };
    let direction = if order.descending { "DESC" } else { "ASC" };
    let sql = format!("WITH matches AS (SELECT DISTINCT r.source FROM intel_report r {LIST_FILTERS}),
        grouped AS (
          SELECT r.source, max(COALESCE(NULLIF(r.analyzed,''),NULLIF(r.published,''),NULLIF(r.occurred,''),
            date(r.imported,'localtime'),'')) AS day, max(r.imported) AS imported, json_group_array(r.id) AS items
          FROM intel_report r JOIN matches m ON m.source=r.source
          WHERE r.state='saved' GROUP BY r.source
        )
        SELECT g.source, COALESCE((SELECT NULLIF(r.title,'') FROM intel_report r
           WHERE r.source=g.source AND r.state='saved' ORDER BY r.ordinal LIMIT 1),'리서치') AS title,
           g.day, g.items,
           (SELECT json_group_array(json(info)) FROM (
             SELECT json_object(
               'author',COALESCE(json_extract(r.meta,'$.author'),json_extract(r.meta,'$.authors'),json_extract(r.meta,'$.작성자')),
               'source',COALESCE(json_extract(r.meta,'$.source'),json_extract(r.meta,'$.source_url'),json_extract(r.meta,'$.출처')),
               'sources',json_extract(r.meta,'$.sources'),'provider',r.provider,'body',substr(r.body,1,4096)) AS info
             FROM intel_report r WHERE r.source=g.source AND r.state='saved' ORDER BY r.ordinal
           )) AS attribution
           FROM grouped g ORDER BY {column} {direction},g.day DESC,g.imported DESC,g.source LIMIT 101 OFFSET ?21");
    list_query(conn, "saved", filter, &sql, |row| {
        let items: String = row.get(3)?;
        let items = serde_json::from_str(&items).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                3,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
        let attribution =
            serde_json::from_str::<Value>(&row.get::<_, String>(4)?).unwrap_or_default();
        let (author, source) = bylines(&attribution);
        Ok(SavedSource {
            batch: row.get(0)?,
            title: row.get(1)?,
            date: row.get(2)?,
            author,
            source,
            items,
        })
    })
}

#[derive(Clone, Debug)]
pub struct Detail {
    pub row: Item,
    pub research: Research,
    pub note: String,
    pub history: Vec<(String, String, String)>,
    pub theses: Vec<(String, String, String, String, bool)>,
    pub notices: Vec<String>,
}
fn load_research(conn: &Connection, id: &str) -> Result<Research> {
    let (meta, body, saved): (String, String, bool) = conn.query_row(
        "SELECT meta,coalesce(saved_body,body),saved_body IS NOT NULL FROM intel_report WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut data: Research = serde_json::from_str(&meta)?;
    if saved {
        data.charts.clear();
    }
    data.body = body;
    Ok(data)
}
pub fn detail(conn: &Connection, id: &str) -> Result<Detail> {
    let row = conn.query_row(
        &format!("SELECT {ROW} FROM intel_report r WHERE r.id=?1"),
        [id],
        item,
    )?;
    let research = load_research(conn, id)?;
    let note = conn.query_row(
        "SELECT user_note FROM intel_report WHERE id=?1",
        [id],
        |r| r.get(0),
    )?;
    let history = conn
        .prepare(
            "SELECT action,at,details FROM intel_history WHERE item=?1 ORDER BY id DESC LIMIT 50",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let theses = conn.prepare("SELECT t.thesis,d.title,t.ai,t.user,t.confirmed FROM intel_thesis t JOIN documents d ON d.id=t.thesis WHERE t.item=?1 ORDER BY d.title")?
        .query_map([id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut notices = quality_notices(conn, id, &research)?;
    if row.status == "draft" {
        let stocks = stocks(conn)?;
        let companies = all_companies(conn)?;
        for company in &research.companies {
            match company_match(company,&companies,&stocks) {
                Match::Existing(_) | Match::Stock(_) => notices.push(format!("{} · 기존 기업 연결",company.name)),
                Match::Ambiguous => notices.push(format!("{} · 동명이거나 식별자가 충돌합니다. 거래소·종목코드 또는 법인 식별자로 확인하세요.",company.name)),
                Match::New => notices.push(format!("{} · 신규 발굴 후보",company.name)),
            }
        }
        if research.industries.is_empty() {
            notices.push("미분류 · 산업 경로를 검토하세요.".into());
        }
    }
    Ok(Detail {
        row,
        research,
        note,
        history,
        theses,
        notices,
    })
}

pub fn add_industry(conn: &Connection, path: &str) -> Result<String> {
    let path = industry_path(path)?;
    let mut current = String::new();
    for segment in path.split('/') {
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(segment);
        conn.execute(
            "INSERT OR IGNORE INTO intel_industry(path) VALUES (?1)",
            [&current],
        )?;
        current = conn.query_row(
            "SELECT path FROM intel_industry WHERE path=?1",
            [&current],
            |r| r.get(0),
        )?;
    }
    Ok(current)
}
pub fn industries(conn: &Connection) -> Result<Vec<(String, i64)>> {
    Ok(conn.prepare("SELECT i.path,(SELECT count(*) FROM intel_report_industry ri JOIN intel_report r ON r.id=ri.item
        WHERE ri.path=i.path AND r.state='saved') FROM intel_industry i ORDER BY i.path")?
        .query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}
pub fn rename_industry(db: &mut Database, old: &str, new: &str) -> Result<()> {
    let old = industry_path(old)?;
    let new = industry_path(new)?;
    ensure!(
        old != new && !new.starts_with(&(old.clone() + "/")),
        "다른 경로를 선택하세요."
    );
    let tx = db.conn.transaction()?;
    let paths = tx.prepare("SELECT path FROM intel_industry WHERE path=?1 OR substr(path,1,length(?1)+1)=?1||'/' COLLATE NOCASE ORDER BY length(path)")?
        .query_map([&old],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(!paths.is_empty(), "선택한 산업이 없습니다.");
    if let Some((parent, _)) = new.rsplit_once('/') {
        add_industry(&tx, parent)?;
    }
    for path in &paths {
        let target = format!("{}{}", new, &path[paths[0].len()..]);
        industry_path(&target)?;
        tx.execute(
            "UPDATE intel_industry SET path=?2 WHERE path=?1",
            params![path, target],
        )?;
        tx.execute(
            "UPDATE OR IGNORE hub_link SET target=?2 WHERE target_kind='topic' AND target=?1 COLLATE NOCASE",
            params![path, target],
        )?;
        tx.execute("UPDATE intel_report SET meta=json_set(meta,'$.industries',
             (SELECT json_group_array(CASE WHEN value=?1 COLLATE NOCASE THEN ?2 ELSE value END) FROM json_each(meta,'$.industries')))
             WHERE id IN (SELECT item FROM intel_report_industry WHERE path=?2)", params![path,target])?;
        tx.execute(
            "UPDATE intel_fts SET terms=(SELECT meta FROM intel_report r WHERE r.id=intel_fts.item)
             WHERE item IN (SELECT item FROM intel_report_industry WHERE path=?1)",
            [&target],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Monitored {
    pub id: String,
    pub identity: Company,
    pub stock: Option<String>,
    pub tier: u8,
    pub status: String,
    pub notes: String,
}
fn stocks(conn: &Connection) -> Result<Vec<Stock>> {
    let mut query = conn.prepare("SELECT json FROM stocks WHERE deleted=0")?;
    let rows = query.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
}
fn all_companies(conn: &Connection) -> Result<Vec<Monitored>> {
    let mut q = conn.prepare("SELECT c.id,c.name,c.exchange,c.ticker,c.legal_id,c.region,c.aliases,c.stock,
        CASE WHEN s.deleted=0 THEN CASE WHEN json_extract(s.json,'$.holding')=1 THEN 1 ELSE 2 END ELSE c.tier END,
        COALESCE(d.status,''),COALESCE(d.details,'{}')
        FROM intel_company c LEFT JOIN stocks s ON s.id=c.stock LEFT JOIN intel_discovery d ON d.company=c.id
        AND (d.item IS NULL OR EXISTS(SELECT 1 FROM intel_report a WHERE a.id=d.item AND a.state='saved'))
        ORDER BY c.name")?;
    let values = q
        .query_map([], |r| {
            Ok(Monitored {
                id: r.get(0)?,
                identity: Company {
                    name: r.get(1)?,
                    exchange: r.get(2)?,
                    ticker: r.get(3)?,
                    legal_id: r.get(4)?,
                    region: r.get(5)?,
                    aliases: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                    ..Default::default()
                },
                stock: r.get(7)?,
                tier: r.get(8)?,
                status: r.get(9)?,
                notes: r.get(10)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(values)
}
pub fn monitored(conn: &Connection) -> Result<Vec<Monitored>> {
    let mut values = all_companies(conn)?;
    for c in &mut values {
        c.identity.industries = conn
            .prepare("SELECT path FROM intel_company_industry WHERE company=?1 ORDER BY path")?
            .query_map([&c.id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    for stock in stocks(conn)? {
        if !values.iter().any(|c| c.stock.as_deref() == Some(&stock.id)) {
            values.push(Monitored {
                id: String::new(),
                identity: Company {
                    name: stock.name,
                    exchange: stock.exchange,
                    ticker: stock.ticker,
                    industries: (!stock.industry.is_empty())
                        .then_some(stock.industry)
                        .into_iter()
                        .collect(),
                    ..Default::default()
                },
                stock: Some(stock.id),
                tier: if stock.holding { 1 } else { 2 },
                status: String::new(),
                notes: "{}".into(),
            });
        }
    }
    Ok(values)
}

enum Match<'a> {
    Existing(&'a Monitored),
    Stock(&'a Stock),
    New,
    Ambiguous,
}
fn company_match<'a>(input: &Company, records: &'a [Monitored], stocks: &'a [Stock]) -> Match<'a> {
    let code = input.ticker.trim().to_uppercase();
    let market = exchange(&input.exchange);
    let legal = input.legal_id.trim().to_uppercase();
    let name = input.name.trim().to_lowercase();
    let market_ok = |exchange_name: &str| {
        let other = exchange(exchange_name);
        other == market
            || (market == "KRX" && matches!(other.as_str(), "KOSPI" | "KOSDAQ" | "KONEX"))
    };
    let identified = !legal.is_empty() || (!code.is_empty() && !market.is_empty());
    let records: Vec<_> = records
        .iter()
        .filter(|record| {
            let other = &record.identity;
            if identified {
                (!legal.is_empty() && other.legal_id == legal)
                    || (!code.is_empty()
                        && !market.is_empty()
                        && market_ok(&other.exchange)
                        && other.ticker == code)
            } else {
                !name.is_empty()
                    && (input.region.is_empty() || other.region.eq_ignore_ascii_case(&input.region))
                    && (other.name.to_lowercase() == name
                        || other.aliases.iter().any(|x| x.to_lowercase() == name))
            }
        })
        .collect();
    let linked: Vec<_> = stocks
        .iter()
        .filter(|stock| {
            if identified {
                !code.is_empty()
                    && !market.is_empty()
                    && market_ok(&stock.exchange)
                    && stock.ticker.eq_ignore_ascii_case(&code)
            } else {
                !name.is_empty()
                    && stock.name.trim().to_lowercase() == name
                    && (code.is_empty() || stock.ticker.eq_ignore_ascii_case(&code))
            }
        })
        .collect();
    match (records.as_slice(), linked.as_slice()) {
        ([record], []) => Match::Existing(record),
        ([record], [stock]) if record.stock.as_ref().is_none_or(|id| id == &stock.id) => {
            Match::Existing(record)
        }
        ([], [stock]) => Match::Stock(stock),
        ([], []) if code.is_empty() || !market.is_empty() || !legal.is_empty() => Match::New,
        _ => Match::Ambiguous,
    }
}

fn register_company(
    conn: &Connection,
    c: &Company,
    item: Option<&str>,
    allow_core: bool,
) -> Result<Option<String>> {
    let stocks = stocks(conn)?;
    let records = all_companies(conn)?;
    let region = c.region.trim();
    let legal = c.legal_id.trim().to_uppercase();
    let market = exchange(&c.exchange);
    let ticker = c.ticker.trim().to_uppercase();
    let (id, stock, new) = match company_match(c, &records, &stocks) {
        Match::Existing(record) => {
            let stock = record
                .stock
                .clone()
                .or_else(|| match company_match(c, &[], &stocks) {
                    Match::Stock(s) => Some(s.id.clone()),
                    _ => None,
                });
            (record.id.clone(), stock, false)
        }
        Match::Stock(stock) => (id(), Some(stock.id.clone()), true),
        Match::New if !c.name.trim().is_empty() => (id(), None, true),
        Match::New | Match::Ambiguous => return Ok(None),
    };
    let tier = if allow_core && c.tier == Some(3) {
        3
    } else {
        4
    };
    if new {
        let name = if c.name.trim().is_empty() {
            stock
                .as_deref()
                .and_then(|id| stocks.iter().find(|s| s.id == id))
                .map_or(ticker.as_str(), |s| s.name.as_str())
        } else {
            c.name.trim()
        };
        conn.execute("INSERT INTO intel_company(id,identity,name,region,exchange,ticker,legal_id,aliases,stock,tier) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id,c.key(),name,region,market,ticker,legal,serde_json::to_string(&c.aliases)?,stock,tier])?;
        if stock.is_none() && tier == 4 {
            conn.execute(
                "INSERT INTO intel_discovery(company,item,created) VALUES(?1,?2,?3)",
                params![id, item, now()],
            )?;
        }
    } else if let Some(record) = records.iter().find(|r| r.id == id) {
        let aliases: BTreeSet<_> = record
            .identity
            .aliases
            .iter()
            .chain(&c.aliases)
            .map(|x| x.trim())
            .filter(|x| !x.is_empty())
            .collect();
        conn.execute(
            "UPDATE intel_company SET aliases=?2, stock=COALESCE(stock,?3) WHERE id=?1",
            params![id, serde_json::to_string(&aliases)?, stock],
        )?;
    }
    for path in &c.industries {
        let key = add_industry(conn, path)?;
        conn.execute(
            "INSERT OR IGNORE INTO intel_company_industry VALUES (?1,?2)",
            params![id, key],
        )?;
    }
    Ok(Some(id))
}

pub fn save_company(db: &mut Database, input: Company) -> Result<String> {
    let tx = db.conn.transaction()?;
    let id = register_company(&tx, &input, None, true)?
        .context("기업명을 입력하거나 거래소·식별자로 동명이인을 구분하세요.")?;
    tx.commit()?;
    Ok(id)
}
pub fn company_tier(db: &mut Database, company: &str, tier: u8) -> Result<()> {
    ensure!(matches!(tier, 3 | 4), "분류가 올바르지 않습니다.");
    let tx = db.conn.transaction()?;
    ensure!(
        tx.execute(
            "UPDATE intel_company SET tier=?2 WHERE id=?1 AND stock IS NULL",
            params![company, tier]
        )? == 1,
        "보유·관심 종목 분류는 종목 화면에서 변경하세요."
    );
    if tier == 4 {
        tx.execute(
            "INSERT OR IGNORE INTO intel_discovery(company,created) VALUES(?1,?2)",
            params![company, now()],
        )?;
    }
    tx.commit()?;
    Ok(())
}
pub fn company_industries(db: &mut Database, company: &str, paths: Vec<String>) -> Result<()> {
    let tx = db.conn.transaction()?;
    ensure!(
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM intel_company WHERE id=?1)",
            [company],
            |r| r.get::<_, bool>(0)
        )?,
        "기업이 없습니다."
    );
    tx.execute(
        "DELETE FROM intel_company_industry WHERE company=?1",
        [company],
    )?;
    for path in paths {
        let name = add_industry(&tx, &path)?;
        tx.execute(
            "INSERT OR IGNORE INTO intel_company_industry VALUES(?1,?2)",
            params![company, name],
        )?;
    }
    tx.commit()?;
    Ok(())
}
pub fn discovery_status(db: &mut Database, company: &str, status: &str, notes: &str) -> Result<()> {
    ensure!(
        DISCOVERY_STATES.contains(&status),
        "발굴 상태가 올바르지 않습니다."
    );
    let mut details: ValueObject =
        serde_json::from_str(notes).context("발굴 정보는 JSON 객체를 사용하세요.")?;
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    if status == "관심 종목 등록" {
        let row = all_companies(&tx)?
            .into_iter()
            .find(|c| c.id == company)
            .context("기업이 없습니다.")?;
        if row.stock.is_none() {
            ensure!(
                !row.identity.ticker.is_empty() && !row.identity.exchange.is_empty(),
                "관심종목으로 등록하려면 거래소와 종목코드가 필요합니다."
            );
            let stock = match company_match(&row.identity, &[], &stocks(&tx)?) {
                Match::Stock(existing) => existing.clone(),
                Match::Ambiguous => anyhow::bail!("일치하는 종목을 거래소와 코드로 확인하세요."),
                _ => {
                    let (country, currency) = match row.identity.exchange.as_str() {
                        "KRX" | "KOSPI" | "KOSDAQ" | "KONEX" => ("KR", "KRW"),
                        "NASDAQ" | "NYSE" | "AMEX" => ("US", "USD"),
                        "TSE" => ("JP", "JPY"),
                        "TWSE" | "TPEX" => ("TW", "TWD"),
                        "SSE" | "SZSE" => ("CN", "CNY"),
                        "HKEX" => ("HK", "HKD"),
                        "LSE" => ("GB", "GBP"),
                        "XETRA" | "EURONEXT" => (row.identity.region.as_str(), "EUR"),
                        _ => (row.identity.region.as_str(), ""),
                    };
                    Stock {
                        name: row.identity.name,
                        ticker: row.identity.ticker,
                        exchange: row.identity.exchange,
                        country: country.into(),
                        currency: currency.into(),
                        ..Default::default()
                    }
                }
            };
            tx.execute(
                "INSERT OR IGNORE INTO stocks(id,name,ticker,deleted,json) VALUES(?1,?2,?3,0,?4)",
                params![
                    stock.id,
                    stock.name,
                    stock.ticker,
                    serde_json::to_string(&stock)?
                ],
            )?;
            tx.execute(
                "UPDATE intel_company SET stock=?2 WHERE id=?1",
                params![company, stock.id],
            )?;
        }
    }
    details.remove("company");
    ensure!(
        tx.execute(
            "UPDATE intel_discovery SET status=?2,details=?3 WHERE company=?1",
            params![company, status, serde_json::to_string(&details)?]
        )? == 1,
        "발굴 후보가 없습니다."
    );
    tx.commit()?;
    Ok(())
}
type ValueObject = serde_json::Map<String, serde_json::Value>;

#[derive(Clone, Debug, Default)]
pub struct Approval {
    pub saved: Vec<String>,
    pub skipped: Vec<(String, String)>,
}
pub fn approve(db: &mut Database, items: Vec<(String, Option<PathBuf>)>) -> Result<Approval> {
    ensure!(
        !items.is_empty() && items.len() <= MAX_REPORTS,
        "저장할 리포트 1~200개를 선택하세요."
    );
    let mut created_files = Vec::new();
    let result = (|| {
        let tx = db
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = approve_items(&tx, &db.root, items, &mut created_files)?;
        tx.commit()?;
        Ok(result)
    })();
    if result.is_err() {
        for path in created_files {
            if let Err(error) = std::fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(%error, "could not discard uncommitted research PDF");
                }
            }
        }
    }
    result
}

fn approve_items(
    tx: &Transaction,
    root: &std::path::Path,
    items: Vec<(String, Option<PathBuf>)>,
    created_files: &mut Vec<PathBuf>,
) -> Result<Approval> {
    let mut outcome = Approval::default();
    for (id, path) in items {
        let row = tx.query_row(
            &format!("SELECT {ROW} FROM intel_report r WHERE r.id=?1"),
            [&id],
            item,
        )?;
        let reason = if row.duplicate {
            "이미 저장된 리포트와 중복됩니다."
        } else if row.status != "draft" {
            "승인 대기 상태가 아닙니다."
        } else if !row.error.is_empty() {
            row.error.as_str()
        } else {
            ""
        };
        if !reason.is_empty() {
            outcome.skipped.push((id, reason.to_owned()));
            continue;
        }
        let data = load_research(tx, &id)?;
        data.validate()?;
        for path in &data.industries {
            let canonical = add_industry(tx, path)?;
            tx.execute(
                "INSERT OR IGNORE INTO intel_report_industry VALUES(?1,?2)",
                params![id, canonical],
            )?;
        }
        for company in &data.companies {
            if let Some(company_id) = register_company(tx, company, Some(&id), false)? {
                tx.execute(
                    "INSERT OR IGNORE INTO intel_report_company VALUES(?1,?2,?3)",
                    params![id, company_id, company.exposure],
                )?;
            }
        }
        let body = data.rendered_body();
        let mut pdf_hash = None;
        if let Some(path) = path {
            let pdf = library::Prepared::open(&path)
                .with_context(|| format!("PDF 연결 실패 · {}", data.title))?;
            pdf_hash = Some(pdf.hash.clone());
            let destination = library::file_path(root, &pdf.hash)?;
            if !destination.try_exists()? {
                created_files.push(destination);
            }
            library::register_pdf(tx, root, pdf)?;
        }
        ingest_relationships(tx, &id, &data)?;
        crate::hub::store::record_intel_origin(tx, &id, &data)?;
        tx.execute(
            "UPDATE intel_report SET state='saved',saved_body=?2,pdf_hash=?3 WHERE id=?1",
            params![id, body, pdf_hash],
        )?;
        tx.execute("INSERT INTO intel_fts(item,title,body,terms) VALUES(?1,?2,?3,(SELECT meta FROM intel_report WHERE id=?1))",
            params![id,row.title,body])?;
        log(tx, &id, "승인 및 저장", "")?;
        outcome.saved.push(id);
    }
    Ok(outcome)
}
fn ingest_relationships(conn: &Connection, item: &str, data: &Research) -> Result<()> {
    for relation in &data.relations {
        if !RELATION_TYPES.contains(&relation.kind.as_str()) {
            continue;
        }
        let subject = register_company(conn, &relation.subject, Some(item), false)?;
        let object = register_company(conn, &relation.object, Some(item), false)?;
        if let (Some(subject), Some(object)) = (subject, object) {
            if subject != object {
                conn.execute(
                    "INSERT OR IGNORE INTO intel_relation VALUES(?1,?2,?3,?4,?5)",
                    params![subject, object, relation.kind, item, relation.note],
                )?;
            }
        }
    }
    for d in &data.discovery {
        if let Some(company) = register_company(conn, &d.company, Some(item), false)? {
            conn.execute("UPDATE intel_discovery SET item=COALESCE(item,?2), details=CASE WHEN details='{}' THEN ?3 ELSE details END WHERE company=?1",
                params![company,item,serde_json::to_string(d)?])?;
        }
    }
    for e in &data.figures {
        let Some(value) = e.value.filter(|v| v.is_finite()) else {
            continue;
        };
        let company = e
            .company
            .as_ref()
            .map(|c| register_company(conn, c, Some(item), false))
            .transpose()?
            .flatten();
        let industry = if e.industry.is_empty() {
            None
        } else {
            industry_path(&e.industry)
                .ok()
                .map(|i| add_industry(conn, &i))
                .transpose()?
        };
        let verified = (!e.source.trim().is_empty()
            && !e.metric.trim().is_empty()
            && !e.unit.trim().is_empty()
            && !e.currency.trim().is_empty()
            && !e.period.trim().is_empty()
            && !e.basis.trim().is_empty()
            && !e.origin.trim().is_empty()
            && matches!(e.kind.as_str(), "actual" | "estimate")
            && chrono::NaiveDate::parse_from_str(&e.as_of, "%Y-%m-%d").is_ok()
            && (company.is_some() || industry.is_some())) as u8;
        conn.execute("INSERT INTO intel_estimate(item,company,industry,metric,period,observed,currency,unit,basis,kind,origin,source,value,verified)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![item,company,industry,e.metric,e.period,e.as_of,e.currency.trim().to_uppercase(),e.unit,e.basis,e.kind,e.origin,e.source,value,verified])?;
    }
    for t in &data.theses {
        let ids = conn
            .prepare(
                "SELECT id FROM documents WHERE deleted=0 AND kind=?1
            AND ((?2<>'' AND id=?2) OR (?2='' AND ?3<>'' AND title=?3 COLLATE NOCASE)) LIMIT 2",
            )?
            .query_map(params![Kind::Thesis.key(), t.id, t.title], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if let [thesis] = ids.as_slice() {
            conn.execute(
                "INSERT OR IGNORE INTO intel_thesis(item,thesis,ai) VALUES(?1,?2,?3)",
                params![item, thesis, t.assessment],
            )?;
        }
    }
    Ok(())
}

pub fn undo_approval(db: &mut Database, item: &str, undo: bool) -> Result<()> {
    set_saved_deleted(db, &[item.to_owned()], undo)
}

pub(crate) fn set_saved_deleted(db: &mut Database, ids: &[String], deleted: bool) -> Result<()> {
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let next = if deleted { "undone" } else { "saved" };
    for id in ids {
        let row = tx.query_row(
            &format!("SELECT {ROW} FROM intel_report r WHERE r.id=?1"),
            [id],
            item,
        )?;
        if row.status == next {
            continue;
        }
        ensure!(
            row.status == if deleted { "saved" } else { "undone" },
            "현재 가져오기 상태를 확인하세요."
        );
        ensure!(
            deleted || !row.duplicate,
            "중복 원본이 이미 저장되어 있습니다."
        );
        tx.execute(
            "UPDATE intel_report SET state=?2 WHERE id=?1",
            params![id, next],
        )?;
        log(
            &tx,
            id,
            if deleted {
                "승인 취소"
            } else {
                "승인 복원"
            },
            "",
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Review {
    pub importance: Option<u8>,
    pub confidence: Option<u8>,
    pub relevance: Option<u8>,
    pub unread: bool,
    pub flagged: bool,
    pub bookmarked: bool,
    pub note: String,
}
pub(super) fn body_revision(body: &str) -> String {
    digest(body)
}

pub(super) fn edit_saved_body(
    db: &mut Database,
    id: &str,
    revision: &str,
    body: &str,
) -> Result<()> {
    ensure!(
        !body.trim().is_empty() && body.len() <= MAX_SOURCE,
        "본문을 입력하세요. Markdown은 최대 12 MiB입니다."
    );
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous: String = tx
        .query_row(
            "SELECT COALESCE(saved_body,body) FROM intel_report WHERE id=?1 AND state='saved'",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .context("저장된 리포트를 찾을 수 없습니다.")?;
    ensure!(
        body_revision(&previous) == revision,
        "본문이 변경되었습니다. 원문을 다시 열어 확인하세요."
    );
    if previous != body {
        crate::report_revisions::snapshot(&tx, "daily", id, previous)?;
        tx.execute(
            "UPDATE intel_report SET saved_body=?2 WHERE id=?1",
            params![id, body],
        )?;
        tx.execute(
            "UPDATE intel_fts SET body=?2 WHERE item=?1",
            params![id, body],
        )?;
        log(&tx, id, "Markdown 편집", "")?;
    }
    tx.commit()?;
    Ok(())
}

pub fn review(db: &mut Database, item: &str, r: Review) -> Result<()> {
    ensure!(
        [r.importance, r.confidence, r.relevance]
            .iter()
            .all(|s| s.is_none_or(|x| x <= 100)),
        "점수 범위는 0~100점입니다."
    );
    let tx = db.conn.transaction()?;
    ensure!(tx.execute("UPDATE intel_report SET importance=?2,confidence=?3,relevance=?4,unread=?5,flagged=?6,bookmarked=?7,user_note=?8 WHERE id=?1 AND state='saved'",
        params![item,r.importance,r.confidence,r.relevance,r.unread,r.flagged,r.bookmarked,r.note])? == 1, "저장된 리포트만 검토할 수 있습니다.");
    log(&tx, item, "사용자 검토", "")?;
    tx.commit()?;
    Ok(())
}
pub fn thesis_review(
    db: &mut Database,
    item: &str,
    thesis: &str,
    assessment: &str,
    reason: &str,
) -> Result<()> {
    ensure!(
        THESIS_STATES.contains(&assessment),
        "가설 평가를 선택하세요."
    );
    let tx = db.conn.transaction()?;
    ensure!(state(&tx, item)? == "saved", "리포트를 먼저 저장하세요.");
    ensure!(
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND kind=?2 AND deleted=0)",
            params![thesis, Kind::Thesis.key()],
            |r| r.get::<_, bool>(0)
        )?,
        "연결할 가설이 없습니다."
    );
    tx.execute("INSERT INTO intel_thesis(item,thesis,ai,user,reason,confirmed) VALUES(?1,?2,'',?3,?4,1)
        ON CONFLICT(item,thesis) DO UPDATE SET user=excluded.user,reason=excluded.reason,confirmed=1",
        params![item,thesis,assessment,reason])?;
    log(
        &tx,
        item,
        "가설 확인",
        &format!("{thesis}: {assessment} · {reason}"),
    )?;
    tx.commit()?;
    Ok(())
}
pub fn link_document(
    db: &mut Database,
    item: &str,
    document: &str,
    outcome: &str,
    quality: &str,
) -> Result<()> {
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row = tx.query_row(
        &format!("SELECT {ROW} FROM intel_report r WHERE r.id=?1"),
        [item],
        self::item,
    )?;
    ensure!(row.status == "saved", "저장된 리포트만 연결할 수 있습니다.");
    let raw: String = tx.query_row(
        "SELECT json FROM documents WHERE id=?1 AND deleted=0",
        [document],
        |r| r.get(0),
    )?;
    let mut doc: Document = serde_json::from_str(&raw)?;
    ensure!(
        matches!(doc.kind, Kind::Journal | Kind::Decision),
        "투자 일기나 판단 기록을 선택하세요."
    );
    let revision: i64 = tx.query_row(
        "SELECT coalesce(max(id),0) FROM intel_history WHERE item=?",
        [item],
        |r| r.get(0),
    )?;
    let data = load_research(&tx, item)?;
    let evidence = json!({"research_version":revision,"as_of":data.analyzed_at,"theses":data.theses,"estimates":data.figures,
        "valuation":data.discovery.iter().map(|d|&d.valuation).collect::<Vec<_>>(),"risks":data.risks,"checks":data.checks});
    let title = row.title.replace(['\n', '\r', '[', ']', '|', '\\'], " ");
    doc.body.push_str(&format!("\n\n## 리서치 근거 ({})\n\n[{title}](atlas://intelligence/{item})\n\n성과 관찰 · {outcome}\n\n판단 품질 · {quality}\n\n```json\n{}\n```\n",
        chrono::Local::now().date_naive(),serde_json::to_string_pretty(&evidence)?));
    doc.updated = now();
    Database::write_document(&tx, &doc, "인텔리전스 연구 근거 연결")?;
    tx.execute(
        "INSERT OR IGNORE INTO intel_document VALUES(?1,?2)",
        params![item, document],
    )?;
    log(&tx, item, "일기·판단 연결", document)?;
    tx.commit()?;
    Ok(())
}
pub fn document_targets(conn: &Connection) -> Result<Vec<(String, String, String)>> {
    Ok(conn.prepare("SELECT id,title,kind FROM documents WHERE deleted=0 AND kind IN (?1,?2,?3) ORDER BY updated DESC LIMIT 250")?
        .query_map(params![Kind::Journal.key(),Kind::Decision.key(),Kind::Thesis.key()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<rusqlite::Result<_>>()?)
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub company: String,
    pub industry: String,
    pub metric: String,
    pub period: String,
    pub date: String,
    pub currency: String,
    pub unit: String,
    pub basis: String,
    pub kind: String,
    pub origin: String,
    pub source: String,
    pub value: f64,
    pub verified: bool,
    pub change: Option<f64>,
    pub conflict: bool,
    pub item: String,
    pub ticker: String,
    pub exchange: String,
}
pub fn observations(conn: &Connection, query: &str) -> Result<Vec<Observation>> {
    let mut stmt = conn.prepare("WITH universe AS (
        SELECT e.*,COALESCE(c.name,'') AS name,COALESCE(c.ticker,'') AS ticker,COALESCE(c.exchange,'') AS exchange,r.id AS item_id,
          (SELECT p.value FROM intel_estimate p JOIN intel_report pr ON pr.id=p.item
           WHERE pr.state='saved' AND p.verified=1 AND p.company IS e.company AND p.industry IS e.industry
               AND p.metric=e.metric AND p.period=e.period AND p.currency=e.currency AND p.unit=e.unit AND p.basis=e.basis
               AND p.kind=e.kind AND p.origin=e.origin AND p.observed<e.observed ORDER BY p.observed DESC,p.id DESC LIMIT 1) AS prior,
          EXISTS(SELECT 1 FROM intel_estimate p JOIN intel_report pr ON pr.id=p.item
           WHERE pr.state='saved' AND p.id<>e.id AND p.company IS e.company AND p.industry IS e.industry
               AND p.metric=e.metric AND p.period=e.period AND p.currency=e.currency AND p.unit=e.unit AND p.basis=e.basis
               AND p.kind=e.kind AND p.observed=e.observed AND p.value<>e.value) AS conflict
        FROM intel_estimate e JOIN intel_report r ON r.id=e.item
        LEFT JOIN intel_company c ON c.id=e.company WHERE r.state='saved'
          AND (?1='' OR instr(lower(COALESCE(c.name,'')||' '||COALESCE(e.industry,'')||' '||e.metric),lower(?1))>0)
        ORDER BY e.observed DESC,e.id DESC LIMIT 300)
      SELECT name,COALESCE(industry,''),metric,period,observed,currency,unit,basis,kind,origin,source,value,verified,prior,conflict,item_id,ticker,exchange FROM universe")?;
    let rows = stmt.query_map([query.trim()], |r| {
        let value: f64 = r.get(11)?;
        let verified: bool = r.get(12)?;
        let change = r
            .get::<_, Option<f64>>(13)?
            .filter(|x| verified && *x != 0.)
            .map(|prior| 100. * (value - prior) / prior.abs())
            .filter(|x| x.is_finite());
        Ok(Observation {
            company: r.get(0)?,
            industry: r.get(1)?,
            metric: r.get(2)?,
            period: r.get(3)?,
            date: r.get(4)?,
            currency: r.get(5)?,
            unit: r.get(6)?,
            basis: r.get(7)?,
            kind: r.get(8)?,
            origin: r.get(9)?,
            source: r.get(10)?,
            value,
            verified,
            change,
            conflict: r.get(14)?,
            item: r.get(15)?,
            ticker: r.get(16)?,
            exchange: r.get(17)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub type RelationRow = (String, String, String, String, String);
pub fn relations(conn: &Connection) -> Result<Vec<RelationRow>> {
    Ok(conn.prepare("SELECT c.name,x.kind,o.name,x.note,r.id FROM intel_relation x JOIN intel_company c ON c.id=x.subject
       JOIN intel_company o ON o.id=x.object JOIN intel_report r ON r.id=x.item
       WHERE r.state='saved' ORDER BY r.imported DESC LIMIT 200")?
        .query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?.collect::<rusqlite::Result<_>>()?)
}
pub type TimelineRow = (String, String, String, String, String, String);
pub fn thesis_timeline(conn: &Connection) -> Result<Vec<TimelineRow>> {
    Ok(conn.prepare("SELECT d.title,COALESCE(NULLIF(r.occurred,''),substr(r.imported,1,10)),t.ai,t.user,t.reason,r.id
        FROM intel_thesis t JOIN documents d ON d.id=t.thesis JOIN intel_report r ON r.id=t.item
        WHERE d.deleted=0 AND r.state='saved' ORDER BY 2 DESC LIMIT 200")?
        .query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?.collect::<rusqlite::Result<_>>()?)
}
#[derive(Clone, Debug, Default)]
pub struct Dashboard {
    pub unread: i64,
    pub flagged: i64,
    pub draft: i64,
    pub discovery: i64,
    pub industries: Vec<(String, i64)>,
    pub sections: Vec<(String, Vec<Item>)>,
}
pub const WIDGETS: &[&str] = &[
    "오늘의 글로벌 브리핑",
    "매크로 변화",
    "산업 변화",
    "주요 기업 업데이트",
    "보유 기업",
    "관심 기업",
    "투자 기회",
    "실적 전망",
    "가설 변화",
    "위험 요인",
    "실적·이벤트 일정",
    "최근 주요 변화",
    "산업별 정보 분포",
    "읽지 않은 리서치",
    "추가 검증",
];
pub fn dashboard(conn: &Connection, days: u16) -> Result<Dashboard> {
    let (draft, unread, flagged) = conn.query_row(
        "SELECT
        (SELECT count(*) FROM intel_report WHERE state='draft'),
        count(*) FILTER(WHERE r.unread), count(*) FILTER(WHERE r.flagged)
        FROM intel_report r
        WHERE r.state='saved'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let discovery = conn.query_row(
        "SELECT count(*) FROM intel_discovery d JOIN intel_company c ON c.id=d.company
        WHERE c.tier=4 AND c.stock IS NULL AND d.status<>'제외' AND (d.item IS NULL OR EXISTS
        (SELECT 1 FROM intel_report r WHERE r.id=d.item AND r.state='saved'))",
        [],
        |r| r.get(0),
    )?;
    let industries = conn.prepare("SELECT substr(i.path,1,instr(i.path||'/','/')-1) lane,count(DISTINCT r.id) count
        FROM intel_report_industry i JOIN intel_report r ON r.id=i.item
        WHERE r.state='saved' AND COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'))>=date('now','localtime','-'||?1||' days')
        GROUP BY lane ORDER BY count DESC,lane LIMIT 12")?.query_map([days],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let conditions = [
        "AND COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'))=date('now','localtime')",
        "AND (r.kind IN ('매크로','macro') OR EXISTS(SELECT 1 FROM intel_report_industry i WHERE i.item=r.id AND i.path LIKE '매크로 경제%'))",
        "AND EXISTS(SELECT 1 FROM intel_report_industry i WHERE i.item=r.id AND i.path NOT LIKE '매크로 경제%')",
        "AND EXISTS(SELECT 1 FROM intel_report_company x WHERE x.item=r.id)",
        "AND EXISTS(SELECT 1 FROM intel_report_company x JOIN intel_company c ON c.id=x.company JOIN stocks s ON s.id=c.stock WHERE x.item=r.id AND s.deleted=0 AND json_extract(s.json,'$.holding')=1)",
        "AND EXISTS(SELECT 1 FROM intel_report_company x JOIN intel_company c ON c.id=x.company JOIN stocks s ON s.id=c.stock WHERE x.item=r.id AND s.deleted=0 AND COALESCE(json_extract(s.json,'$.unlisted'),0)=0 AND (json_extract(s.json,'$.holding')=0 OR EXISTS(SELECT 1 FROM json_each(s.json,'$.also') p WHERE json_extract(p.value,'$.holding')=0)))",
        "AND EXISTS(SELECT 1 FROM intel_discovery d JOIN intel_company c ON c.id=d.company WHERE d.item=r.id AND c.tier=4 AND c.stock IS NULL AND d.status<>'제외')",
        "AND (EXISTS(SELECT 1 FROM intel_estimate e WHERE e.item=r.id) OR json_extract(r.meta,'$.event_type')='실적 전망 변경')",
        "AND EXISTS(SELECT 1 FROM intel_thesis t WHERE t.item=r.id)",
        "AND (json_array_length(json_extract(r.meta,'$.risks'))>0 OR r.impact IN ('negative','부정'))",
        "AND COALESCE(NULLIF(json_extract(r.meta,'$.event_date'),''),r.occurred)>=date('now','localtime')",
        "",
        "AND 0",
        "AND r.unread=1",
        "AND (r.flagged=1 OR json_array_length(json_extract(r.meta,'$.checks'))>0 OR EXISTS(SELECT 1 FROM intel_estimate e WHERE e.item=r.id AND e.verified=0))",
    ];
    let mut sections = Vec::new();
    for (index, (title, filter)) in WIDGETS.iter().zip(conditions).enumerate() {
        let period = if index == 10 {
            ""
        } else {
            "AND COALESCE(NULLIF(r.occurred,''),NULLIF(r.published,''),NULLIF(r.analyzed,''),date(r.imported,'localtime'))>=date('now','localtime','-'||?1||' days')"
        };
        let order = if index == 10 {
            "COALESCE(NULLIF(json_extract(r.meta,'$.event_date'),''),r.occurred) ASC"
        } else {
            "r.importance IS NULL,r.importance DESC,r.imported DESC"
        };
        let query = format!("SELECT {ROW} FROM intel_report r WHERE r.state='saved' {period} {filter} ORDER BY {order} LIMIT 5");
        let mut stmt = conn.prepare(&query)?;
        let rows = if index == 10 {
            stmt.query_map([], item)?
        } else {
            stmt.query_map([days], item)?
        };
        sections.push(((*title).into(), rows.collect::<rusqlite::Result<_>>()?));
    }
    Ok(Dashboard {
        unread,
        flagged,
        draft,
        discovery,
        industries,
        sections,
    })
}

#[derive(Clone, Debug)]
pub struct Related {
    pub kind: String,
    pub id: String,
    pub title: String,
}
pub fn unified(conn: &Connection, query: &str) -> Result<Vec<Related>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let sql = "SELECT '문서',id,title FROM documents WHERE deleted=0 AND (instr(lower(title),lower(?1))>0 OR instr(lower(body),lower(?1))>0)
        UNION ALL SELECT '종목',id,name FROM stocks WHERE deleted=0 AND (instr(lower(name),lower(?1))>0 OR instr(lower(ticker),lower(?1))>0)
        UNION ALL SELECT '기업',id,name FROM intel_company WHERE stock IS NULL AND (instr(lower(name),lower(?1))>0 OR instr(lower(ticker),lower(?1))>0 OR instr(lower(aliases),lower(?1))>0)
        UNION ALL SELECT '산업',path,path FROM intel_industry WHERE instr(lower(path),lower(?1))>0 LIMIT 60";
    Ok(conn
        .prepare(sql)?
        .query_map([query.trim()], |r| {
            Ok(Related {
                kind: r.get(0)?,
                id: r.get(1)?,
                title: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

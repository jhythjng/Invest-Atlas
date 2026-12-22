use super::{analysis::*, pdf};
use crate::{
    database::Database,
    domain::{id, now, Document, Kind, Stock},
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn migrate(c: &mut Connection) -> Result<()> {
    let v: i32 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v == 1 {
        let tx = c.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        for (kind,items) in [("topics","글로벌 경제,미국 경제,한국 경제,중국 경제,일본 경제,유럽 경제,통화정책,재정정책,기준금리,국채금리,환율,인플레이션,글로벌 유동성,신용시장,원자재,지정학,주식시장 전망,자산배분,경기 사이클"),("industries","반도체,반도체/DRAM,반도체/NAND,반도체/HBM,반도체/파운드리,반도체/시스템 반도체,반도체/반도체 장비,반도체/반도체 소재,반도체/첨단 패키징,AI 인프라,AI 인프라/GPU,AI 인프라/ASIC,AI 인프라/TPU,AI 인프라/클라우드,AI 인프라/데이터센터,AI 인프라/AI 소프트웨어,AI 인프라/전력 인프라,자동차,자동차/전기차,자동차/자율주행,자동차/배터리,자동차/자동차 부품,바이오 및 제약,디스플레이,전자부품,에너지,금융,소비재,기타 산업")]{for name in items.split(','){entity(&tx,kind,name,"")?;}}
        tx.commit()?;
    }
    if v <= 2 {
        let tx = c.transaction()?;
        // Early schema-2 builds shipped before the optional PDF and profile fields.
        let has_sizes: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('research_files') WHERE name='sizes')",
            [],
            |row| row.get(0),
        )?;
        if !has_sizes {
            tx.execute_batch(
                "ALTER TABLE research_files ADD COLUMN sizes TEXT NOT NULL DEFAULT '[]'",
            )?;
        }
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS research_affiliations(analyst TEXT NOT NULL REFERENCES research_entities, institution TEXT NOT NULL, since TEXT NOT NULL, PRIMARY KEY(analyst,institution,since));
             CREATE INDEX IF NOT EXISTS research_affiliations_org ON research_affiliations(institution,since);
             CREATE TABLE IF NOT EXISTS research_images(hash TEXT PRIMARY KEY,extension TEXT NOT NULL,bytes BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS research_note_images(report TEXT NOT NULL REFERENCES research_reports,hash TEXT NOT NULL REFERENCES research_images,PRIMARY KEY(report,hash));"
        )?;
        tx.execute_batch(include_str!("annotations.sql"))?;
        tx.commit()?;
    }
    Ok(())
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Report {
    pub id: String,
    pub hash: Option<String>,
    pub revision: i64,
    pub created: String,
    pub updated: String,
    pub opened: String,
    pub last_page: i32,
    pub meta: Meta,
    pub analysis: String,
    pub personal: String,
    pub stocks: Vec<String>,
    pub favorite: bool,
    pub archived: bool,
    pub deleted: bool,
}
impl Report {
    pub fn new() -> Self {
        Self {
            id: id(),
            created: now(),
            last_page: 1,
            meta: BTreeMap::from([
                ("title".into(), json!("새 리포트")),
                ("report_type".into(), json!("미분류")),
                ("status".into(), json!("AI 분석 대기")),
            ]),
            ..Default::default()
        }
    }
    pub fn get(&self, k: &str) -> String {
        val(&self.meta, k)
    }
    pub fn title(&self) -> String {
        self.get("title")
    }
}
pub fn load(c: &Connection, id: &str) -> Result<Report> {
    let mut r=c.query_row("SELECT id,hash,revision,created,updated,opened,last_page,meta,analysis,personal,favorite,archived,deleted FROM research_reports WHERE id=?",[id],|r|Ok(Report{id:r.get(0)?,hash:r.get(1)?,revision:r.get(2)?,created:r.get(3)?,updated:r.get(4)?,opened:r.get(5)?,last_page:r.get(6)?,meta:serde_json::from_str(&r.get::<_,String>(7)?).map_err(|e|rusqlite::Error::FromSqlConversionFailure(7,rusqlite::types::Type::Text,Box::new(e)))?,analysis:r.get(8)?,personal:r.get(9)?,favorite:r.get(10)?,archived:r.get(11)?,deleted:r.get(12)?,stocks:vec![]}))?;
    r.stocks = strings(
        c,
        "SELECT stock FROM research_companies WHERE report=? ORDER BY stock",
        id,
    )?;
    Ok(r)
}
pub fn strings(c: &Connection, sql: &str, arg: &str) -> Result<Vec<String>> {
    let mut st = c.prepare(sql)?;
    let rows = st.query_map([arg], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
fn entity(c: &Connection, k: &str, name: &str, scope: &str) -> Result<String> {
    if k == "analysts" {
        let matches=strings(c,"SELECT DISTINCT e.id FROM research_entities e JOIN research_affiliations a ON a.analyst=e.id WHERE e.kind='analysts' AND e.name||char(31)||a.institution=?",&format!("{name}\x1f{scope}"))?;
        if matches.len() == 1 {
            return Ok(matches[0].clone());
        }
    }
    c.execute("INSERT INTO research_entities(id,kind,name,scope) VALUES(?,?,?,?) ON CONFLICT(kind,name,scope) DO NOTHING",params![id(),k,name,scope])?;
    Ok(c.query_row(
        "SELECT id FROM research_entities WHERE kind=? AND name=? AND scope=?",
        params![k, name, scope],
        |r| r.get(0),
    )?)
}
pub fn stock_terms(s: &Stock) -> String {
    let aliases = match s.ticker.to_ascii_uppercase().as_str() {
        "005930" => "Samsung Electronics 삼성전자",
        "000660" => "SK Hynix SK하이닉스",
        "NVDA" => "NVIDIA 엔비디아",
        "MU" => "Micron Technology 마이크론",
        _ => "",
    };
    format!(
        "{} | {} | {} | {} | {} | {} | {} | {} | {}",
        s.name,
        s.ticker,
        s.country,
        s.exchange,
        s.tags,
        s.industry,
        aliases,
        s.english_name,
        s.aliases
    )
}
pub fn resolve<'a>(stocks: &'a [Stock], s: &str) -> Option<&'a Stock> {
    let q = s.trim().to_lowercase();
    let mut hits = stocks.iter().filter(|v| {
        !v.deleted
            && (v.id == s
                || !q.is_empty()
                    && (v.english_name.to_lowercase() == q
                        || v.aliases.split(',').any(|n| n.trim().to_lowercase() == q))
                || v.name.to_lowercase() == q
                || v.ticker.to_lowercase() == q
                || v.tags.split(',').any(|a| a.trim().to_lowercase() == q)
                || match v.ticker.as_str() {
                    "005930" => q == "samsung electronics",
                    "000660" => q == "sk hynix",
                    "MU" => matches!(q.as_str(), "micron technology" | "마이크론"),
                    "NVDA" => matches!(q.as_str(), "nvidia" | "엔비디아"),
                    _ => false,
                })
    });
    let hit = hits.next()?;
    hits.next().is_none().then_some(hit)
}
pub fn save(db: &mut Database, r: &Report, reason: &str) -> Result<()> {
    let tx = db.conn.transaction()?;
    write(&tx, r, reason)?;
    tx.commit()?;
    Ok(())
}
pub(crate) fn write(tx: &Transaction, r: &Report, reason: &str) -> Result<()> {
    crate::database::validate_id(&r.id)?;
    ensure!(!r.title().trim().is_empty(), "리포트 제목이 필요합니다");
    let ts = now();
    let n=tx.execute("INSERT INTO research_reports(id,hash,revision,created,updated,meta,analysis,personal,favorite,archived,deleted) SELECT ?1,?2,1,?3,?4,?5,?6,?7,?8,?9,?10 WHERE ?11=0 OR EXISTS(SELECT 1 FROM research_reports WHERE id=?1) ON CONFLICT(id) DO UPDATE SET hash=excluded.hash,revision=research_reports.revision+1,updated=excluded.updated,meta=excluded.meta,analysis=excluded.analysis,personal=excluded.personal,favorite=excluded.favorite,archived=excluded.archived,deleted=excluded.deleted WHERE research_reports.revision=?11",params![r.id,r.hash,r.created,ts,serde_json::to_string(&r.meta)?,r.analysis,r.personal,r.favorite,r.archived,r.deleted,r.revision])?;
    ensure!(
        n == 1,
        "다른 변경 사항이 있습니다. 현재 초안을 보존하고 리포트를 다시 여세요."
    );
    tx.execute("DELETE FROM research_companies WHERE report=?", [&r.id])?;
    for s in &r.stocks {
        tx.execute(
            "INSERT OR IGNORE INTO research_companies VALUES(?,?)",
            params![r.id, s],
        )?;
    }
    tx.execute("DELETE FROM research_links WHERE report=?", [&r.id])?;
    let institution = r.get("institution");
    for k in [
        "institution",
        "analysts",
        "industries",
        "topics",
        "tags",
        "collections",
    ] {
        for name in list(&r.meta, k) {
            let scope = if k == "analysts" { &institution } else { "" };
            let key = entity(tx, k, &name, scope)?;
            if k == "analysts" && !scope.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO research_affiliations VALUES(?,?,?)",
                    params![key, scope, ""],
                )?;
            }
            tx.execute(
                "INSERT OR IGNORE INTO research_links VALUES(?,?)",
                params![r.id, key],
            )?;
        }
    }
    tx.execute("DELETE FROM research_estimates WHERE report=?", [&r.id])?;
    if let Some(v) = r.meta.get("financial_estimates").filter(|v| !v.is_null()) {
        for e in serde_json::from_value::<Vec<Estimate>>(v.clone())? {
            e.check()?;
            let candidates = r
                .stocks
                .iter()
                .filter(|sid| {
                    if e.company.is_empty() {
                        return r.stocks.len() == 1;
                    }
                    tx.query_row("SELECT json FROM stocks WHERE id=?", [sid], |row| {
                        row.get::<_, String>(0)
                    })
                    .ok()
                    .and_then(|s| serde_json::from_str::<Stock>(&s).ok())
                    .is_some_and(|s| resolve(&[s], &e.company).is_some())
                })
                .collect::<Vec<_>>();
            if candidates.len() == 1 {
                tx.execute(
                    "INSERT INTO research_estimates VALUES(?,?,?)",
                    params![r.id, candidates[0], serde_json::to_string(&e)?],
                )?;
            }
        }
    }
    tx.execute("DELETE FROM research_fts WHERE report=?", [&r.id])?;
    for (source, body) in [
        (
            "등록 정보",
            r.meta.values().map(display).collect::<Vec<_>>().join(" "),
        ),
        ("AI 분석", r.analysis.clone()),
        ("개인 노트", r.personal.clone()),
    ] {
        if !body.is_empty() {
            tx.execute(
                "INSERT INTO research_fts VALUES(?,?,?)",
                params![r.id, source, body],
            )?;
        }
    }
    tx.execute(
        "INSERT INTO research_versions(report,created,reason,snapshot) VALUES(?,?,?,?)",
        params![r.id, ts, reason, serde_json::to_string(r)?],
    )?;
    Ok(())
}

pub struct Prepared {
    pub name: String,
    pub bytes: Vec<u8>,
    pub hash: String,
    pub index: pdf::Index,
}
impl Prepared {
    pub fn open(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(512 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Self::from_bytes(name, bytes)
    }

    /// A PDF already in memory, such as one just downloaded, under `name`.
    pub fn from_bytes(name: String, bytes: Vec<u8>) -> Result<Self> {
        ensure!(
            bytes.len() <= 512 * 1024 * 1024,
            "PDF 파일이 512 MiB를 초과합니다."
        );
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let index = pdf::index(&bytes)?;
        Ok(Self {
            name,
            bytes,
            hash,
            index,
        })
    }
}
pub enum Imported {
    Created(String),
    Duplicate(String),
}
pub fn file_path(root: &Path, hash: &str) -> Result<PathBuf> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "PDF 식별자 오류"
    );
    Ok(root.join("attachments").join(hash))
}
pub fn import(
    db: &mut Database,
    p: Prepared,
    attach: Option<&str>,
    separate: bool,
) -> Result<Imported> {
    let tx = db.conn.transaction()?;
    let exists = tx
        .query_row(
            "SELECT id FROM research_reports WHERE hash=? ORDER BY deleted,created LIMIT 1",
            [&p.hash],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if !separate && attach.is_none() {
        if let Some(id) = exists {
            return Ok(Imported::Duplicate(id));
        }
    }
    let mut r = match attach {
        Some(id) => load(&tx, id)?,
        None => Report::new(),
    };
    ensure!(r.hash.is_none(), "원본이 이미 연결되어 있습니다.");
    r.hash = Some(p.hash.clone());
    if attach.is_none() {
        r.meta.insert(
            "title".into(),
            json!(Path::new(&p.name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()),
        );
    }
    register_pdf(&tx, &db.root, p)?;
    write(&tx, &r, "PDF 등록")?;
    tx.commit()?;
    Ok(Imported::Created(r.id))
}
pub(crate) fn register_pdf(tx: &Transaction, root: &Path, p: Prepared) -> Result<()> {
    let dest = file_path(root, &p.hash)?;
    if dest.exists() {
        ensure!(
            crate::backup::digest(&dest)? == p.hash,
            "기존 PDF 체크섬 불일치"
        )
    } else {
        let mut f = tempfile::NamedTempFile::new_in(root.join("attachments"))?;
        f.write_all(&p.bytes)?;
        f.as_file().sync_all()?;
        f.persist_noclobber(&dest)?;
    }
    let added = tx.execute(
        "INSERT OR IGNORE INTO research_files(hash,original,bytes,pages,sizes,outline) VALUES(?,?,?,?,?,?)",
        params![
            p.hash,
            p.name,
            p.bytes.len(),
            p.index.pages.len(),
            serde_json::to_string(&p.index.sizes)?,
            serde_json::to_string(&p.index.outline)?
        ],
    )?;
    if added == 1 {
        for (i, body) in p.index.pages.into_iter().enumerate() {
            tx.execute(
                "INSERT INTO research_pages VALUES(?,?,?)",
                params![p.hash, i + 1, body],
            )?;
            if !body.is_empty() {
                tx.execute(
                    "INSERT INTO research_fts VALUES(?,?,?)",
                    params![p.hash, format!("PDF p.{}", i + 1), body],
                )?;
            }
        }
    }
    Ok(())
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Filter {
    pub recent_days: u16,
    pub counter: bool,
    pub entity: String,
    pub shelf: String,
    pub query: String,
    pub stock: String,
    pub industry: String,
    pub industry_scope: String,
    pub macro_topic: String,
    pub institution: String,
    pub analyst: String,
    pub tag: String,
    pub opinion: String,
    pub collection: String,
    pub from: String,
    pub until: String,
    pub added_from: String,
    pub added_until: String,
    pub importance: String,
    pub direction: String,
    pub target: String,
    pub holding: bool,
    pub favorite: bool,
    pub pending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopicKind {
    Industry,
    Macro,
}

impl TopicKind {
    pub fn field(self) -> &'static str {
        match self {
            Self::Industry => "industries",
            Self::Macro => "topics",
        }
    }

    pub fn label(self) -> &'static str {
        field_name(self.field())
    }

    fn normalized_name(self, name: &str) -> String {
        match self {
            Self::Industry => name
                .split('/')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("/"),
            Self::Macro => name.trim().to_owned(),
        }
    }

    fn normalized_names(self, names: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
        let mut seen = BTreeSet::new();
        names
            .into_iter()
            .map(|name| self.normalized_name(name.as_ref()))
            .filter(|name| !name.is_empty() && seen.insert(name.to_lowercase()))
            .collect()
    }

    pub fn names(self, meta: &Meta) -> Vec<String> {
        self.normalized_names(list(meta, self.field()))
    }

    pub fn set_names(self, meta: &mut Meta, names: &[String]) {
        let names = self.normalized_names(names);
        if names.is_empty() {
            meta.remove(self.field());
        } else {
            meta.insert(self.field().into(), json!(names));
        }
    }

    pub fn matches_scope(self, linked: &str, scope: &str) -> bool {
        let linked = self.normalized_name(linked).to_lowercase();
        let scope = self.normalized_name(scope).to_lowercase();
        !scope.is_empty()
            && (linked == scope
                || self == Self::Industry
                    && linked
                        .strip_prefix(&scope)
                        .is_some_and(|child| child.starts_with('/')))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopicFacet {
    pub name: String,
    pub report_count: usize,
}

pub fn topic_catalog(conn: &Connection, kind: TopicKind) -> Result<Vec<TopicFacet>> {
    let mut statement = conn.prepare(
        "SELECT e.name,r.id FROM research_entities e
         LEFT JOIN research_links l ON l.entity=e.id
         LEFT JOIN research_reports r ON r.id=l.report AND r.deleted=0 AND r.archived=0
         WHERE e.kind=? ORDER BY e.name",
    )?;
    let entries = statement.query_map([kind.field()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut topics: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    for entry in entries {
        let (name, report) = entry?;
        let mut topic = kind.normalized_name(&name);
        while !topic.is_empty() {
            let (_, reports) = topics
                .entry(topic.to_lowercase())
                .or_insert_with(|| (topic.clone(), BTreeSet::new()));
            if let Some(report) = &report {
                reports.insert(report.clone());
            }
            if kind == TopicKind::Macro {
                break;
            }
            let Some(parent) = topic.rfind('/') else {
                break;
            };
            topic.truncate(parent);
        }
    }
    Ok(topics
        .into_values()
        .map(|(name, reports)| TopicFacet {
            name,
            report_count: reports.len(),
        })
        .collect())
}

pub fn company_report_counts(conn: &Connection) -> Result<BTreeMap<String, usize>> {
    let mut statement = conn.prepare(
        "SELECT c.stock,count(*) FROM research_companies c
         JOIN research_reports r ON r.id=c.report AND r.deleted=0 AND r.archived=0
         GROUP BY c.stock",
    )?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub has_pdf: bool,
    pub counter: bool,
    pub archived: bool,
    pub id: String,
    pub meta: Meta,
    pub stocks: Vec<String>,
    pub created: String,
    pub updated: String,
    pub opened: String,
    pub favorite: bool,
    pub hit: String,
    pub snippet: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardGroup {
    #[default]
    Status,
    ReportType,
}

impl BoardGroup {
    pub fn field(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::ReportType => "report_type",
        }
    }

    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Status => STATUS,
            Self::ReportType => KINDS,
        }
    }

    pub fn value(self, meta: &Meta, archived: bool) -> &str {
        if self == Self::Status && archived {
            return "보관됨";
        }
        meta.get(self.field())
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    }

    pub fn move_report(self, report: &mut Report, from: &str, to: &str) -> Result<bool> {
        ensure!(!report.deleted, "삭제된 리포트는 이동할 수 없습니다");
        ensure!(
            self.columns().contains(&to),
            "보드 이동 대상이 올바르지 않습니다"
        );
        let current = self.value(&report.meta, report.archived);
        if current == to {
            return Ok(false);
        }
        ensure!(
            current == from,
            "리포트 속성이 변경되었습니다. 새 위치에서 이동하세요"
        );
        if self == Self::Status {
            report.archived = to == "보관됨";
        }
        report.meta.insert(self.field().into(), json!(to));
        Ok(true)
    }
}

pub fn relocate(
    db: &mut Database,
    id: &str,
    group: BoardGroup,
    from: &str,
    to: &str,
) -> Result<bool> {
    let tx = db.conn.transaction()?;
    let mut report = load(&tx, id)?;
    let changed = group.move_report(&mut report, from, to)?;
    if changed {
        write(&tx, &report, "보드에서 리포트 이동")?;
    }
    tx.commit()?;
    Ok(changed)
}
impl Row {
    pub fn get(&self, k: &str) -> String {
        val(&self.meta, k)
    }
    pub(super) fn source(&self) -> String {
        let publisher = self.get("institution");
        if publisher.trim().is_empty() {
            self.get("source_url")
        } else {
            publisher
        }
    }
}

#[derive(Clone, Debug)]
pub struct RelatedReport {
    pub row: Row,
    pub stocks: Vec<String>,
    pub industries: Vec<String>,
    pub macro_topics: Vec<String>,
}

pub fn related_reports(db: &Database, source: &Report, limit: usize) -> Result<Vec<RelatedReport>> {
    let industry = TopicKind::Industry;
    let macro_topic = TopicKind::Macro;
    let industries = industry.names(&source.meta);
    let topics = macro_topic.names(&source.meta);
    let stocks = db
        .stocks()?
        .into_iter()
        .filter(|stock| !stock.deleted && source.stocks.contains(&stock.id))
        .map(|stock| stock.id)
        .collect::<BTreeSet<_>>();
    if limit == 0 || stocks.is_empty() && industries.is_empty() && topics.is_empty() {
        return Ok(Vec::new());
    }

    let mut relations = Vec::new();
    for row in listing(db, &Filter::default())? {
        if row.id == source.id {
            continue;
        }
        let matching_stocks = row
            .stocks
            .iter()
            .filter(|id| stocks.contains(*id))
            .cloned()
            .collect::<Vec<_>>();
        let matching_industries = industry
            .names(&row.meta)
            .into_iter()
            .filter(|name| {
                industries.iter().any(|source_name| {
                    industry.matches_scope(name, source_name)
                        || industry.matches_scope(source_name, name)
                })
            })
            .collect::<Vec<_>>();
        let matching_topics = macro_topic
            .names(&row.meta)
            .into_iter()
            .filter(|name| {
                topics
                    .iter()
                    .any(|source_name| macro_topic.matches_scope(name, source_name))
            })
            .collect::<Vec<_>>();
        if !matching_stocks.is_empty()
            || !matching_industries.is_empty()
            || !matching_topics.is_empty()
        {
            relations.push(RelatedReport {
                row,
                stocks: matching_stocks,
                industries: matching_industries,
                macro_topics: matching_topics,
            });
        }
    }
    relations.sort_by(|a, b| {
        let rank = |r: &RelatedReport| {
            let direct = !r.stocks.is_empty();
            let industry = !r.industries.is_empty();
            let macro_topic = !r.macro_topics.is_empty();
            (
                usize::from(direct) + usize::from(industry) + usize::from(macro_topic),
                direct,
                industry,
            )
        };
        rank(b)
            .cmp(&rank(a))
            .then_with(|| b.row.updated.cmp(&a.row.updated))
            .then_with(|| a.row.id.cmp(&b.row.id))
    });
    relations.truncate(limit);
    Ok(relations)
}

pub fn listing(db: &Database, f: &Filter) -> Result<Vec<Row>> {
    let membership = if f.entity.is_empty() {
        None
    } else {
        Some(
            strings(
                &db.conn,
                "SELECT report FROM research_links WHERE entity=?",
                &f.entity,
            )?
            .into_iter()
            .collect::<BTreeSet<_>>(),
        )
    };
    let q = f.query.trim();
    let folded_query = q.to_lowercase();
    let use_fts = q.chars().count() >= 3;
    let hits = if q.is_empty() {
        BTreeMap::new()
    } else {
        let sql = if use_fts {
            "SELECT report,source,snippet(research_fts,2,'〔','〕','…',18) FROM research_fts WHERE research_fts MATCH ? ORDER BY rank"
        } else {
            "SELECT report,source,substr(body,max(1,instr(lower(body),lower(?1))-25),100) FROM research_fts WHERE instr(lower(body),lower(?1))>0"
        };
        let mut s = db.conn.prepare(sql)?;
        let arg = if use_fts {
            format!("body:\"{}\"", q.replace('"', "\"\""))
        } else {
            q.into()
        };
        let mut hits = BTreeMap::new();
        for row in s.query_map([arg], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (id, src, snip) = row?;
            hits.entry(id).or_insert((src, snip));
        }
        hits
    };
    let all = db
        .stocks()?
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect::<BTreeMap<_, _>>();
    let mut st=db.conn.prepare("SELECT r.id,json_remove(r.meta,'$.structured_source','$.financial_estimates','$.assumptions','$.source_references','$.ai_interpretation'),r.created,r.updated,r.opened,r.favorite,r.hash,coalesce((SELECT group_concat(stock) FROM research_companies WHERE report=r.id),''),coalesce(f.original,''),EXISTS(SELECT 1 FROM research_citations c WHERE c.report=r.id AND c.role='반대 증거'),r.archived FROM research_reports r LEFT JOIN research_files f ON r.hash=f.hash WHERE r.deleted=? AND (? OR r.archived=?) ORDER BY r.updated DESC")?;
    let trash = f.shelf == "휴지통";
    let archive = f.shelf == "보관함";
    let earliest = (chrono::Local::now().date_naive()
        - chrono::Duration::days(i64::from(f.recent_days)))
    .to_string();
    let mut rows = st.query(params![trash, trash, archive])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        if membership.as_ref().is_some_and(|v| !v.contains(&id)) {
            continue;
        }
        let meta: Meta = serde_json::from_str(&r.get::<_, String>(1)?)?;
        let stocks = r
            .get::<_, String>(7)?
            .split(',')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect::<Vec<_>>();
        let linked = stocks
            .iter()
            .filter_map(|id| all.get(id))
            .collect::<Vec<_>>();
        let held = linked.iter().any(|s| s.holding && !s.deleted);
        let fav = r.get(5)?;
        let opened: String = r.get(4)?;
        let pending = matches!(
            val(&meta, "status").as_str(),
            "" | "미분류" | "AI 분석 대기" | "분석 진행 중"
        );
        let created: String = r.get(2)?;
        let date = val(&meta, "published_date");
        let kind = val(&meta, "report_type");
        let shelf = match f.shelf.as_str() {
            "미분류 자료" => kind == "미분류",
            "매크로 리서치" => kind == "매크로",
            "산업 리서치" => kind == "산업",
            "종목 리서치" => kind == "종목",
            "보유 종목 관련 리포트" => held,
            "관심 종목 관련 리포트" => linked
                .iter()
                .any(|s| !s.deleted && crate::stock_category::on_list(s, false)),
            "AI 분석 대기" => pending,
            "즐겨찾기" => fav,
            "미열람" => opened.is_empty(),
            "최근 열람" => !opened.is_empty(),
            _ => true,
        };
        let matches_date = |d: &str, a: &String, b: &String| {
            (a.is_empty() || d >= a.as_str())
                && (b.is_empty() || (!d.is_empty() && d <= b.as_str()))
        };
        let counter: bool = r.get(9)?;
        if !shelf
            || f.counter && !counter
            || f.recent_days > 0 && date < earliest
            || f.holding && !held
            || f.favorite && !fav
            || f.pending && !pending
            || !f.stock.is_empty() && !stocks.contains(&f.stock)
            || !matches_date(&date, &f.from, &f.until)
            || !matches_date(
                &crate::domain::local_day(&created),
                &f.added_from,
                &f.added_until,
            )
        {
            continue;
        }
        if (!f.industry_scope.is_empty()
            && !TopicKind::Industry
                .names(&meta)
                .iter()
                .any(|name| TopicKind::Industry.matches_scope(name, &f.industry_scope)))
            || (!f.macro_topic.is_empty()
                && !TopicKind::Macro
                    .names(&meta)
                    .iter()
                    .any(|name| TopicKind::Macro.matches_scope(name, &f.macro_topic)))
        {
            continue;
        }
        if [
            ("industries", &f.industry),
            ("institution", &f.institution),
            ("analysts", &f.analyst),
            ("tags", &f.tag),
            ("collections", &f.collection),
            ("investment_opinion", &f.opinion),
            ("importance", &f.importance),
            ("estimate_direction", &f.direction),
        ]
        .iter()
        .any(|(k, s)| !s.is_empty() && !val(&meta, k).to_lowercase().contains(&s.to_lowercase()))
        {
            continue;
        }
        if !f.target.is_empty() {
            let delta = target_change(&meta);
            if !delta
                .is_some_and(|d| (f.target == "상향" && d > 0.) || (f.target == "하향" && d < 0.))
            {
                continue;
            }
        }
        let hash = r.get::<_, Option<String>>(6)?.unwrap_or_default();
        let hit = hits.get(&id).or_else(|| hits.get(&hash));
        let filename: String = r.get(8)?;
        let alias_hit = !q.is_empty()
            && hit.is_none()
            && linked
                .iter()
                .any(|s| stock_terms(s).to_lowercase().contains(&folded_query));
        if !q.is_empty()
            && hit.is_none()
            && !alias_hit
            && !filename.to_lowercase().contains(&folded_query)
        {
            continue;
        }
        let (hit, snippet) = hit.cloned().unwrap_or_else(|| {
            if q.is_empty() {
                Default::default()
            } else {
                (if alias_hit { "기업" } else { "파일명" }.into(), q.into())
            }
        });
        out.push(Row {
            has_pdf: !hash.is_empty(),
            counter,
            archived: r.get(10)?,
            id,
            meta,
            stocks,
            created,
            updated: r.get(3)?,
            opened,
            favorite: fav,
            hit,
            snippet,
        });
    }
    if f.shelf == "최근 열람" {
        out.sort_by(|a, b| b.opened.cmp(&a.opened))
    }
    if f.shelf == "최근 등록" {
        out.sort_by(|a, b| b.created.cmp(&a.created))
    }
    Ok(out)
}
pub fn target_change(m: &Meta) -> Option<f64> {
    let prev = m.get("previous_target_price")?.as_f64()?;
    if prev == 0. {
        return None;
    }
    Some((m.get("target_price")?.as_f64()? / prev - 1.) * 100.)
}
#[derive(Clone, Default)]
pub struct FileInfo {
    pub sizes: Vec<(f32, f32)>,
    pub original: String,
    pub bytes: u64,
    pub pages: i32,
    pub outline: Vec<(String, i32)>,
}
pub fn file_info(c: &Connection, r: &Report) -> Result<FileInfo> {
    let Some(hash) = &r.hash else {
        return Ok(FileInfo::default());
    };
    let (original, bytes, pages, outline, sizes) = c.query_row(
        "SELECT original,bytes,pages,outline,sizes FROM research_files WHERE hash=?",
        [hash],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        },
    )?;
    let mut sizes: Vec<(f32, f32)> = serde_json::from_str(&sizes)?;
    sizes.resize(pages as usize, (595., 842.));
    Ok(FileInfo {
        sizes,
        original,
        bytes,
        pages,
        outline: serde_json::from_str(&outline)?,
    })
}
pub fn versions(c: &Connection, id: &str) -> Result<Vec<(i64, String, String)>> {
    let mut st = c.prepare(
        "SELECT id,created,reason FROM research_versions WHERE report=? ORDER BY id DESC",
    )?;
    let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub(super) fn analysis_versions(c: &Connection, id: &str) -> Result<Vec<(i64, String, String)>> {
    let mut st = c.prepare(
        "WITH bodies AS (
             SELECT id,created,reason,coalesce(json_extract(snapshot,'$.analysis'),'') AS body
             FROM research_versions WHERE report=?1
         ), changes AS (
             SELECT *,lag(body,1,'') OVER (ORDER BY id) AS previous FROM bodies
         )
         SELECT id,created,reason FROM changes WHERE body<>previous ORDER BY id DESC",
    )?;
    let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn old(c: &Connection, id: &str, version: i64) -> Result<Report> {
    let s: String = c.query_row(
        "SELECT snapshot FROM research_versions WHERE report=? AND id=?",
        params![id, version],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_str(&s)?)
}
pub fn export(db: &Database, ids: &[String], dir: &Path, pattern: &str) -> Result<()> {
    let stage = tempfile::tempdir_in(dir)?;
    for id in ids {
        let r = load(&db.conn, id)?;
        crate::database::validate_id(id)?;
        let folder = stage.path().join(id);
        std::fs::create_dir(&folder)?;
        std::fs::write(folder.join("metadata.json"), serde_json::to_vec_pretty(&r)?)?;
        let annotations = super::annotations::list(&db.conn, id)?;
        if !annotations.is_empty() {
            std::fs::write(
                folder.join("annotations.json"),
                serde_json::to_vec_pretty(&annotations)?,
            )?;
        }
        let (mut analysis, mut personal) = (r.analysis.clone(), r.personal.clone());
        for (uri, b) in note_images(&db.conn, id)? {
            if analysis.contains(&uri) || personal.contains(&uri) {
                let filename = uri.strip_prefix("bytes://").context("이미지 이름 오류")?;
                ensure!(
                    filename
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'.'),
                    "이미지 이름 오류"
                );
                std::fs::write(folder.join(filename), b)?;
                analysis = analysis.replace(&uri, filename);
                personal = personal.replace(&uri, filename);
            }
        }
        std::fs::write(folder.join("analysis.md"), analysis)?;
        std::fs::write(folder.join("personal.md"), personal)?;
        if let Some(hash) = &r.hash {
            let mut name = pattern.to_string();
            for k in [
                "published_date",
                "companies",
                "industries",
                "topics",
                "institution",
                "title",
            ] {
                name = name.replace(&format!("{{{k}}}"), &r.get(k))
            }
            let name = name
                .chars()
                .map(|c| {
                    if c.is_control() || "/\\:*?\"<>|".contains(c) {
                        '_'
                    } else {
                        c
                    }
                })
                .take(140)
                .collect::<String>();
            std::fs::copy(
                file_path(&db.root, hash)?,
                folder.join(format!("Report_{}.pdf", name.trim_matches([' ', '.']))),
            )?;
        }
    }
    std::fs::rename(stage.path(), dir.join(format!("Atlas-reports-{}", id())))?;
    Ok(())
}
pub struct Citation<'a> {
    pub page: i32,
    pub quote: &'a str,
    pub comment: &'a str,
    pub role: &'a str,
}
pub fn cite(
    db: &mut Database,
    rid: &str,
    existing: Option<String>,
    kind: Kind,
    source: Citation<'_>,
) -> Result<String> {
    let Citation {
        page,
        quote,
        comment,
        role,
    } = source;
    let tx = db.conn.transaction()?;
    let r = load(&tx, rid)?;
    let info = file_info(&tx, &r)?;
    ensure!(page >= 0 && page <= info.pages, "원문 페이지를 확인하세요.");
    let mut doc = if let Some(s) = existing {
        let text: String = tx.query_row(
            "SELECT json FROM documents WHERE id=? AND deleted=0",
            [s],
            |row| row.get(0),
        )?;
        serde_json::from_str(&text)?
    } else {
        if let Some(id)=tx.query_row("SELECT c.doc FROM research_citations c JOIN documents d ON c.doc=d.id WHERE c.report=?1 AND c.page=?2 AND c.quote=?3 AND c.role=?4 AND d.deleted=0",params![rid,page,quote,role],|r|r.get(0)).optional()?{return Ok(id)}
        let mut d = Document::new(kind);
        d.title = format!("{} · {}", role, r.title());
        d.stock_ids = r.stocks.clone();
        d
    };
    let n = tx.execute(
        "INSERT OR IGNORE INTO research_citations VALUES(?,?,?,?,?,?)",
        params![rid, doc.id, page, quote, comment, role],
    )?;
    if n > 0 {
        let body = format!(
            "\n\n> {quote}\n\n{comment}\n\n출처 · {} ({}, {}) · p.{page}",
            r.title(),
            r.get("institution"),
            r.get("published_date")
        );
        if role == "반대 증거" {
            doc.counter.push_str(&body)
        } else {
            doc.body.push_str(&body)
        }
        if role == "추적 지표" {
            doc.indicator = Some(crate::tracking::Observation {
                name: quote.into(),
                unit: String::new(),
                value: None,
            });
        }
        doc.updated = now();
        Database::write_document(&tx, &doc, "리포트 원문 연결")?;
    }
    tx.commit()?;
    Ok(doc.id)
}
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub key: String,
    pub n: usize,
    pub mean: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub variance: f64,
    pub points: Vec<(String, f64)>,
    pub change: Option<f64>,
}
pub fn consensus(
    db: &Database,
    stock: &str,
    from: &str,
    until: &str,
    institutions: &str,
) -> Result<Vec<Sample>> {
    let mut st=db.conn.prepare("SELECT r.id,json_extract(meta,'$.institution'),json_extract(meta,'$.published_date'),e.data FROM research_estimates e JOIN research_reports r ON r.id=e.report WHERE stock=? AND deleted=0 ORDER BY json_extract(meta,'$.published_date') DESC,r.created DESC")?;
    let mut groups: BTreeMap<String, BTreeMap<String, (String, f64)>> = Default::default();
    let mut previous: BTreeMap<(String, String), f64> = BTreeMap::new();
    let allowed: BTreeSet<_> = institutions
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut rows = st.query([stock])?;
    while let Some(row) = rows.next()? {
        let org = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let date = row.get::<_, Option<String>>(2)?.unwrap_or_default();
        if org.is_empty()
            || date.is_empty()
            || date.as_str() < from
            || !until.is_empty() && date.as_str() > until
            || !allowed.is_empty() && !allowed.contains(org.as_str())
        {
            continue;
        }
        let e: Estimate = serde_json::from_str(&row.get::<_, String>(3)?)?;
        if e.kind != "estimate" || e.basis.is_empty() || e.currency.is_empty() {
            continue;
        }
        let key = format!(
            "{} · {} · {} · {} · {} · {}",
            e.fiscal_year,
            e.quarter.map(|q| format!("Q{q}")).unwrap_or("FY".into()),
            e.metric,
            e.currency,
            e.unit,
            e.basis
        );
        if let Some(value) = e.value {
            let group = groups.entry(key.clone()).or_default();
            match group.entry(org.clone()) {
                std::collections::btree_map::Entry::Occupied(_) => {
                    previous.entry((key, org)).or_insert(value);
                }
                std::collections::btree_map::Entry::Vacant(entry) => {
                    if let Some(prev) = e.previous_value {
                        previous.insert((key, org), prev);
                    }
                    entry.insert((row.get(0)?, value));
                }
            }
        }
    }
    Ok(groups
        .into_iter()
        .map(|(key, m)| {
            let pairs = m
                .iter()
                .filter_map(|(org, (_, v))| {
                    previous
                        .get(&(key.clone(), org.clone()))
                        .map(|prev| (*v, *prev))
                })
                .collect::<Vec<_>>();
            let prev = pairs.iter().map(|p| p.1).sum::<f64>();
            let change = (prev != 0.)
                .then(|| 100. * (pairs.iter().map(|p| p.0).sum::<f64>() - prev) / prev.abs());
            let points = m.into_values().collect::<Vec<_>>();
            let mut v = points.iter().map(|p| p.1).collect::<Vec<_>>();
            v.sort_by(f64::total_cmp);
            let n = v.len();
            let mean = v.iter().sum::<f64>() / n as f64;
            Sample {
                key,
                n,
                mean,
                median: (v[(n - 1) / 2] + v[n / 2]) / 2.,
                min: v[0],
                max: v[n - 1],
                variance: v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64,
                change,
                points,
            }
        })
        .collect())
}
pub(crate) fn set_deleted(db: &mut Database, ids: &[String], deleted: bool) -> Result<()> {
    let tx = db
        .conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for id in ids {
        let mut report = load(&tx, id)?;
        if report.deleted != deleted {
            report.deleted = deleted;
            write(&tx, &report, if deleted { "삭제" } else { "삭제 취소" })?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn bulk(db: &mut Database, ids: &[String], op: &str, v: &str) -> Result<()> {
    let stocks = db.stocks()?;
    let tx = db.conn.transaction()?;
    for id in ids {
        let mut r = load(&tx, id)?;
        match op {
            "보관" => r.archived = true,
            "보관 해제" => r.archived = false,
            "휴지통" => r.deleted = true,
            "복원" => {
                r.deleted = false;
                r.archived = false
            }
            "분류 변경" => {
                r.meta.insert("report_type".into(), json!(kind(v)?));
            }
            "중요도 변경" => {
                r.meta.insert("importance".into(), json!(v));
            }
            "기업 연결" => {
                let s = resolve(&stocks, v).context("등록된 기업 확인 필요")?;
                if !r.stocks.contains(&s.id) {
                    r.stocks.push(s.id.clone());
                }
                let mut names = list(&r.meta, "companies");
                if !names.contains(&s.name) {
                    names.push(s.name.clone())
                }
                r.meta.insert("companies".into(), json!(names));
            }
            "산업 연결" | "매크로 주제 연결" => {
                let topic = if op == "산업 연결" {
                    TopicKind::Industry
                } else {
                    TopicKind::Macro
                };
                ensure!(!topic.normalized_name(v).is_empty(), "값을 입력하세요");
                let mut names = topic.names(&r.meta);
                names.push(v.to_owned());
                topic.set_names(&mut r.meta, &names);
            }
            _ => {
                ensure!(!v.is_empty(), "값을 입력하세요");
                let k = match op {
                    "컬렉션 추가" => "collections",
                    _ => "tags",
                };
                let mut vals = list(&r.meta, k);
                vals.retain(|s| s != v);
                if op != "태그 제거" {
                    vals.push(v.to_owned());
                }
                r.meta.insert(k.into(), json!(vals));
            }
        }
        write(&tx, &r, op)?;
    }
    tx.commit()?;
    Ok(())
}
pub fn rename_entity(db: &mut Database, id: &str, k: &str, name: &str, note: &str) -> Result<()> {
    let tx = db.conn.transaction()?;
    let orig = tx
        .query_row(
            "SELECT name,scope FROM research_entities WHERE id=? AND kind=?",
            params![id, k],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let scope = orig.as_ref().map_or("", |o| o.1.as_str());
    let existing = tx
        .query_row(
            "SELECT id FROM research_entities WHERE kind=? AND name=? AND scope=?",
            params![k, name, scope],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let key = if orig.is_some() && existing.is_none() {
        tx.execute(
            "UPDATE research_entities SET name=? WHERE id=?",
            params![name, id],
        )?;
        id.to_string()
    } else {
        entity(&tx, k, name, scope)?
    };
    if let Some((old, _)) = orig {
        if old != name {
            let ids = strings(&tx, "SELECT report FROM research_links WHERE entity=?", id)?;
            for rid in ids {
                let mut r = load(&tx, &rid)?;
                let vals = list(&r.meta, k)
                    .into_iter()
                    .map(|s| if s == old { name.to_owned() } else { s })
                    .collect::<BTreeSet<_>>();
                r.meta.insert(
                    k.into(),
                    if k == "institution" {
                        json!(name)
                    } else {
                        json!(vals)
                    },
                );
                write(&tx, &r, "분류 이름 변경·병합")?;
            }
            if key != id {
                tx.execute("INSERT OR IGNORE INTO research_affiliations SELECT ?1,institution,since FROM research_affiliations WHERE analyst=?2",params![key,id])?;
                tx.execute("DELETE FROM research_affiliations WHERE analyst=?", [id])?;
                tx.execute("DELETE FROM research_entities WHERE id=?", [id])?;
            }
        }
    }
    tx.execute(
        "UPDATE research_entities SET profile=? WHERE id=?",
        params![note, key],
    )?;
    tx.commit()?;
    Ok(())
}
/// Stable source pointers accompany every numeric series. Calendar, unit and currency
/// are part of each series name, including for data merged from multiple institutions.
#[derive(Clone, Default, Debug)]
pub struct Trend {
    pub series: BTreeMap<String, Vec<(String, String, f64)>>,
    pub compatible: BTreeMap<String, String>,
    pub counts: BTreeMap<String, usize>,
    pub statistics: Vec<String>,
    pub personal: BTreeMap<String, (String, String, f64)>,
}
pub fn trends(db: &Database, stock: &str, from: &str, until: &str, orgs: &str) -> Result<Trend> {
    let ids=strings(&db.conn,"SELECT r.id FROM research_reports r JOIN research_companies c ON c.report=r.id WHERE c.stock=? AND deleted=0 ORDER BY json_extract(meta,'$.published_date'),created",stock)?;
    let allowed: BTreeSet<_> = orgs
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Trend::default();
    let mut targets: BTreeMap<String, BTreeMap<String, f64>> = Default::default();
    let mut freq = BTreeMap::new();
    let mut latest: BTreeMap<String, BTreeMap<String, f64>> = Default::default();
    let mut actual = BTreeMap::new();
    let mut forecasts = vec![];
    let currency: String = db.conn.query_row(
        "SELECT coalesce(json_extract(json,'$.currency'),'') FROM stocks WHERE id=?",
        [stock],
        |r| r.get(0),
    )?;
    let mut observations = Vec::new();
    for doc_id in strings(&db.conn,"SELECT d.id FROM documents d JOIN entity_links e ON e.document_id=d.id WHERE e.stock_id=? AND d.kind='review' AND d.deleted=0 ORDER BY d.date,d.updated",stock)?{
        let d=db.document(&doc_id)?;if d.stock_ids.len()!=1||d.date.as_str()<from||!until.is_empty()&&d.date.as_str()>until{continue}
        let source=format!("doc:{doc_id}");if let Some(price)=d.price{observations.push((d.date.clone(),price));out.series.entry(format!("기록 당시 주가 · {currency}")).or_default().push((source.clone(),d.date.clone(),price));}
        if d.forecast_unit.is_empty()||d.forecast_basis.is_empty()||currency.is_empty(){continue}
        for (value,period,label) in [(d.expected_profit,d.forecast_period,"나의 추정"),(d.reported_profit,d.earnings_period,"내가 기록한 공시")]{if let Some(v)=value{let p=period.trim().to_uppercase();let mut fields=p.split_whitespace();let Some(fy)=fields.next().and_then(|x|x.parse::<u16>().ok())else{continue};let part=fields.next().unwrap_or("FY");if !["FY","Q1","Q2","Q3","Q4"].contains(&part)||fields.next().is_some(){continue}
        let k=format!("{fy} · {part} · 순이익 · {currency} · {} · {}",d.forecast_unit,d.forecast_basis);if label=="나의 추정"{out.personal.insert(k.clone(),(source.clone(),d.date.clone(),v));}out.series.entry(format!("{label} · {k}")).or_default().push((source.clone(),d.date.clone(),v));}}
    }
    for id in ids {
        let r = load(&db.conn, &id)?;
        let date = r.get("published_date");
        let org = r.get("institution");
        if date.is_empty()
            || date.as_str() < from
            || !until.is_empty() && date.as_str() > until
            || !allowed.is_empty() && !allowed.contains(org.as_str())
        {
            continue;
        }
        let currency = r.get("currency");
        if let (Some(target), Some(days), Ok(start)) = (
            r.meta.get("target_price").and_then(|v| v.as_f64()),
            r.get("target_days").parse::<i64>().ok(),
            chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d"),
        ) {
            if days > 0
                && days <= 3650
                && !currency.is_empty()
                && db.conn.query_row(
                    "SELECT json_extract(json,'$.currency') FROM stocks WHERE id=?",
                    [stock],
                    |row| row.get::<_, String>(0),
                )? == currency
            {
                let end = start + chrono::Duration::days(days);
                let observations = observations
                    .iter()
                    .filter(|(s, _)| {
                        s.parse::<chrono::NaiveDate>()
                            .is_ok_and(|d| d >= start && d <= end)
                    })
                    .collect::<Vec<_>>();
                if !observations.is_empty() {
                    let hit = observations.iter().any(|(_, p)| *p >= target);
                    out.statistics.push(format!(
                        "{org} · {date} ~ {end} · 기록 주가 {}건 · 목표 {target} {currency} · {}",
                        observations.len(),
                        if hit {
                            "도달 관측"
                        } else {
                            "도달 관측 없음"
                        }
                    ));
                }
            }
        }

        let mut point = |label: String, v: f64| {
            out.series
                .entry(label)
                .or_default()
                .push((id.clone(), date.clone(), v))
        };
        if let Some(v) = r
            .meta
            .get("target_price")
            .and_then(|v| v.as_f64())
            .filter(|_| !org.is_empty() && !currency.is_empty())
        {
            let dim = format!("주가 {currency}");
            for key in [
                format!("기록 당시 주가 · {currency}"),
                format!("목표주가 · {currency} · {org}"),
                format!("표본 평균 목표주가 · {currency}"),
            ] {
                out.compatible.insert(key, dim.clone());
            }
            point(format!("목표주가 · {currency} · {org}"), v);
            let bucket = targets.entry(currency.clone()).or_default();
            bucket.insert(org.clone(), v);
            point(
                format!("표본 평균 목표주가 · {currency}"),
                bucket.values().sum::<f64>() / bucket.len() as f64,
            );
        }
        let month = date.get(..7).unwrap_or(&date).to_owned();
        let n = freq.entry(month).or_insert(0);
        *n += 1;
        point("월별 발행 누계".into(), *n as f64);
        let opinion = r.get("investment_opinion");
        if !opinion.is_empty() {
            *out.counts.entry(opinion).or_default() += 1
        }
        let mut st = db
            .conn
            .prepare("SELECT data FROM research_estimates WHERE report=? AND stock=?")?;
        let rows = st.query_map(params![id, stock], |r| r.get::<_, String>(0))?;
        for row in rows {
            let e: Estimate = serde_json::from_str(&row?)?;
            let Some(v) = e.value else { continue };
            if e.basis.is_empty() || e.currency.is_empty() {
                continue;
            }
            let key = format!(
                "{} · {} · {} · {} · {} · {}",
                e.fiscal_year,
                e.quarter.map(|q| format!("Q{q}")).unwrap_or("FY".into()),
                e.metric,
                e.currency,
                e.unit,
                e.basis
            );
            for label in [
                format!("나의 추정 · {key}"),
                format!("내가 기록한 공시 · {key}"),
                format!("기관 추정 · {org} · {key}"),
                format!("공시값 · {key}"),
            ] {
                out.compatible.insert(label, key.clone());
            }
            if e.kind == "actual" {
                actual.insert(key.clone(), (date.clone(), v));
                point(format!("공시값 · {key}"), v);
            } else if !org.is_empty() {
                forecasts.push((org.clone(), date.clone(), key.clone(), v));
                point(format!("기관 추정 · {org} · {key}"), v);
                let b = latest.entry(key.clone()).or_default();
                b.insert(org.clone(), v);
                let mean = b.values().sum::<f64>() / b.len() as f64;
                let variance = b.values().map(|x| (x - mean).powi(2)).sum::<f64>() / b.len() as f64;
                point(format!("전망 분산 · {key}"), variance);
            }
        }
    }
    let mut errors: BTreeMap<(String, String), Vec<(String, f64)>> = BTreeMap::new();
    for (o, date, key, v) in forecasts {
        if let Some((disclosed, a)) = actual.get(&key) {
            if date < *disclosed && *a != 0. {
                errors
                    .entry((o, key))
                    .or_default()
                    .push((date, 100. * (v - a) / a.abs()))
            }
        }
    }
    for ((org, key), v) in errors {
        if v.len() >= 2 {
            let n = v.len() as f64;
            out.statistics.push(format!(
                "{org} · {key} · n={} · {} ~ {} · 평균 오차 {:+.1}% · 평균 절대 오차 {:.1}%",
                v.len(),
                v.first().unwrap().0,
                v.last().unwrap().0,
                v.iter().map(|p| p.1).sum::<f64>() / n,
                v.iter().map(|p| p.1.abs()).sum::<f64>() / n
            ));
        }
    }
    Ok(out)
}

pub fn verify_originals(db: &Database) -> Result<()> {
    let mut s = db.conn.prepare("SELECT hash,bytes FROM research_files")?;
    let mut rows = s.query([])?;
    while let Some(row) = rows.next()? {
        let hash: String = row.get(0)?;
        let path = file_path(&db.root, &hash)?;
        ensure!(
            path.metadata()?.len() == row.get::<_, u64>(1)?
                && crate::backup::digest(&path)? == hash,
            "리포트 PDF 체크섬 불일치"
        );
    }
    Ok(())
}
pub fn add_note_image(db: &mut Database, rid: &str, path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(12 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 12 * 1024 * 1024, "이미지 크기 한도 12 MiB");
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()?;
    let ext = match reader.format() {
        Some(image::ImageFormat::Png) => "png",
        Some(image::ImageFormat::Jpeg) => "jpg",
        _ => anyhow::bail!("PNG 또는 JPEG 이미지가 필요합니다"),
    };
    let (w, h) = reader.into_dimensions()?;
    ensure!(
        u64::from(w) * u64::from(h) <= 16000000,
        "이미지 해상도 한도 초과"
    );
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let tx = db.conn.transaction()?;
    tx.execute(
        "INSERT OR IGNORE INTO research_images VALUES(?,?,?)",
        params![hash, ext, bytes],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO research_note_images VALUES(?,?)",
        params![rid, hash],
    )?;
    tx.commit()?;
    Ok(format!("bytes://atlas-report-{hash}.{ext}"))
}
pub fn note_images(c: &Connection, id: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let mut stmt=c.prepare("SELECT 'bytes://atlas-report-'||i.hash||'.'||i.extension,i.bytes FROM research_images i JOIN research_note_images n ON i.hash=n.hash WHERE n.report=?")?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

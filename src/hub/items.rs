//! 저장소별 자료를 하나의 목록 행으로 모은다. 저장소마다 어댑터 질의 하나씩.

use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};

pub const PAGE: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ItemKind {
    Intel,
    Library,
    Document,
    Telegram,
}

impl ItemKind {
    pub const ALL: [ItemKind; 4] = [Self::Intel, Self::Library, Self::Document, Self::Telegram];
    pub fn key(self) -> &'static str {
        match self {
            Self::Intel => "intel",
            Self::Library => "library",
            Self::Document => "document",
            Self::Telegram => "telegram",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Intel => "받은 리서치",
            Self::Library => "리포트",
            Self::Document => "기록",
            Self::Telegram => "텔레그램",
        }
    }
}

/// 허브가 모으는 대상.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Target {
    /// 앱 종목(`stocks.id`)
    Stock(String),
    /// 인텔리전스 기업(`intel_company.id`). 앱 종목이 아니어도 된다.
    Company(String),
    /// 산업 · 주제 경로. 하위 경로의 자료를 함께 모은다.
    Topic(String),
}

impl Target {
    pub fn link_kind(&self) -> (&'static str, &str) {
        match self {
            Self::Stock(id) => ("stock", id),
            Self::Company(id) => ("company", id),
            Self::Topic(path) => ("topic", path),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Filter {
    pub kind: Option<ItemKind>,
    pub verification: String,
    pub source: String,
    pub query: String,
    pub hide_refuted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    pub id: String,
    pub title: String,
    pub date: String,
    /// 문서 종류, 증권사, 작성 주체, 채널처럼 저장소마다 다른 보조 정보.
    pub detail: String,
    /// 받은 리서치의 가져오기 묶음(열 때 필요).
    pub batch: String,
    pub source_kind: String,
    pub verification: String,
    pub nature: String,
    pub stance: String,
    /// 사용자가 직접 연결한 자료면 참.
    pub manual: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub items: Vec<Item>,
    pub total: usize,
    pub more: bool,
}

const ROWS: &str = "
rows(kind,id,title,date,detail,batch) AS (
  SELECT 'document',d.id,d.title,d.date,d.kind,'' FROM documents d
    JOIN hits h ON h.kind='document' AND h.id=d.id WHERE d.deleted=0
  UNION ALL
  SELECT 'library',r.id,coalesce(json_extract(r.meta,'$.title'),''),
    coalesce(nullif(json_extract(r.meta,'$.published_date'),''),substr(r.created,1,10)),
    coalesce(json_extract(r.meta,'$.institution'),''),'' FROM research_reports r
    JOIN hits h ON h.kind='library' AND h.id=r.id WHERE r.deleted=0
  UNION ALL
  SELECT 'intel',i.id,i.title,coalesce(nullif(i.published,''),nullif(i.analyzed,''),substr(i.imported,1,10)),
    i.provider,i.source FROM intel_report i
    JOIN hits h ON h.kind='intel' AND h.id=i.id WHERE i.state='saved'
  UNION ALL
  SELECT 'telegram',t.id,t.title,t.date,t.channel,'' FROM telegram_entries t
    JOIN hits h ON h.kind='telegram' AND h.id=t.id WHERE t.deleted=0
),
listed AS (
  SELECT r.kind,r.id,r.title,r.date,r.detail,r.batch,coalesce(src.kind,'') AS source_kind,
    coalesce(s.verification,'unverified') AS verification,coalesce(s.nature,'unset') AS nature,
    coalesce(s.stance,'unset') AS stance,
    EXISTS(SELECT 1 FROM hub_link l WHERE l.item_kind=r.kind AND l.item_id=r.id
           AND l.target_kind=?1 AND l.target=?2) AS manual
  FROM rows r
  LEFT JOIN hub_item_state s ON s.item_kind=r.kind AND s.item_id=r.id
  LEFT JOIN hub_item_origin o ON o.item_kind=r.kind AND o.item_id=r.id
  LEFT JOIN hub_source src ON src.id=o.source
  WHERE (?3='' OR r.kind=?3) AND (?4='' OR coalesce(s.verification,'unverified')=?4)
    AND (?5='' OR coalesce(src.kind,'')=?5)
    AND (?6='' OR instr(lower(r.title),lower(?6))>0)
    AND (?7=0 OR coalesce(s.verification,'unverified')<>'refuted')
)";

/// 대상의 자료 행을 찾는 질의. 결과 열은 (kind,id). 매개변수 ?2가 대상 값이다.
fn hits(target: &Target) -> &'static str {
    match target {
        Target::Stock(_) => {
            "hits(kind,id) AS (
  SELECT 'document',e.document_id FROM entity_links e WHERE e.stock_id=?2
  UNION SELECT 'library',c.report FROM research_companies c WHERE c.stock=?2
  UNION SELECT 'intel',rc.item FROM intel_company ic
    JOIN intel_report_company rc ON rc.company=ic.id WHERE ic.stock=?2
  UNION SELECT l.item_kind,l.item_id FROM hub_link l WHERE l.target_kind='stock' AND l.target=?2
  UNION SELECT l.item_kind,l.item_id FROM intel_company ic
    JOIN hub_link l ON l.target_kind='company' AND l.target=ic.id WHERE ic.stock=?2
)"
        }
        Target::Company(_) => {
            "hits(kind,id) AS (
  SELECT 'intel',rc.item FROM intel_report_company rc WHERE rc.company=?2
  UNION SELECT l.item_kind,l.item_id FROM hub_link l WHERE l.target_kind='company' AND l.target=?2
  UNION SELECT 'document',e.document_id FROM intel_company ic
    JOIN entity_links e ON e.stock_id=ic.stock WHERE ic.id=?2
  UNION SELECT 'library',c.report FROM intel_company ic
    JOIN research_companies c ON c.stock=ic.stock WHERE ic.id=?2
  UNION SELECT 'intel',rc.item FROM intel_company ic JOIN intel_company other ON other.stock=ic.stock
    JOIN intel_report_company rc ON rc.company=other.id WHERE ic.id=?2 AND ic.stock IS NOT NULL
  UNION SELECT l.item_kind,l.item_id FROM intel_company ic
    JOIN hub_link l ON l.target_kind='stock' AND l.target=ic.stock WHERE ic.id=?2
)"
        }
        Target::Topic(_) => {
            "hits(kind,id) AS (
  SELECT 'intel',ri.item FROM intel_report_industry ri
    WHERE lower(ri.path)=lower(?2) OR lower(substr(ri.path,1,length(?2)+1))=lower(?2||'/')
  UNION SELECT 'library',rl.report FROM hub_topic_map m JOIN research_links rl ON rl.entity=m.entity
    WHERE lower(m.path)=lower(?2) OR lower(substr(m.path,1,length(?2)+1))=lower(?2||'/')
  UNION SELECT l.item_kind,l.item_id FROM hub_link l WHERE l.target_kind='topic'
    AND (lower(l.target)=lower(?2) OR lower(substr(l.target,1,length(?2)+1))=lower(?2||'/'))
)"
        }
    }
}

fn query(target: &Target, tail: &str) -> String {
    format!("WITH {}, {ROWS} {tail}", hits(target))
}

/// 대상의 자료를 날짜 내림차순으로 한 쪽(60건) 읽는다.
pub fn page(conn: &Connection, target: &Target, filter: &Filter, offset: usize) -> Result<Page> {
    let (link_kind, value) = target.link_kind();
    let kind = filter.kind.map_or("", ItemKind::key);
    let args = params![
        link_kind,
        value,
        kind,
        filter.verification,
        filter.source,
        filter.query.trim(),
        filter.hide_refuted
    ];
    let total = conn.query_row(&query(target, "SELECT count(*) FROM listed"), args, |r| {
        r.get::<_, usize>(0)
    })?;
    let mut stmt = conn.prepare(&query(
        target,
        &format!(
            "SELECT kind,id,title,date,detail,batch,source_kind,verification,nature,stance,manual
             FROM listed ORDER BY date DESC,title,id LIMIT {} OFFSET {offset}",
            PAGE + 1
        ),
    ))?;
    let mut items = stmt
        .query_map(args, |r| {
            Ok(Item {
                kind: ItemKind::from_key(&r.get::<_, String>(0)?).unwrap_or(ItemKind::Document),
                id: r.get(1)?,
                title: r.get(2)?,
                date: r.get(3)?,
                detail: r.get(4)?,
                batch: r.get(5)?,
                source_kind: r.get(6)?,
                verification: r.get(7)?,
                nature: r.get(8)?,
                stance: r.get(9)?,
                manual: r.get(10)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len() > PAGE;
    items.truncate(PAGE);
    Ok(Page { items, total, more })
}

/// 사용자가 자료 한 건을 대상에 직접 연결한다.
pub fn link(conn: &Connection, kind: ItemKind, id: &str, target: &Target) -> Result<bool> {
    let (target_kind, value) = target.link_kind();
    ensure!(!value.trim().is_empty(), "연결할 대상을 고르세요.");
    Ok(conn.execute(
        "INSERT OR IGNORE INTO hub_link(item_kind,item_id,target_kind,target,created) VALUES(?1,?2,?3,?4,?5)",
        params![kind.key(), id, target_kind, value, crate::domain::now()],
    )? > 0)
}

pub fn unlink(conn: &Connection, kind: ItemKind, id: &str, target: &Target) -> Result<bool> {
    let (target_kind, value) = target.link_kind();
    Ok(conn.execute(
        "DELETE FROM hub_link WHERE item_kind=?1 AND item_id=?2 AND target_kind=?3 AND target=?4",
        params![kind.key(), id, target_kind, value],
    )? > 0)
}

/// 직접 연결할 자료 후보: 연결 열이 없는 텔레그램 분석과 기록(매크로 · 산업 분석글 등).
pub fn candidates(conn: &Connection, query: &str) -> Result<Vec<Item>> {
    let mut stmt = conn.prepare(
        "SELECT kind,id,title,date,detail FROM (
           SELECT 'telegram' kind,id,title,date,channel detail FROM telegram_entries WHERE deleted=0
           UNION ALL SELECT 'document',id,title,date,kind FROM documents WHERE deleted=0
           UNION ALL SELECT 'intel',id,title,coalesce(nullif(published,''),substr(imported,1,10)),provider
             FROM intel_report WHERE state='saved'
         ) WHERE ?1='' OR instr(lower(title),lower(?1))>0
         ORDER BY date DESC,title LIMIT 40",
    )?;
    let rows = stmt
        .query_map([query.trim()], |r| {
            Ok(Item {
                kind: ItemKind::from_key(&r.get::<_, String>(0)?).unwrap_or(ItemKind::Document),
                id: r.get(1)?,
                title: r.get(2)?,
                date: r.get(3)?,
                detail: r.get(4)?,
                batch: String::new(),
                source_kind: String::new(),
                verification: String::new(),
                nature: String::new(),
                stance: String::new(),
                manual: false,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Company {
    pub id: String,
    pub name: String,
    pub market: String,
    pub stock: Option<String>,
}

pub fn companies(conn: &Connection) -> Result<Vec<Company>> {
    let mut stmt = conn.prepare(
        "SELECT id,name,trim(exchange||' '||ticker),stock FROM intel_company ORDER BY name COLLATE NOCASE LIMIT 5000",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Company {
                id: r.get(0)?,
                name: r.get(1)?,
                market: r.get(2)?,
                stock: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// 주제 고르기 목록: 인텔리전스 산업 경로와 그 상위 경로.
pub fn topics(conn: &Connection) -> Result<Vec<String>> {
    let mut all = std::collections::BTreeSet::new();
    let paths = conn
        .prepare("SELECT path FROM intel_industry")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for path in paths {
        let parts = path.split('/').collect::<Vec<_>>();
        for end in 1..=parts.len() {
            all.insert(parts[..end].join("/"));
        }
    }
    Ok(all.into_iter().collect())
}

/// 라이브러리 산업 · 주제(research_entities) 중 경로와 짝지을 수 있는 것.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub mapped: bool,
}

pub fn entities(conn: &Connection, path: &str) -> Result<Vec<Entity>> {
    let mut stmt = conn.prepare(
        "SELECT e.id,e.kind,e.name,EXISTS(SELECT 1 FROM hub_topic_map m WHERE m.entity=e.id AND m.path=?1)
         FROM research_entities e WHERE e.kind IN ('industries','topics') ORDER BY e.name COLLATE NOCASE LIMIT 2000",
    )?;
    let rows = stmt
        .query_map([path], |r| {
            Ok(Entity {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                mapped: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// 사용자가 확인한 경로 ↔ 라이브러리 주제 짝을 저장하거나 지운다.
pub fn map_topic(conn: &Connection, path: &str, entity: &str, on: bool) -> Result<()> {
    ensure!(!path.trim().is_empty(), "주제 경로를 고르세요.");
    if on {
        conn.execute(
            "INSERT OR IGNORE INTO hub_topic_map(path,entity,created) VALUES(?1,?2,?3)",
            params![path.trim(), entity, crate::domain::now()],
        )?;
    } else {
        conn.execute(
            "DELETE FROM hub_topic_map WHERE path=?1 AND entity=?2",
            params![path.trim(), entity],
        )?;
    }
    Ok(())
}

/// 대상의 표시 이름.
pub fn target_name(conn: &Connection, target: &Target) -> Result<String> {
    Ok(match target {
        Target::Stock(id) => conn
            .query_row("SELECT name FROM stocks WHERE id=?1", [id], |r| r.get(0))
            .optional()?
            .unwrap_or_default(),
        Target::Company(id) => conn
            .query_row("SELECT name FROM intel_company WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_default(),
        Target::Topic(path) => path.clone(),
    })
}

/// AI 검토용 묶음에 넣는 최대 글자 수. 넘으면 뒤쪽 자료는 제목만 남긴다.
pub const BUNDLE_LIMIT: usize = 60_000;

pub(crate) fn body(conn: &Connection, item: &Item) -> Result<String> {
    let sql = match item.kind {
        ItemKind::Intel => "SELECT coalesce(saved_body,body) FROM intel_report WHERE id=?1",
        ItemKind::Library => "SELECT analysis FROM research_reports WHERE id=?1",
        ItemKind::Document => "SELECT body FROM documents WHERE id=?1",
        ItemKind::Telegram => "SELECT markdown FROM telegram_entries WHERE id=?1",
    };
    Ok(conn
        .query_row(sql, [&item.id], |r| r.get::<_, String>(0))
        .optional()?
        .unwrap_or_default())
}

/// 고른 자료를 AI에게 붙여 넣을 Markdown 한 편으로 묶는다. 전송은 하지 않는다.
pub fn bundle(conn: &Connection, name: &str, rows: &[Item]) -> Result<String> {
    use std::fmt::Write;
    let mut text = format!(
        "# {name} · 자료 검토 묶음\n\n아래 자료 {}건의 사실 · 추정 · 의견을 구분하고, 서로 맞지 않는 주장과 확인이 필요한 근거를 짚어 주세요.\n",
        rows.len()
    );
    let mut cut = 0;
    for (index, item) in rows.iter().enumerate() {
        let state = super::state::label(&super::state::VERIFICATIONS, &item.verification);
        let mut entry = format!(
            "\n---\n\n## {}. {}\n\n- 저장소: {}\n- 날짜: {}\n- 검증: {}\n",
            index + 1,
            item.title.replace(['\r', '\n'], " "),
            item.kind.label(),
            if item.date.is_empty() {
                "-"
            } else {
                &item.date
            },
            state
        );
        if !item.source_kind.is_empty() {
            let _ = writeln!(
                entry,
                "- 출처: {}",
                super::store::source_label(&item.source_kind)
            );
        }
        let content = body(conn, item)?;
        if text.len() + entry.len() + content.len() > BUNDLE_LIMIT {
            cut += 1;
            text.push_str(&entry);
            text.push_str("\n(본문은 길이 제한으로 생략)\n");
            continue;
        }
        text.push_str(&entry);
        text.push('\n');
        text.push_str(content.trim());
        text.push('\n');
    }
    if cut > 0 {
        let _ = write!(
            text,
            "\n---\n\n길이 제한({} 글자)으로 {cut}건은 본문을 뺐습니다.\n",
            BUNDLE_LIMIT
        );
    }
    Ok(text)
}

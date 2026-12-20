//! 리서치 허브 저장: 출처, 자료 출처, 수동 연결, 주제 짝, 검증 상태.

use crate::domain::now;
use crate::intelligence::model::Research;
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};

pub const VERSION: i64 = 9;

pub const SOURCE_KINDS: [(&str, &str); 8] = [
    ("ai", "AI"),
    ("x", "X"),
    ("news", "뉴스"),
    ("broker", "증권사"),
    ("blog", "블로그"),
    ("telegram", "텔레그램"),
    ("self", "직접 작성"),
    ("other", "기타"),
];

pub fn source_label(kind: &str) -> &'static str {
    SOURCE_KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("기타", |(_, label)| label)
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS hub_source(
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK(kind IN ('ai','x','news','broker','blog','telegram','self','other')),
  handle TEXT NOT NULL DEFAULT '',
  name TEXT NOT NULL DEFAULT '',
  url TEXT NOT NULL DEFAULT '',
  note TEXT NOT NULL DEFAULT '',
  created TEXT NOT NULL,
  updated TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS hub_source_identity ON hub_source(kind,lower(handle));
CREATE TABLE IF NOT EXISTS hub_item_origin(
  item_kind TEXT NOT NULL CHECK(item_kind IN ('intel','library','document','telegram')),
  item_id TEXT NOT NULL,
  source TEXT REFERENCES hub_source(id) ON DELETE SET NULL,
  url TEXT NOT NULL DEFAULT '',
  external_id TEXT NOT NULL DEFAULT '',
  posted TEXT NOT NULL DEFAULT '',
  posted_estimated INTEGER NOT NULL DEFAULT 0 CHECK(posted_estimated IN (0,1)),
  model TEXT NOT NULL DEFAULT '',
  prompt TEXT NOT NULL DEFAULT '',
  created TEXT NOT NULL,
  PRIMARY KEY(item_kind,item_id)
);
CREATE INDEX IF NOT EXISTS hub_origin_source ON hub_item_origin(source,posted DESC);
CREATE TABLE IF NOT EXISTS hub_link(
  item_kind TEXT NOT NULL CHECK(item_kind IN ('intel','library','document','telegram')),
  item_id TEXT NOT NULL,
  target_kind TEXT NOT NULL CHECK(target_kind IN ('stock','company','topic')),
  target TEXT NOT NULL,
  created TEXT NOT NULL,
  PRIMARY KEY(item_kind,item_id,target_kind,target)
);
CREATE INDEX IF NOT EXISTS hub_link_target ON hub_link(target_kind,target,item_kind,item_id);
CREATE TABLE IF NOT EXISTS hub_topic_map(
  path TEXT NOT NULL COLLATE NOCASE REFERENCES intel_industry(path) ON UPDATE CASCADE ON DELETE CASCADE,
  entity TEXT NOT NULL REFERENCES research_entities(id) ON DELETE CASCADE,
  created TEXT NOT NULL,
  PRIMARY KEY(path,entity)
);
CREATE INDEX IF NOT EXISTS hub_topic_entity ON hub_topic_map(entity,path);
CREATE TABLE IF NOT EXISTS hub_item_state(
  item_kind TEXT NOT NULL CHECK(item_kind IN ('intel','library','document','telegram')),
  item_id TEXT NOT NULL,
  verification TEXT NOT NULL DEFAULT 'unverified'
    CHECK(verification IN ('unverified','checking','confirmed','partly','refuted')),
  nature TEXT NOT NULL DEFAULT 'unset' CHECK(nature IN ('fact','estimate','opinion','unset')),
  stance TEXT NOT NULL DEFAULT 'unset' CHECK(stance IN ('bull','bear','neutral','unset')),
  note TEXT NOT NULL DEFAULT '',
  updated TEXT NOT NULL,
  PRIMARY KEY(item_kind,item_id)
);
CREATE INDEX IF NOT EXISTS hub_state_verification ON hub_item_state(verification,updated DESC);
CREATE TABLE IF NOT EXISTS hub_state_history(
  id INTEGER PRIMARY KEY,
  item_kind TEXT NOT NULL,
  item_id TEXT NOT NULL,
  field TEXT NOT NULL,
  before TEXT NOT NULL,
  after TEXT NOT NULL,
  at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS hub_state_history_item ON hub_state_history(item_kind,item_id,id);
";

/// 버전 8 → 9. 새 표만 만들고 기존 행은 건드리지 않는다.
pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version != 8 {
        return Ok(());
    }
    let tx = conn.transaction()?;
    tx.execute_batch(SCHEMA)?;
    tx.execute(
        "INSERT OR IGNORE INTO schema_migrations VALUES(?1,?2)",
        params![VERSION, now()],
    )?;
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    Ok(())
}

/// 출처 하나를 찾거나 만든다. 같은 종류에서 계정 이름은 대소문자를 구분하지 않는다.
pub fn ensure_source(conn: &Connection, kind: &str, handle: &str, name: &str) -> Result<String> {
    ensure!(
        SOURCE_KINDS.iter().any(|(k, _)| *k == kind),
        "알 수 없는 출처 종류입니다."
    );
    let handle = handle.trim();
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM hub_source WHERE kind=?1 AND lower(handle)=lower(?2)",
            params![kind, handle],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let id = crate::domain::id();
    let stamp = now();
    conn.execute(
        "INSERT INTO hub_source(id,kind,handle,name,created,updated) VALUES(?1,?2,?3,?4,?5,?5)",
        params![id, kind, handle, name.trim(), stamp],
    )?;
    Ok(id)
}

/// 알려진 AI 서비스 이름이면 AI 출처로 본다.
pub fn is_ai_provider(provider: &str) -> bool {
    let lower = provider.to_lowercase();
    [
        "claude",
        "chatgpt",
        "gpt",
        "openai",
        "gemini",
        "perplexity",
        "grok",
        "copilot",
        "deepseek",
        "clova",
        "llama",
        "mistral",
        "ai ",
    ]
    .iter()
    .any(|name| lower.starts_with(name) || lower.contains(&format!(" {name}")))
        || lower == "ai"
}

fn text(data: &Research, key: &str) -> String {
    data.extra
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// 리서치 한 건의 출처 정보. 초안 미리보기와 저장이 같은 규칙을 쓴다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    pub kind: String,
    pub handle: String,
    pub url: String,
    pub external_id: String,
    pub posted: String,
    pub estimated: bool,
    pub model: String,
    pub prompt: String,
}

pub fn origin_of(data: &Research) -> Option<Origin> {
    let declared = text(data, "source_kind");
    let x_url = text(data, "x_url");
    let model = [text(data, "model"), text(data, "ai_model")]
        .into_iter()
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    let prompt = [text(data, "prompt"), text(data, "prompt_name")]
        .into_iter()
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    let kind = if SOURCE_KINDS.iter().any(|(k, _)| *k == declared) {
        declared
    } else if !x_url.is_empty() {
        "x".into()
    } else if !model.is_empty() || is_ai_provider(&data.provider) {
        "ai".into()
    } else if !data.provider.trim().is_empty() {
        "other".into()
    } else {
        return None;
    };
    let handle = if kind == "x" {
        let handle = text(data, "x_handle");
        if handle.is_empty() {
            data.provider
                .trim()
                .trim_start_matches("X ")
                .trim_start_matches('@')
                .to_owned()
        } else {
            handle
        }
    } else {
        data.provider.trim().to_owned()
    };
    let estimate = text(data, "posted_estimate");
    Some(Origin {
        estimated: !estimate.is_empty() && estimate == data.published_at,
        kind,
        handle,
        url: x_url,
        external_id: data.report_id.clone(),
        posted: data.published_at.clone(),
        model,
        prompt,
    })
}

/// 저장하는 리서치의 출처를 같은 트랜잭션 안에서 남긴다.
pub fn record_intel_origin(conn: &Connection, item: &str, data: &Research) -> Result<()> {
    let Some(origin) = origin_of(data) else {
        return Ok(());
    };
    let source = ensure_source(conn, &origin.kind, &origin.handle, &origin.handle)?;
    conn.execute(
        "INSERT INTO hub_item_origin(item_kind,item_id,source,url,external_id,posted,posted_estimated,model,prompt,created)
         VALUES('intel',?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(item_kind,item_id) DO UPDATE SET source=excluded.source,url=excluded.url,
           external_id=excluded.external_id,posted=excluded.posted,posted_estimated=excluded.posted_estimated,
           model=excluded.model,prompt=excluded.prompt",
        params![
            item,
            source,
            origin.url,
            origin.external_id,
            origin.posted,
            origin.estimated,
            origin.model,
            origin.prompt,
            now()
        ],
    )?;
    Ok(())
}

/// 이미 저장된 X 게시물이면 그 리서치가 든 가져오기 묶음을 돌려준다.
pub fn saved_x_batch(conn: &Connection, external_id: &str) -> Result<Option<String>> {
    if !external_id.starts_with("x:") {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT source FROM intel_report WHERE state='saved' AND external_id=?1 LIMIT 1",
            [external_id],
            |r| r.get(0),
        )
        .optional()?)
}

fn set_text(data: &mut Research, key: &str, value: &str) {
    if value.trim().is_empty() {
        data.extra.remove(key);
    } else {
        data.extra
            .insert(key.into(), serde_json::Value::String(value.trim().into()));
    }
}

/// 미리보기에서 고친 출처를 초안 메타데이터에 적는다. 본문은 바꾸지 않는다.
pub fn apply_origin(data: &mut Research, origin: &Origin) {
    set_text(data, "source_kind", &origin.kind);
    let handle = origin.handle.trim().trim_start_matches('@');
    data.provider = match origin.kind.as_str() {
        "x" if handle.is_empty() => "X".into(),
        "x" => format!("X @{handle}"),
        _ => origin.handle.trim().into(),
    };
    if origin.kind == "x" {
        set_text(data, "x_handle", handle);
    }
    set_text(data, "model", &origin.model);
    set_text(data, "prompt", &origin.prompt);
    data.extra.remove("ai_model");
    data.extra.remove("prompt_name");
    data.published_at = origin.posted.trim().into();
}

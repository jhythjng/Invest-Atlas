use anyhow::Result;
use investment_atlas::{
    database::{Database, SCHEMA_VERSION},
    domain::{Document, Kind, Stock},
    intelligence::store::*,
};
use rusqlite::types::ValueRef;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const POSTS: &str = "HBM 공급이 빠듯하다는 관찰\n\
https://x.com/alpha_desk/status/1741610183685046272?s=20\n\
2/ 가격도 오른다\n\
https://twitter.com/alpha_desk/status/1741836676101046272\n\
반대 관점\n\
https://mobile.twitter.com/beta_view/status/1741836676101046273";

fn paste(db: &mut Database, text: &str) -> Result<Vec<String>> {
    stage_daily(
        db,
        vec![Input {
            name: "클립보드 리서치".into(),
            text: text.into(),
            json_only: false,
        }],
    )
}
fn drafts(db: &Database, batches: &[String]) -> Result<Vec<(String, Option<PathBuf>)>> {
    let mut items = Vec::new();
    for batch in batches {
        items.extend(
            batch_drafts(&db.conn, batch)?
                .into_iter()
                .map(|id| (id, None)),
        );
    }
    Ok(items)
}
fn count(db: &Database, sql: &str) -> Result<i64> {
    Ok(db.conn.query_row(sql, [], |r| r.get(0))?)
}

/// 허브 표와 이전 작업 기록을 뺀 모든 표의 내용을 해시한다.
fn content_hash(db: &Database) -> Result<String> {
    let tables = db
        .conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'hub_%'
             AND name<>'schema_migrations' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut hash = Sha256::new();
    for table in tables {
        hash.update(table.as_bytes());
        let mut stmt = db.conn.prepare(&format!("SELECT * FROM \"{table}\""))?;
        let columns = stmt.column_count();
        let mut rows = stmt.query([])?;
        let mut lines = Vec::new();
        while let Some(row) = rows.next()? {
            let mut line = String::new();
            for index in 0..columns {
                line.push_str(&match row.get_ref(index)? {
                    ValueRef::Null => "∅".to_owned(),
                    ValueRef::Integer(v) => v.to_string(),
                    ValueRef::Real(v) => v.to_string(),
                    ValueRef::Text(v) => String::from_utf8_lossy(v).into_owned(),
                    ValueRef::Blob(v) => format!("{v:?}"),
                });
                line.push('\u{1f}');
            }
            lines.push(line);
        }
        lines.sort();
        for line in lines {
            hash.update(line.as_bytes());
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[test]
fn migration_to_hub_keeps_existing_rows_and_runs_once() -> Result<()> {
    let root = tempfile::tempdir()?;
    {
        let mut db = Database::open(root.path())?;
        let mut stock = Stock::default();
        stock.name = "가상전자".into();
        stock.ticker = "000001".into();
        db.save_stock(&stock)?;
        let mut doc = Document::new(Kind::Industry);
        doc.title = "가상 산업 메모".into();
        doc.body = "본문".into();
        db.save_document(&doc, "테스트")?;
        let batches = paste(
            &mut db,
            "---\ntitle: 가상 리서치\nprovider: Claude\n---\n본문",
        )?;
        let items = drafts(&db, &batches)?;
        approve(&mut db, items)?;
        // 버전 8 데이터로 되돌린다.
        db.conn.execute_batch(
            "DROP TABLE hub_state_history; DROP TABLE hub_item_state; DROP TABLE hub_topic_map;
             DROP TABLE hub_link; DROP TABLE hub_item_origin; DROP TABLE hub_source;
             DELETE FROM schema_migrations WHERE version=9; PRAGMA user_version=8;",
        )?;
    }
    let before = content_hash(&Database {
        conn: rusqlite::Connection::open(root.path().join("atlas.sqlite3"))?,
        root: root.path().to_owned(),
    })?;
    let db = Database::open(root.path())?;
    assert_eq!(
        db.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
        SCHEMA_VERSION
    );
    assert_eq!(SCHEMA_VERSION, 9);
    assert!(root.path().join("before-research-hub.sqlite3").exists());
    assert_eq!(content_hash(&db)?, before);
    for table in [
        "hub_source",
        "hub_item_origin",
        "hub_link",
        "hub_topic_map",
        "hub_item_state",
        "hub_state_history",
    ] {
        assert_eq!(count(&db, &format!("SELECT count(*) FROM {table}"))?, 0);
    }
    drop(db);
    // 다시 열어도 이전 작업은 한 번만 기록된다.
    let db = Database::open(root.path())?;
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM schema_migrations WHERE version=9"
        )?,
        1
    );
    assert_eq!(content_hash(&db)?, before);
    drop(db);
    // 더 새로운 버전은 열지 않는다.
    let conn = rusqlite::Connection::open(root.path().join("atlas.sqlite3"))?;
    conn.execute_batch("PRAGMA user_version=10")?;
    drop(conn);
    assert!(Database::open(root.path()).is_err());
    Ok(())
}

#[test]
fn x_posts_become_drafts_with_origin_and_never_duplicate() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let batches = paste(&mut db, POSTS)?;
    let items = drafts(&db, &batches)?;
    assert_eq!(items.len(), 2, "같은 계정의 타래는 한 건, 다른 계정은 따로");
    let detail_first = detail(&db.conn, &items[0].0)?;
    assert_eq!(detail_first.research.report_id, "x:1741610183685046272");
    assert_eq!(detail_first.research.provider, "X @alpha_desk");
    assert_eq!(detail_first.research.published_at, "2024-01-01");
    assert!(
        detail_first.research.body.contains("?s=20"),
        "원문은 그대로 둔다"
    );
    let saved = approve(&mut db, items)?;
    assert_eq!(saved.saved.len(), 2);

    let origin: (String, String, String, String, String, i64) = db.conn.query_row(
        "SELECT s.kind,s.handle,o.url,o.external_id,o.posted,o.posted_estimated
         FROM hub_item_origin o JOIN hub_source s ON s.id=o.source WHERE o.item_id=?1",
        [&saved.saved[0]],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        },
    )?;
    assert_eq!(
        origin,
        (
            "x".into(),
            "alpha_desk".into(),
            "https://x.com/alpha_desk/status/1741610183685046272".into(),
            "x:1741610183685046272".into(),
            "2024-01-01".into(),
            1
        )
    );
    let reports = count(&db, "SELECT count(*) FROM intel_report")?;
    let sources = count(&db, "SELECT count(*) FROM intel_source")?;

    // 같은 원문을 다시 붙여 넣기
    let again = paste(&mut db, POSTS)?;
    assert_eq!(again, batches);
    // 다른 문장과 다른 주소 형태로 같은 게시물을 붙여 넣기
    let other = paste(
        &mut db,
        "다시 읽어 볼 글\nhttps://twitter.com/ALPHA_DESK/status/1741610183685046272#x",
    )?;
    assert_eq!(other, batches);
    assert_eq!(count(&db, "SELECT count(*) FROM intel_report")?, reports);
    assert_eq!(count(&db, "SELECT count(*) FROM intel_source")?, sources);
    assert_eq!(
        count(&db, "SELECT count(*) FROM hub_source WHERE kind='x'")?,
        2
    );

    // 새 게시물이 섞이면 새 초안만 저장 대상이 된다.
    let mixed = paste(
        &mut db,
        "새 글\nhttps://x.com/gamma/status/1741836676101046280\n\
         이전 글\nhttps://x.com/beta_view/status/1741836676101046273",
    )?;
    let reading = reading(&db.conn, &mixed, None, false)?;
    let fresh = reading
        .rows
        .iter()
        .filter(|(row, _)| row.status == "draft" && !row.duplicate)
        .count();
    assert_eq!(fresh, 1);
    Ok(())
}

#[test]
fn ai_research_records_model_and_prompt() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let batches = paste(
        &mut db,
        "---\ntitle: 메모리 가격 점검\nprovider: Claude\nmodel: 가상 모델 1\nprompt: 산업 점검 프롬프트\n---\n본문",
    )?;
    let items = drafts(&db, &batches)?;
    let saved = approve(&mut db, items)?;
    let origin: (String, String, String, String) = db.conn.query_row(
        "SELECT s.kind,s.handle,o.model,o.prompt FROM hub_item_origin o JOIN hub_source s ON s.id=o.source
         WHERE o.item_id=?1",
        [&saved.saved[0]],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    assert_eq!(
        origin,
        (
            "ai".into(),
            "Claude".into(),
            "가상 모델 1".into(),
            "산업 점검 프롬프트".into()
        )
    );
    // 출처 정보가 없는 원고는 출처 행을 만들지 않는다.
    let batches = paste(&mut db, "# 출처 없는 메모\n\n본문")?;
    let items = drafts(&db, &batches)?;
    let saved = approve(&mut db, items)?;
    assert_eq!(
        db.conn.query_row(
            "SELECT count(*) FROM hub_item_origin WHERE item_id=?1",
            [&saved.saved[0]],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    Ok(())
}

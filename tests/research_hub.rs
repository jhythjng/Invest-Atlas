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
        let stock = Stock {
            name: "가상전자".into(),
            ticker: "000001".into(),
            ..Default::default()
        };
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

mod hub_lists {
    use super::*;
    use investment_atlas::hub::{
        items::{self, Filter, ItemKind, Target},
        state::{self, ItemState},
    };

    fn stock(db: &mut Database, name: &str, ticker: &str) -> Result<String> {
        let stock = Stock {
            name: name.into(),
            ticker: ticker.into(),
            exchange: "KRX".into(),
            ..Default::default()
        };
        db.save_stock(&stock)?;
        Ok(stock.id)
    }
    fn save(db: &mut Database, text: &str) -> Result<Vec<String>> {
        let batches = paste(db, text)?;
        let items = drafts(db, &batches)?;
        let result = approve(db, items)?;
        assert!(result.skipped.is_empty(), "{:?}", result.skipped);
        Ok(result.saved)
    }
    fn library_report(db: &Database, id: &str, title: &str, date: &str) -> Result<()> {
        db.conn.execute(
            "INSERT INTO research_reports(id,hash,revision,created,updated,meta,analysis,personal,favorite,archived,deleted)
             VALUES(?1,NULL,1,'2026-01-01','2026-01-01',json_object('title',?2,'published_date',?3),'','',0,0,0)",
            params![id, title, date],
        )?;
        Ok(())
    }
    use rusqlite::params;

    #[test]
    fn stock_company_and_topic_hubs_collect_every_store() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock_id = stock(&mut db, "가상전자", "000001")?;
        // 기록: 종목 연결
        let mut doc = Document::new(Kind::Review);
        doc.title = "가상전자 리뷰".into();
        doc.date = "2026-03-01".into();
        doc.stock_ids = vec![stock_id.clone()];
        db.save_document(&doc, "테스트")?;
        // 리포트 보관함: 종목 연결
        library_report(&db, "lib-1", "가상전자 증권사 리포트", "2026-02-01")?;
        db.conn.execute(
            "INSERT INTO research_companies(report,stock) VALUES('lib-1',?1)",
            [&stock_id],
        )?;
        // 받은 리서치: 기업 연결(종목코드로 앱 종목과 맞춰짐)과 산업
        let intel = save(
            &mut db,
            "---\ntitle: 가상전자 HBM 점검\nprovider: Claude\npublished_at: 2026-04-01\n\
             companies:\n  - name: 가상전자\n    exchange: KRX\n    ticker: \"000001\"\n\
             industries: [\"반도체/메모리/HBM\"]\n---\nHBM 공급 점검 본문",
        )?;
        // 앱 종목이 아닌 해외 기업
        let foreign = save(
            &mut db,
            "---\ntitle: 해외 가상 기업 점검\nprovider: Claude\n\
             companies:\n  - name: Foreign Virtual Corp\n    exchange: NASDAQ\n    ticker: FVCX\n---\n해외 기업 점검 본문",
        )?;
        // 텔레그램 분석: 연결 열이 없어 직접 연결만 된다.
        db.conn.execute(
            "INSERT INTO telegram_entries(id,title,date,channel,markdown,updated,deleted,saved)
             VALUES('tg-1','가상전자 채널 메모','2026-05-01','가상 채널','본문','2026-05-01',0,'2026-05-01')",
            [],
        )?;
        let target = Target::Stock(stock_id.clone());
        let page = items::page(&db.conn, &target, &Filter::default(), 0)?;
        let kinds = page.items.iter().map(|i| i.kind).collect::<Vec<_>>();
        assert_eq!(
            kinds,
            vec![ItemKind::Intel, ItemKind::Document, ItemKind::Library],
            "날짜 내림차순, 텔레그램은 아직 없음"
        );
        assert!(items::candidates(&db.conn, "채널 메모")?
            .iter()
            .any(|c| c.id == "tg-1"));
        assert!(items::link(&db.conn, ItemKind::Telegram, "tg-1", &target)?);
        assert!(!items::link(&db.conn, ItemKind::Telegram, "tg-1", &target)?);
        let page = items::page(&db.conn, &target, &Filter::default(), 0)?;
        assert_eq!(page.total, 4);
        assert_eq!(page.items[0].kind, ItemKind::Telegram);
        assert!(page.items[0].manual);
        // 필터
        let only = Filter {
            kind: Some(ItemKind::Library),
            ..Filter::default()
        };
        assert_eq!(items::page(&db.conn, &target, &only, 0)?.total, 1);
        let ai = Filter {
            source: "ai".into(),
            ..Filter::default()
        };
        assert_eq!(
            items::page(&db.conn, &target, &ai, 0)?.items[0].id,
            intel[0]
        );

        // 앱 종목이 아닌 기업의 허브
        let company: String = db.conn.query_row(
            "SELECT id FROM intel_company WHERE ticker='FVCX'",
            [],
            |r| r.get(0),
        )?;
        let page = items::page(&db.conn, &Target::Company(company), &Filter::default(), 0)?;
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, foreign[0]);
        // 앱 종목과 맞춰진 기업은 그 종목의 자료도 모은다.
        let linked: String = db.conn.query_row(
            "SELECT id FROM intel_company WHERE stock=?1",
            [&stock_id],
            |r| r.get(0),
        )?;
        assert_eq!(
            items::page(&db.conn, &Target::Company(linked), &Filter::default(), 0)?.total,
            4
        );

        // 주제 허브: 상위 경로가 하위 자료를 포함하고, 라이브러리 주제는 짝지은 뒤에만 들어온다.
        let topic = Target::Topic("반도체".into());
        assert_eq!(
            items::page(&db.conn, &topic, &Filter::default(), 0)?.total,
            1
        );
        db.conn.execute(
            "INSERT INTO research_entities(id,kind,name,scope,profile) VALUES('ent-1','industries','메모리','','{}')",
            [],
        )?;
        db.conn.execute(
            "INSERT INTO research_links(report,entity) VALUES('lib-1','ent-1')",
            [],
        )?;
        assert_eq!(
            items::page(&db.conn, &topic, &Filter::default(), 0)?.total,
            1
        );
        assert!(items::topics(&db.conn)?.contains(&"반도체/메모리".to_owned()));
        items::map_topic(&db.conn, "반도체/메모리", "ent-1", true)?;
        assert_eq!(
            items::page(&db.conn, &topic, &Filter::default(), 0)?.total,
            2
        );
        assert!(items::entities(&db.conn, "반도체/메모리")?
            .iter()
            .any(|e| e.id == "ent-1" && e.mapped));
        // 경로 이름을 바꾸면 짝도 따라간다.
        rename_industry(&mut db, "반도체/메모리", "반도체/기억장치")?;
        assert_eq!(
            items::page(
                &db.conn,
                &Target::Topic("반도체/기억장치".into()),
                &Filter::default(),
                0
            )?
            .total,
            2
        );
        items::map_topic(&db.conn, "반도체/기억장치", "ent-1", false)?;
        assert_eq!(
            items::page(&db.conn, &topic, &Filter::default(), 0)?.total,
            1
        );
        // 직접 연결 해제
        assert!(items::unlink(
            &db.conn,
            ItemKind::Telegram,
            "tg-1",
            &target
        )?);
        assert_eq!(
            items::page(&db.conn, &target, &Filter::default(), 0)?.total,
            3
        );
        Ok(())
    }

    #[test]
    fn verification_state_keeps_history_and_survives_backup() -> Result<()> {
        let root = tempfile::tempdir()?;
        let backups = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock_id = stock(&mut db, "가상전자", "000001")?;
        let saved = save(
            &mut db,
            "HBM 가격이 오른다는 주장\nhttps://x.com/alpha_desk/status/1741610183685046272",
        )?;
        let item = saved[0].clone();
        db.conn.execute(
            "INSERT INTO hub_link(item_kind,item_id,target_kind,target,created) VALUES('intel',?1,'stock',?2,'2026')",
            params![item, stock_id],
        )?;
        // 검증 필요 카드: 판정하지 않은 X 출처 자료
        let (count, rows) = state::pending(&db.conn, 5)?;
        assert_eq!((count, rows[0].id.as_str()), (1, item.as_str()));
        assert_eq!(
            state::get(&db.conn, ItemKind::Intel, &item)?,
            ItemState::default()
        );
        let next = ItemState {
            verification: "refuted".into(),
            stance: "bull".into(),
            note: "공급 계약 공시와 다름".into(),
            ..Default::default()
        };
        assert!(state::set(&mut db.conn, ItemKind::Intel, &item, &next)?);
        assert!(!state::set(&mut db.conn, ItemKind::Intel, &item, &next)?);
        assert_eq!(state::history(&db.conn, ItemKind::Intel, &item)?.len(), 3);
        assert_eq!(state::pending(&db.conn, 5)?.0, 0);
        assert!(state::set(
            &mut db.conn,
            ItemKind::Intel,
            &item,
            &ItemState {
                verification: "bogus".into(),
                ..ItemState::default()
            }
        )
        .is_err());

        let target = Target::Stock(stock_id.clone());
        let page = items::page(&db.conn, &target, &Filter::default(), 0)?;
        assert_eq!(page.items[0].verification, "refuted");
        assert_eq!(page.items[0].stance, "bull");
        let hidden = Filter {
            hide_refuted: true,
            ..Filter::default()
        };
        assert_eq!(items::page(&db.conn, &target, &hidden, 0)?.total, 0);

        let records = state::source_records(&db.conn)?;
        assert_eq!(records.len(), 1);
        assert_eq!((records[0].refuted, records[0].small()), (1, true));

        // 이 자료를 근거로 삼은 가설에 "근거 반박됨"
        let mut thesis = Document::new(Kind::Thesis);
        thesis.title = "가상 가설".into();
        db.save_document(&thesis, "테스트")?;
        db.conn.execute(
            "INSERT INTO intel_document(item,document) VALUES(?1,?2)",
            params![item, thesis.id],
        )?;
        let refuted = state::refuted_evidence(&db.conn, &thesis.id)?;
        assert_eq!(refuted.len(), 1);
        // 판단 기록이 참조한 기록이 반박된 경우
        let mut note = Document::new(Kind::Note);
        note.title = "가상 근거 메모".into();
        db.save_document(&note, "테스트")?;
        let mut decision = Document::new(Kind::Decision);
        decision.title = "가상 판단".into();
        decision.decision_references = vec![investment_atlas::domain::DecisionReference {
            id: note.id.clone(),
            kind: Kind::Note,
            title: note.title.clone(),
            source_date: String::new(),
            source_updated: String::new(),
            captured_at: String::new(),
            excerpt: String::new(),
        }];
        db.save_document(&decision, "테스트")?;
        assert!(state::refuted_evidence(&db.conn, &decision.id)?.is_empty());
        state::set(
            &mut db.conn,
            ItemKind::Document,
            &note.id,
            &ItemState {
                verification: "refuted".into(),
                ..ItemState::default()
            },
        )?;
        assert_eq!(
            state::refuted_evidence(&db.conn, &decision.id)?,
            vec!["가상 근거 메모".to_owned()]
        );

        // 백업 후 상태를 바꾸고 복원하면 백업 때 상태로 돌아온다.
        let backup = investment_atlas::backup::create(&db, backups.path(), 3)?;
        state::set(&mut db.conn, ItemKind::Intel, &item, &ItemState::default())?;
        investment_atlas::backup::restore(&mut db, &backup.path, backups.path())?;
        assert_eq!(
            state::get(&db.conn, ItemKind::Intel, &item)?.verification,
            "refuted"
        );
        assert_eq!(state::history(&db.conn, ItemKind::Intel, &item)?.len(), 3);
        drop(db);
        let db = Database::open(root.path())?;
        assert_eq!(
            state::get(&db.conn, ItemKind::Intel, &item)?.note,
            "공급 계약 공시와 다름"
        );
        Ok(())
    }

    #[test]
    fn first_page_of_ten_thousand_items_is_fast() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock_id = stock(&mut db, "가상전자", "000001")?;
        let tx = db.conn.transaction()?;
        tx.execute(
            "INSERT INTO intel_source(id,digest,name,original,external_id,created) VALUES('src','d','가상','','','2026')",
            [],
        )?;
        tx.execute(
            "INSERT INTO intel_company(id,identity,name,exchange,ticker,stock,tier) VALUES('co','krx:000001','가상전자','KRX','000001',?1,3)",
            [&stock_id],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO intel_industry(path) VALUES('반도체')",
            [],
        )?;
        for n in 0..10_000 {
            let date = format!("2026-{:02}-{:02}", n % 12 + 1, n % 28 + 1);
            match n % 4 {
                0 => {
                    tx.execute(
                        "INSERT INTO documents(id,kind,title,date,body,tags,updated,json) VALUES(?1,'note',?2,?3,'','',?3,'{}')",
                        params![format!("d{n}"), format!("가상 기록 {n}"), date],
                    )?;
                    if n % 8 == 0 {
                        tx.execute(
                            "INSERT INTO entity_links(document_id,stock_id) VALUES(?1,?2)",
                            params![format!("d{n}"), stock_id],
                        )?;
                    }
                }
                1 => {
                    tx.execute(
                        "INSERT INTO research_reports(id,hash,revision,created,updated,meta,analysis,personal,favorite,archived,deleted)
                         VALUES(?1,NULL,1,?2,?2,json_object('title',?3,'published_date',?2),'','',0,0,0)",
                        params![format!("r{n}"), date, format!("가상 리포트 {n}")],
                    )?;
                    if n % 8 == 1 {
                        tx.execute(
                            "INSERT INTO research_companies(report,stock) VALUES(?1,?2)",
                            params![format!("r{n}"), stock_id],
                        )?;
                    }
                }
                2 => {
                    tx.execute(
                        "INSERT INTO intel_report(id,source,ordinal,title,body,meta,digest,state,imported,published)
                         VALUES(?1,'src',?2,?3,'','{}',?1,'saved',?4,?4)",
                        params![format!("i{n}"), n, format!("가상 리서치 {n}"), date],
                    )?;
                    if n % 8 == 2 {
                        tx.execute(
                            "INSERT INTO intel_report_company(item,company) VALUES(?1,'co')",
                            [format!("i{n}")],
                        )?;
                    }
                    tx.execute(
                        "INSERT INTO intel_report_industry(item,path) VALUES(?1,'반도체')",
                        [format!("i{n}")],
                    )?;
                }
                _ => {
                    tx.execute(
                        "INSERT INTO telegram_entries(id,title,date,channel,markdown,updated,deleted,saved)
                         VALUES(?1,?2,?3,'가상 채널','',?3,0,?3)",
                        params![format!("t{n}"), format!("가상 텔레그램 {n}"), date],
                    )?;
                }
            }
        }
        tx.commit()?;
        db.conn.execute_batch("ANALYZE")?;
        for target in [Target::Stock(stock_id), Target::Topic("반도체".into())] {
            let started = std::time::Instant::now();
            let page = items::page(&db.conn, &target, &Filter::default(), 0)?;
            let elapsed = started.elapsed();
            assert_eq!(page.items.len(), items::PAGE);
            assert!(page.more);
            eprintln!("{target:?} first page {elapsed:?} total {}", page.total);
            assert!(elapsed.as_millis() < 150, "{target:?}: {elapsed:?}");
        }
        Ok(())
    }
}

#[test]
fn review_bundle_is_markdown_with_a_cap() -> Result<()> {
    use investment_atlas::hub::items::{self, Filter, Target};
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let batches = paste(
        &mut db,
        "---\ntitle: 짧은 메모\nprovider: Claude\nindustries: [\"반도체/메모리\"]\n---\n짧은 본문",
    )?;
    let items_saved = drafts(&db, &batches)?;
    approve(&mut db, items_saved)?;
    let long = format!(
        "---\ntitle: 긴 메모\nindustries: [\"반도체/메모리\"]\n---\n{}",
        "가".repeat(items::BUNDLE_LIMIT)
    );
    let batches = paste(&mut db, &long)?;
    let items_saved = drafts(&db, &batches)?;
    approve(&mut db, items_saved)?;
    let page = items::page(
        &db.conn,
        &Target::Topic("반도체".into()),
        &Filter::default(),
        0,
    )?;
    assert_eq!(page.total, 2);
    let text = items::bundle(&db.conn, "반도체", &page.items)?;
    assert!(text.starts_with("# 반도체 · 자료 검토 묶음"));
    assert!(text.contains("짧은 본문"));
    assert!(text.contains("1건은 본문을 뺐습니다"));
    assert!(text.len() < items::BUNDLE_LIMIT + 2_000);
    Ok(())
}

#[test]
fn table_rows_become_indicator_records_once() -> Result<()> {
    use investment_atlas::hub::table::{self, Dates, Plan};
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let stock = Stock {
        name: "가상전자".into(),
        ticker: "000001".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;
    let body = "| 날짜 | 가격 |\n| --- | --- |\n| 2026-01-31 | 3.25 |\n| 2026-02-28 | 3.40 |\n| 미정 | 3.5 |";
    let found = table::tables(body);
    let preview = table::preview(
        &found[0],
        &Plan {
            name: "DRAM 현물".into(),
            value: 1,
            label: None,
            dates: Dates::Column(0),
        },
    );
    assert_eq!((preview.points.len(), preview.skipped.len()), (2, 1));
    let saved = table::save(&mut db, &preview.points, "", Some(&stock.id), "합성 자료")?;
    assert_eq!((saved.saved, saved.existing), (2, 0));
    // 같은 값을 다시 보내면 새 기록을 만들지 않는다.
    let again = table::save(&mut db, &preview.points, "", Some(&stock.id), "합성 자료")?;
    assert_eq!((again.saved, again.existing), (0, 2));
    // 기존 추적 지표 화면이 읽는 경로로 보인다. 단위는 비어 있는 그대로다.
    let samples = investment_atlas::tracking::samples(&db, Some(&stock.id))?;
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0].indicator.name, "DRAM 현물");
    assert_eq!(samples[0].indicator.unit, "");
    assert_eq!(samples[0].indicator.value, Some(3.4));
    assert_eq!(samples[0].date.to_string(), "2026-02-28");
    // 단위가 다르면 다른 측정 기록이다.
    let other = table::save(
        &mut db,
        &preview.points[..1],
        "달러",
        Some(&stock.id),
        "합성 자료",
    )?;
    assert_eq!(other.saved, 1);
    Ok(())
}

#[test]
fn link_suggestions_skip_linked_targets_and_save_only_choices() -> Result<()> {
    use investment_atlas::hub::{
        items::{self, ItemKind, Target},
        suggest,
    };
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let alpha = Stock {
        name: "가상반도체".into(),
        ticker: "123456".into(),
        exchange: "KRX".into(),
        ..Default::default()
    };
    let beta = Stock {
        name: "베타소재".into(),
        ticker: "654321".into(),
        exchange: "KRX".into(),
        ..Default::default()
    };
    db.save_stock(&alpha)?;
    db.save_stock(&beta)?;
    let batches = paste(
        &mut db,
        "---\ntitle: 공급망 메모\n---\n가상반도체가 증설을 발표했다. 베타소재의 납품이 늘 것이다. AI 수요는 견조하다.",
    )?;
    let ready = drafts(&db, &batches)?;
    let saved = approve(&mut db, ready)?.saved;
    let item = &saved[0];
    let found = suggest::for_item(&db.conn, ItemKind::Intel, item)?;
    let targets = found.iter().map(|s| s.target.clone()).collect::<Vec<_>>();
    assert_eq!(
        targets,
        vec![
            Target::Stock(alpha.id.clone()),
            Target::Stock(beta.id.clone())
        ]
    );
    assert!(found[0].evidence.contains("증설"));
    // 제안만으로는 아무것도 연결되지 않는다.
    assert_eq!(count(&db, "SELECT count(*) FROM hub_link")?, 0);
    items::link(&db.conn, ItemKind::Intel, item, &targets[0])?;
    let rest = suggest::for_item(&db.conn, ItemKind::Intel, item)?;
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].target, Target::Stock(beta.id.clone()));
    Ok(())
}

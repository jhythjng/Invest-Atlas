use anyhow::Result;
use investment_atlas::{
    backup,
    database::{Database, SCHEMA_VERSION},
    domain::{Document, Kind, Stock},
    intelligence::{model::parse, store::*},
    library::store as library,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const EXAMPLE: &str = include_str!("../docs/intelligence/example.json");

fn receive(db: &mut Database, name: &str, text: &str) -> Result<String> {
    Ok(stage(
        db,
        vec![Input {
            name: name.into(),
            text: text.into(),
            json_only: name.ends_with(".json"),
        }],
    )?[0]
        .clone())
}
fn ids(db: &Database, batch: &str) -> Result<Vec<String>> {
    batch_drafts(&db.conn, batch)
}
fn no_pdf(items: Vec<String>) -> Vec<(String, Option<PathBuf>)> {
    items.into_iter().map(|id| (id, None)).collect()
}
fn approve_json(db: &mut Database, reports: Vec<Value>) -> Result<Vec<String>> {
    let batch = receive(db, "report.json", &json!({"reports":reports}).to_string())?;
    let items = ids(db, &batch)?;
    approve(db, no_pdf(items.clone()))?;
    Ok(items)
}

#[test]
fn format_and_raw_source_cover_json_markdown_fences_and_incomplete_input() -> Result<()> {
    let demo = parse(EXAMPLE, true)?;
    assert_eq!(demo.reports.len(), 1);
    assert_eq!(demo.external_id, "example-2026-11-30");
    assert_eq!(demo.reports[0].error, "");
    assert!(demo.reports[0].research.body.contains("```echarts"));
    assert!(
        parse(&format!("```json\n{EXAMPLE}\n```"), false)?.reports[0]
            .error
            .is_empty()
    );
    let input="--- atlas\n{\"schema_version\":1,\"industries\":[\"에너지\"]}\n---\n# 첫 글\n\n```text\n<!-- atlas:next -->\n```\n<!-- atlas:next -->\n# 둘째 글\n";
    let markdown = parse(input, false)?;
    assert_eq!(markdown.reports.len(), 2);
    assert_eq!(markdown.reports[0].research.title, "첫 글");
    assert!(markdown.reports[0]
        .research
        .body
        .contains("<!-- atlas:next -->"));
    assert_eq!(markdown.reports[1].research.title, "둘째 글");
    let recovered = parse("--- atlas\n{\"schema_version\":9}\n---\n# 제목", false)?;
    assert!(recovered.reports[0].error.is_empty());
    assert_eq!(recovered.reports[0].research.body, "# 제목");
    assert!(!parse("{bad JSON}", true)?.reports[0].error.is_empty());
    Ok(())
}

#[test]
fn approval_can_be_undone_and_recovers_with_pdf_in_full_backup() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let batch = receive(&mut db, "example.json", EXAMPLE)?;
    assert_eq!(receive(&mut db, "same-copy.json", EXAMPLE)?, batch);
    let item = ids(&db, &batch)?.remove(0);
    assert_eq!(original(&db.conn, &item)?, EXAMPLE);
    let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/research-sample.pdf");
    let result = approve(&mut db, vec![(item.clone(), Some(pdf))])?;
    assert_eq!(result.saved.len(), 1);
    assert_eq!(result.saved, std::slice::from_ref(&item));
    assert!(detail(&db.conn, &item)?
        .research
        .body
        .contains("```echarts"));
    assert!(library::listing(&db, &library::Filter::default())?.is_empty());
    let (attachment, _) = saved_attachment(&db.conn, &item)?.unwrap();
    assert!(library::file_path(root.path(), &attachment)?.is_file());
    let pages: i32 = db.conn.query_row(
        "SELECT pages FROM research_files WHERE hash=?",
        [&attachment],
        |r| r.get(0),
    )?;
    assert_eq!(pages, 2);
    assert_eq!(
        listing(&db.conn, "inbox", &Filter::default())?[0].status,
        "saved"
    );
    undo_approval(&mut db, &item, true)?;
    assert_eq!(detail(&db.conn, &item)?.row.status, "undone");
    assert!(listing(&db.conn, "saved", &Filter::default())?.is_empty());
    undo_approval(&mut db, &item, false)?;
    assert_eq!(detail(&db.conn, &item)?.row.status, "saved");
    let backup_dir = tempfile::tempdir()?;
    let snapshot = backup::create(&db, backup_dir.path(), 2)?;
    let dest = tempfile::tempdir()?;
    let mut restored = Database::open(dest.path())?;
    backup::restore(&mut restored, &snapshot.path, &dest.path().join("safety"))?;
    assert_eq!(original(&restored.conn, &item)?, EXAMPLE);
    assert!(library::file_path(dest.path(), &attachment)?.is_file());
    assert_eq!(detail(&restored.conn, &item)?.history.len(), 4);
    assert_eq!(
        listing(
            &restored.conn,
            "saved",
            &Filter {
                query: "가상 수치 분석".into(),
                ..Default::default()
            }
        )?
        .len(),
        1
    );
    Ok(())
}

#[test]
fn one_failed_pdf_rolls_back_batch_and_discards_new_files() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let batch = receive(
        &mut db,
        "test.md",
        "# 첫 검증\n알파\n<!-- atlas:next -->\n# 둘째 검증\n베타\n",
    )?;
    let rows = ids(&db, &batch)?;
    let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/research-sample.pdf");
    let broken = root.path().join("missing.pdf");
    assert!(approve(
        &mut db,
        vec![
            (rows[0].clone(), Some(pdf)),
            (rows[1].clone(), Some(broken))
        ]
    )
    .is_err());
    assert_eq!(ids(&db, &batch)?, rows);
    assert_eq!(
        std::fs::read_dir(root.path().join("attachments"))?.count(),
        0
    );
    let saved = approve(&mut db, no_pdf(rows))?;
    assert_eq!(saved.saved.len(), 2);
    let next = receive(
        &mut db,
        "next.json",
        "{\"reports\":[{\"body\":\"# 첫 검증\\n알파\"},{\"title\":123}]}",
    )?;
    let pending = ids(&db, &next)?;
    let result = approve(&mut db, no_pdf(pending))?;
    assert_eq!((result.saved.len(), result.skipped.len()), (0, 2));
    Ok(())
}

#[test]
fn identity_taxonomy_discovery_and_explicit_watchlist_promotion() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let held = Stock {
        name: "US Supply".into(),
        ticker: "SAME".into(),
        exchange: "NASDAQ".into(),
        holding: true,
        country: "US".into(),
        ..Default::default()
    };
    db.save_stock(&held)?;
    let item=approve_json(&mut db,vec![json!({
        "title":"국가별 공급망","body":"납기 갱신","keywords":["HBM"],
        "companies":[{"name":"US Supply","ticker":"SAME","exchange":"XNAS"},{"name":"JP Supply","ticker":"SAME","exchange":"XTKS"},
          {"name":"Private Chip","legal_id":"LEI-PRIVATE","industries":["반도체/장비 및 소재"]}]
    })])?.remove(0);
    let firms = monitored(&db.conn)?;
    let us = firms
        .iter()
        .find(|c| c.identity.name == "US Supply")
        .unwrap();
    assert_eq!(us.tier, 1);
    assert_eq!(us.stock.as_deref(), Some(held.id.as_str()));
    let jp = firms
        .iter()
        .find(|c| c.identity.name == "JP Supply")
        .unwrap();
    assert_eq!(jp.tier, 4);
    let private = firms
        .iter()
        .find(|c| c.identity.legal_id == "LEI-PRIVATE")
        .unwrap();
    assert!(private.stock.is_none());
    assert_eq!(db.stocks()?.len(), 1);
    discovery_status(
        &mut db,
        &jp.id,
        "관심 종목 등록",
        "{\"idea\":\"수출 비중 검토\"}",
    )?;
    assert_eq!(
        db.stocks()?
            .iter()
            .find(|c| c.exchange == "TSE")
            .unwrap()
            .currency,
        "JPY"
    );
    assert!(discovery_status(&mut db, &private.id, "관심 종목 등록", "{}").is_err());
    let row = detail(&db.conn, &item)?;
    assert_eq!(row.research.industries, vec!["반도체/메모리/HBM"]);
    rename_industry(&mut db, "반도체/메모리", "반도체/메모리 반도체")?;
    let filtered = listing(
        &db.conn,
        "saved",
        &Filter {
            industry: "반도체/메모리 반도체".into(),
            ..Default::default()
        },
    )?;
    assert_eq!(filtered.len(), 1);
    assert_eq!(
        detail(&db.conn, &item)?.research.industries,
        ["반도체/메모리 반도체/HBM"]
    );
    assert!(library::listing(&db, &library::Filter::default())?.is_empty());
    Ok(())
}

#[test]
fn evidence_series_conflicts_timeline_and_journal_are_distinct() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let mut thesis = Document::new(Kind::Thesis);
    thesis.title = "전력 계약이 수주를 선행한다".into();
    db.save_document(&thesis, "초기 가설")?;
    let mut journal = Document::new(Kind::Journal);
    journal.title = "전력 비용 검토".into();
    db.save_document(&journal, "초기 기록")?;
    let company = json!({"name":"Series Inc","exchange":"NASDAQ","ticker":"SRS"});
    let estimate = |v: f64, date: &str, unit: &str, source: &str| {
        json!({"company":company,"metric":"매출","period":"FY2027","as_of":date,
        "currency":"USD","unit":unit,"basis":"consolidated","kind":"estimate","origin":"AI","source":source,"value":v})
    };
    let base = |title: &str, date: &str, figure: Value| {
        json!({"title":title,"body":format!("# {title}\n\n근거: {date}"),
        "occurred_at":date,"event_id":"power-grid","event_type":"실적 전망 변경","companies":[company],"figures":[figure]})
    };
    let mut first = base(
        "기존 전망",
        "2026-01-01",
        estimate(100., "2026-01-01", "million", "A"),
    );
    first["theses"] = json!([{"id":thesis.id,"assessment":"가설 강화","evidence":"공급계약","counter_evidence":"지연 가능"}]);
    first["relations"] = json!([{"subject":company,"object":{"name":"Grid Partner","legal_id":"PARTNER"},"kind":"공급사","note":"장기 공급"}]);
    let items = approve_json(
        &mut db,
        vec![
            first,
            base(
                "최근 전망",
                "2026-02-01",
                estimate(120., "2026-02-01", "million", "B"),
            ),
            base(
                "같은 날짜 충돌",
                "2026-02-01",
                estimate(160., "2026-02-01", "million", "C"),
            ),
            base(
                "단위가 다름",
                "2026-03-01",
                estimate(1., "2026-03-01", "billion", "D"),
            ),
            base(
                "출처 없음",
                "2026-04-01",
                estimate(190., "2026-04-01", "million", ""),
            ),
        ],
    )?;
    let observations = observations(&db.conn, "매출")?;
    assert_eq!(observations.len(), 5);
    let latest = observations.iter().find(|o| o.source == "B").unwrap();
    assert!(latest.conflict);
    assert!((latest.change.unwrap() - 20.).abs() < 1e-6);
    assert_eq!(
        observations
            .iter()
            .find(|o| o.source == "D")
            .unwrap()
            .change,
        None
    );
    assert!(
        !observations
            .iter()
            .find(|o| o.source.is_empty())
            .unwrap()
            .verified
    );
    assert_eq!(relations(&db.conn)?.len(), 1);
    assert_eq!(
        listing(
            &db.conn,
            "saved",
            &Filter {
                event: "id:power-grid".into(),
                ..Default::default()
            }
        )?
        .len(),
        5
    );
    thesis_review(
        &mut db,
        &items[0],
        &thesis.id,
        "가설 약화",
        "직접 확인 필요",
    )?;
    let timeline = thesis_timeline(&db.conn)?;
    assert_eq!(
        (&timeline[0].2[..], &timeline[0].3[..]),
        ("가설 강화", "가설 약화")
    );
    assert_eq!(db.document(&thesis.id)?.body, thesis.body);
    link_document(
        &mut db,
        &items[0],
        &journal.id,
        "성과는 추후 확인",
        "반증을 보존했음",
    )?;
    let saved = db.document(&journal.id)?;
    assert!(saved.body.contains("atlas://intelligence/"));
    assert!(saved.body.contains("성과 관찰"));
    assert!(saved.body.contains("research_version"));
    assert_eq!(db.versions(&journal.id)?.len(), 2);
    Ok(())
}

#[test]
fn legacy_schema_four_copies_the_last_saved_analysis_then_separates_reports() -> Result<()> {
    let root = tempfile::tempdir()?;
    let legacy = rusqlite::Connection::open(root.path().join("atlas.sqlite3"))?;
    for sql in [
        include_str!("../src/schema.sql"),
        include_str!("../src/library/schema.sql"),
        include_str!("../src/library/annotations.sql"),
    ] {
        legacy.execute_batch(sql)?;
    }
    let mut db = Database {
        conn: legacy,
        root: root.path().to_owned(),
    };
    let mut report = library::Report::new();
    report.analysis = "# 기존 리포트".into();
    library::save(&mut db, &report, "이전 버전")?;
    db.conn
        .execute_batch(include_str!("../src/intelligence/schema.sql"))?;
    db.conn.execute_batch("PRAGMA user_version=4;")?;
    db.conn.execute(
        "INSERT INTO intel_source VALUES('source','hash','legacy.md','# 원본','','2026-11-30')",
        [],
    )?;
    db.conn.execute("INSERT INTO intel_report(id,source,ordinal,report,title,body,meta,digest,state,imported)
        VALUES('shared','source',0,?,'이전 인텔리전스 제목','# 원본','{}','legacy-digest','saved','2026-11-30')",[&report.id])?;
    report = library::load(&db.conn, &report.id)?;
    report.analysis = "# 나중에 수정된 공유 원문".into();
    library::save(&mut db, &report, "마지막 공유 수정")?;
    drop(db);
    let mut db = Database::open(root.path())?;
    assert_eq!(
        db.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
        SCHEMA_VERSION
    );
    assert!(root
        .path()
        .join("before-library-separation.sqlite3")
        .exists());
    assert_eq!(detail(&db.conn, "shared")?.research.body, report.analysis);
    assert_eq!(original(&db.conn, "shared")?, "# 원본");
    assert_eq!(library::versions(&db.conn, &report.id)?.len(), 2);

    report = library::load(&db.conn, &report.id)?;
    let snapshot = report.analysis.clone();
    report.analysis = "라이브러리에서만 변경한 새로운 내용입니다.".into();
    report.deleted = true;
    library::save(&mut db, &report, "라이브러리에서 삭제")?;
    assert_eq!(detail(&db.conn, "shared")?.research.body, snapshot);
    assert!(listing(
        &db.conn,
        "saved",
        &Filter {
            query: "변경한 새로운".into(),
            ..Default::default()
        }
    )?
    .is_empty());
    assert_eq!(
        listing(
            &db.conn,
            "saved",
            &Filter {
                query: "수정된 공유".into(),
                ..Default::default()
            }
        )?
        .len(),
        1
    );
    assert!(unified(&db.conn, "라이브러리에서만")?.is_empty());
    let mut library_copy = library::load(&db.conn, &report.id)?;
    library_copy.deleted = false;
    library::save(&mut db, &library_copy, "라이브러리 삭제 취소")?;
    undo_approval(&mut db, "shared", true)?;
    assert!(!library::load(&db.conn, &report.id)?.deleted);
    undo_approval(&mut db, "shared", false)?;
    let d = dashboard(&db.conn, 7)?;
    assert_eq!((d.unread, d.flagged, d.draft), (1, 0, 0));
    assert_eq!(d.sections.len(), 15);
    db.integrity()?;
    Ok(())
}

#[test]
fn relaxed_markdown_accepts_wrappers_bom_bad_yaml_and_safe_boundaries() -> Result<()> {
    let raw = "\u{feff}  ````markdown\r\n---\r\ntitle: 첫째 리서치\r\ndate: 2026-11-30\r\nindustries: [반도체, 에너지]\r\ncompanies: [가온소재]\r\n---\r\n# 첫째 리서치\r\n\r\n```text\r\nEND_REPORT\r\n```\r\n\r\n---\r\ntitle: [broken\r\n---\r\n# 둘째 리서치\r\n\r\n보존할 첫 문단과 마지막 문단\r\n\r\n```` ";
    let parsed = parse(raw, false)?;
    assert_eq!(parsed.reports.len(), 2);
    assert!(parsed.reports.iter().all(|c| c.error.is_empty()));
    assert_eq!(parsed.reports[0].research.title, "첫째 리서치");
    assert_eq!(parsed.reports[0].research.published_at, "2026-11-30");
    assert_eq!(parsed.reports[0].research.industries, ["반도체", "에너지"]);
    assert!(parsed.reports[0].research.body.contains("END_REPORT"));
    assert!(parsed.reports[1]
        .research
        .body
        .contains("보존할 첫 문단과 마지막 문단"));
    assert!(!parsed.reports[1].research.body.contains("title:"));
    let plain = parse(
        "# 한 건\n\n## 핵심 요약\n\n표현\n\n## 위험\n\n추가 설명",
        false,
    )?;
    assert_eq!(plain.reports.len(), 1);
    assert_eq!(
        parse("# 있습니다\n\n첫 항목\n\n# 없습니다\n\n둘째 항목", false)?
            .reports
            .len(),
        2
    );
    let subdivisions = "\n\n## 1. 현황\n실적\n\n## 2. 위험\n위험 요인\n\n## 3. 전망\n앞으로의 계획";
    assert_eq!(
        parse(&format!("# 단일 기업 심층 분석{subdivisions}"), false)?
            .reports
            .len(),
        1
    );
    assert_eq!(
        parse(&format!("# 글로벌 일간 브리핑{subdivisions}"), false)?
            .reports
            .len(),
        3
    );
    let bad_json = parse(
        r##"{"title":"읽을 수 있는 글","importance":"high","body":"# 본문\n\n확인할 정보"}"##,
        false,
    )?;
    assert_eq!(bad_json.reports[0].research.title, "읽을 수 있는 글");
    assert!(bad_json.reports[0].error.is_empty());
    assert_eq!(
        parse(include_str!("../docs/intelligence/daily-example.md"), false)?
            .reports
            .len(),
        2
    );
    Ok(())
}

#[test]
fn daily_research_stages_reads_saves_searches_and_reopens_eighteen_reports() -> Result<()> {
    let original_input = include_str!("fixtures/ai-daily-research.md");
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let stock = Stock {
        name: "가온소재".into(),
        ticker: "005930".into(),
        exchange: "KOSPI".into(),
        industry: "반도체/장비 및 소재".into(),
        holding: true,
        ..Default::default()
    };
    db.save_stock(&stock)?;
    let batch = receive(&mut db, "daily.md", original_input)?;
    let batches = vec![batch.clone()];
    let before = reading(&db.conn, &batches, None, false)?;
    assert_eq!(before.rows.len(), 18);
    assert_eq!(before.rows[0].1.companies[0].name, stock.name);
    assert!(before.rows[0].1.industries.contains(&stock.industry));
    let only = reading_markdown(&before, Some(&before.rows[17].0.id));
    assert!(only.contains("daily-source-18") && !only.contains("daily-source-01"));
    let preview = reading_markdown(&before, None);
    assert!(preview.contains("daily-source-01") && preview.contains("daily-source-18"));
    assert_eq!(original(&db.conn, &before.rows[0].0.id)?, original_input);
    let saved = save_reading(&mut db, &batches)?;
    assert_eq!(saved.saved.len(), 18);
    assert!(library::listing(&db, &library::Filter::default())?.is_empty());
    assert_eq!(
        listing(
            &db.conn,
            "saved",
            &Filter {
                company: stock.ticker,
                ..Default::default()
            }
        )?
        .len(),
        1
    );
    drop(db);
    let mut db = Database::open(root.path())?;
    let result = listing(
        &db.conn,
        "saved",
        &Filter {
            query: "daily-source-18".into(),
            ..Default::default()
        },
    )?;
    assert_eq!(result.len(), 1);
    assert_eq!(reading(&db.conn, &batches, None, true)?.rows.len(), 18);
    assert_eq!(receive(&mut db, "repeat.md", original_input)?, batch);
    assert_eq!(save_reading(&mut db, &batches)?.saved.len(), 0);
    db.integrity()?;
    Ok(())
}

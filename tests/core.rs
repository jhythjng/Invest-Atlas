use investment_atlas::{analytics::*, backup, database::Database, domain::*};
use tempfile::tempdir;

#[test]
fn valuation_units_and_edge_cases() {
    let v = per(1e9, 12., 1e6, 10000., 2., 500., 0.).unwrap();
    assert!((v.market_cap - 12e9).abs() < 0.01);
    assert_eq!(v.target_price, 12000.);
    assert!((v.upside - 0.25).abs() < 1e-10);
    assert!((v.annual_return - (1.25f64.sqrt() - 1.)).abs() < 1e-10);
    assert!(per(-1., 12., 100., 10., 1., 0., 0.).is_err());
    assert!(per(1., 12., 0., 10., 1., 0., 0.).is_err());
    assert!(per(1., 12., 100., 10., 0., 0., 0.).is_err());
    assert!(per(f64::NAN, 12., 100., 10., 1., 0., 0.).is_err());
    assert_eq!(convert(2., 1e8, 1.).unwrap(), 2e8);
    assert_eq!(convert(10., 1e6, 1400.).unwrap(), 14e9);
    assert!(convert(10., 1., 0.).is_err());
    assert!(convert(10., 1., -1.).is_err());
    assert_eq!(stress(100_000_000., 0.4, 0.5).unwrap(), 20_000_000.);
    assert!(stress(100., 1.1, 0.3).is_err());
}
#[test]
fn probability_and_missing_scores() {
    let rows = vec![
        Scenario {
            name: "bull".into(),
            probability: 25.,
            target: 150.,
            dividend: 0.,
        },
        Scenario {
            name: "base".into(),
            probability: 50.,
            target: 120.,
            dividend: 0.,
        },
        Scenario {
            name: "bear".into(),
            probability: 25.,
            target: 50.,
            dividend: 0.,
        },
    ];
    let (expected, loss) = scenarios(&rows, 100.).unwrap();
    assert!((expected - 0.1).abs() < 1e-10);
    assert_eq!(loss, 0.25);
    assert!(scenarios(&rows[..2], 100.).is_err());
    assert!(scenarios(&rows, 0.).is_err());
    let mut s = sections();
    assert_eq!(score(&s).unwrap(), (None, 0.));
    s[0].score = Some(8.);
    assert_eq!(score(&s).unwrap(), (Some(80.), 0.08));
    s[0].score = Some(-1.);
    assert!(score(&s).is_err());
}
#[test]
fn documents_links_versions_search_and_trash() {
    let root = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let s = Stock {
        name: "삼성전자".into(),
        ticker: "005930".into(),
        ..Stock::default()
    };
    db.save_stock(&s).unwrap();
    let mut d = Document::new(Kind::Review);
    d.title = "반도체 산업 분석".into();
    d.body = "HBM 공급 증가율과 재고를 점검한다. 100% 확신은 금물".into();
    d.stock_ids.push(s.id.clone());
    db.save_document(&d, "first").unwrap();
    assert_eq!(db.list(None, None, "도체", false, 0).unwrap().len(), 1);
    assert_eq!(db.list(None, None, "100%", false, 0).unwrap().len(), 1);
    assert_eq!(db.list(None, None, "\"", false, 0).unwrap().len(), 0);
    assert_eq!(db.list(None, None, "", false, 0).unwrap().len(), 1);
    d.body = "새로운 정보".into();
    d.updated = now();
    db.save_document(&d, "second").unwrap();
    let versions = db.versions(&d.id).unwrap();
    assert_eq!(versions.len(), 2);
    assert!(versions[1].document.body.contains("HBM"));
    assert_eq!(db.list(None, Some(&s.id), "", false, 0).unwrap().len(), 1);
    d.deleted = true;
    db.save_document(&d, "trash").unwrap();
    assert!(db.list(None, None, "", false, 0).unwrap().is_empty());
    assert_eq!(db.list(None, None, "", true, 0).unwrap().len(), 1);
    d.deleted = false;
    db.save_document(&d, "restore").unwrap();
    drop(db);
    let db = Database::open(root.path()).unwrap();
    assert_eq!(db.document(&d.id).unwrap().body, "새로운 정보");
    db.integrity().unwrap();
}
#[test]
fn wal_backup_restore_attachments_and_safety_copy() {
    let root = tempdir().unwrap();
    let backups = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let mut d = Document::new(Kind::Journal);
    d.title = "한글 일기".into();
    db.save_document(&d, "initial").unwrap();
    let file = root.path().join("원본.txt");
    std::fs::write(&file, "첨부 자료").unwrap();
    let a = db.attach(&d.id, &file).unwrap();
    let b = backup::create(&db, backups.path(), 2).unwrap();
    backup::verify(&b.path).unwrap();
    d.title = "백업 이후 변경".into();
    db.save_document(&d, "changed").unwrap();
    let safety = backup::restore(&mut db, &b.path, backups.path()).unwrap();
    assert!(safety.path.join("COMPLETE").is_file());
    assert_eq!(db.document(&d.id).unwrap().title, "한글 일기");
    assert_eq!(
        std::fs::read_to_string(root.path().join("attachments").join(&a.stored_name)).unwrap(),
        "첨부 자료"
    );
    std::fs::write(b.path.join("attachments").join(a.stored_name), "bad").unwrap();
    assert!(backup::verify(&b.path).is_err());
}
#[test]
fn import_is_atomic_and_preserves_existing_records() {
    let root = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let mut d = Document::new(Kind::Note);
    d.title = "original".into();
    db.save_document(&d, "first").unwrap();
    let mut exported = db.export().unwrap();
    exported.documents[0].title = "attempted overwrite".into();
    assert_eq!(db.import(exported).unwrap(), 0);
    assert_eq!(db.document(&d.id).unwrap().title, "original");
    let mut data = db.export().unwrap();
    let mut invalid = Document::new(Kind::Note);
    invalid.date = "invalid date".into();
    data.documents.push(invalid);
    let mut new = Document::new(Kind::Note);
    new.title = "must rollback".into();
    data.documents.insert(0, new);
    assert!(db.import(data).is_err());
    assert_eq!(db.list(None, None, "", false, 0).unwrap().len(), 1);
}
#[test]
fn newer_schema_is_rejected() {
    let root = tempdir().unwrap();
    let db = Database::open(root.path()).unwrap();
    db.conn.execute_batch("PRAGMA user_version=999").unwrap();
    drop(db);
    assert!(Database::open(root.path()).is_err());
}

#[test]
fn crash_child() {
    let Some(path) = std::env::var_os("ATLAS_CRASH_TEST_PATH") else {
        return;
    };
    let mut db = Database::open(std::path::Path::new(&path)).unwrap();
    let mut d = Document::new(Kind::Journal);
    d.id = "crash-document".into();
    d.title = "저장된 한글 초안".into();
    db.save_document(&d, "autosave").unwrap();
    db.conn
        .execute_batch(
            "BEGIN IMMEDIATE; UPDATE documents SET title='uncommitted' WHERE id='crash-document';",
        )
        .unwrap();
    // Terminate without Rust destructors, simulating abrupt process loss during a transaction.
    std::process::exit(73);
}

#[test]
fn abrupt_exit_preserves_commit_and_rolls_back_partial_transaction() {
    let root = tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child", "--nocapture"])
        .env("ATLAS_CRASH_TEST_PATH", root.path())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    let db = Database::open(root.path()).unwrap();
    db.integrity().unwrap();
    assert_eq!(
        db.document("crash-document").unwrap().title,
        "저장된 한글 초안"
    );
    assert_eq!(db.list(None, None, "저장된", false, 0).unwrap().len(), 1);
    assert!(db
        .list(None, None, "uncommitted", false, 0)
        .unwrap()
        .is_empty());
}

#[test]
fn checksum_rejects_same_size_attachment_corruption() {
    let root = tempdir().unwrap();
    let backups = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let d = Document::new(Kind::Note);
    db.save_document(&d, "test").unwrap();
    let p = root.path().join("test.bin");
    std::fs::write(&p, b"ABCD").unwrap();
    let a = db.attach(&d.id, &p).unwrap();
    let b = backup::create(&db, backups.path(), 5).unwrap();
    std::fs::write(b.path.join("attachments").join(a.stored_name), b"WXYZ").unwrap();
    assert!(backup::verify(&b.path).is_err());
}

#[test]
#[ignore = "requires the manually exercised isolated UI workspace"]
fn ui_smoke_readback() {
    let db = Database::open(std::path::Path::new("test-output/ui-data")).unwrap();
    let rows = db
        .list(Some(Kind::Journal), None, "한글 입력 검증", false, 0)
        .unwrap();
    assert_eq!(rows.len(), 1);
    let d = db.document(&rows[0].id).unwrap();
    assert!(d.body.contains("객관적 사실 확인"));
    assert!(d.body.contains("가격만으로 판단을 바꾸지 않는다"));
    assert!(db.versions(&d.id).unwrap().len() >= 3);
    println!("UI Korean title/body, autosave and snapshots read back successfully");
}
#[test]
fn pagination_is_bounded() {
    let root = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    for i in 0..75 {
        let mut d = Document::new(Kind::Journal);
        d.title = format!("기록 {i}");
        db.save_document(&d, "test").unwrap();
    }
    assert_eq!(db.list(None, None, "", false, 0).unwrap().len(), 60);
    assert_eq!(db.list(None, None, "", false, 60).unwrap().len(), 15);
}

#[test]
#[ignore = "explicit scale benchmark"]
fn ten_thousand_documents() {
    let root = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let start = std::time::Instant::now();
    for i in 0..10000 {
        let mut d = Document::new(Kind::Review);
        d.title = format!("반도체 연구 {i}");
        d.body = "수요와 공급 · 산업 사이클 검증".repeat(20);
        db.save_document(&d, "benchmark").unwrap();
    }
    let insert = start.elapsed();
    let start = std::time::Instant::now();
    assert_eq!(db.list(None, None, "사이클", false, 0).unwrap().len(), 60);
    println!(
        "10000 docs insert={insert:?}, Korean search={:?}",
        start.elapsed()
    );
}

#[test]
fn all_document_kinds_trash_atomically_and_restore_links_and_attachments() {
    let root = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let stock = Stock {
        name: "검증 기업".into(),
        ..Default::default()
    };
    db.save_stock(&stock).unwrap();
    let mut ids = Vec::new();
    for kind in Kind::ALL {
        let mut d = Document::new(kind);
        d.title = format!("{} 기록", kind.key());
        d.stock_ids.push(stock.id.clone());
        d.archived = kind == Kind::Industry;
        db.save_document(&d, "작성").unwrap();
        ids.push(d.id);
    }
    let file = root.path().join("메모.txt");
    std::fs::write(&file, "기존 첨부").unwrap();
    db.attach(&ids[0], &file).unwrap();
    assert!(db
        .set_documents_deleted(&[ids[0].clone(), "unknown".into()], true)
        .is_err());
    assert!(!db.document(&ids[0]).unwrap().deleted);
    db.set_documents_deleted(&ids, true).unwrap();
    db.set_documents_deleted(&ids, true).unwrap();
    assert_eq!(db.list(None, None, "", true, 0).unwrap().len(), 8);
    for id in &ids {
        assert!(db.document(id).unwrap().deleted);
        assert_eq!(db.versions(id).unwrap().len(), 2);
    }
    db.set_documents_deleted(&ids, false).unwrap();
    assert!(db.list(None, None, "", true, 0).unwrap().is_empty());
    for id in &ids {
        let d = db.document(id).unwrap();
        assert_eq!(d.stock_ids.as_slice(), std::slice::from_ref(&stock.id));
        assert_eq!(d.archived, d.kind == Kind::Industry);
    }
    assert_eq!(db.attachments(&ids[0]).unwrap().len(), 1);
}

#[test]
fn deleted_backup_can_rejoin_the_list_without_restoring_workspace() {
    let root = tempdir().unwrap();
    let store = tempdir().unwrap();
    let mut db = Database::open(root.path()).unwrap();
    let backup = investment_atlas::backup::create(&db, store.path(), 3).unwrap();
    let mut doc = Document::new(Kind::Note);
    doc.title = "백업 후 작성".into();
    db.save_document(&doc, "작성").unwrap();
    investment_atlas::backup::move_to_or_from_trash(store.path(), &backup.path, false).unwrap();
    assert!(investment_atlas::backup::list(store.path())
        .unwrap()
        .is_empty());
    let moved = investment_atlas::backup::deleted_list(store.path())
        .unwrap()
        .pop()
        .unwrap();
    assert!(
        investment_atlas::backup::move_to_or_from_trash(root.path(), &moved.path, true).is_err()
    );
    investment_atlas::backup::move_to_or_from_trash(store.path(), &moved.path, true).unwrap();
    assert!(investment_atlas::backup::verify(&backup.path).is_ok());
    assert!(investment_atlas::backup::deleted_list(store.path())
        .unwrap()
        .is_empty());
    assert_eq!(db.document(&doc.id).unwrap().title, doc.title);
}

#[test]
fn reader_settings_and_annotations_survive_real_restore() {
    let root = tempdir().unwrap();
    let backups = tempdir().unwrap();
    let chart = r#"[["0123456789abcdef",{"scale":125,"fit":false}]]"#;
    std::fs::write(root.path().join("reader-visuals.json"), chart).unwrap();
    let mut db = Database::open(root.path()).unwrap();
    db.conn
        .execute(
            "INSERT INTO settings VALUES('reader-note:example','synthetic quote')",
            [],
        )
        .unwrap();
    let snapshot = backup::create(&db, backups.path(), 2).unwrap();
    db.conn
        .execute("DELETE FROM settings WHERE key LIKE 'reader-%'", [])
        .unwrap();
    backup::restore(&mut db, &snapshot.path, backups.path()).unwrap();
    let values: Vec<String> = db
        .conn
        .prepare("SELECT value FROM settings WHERE key LIKE 'reader-%' ORDER BY key")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(values[1], "synthetic quote");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&values[0]).unwrap()[0][1]["scale"],
        125
    );
}

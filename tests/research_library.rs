use anyhow::Result;
use investment_atlas::{
    backup,
    database::Database,
    domain::{Kind, Stock},
    library::{analysis::*, pdf, store::*},
};
use serde_json::json;
use std::{path::Path, time::Instant};
fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/research-sample.pdf"
    ))
}

#[test]
fn early_schema_two_upgrade_preserves_pdf_history_and_annotations() -> Result<()> {
    use investment_atlas::library::annotations;
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let report_id = imported(&mut db)?;
    let original = load(&db.conn, &report_id)?;
    let history = versions(&db.conn, &report_id)?;
    db.conn.execute_batch(
        "DROP TABLE telegram_entries;
         DROP TABLE intel_note_images;
         DROP INDEX intel_pdf;
         ALTER TABLE intel_report DROP COLUMN saved_body;
         ALTER TABLE intel_report DROP COLUMN pdf_hash;
         DROP TABLE research_annotations;
         DROP TABLE research_note_images;
         DROP TABLE research_images;
         DROP TABLE research_affiliations;
         ALTER TABLE research_files DROP COLUMN sizes;
         DELETE FROM schema_migrations WHERE version>=3;
         PRAGMA user_version=2;",
    )?;
    let backup_dir = tempfile::tempdir()?;
    let legacy = backup::create(&db, backup_dir.path(), 1)?;
    drop(db);

    let db = Database::open(root.path())?;
    assert_eq!(load(&db.conn, &report_id)?, original);
    assert_eq!(versions(&db.conn, &report_id)?, history);
    assert_eq!(file_info(&db.conn, &original)?.sizes.len(), 2);
    annotations::add(&db.conn, &report_id, 2, "bookmark", "")?;
    annotations::add(&db.conn, &report_id, 2, "note", "분기 추정치 확인")?;
    assert!(annotations::add(&db.conn, &report_id, 25, "bookmark", "").is_err());
    let updated = backup::create(&db, backup_dir.path(), 2)?;
    let restored = tempfile::tempdir()?;
    let mut restored_db = Database::open(restored.path())?;
    backup::restore(
        &mut restored_db,
        &updated.path,
        &restored.path().join("backups"),
    )?;
    assert_eq!(annotations::list(&restored_db.conn, &report_id)?.len(), 2);
    backup::restore(
        &mut restored_db,
        &legacy.path,
        &restored.path().join("backups"),
    )?;
    assert_eq!(load(&restored_db.conn, &report_id)?, original);
    assert!(annotations::list(&restored_db.conn, &report_id)?.is_empty());
    restored_db.integrity()?;
    Ok(())
}
fn imported(db: &mut Database) -> Result<String> {
    match import(db, Prepared::open(fixture())?, None, false)? {
        Imported::Created(id) => Ok(id),
        _ => unreachable!(),
    }
}

#[test]
fn library_topics_count_unique_active_members_and_keep_old_filters() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let mut db = Database::open(workspace.path())?;
    let stock = Stock {
        name: "한빛전자".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;

    let mut company = Report::new();
    company.stocks.push(stock.id.clone());
    company.meta.insert(
        "industries".into(),
        json!("반도체 / HBM; 반도체; 반도체/HBM"),
    );
    company.meta.insert("topics".into(), json!(["환율 위험"]));
    save(&mut db, &company, "이전 형식 리포트")?;

    let mut macro_report = Report::new();
    macro_report.stocks.push(stock.id.clone());
    macro_report
        .meta
        .insert("report_type".into(), json!("매크로"));
    TopicKind::Industry.set_names(&mut macro_report.meta, &["반도체/DRAM".into()]);
    TopicKind::Macro.set_names(
        &mut macro_report.meta,
        &["  환율 ".into(), "환율".into(), " 금리 ".into()],
    );
    save(&mut db, &macro_report, "산업과 매크로 연결")?;

    let mut archived = Report::new();
    archived.archived = true;
    archived.stocks.push(stock.id.clone());
    archived
        .meta
        .insert("industries".into(), json!(["반도체/HBM"]));
    archived.meta.insert("topics".into(), json!(["환율"]));
    save(&mut db, &archived, "보관 자료")?;

    assert_eq!(
        TopicKind::Industry.names(&company.meta),
        ["반도체/HBM", "반도체"]
    );
    assert_eq!(
        TopicKind::Macro.names(&load(&db.conn, &macro_report.id)?.meta),
        ["환율", "금리"]
    );
    let industry = topic_catalog(&db.conn, TopicKind::Industry)?;
    let macro_topics = topic_catalog(&db.conn, TopicKind::Macro)?;
    let count = |topics: &[TopicFacet], name| {
        topics
            .iter()
            .find(|topic| topic.name == name)
            .map(|topic| topic.report_count)
    };
    assert_eq!(count(&industry, "반도체"), Some(2));
    assert_eq!(count(&industry, "반도체/HBM"), Some(1));
    assert_eq!(count(&macro_topics, "환율"), Some(1));
    assert_eq!(company_report_counts(&db.conn)?.get(&stock.id), Some(&2));
    let scoped = listing(
        &db,
        &Filter {
            industry_scope: "반도체".into(),
            macro_topic: "환율".into(),
            shelf: "매크로 리서치".into(),
            stock: stock.id,
            ..Default::default()
        },
    )?;
    assert_eq!(scoped.len(), 1);
    assert_eq!(scoped[0].id, macro_report.id);
    let child = listing(
        &db,
        &Filter {
            industry_scope: "반도체 / hbm".into(),
            ..Default::default()
        },
    )?;
    assert_eq!(child.len(), 1);
    assert_eq!(child[0].id, company.id);
    assert_eq!(
        listing(
            &db,
            &Filter {
                macro_topic: "환율".into(),
                ..Default::default()
            }
        )?
        .len(),
        1
    );
    let legacy: Filter = serde_json::from_value(json!({"industry": "반도체", "recent_days": 0}))?;
    assert_eq!(listing(&db, &legacy)?.len(), 2);

    bulk(
        &mut db,
        std::slice::from_ref(&macro_report.id),
        "매크로 주제 연결",
        " 지정학 ",
    )?;
    let history = versions(&db.conn, &macro_report.id)?;
    assert_eq!(history.len(), 2);
    assert_eq!(
        TopicKind::Macro.names(&old(&db.conn, &macro_report.id, history[0].0)?.meta),
        ["환율", "금리", "지정학"]
    );
    Ok(())
}

#[test]
fn related_library_reports_explain_connections_without_matching_siblings() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let mut db = Database::open(workspace.path())?;
    let stock = Stock {
        name: "한빛전자".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;
    let mut source = Report::new();
    source.stocks.push(stock.id.clone());
    TopicKind::Industry.set_names(&mut source.meta, &["반도체/HBM".into()]);
    TopicKind::Macro.set_names(&mut source.meta, &["환율".into()]);
    save(&mut db, &source, "기준 리포트")?;
    let mut direct = source.clone();
    direct.id = investment_atlas::domain::id();
    TopicKind::Industry.set_names(&mut direct.meta, &["반도체".into()]);
    save(&mut db, &direct, "복수 관계")?;
    let mut macro_report = Report::new();
    TopicKind::Macro.set_names(&mut macro_report.meta, &["환율".into()]);
    save(&mut db, &macro_report, "같은 매크로")?;
    let mut unrelated = Report::new();
    TopicKind::Industry.set_names(&mut unrelated.meta, &["반도체/DRAM".into()]);
    TopicKind::Macro.set_names(&mut unrelated.meta, &["환율 위험".into()]);
    save(&mut db, &unrelated, "같은 상위 산업")?;
    let mut deleted = source.clone();
    deleted.id = investment_atlas::domain::id();
    deleted.deleted = true;
    save(&mut db, &deleted, "삭제 자료")?;

    let rows = related_reports(&db, &source, 10)?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].row.id, direct.id);
    assert_eq!(rows[0].stocks, [stock.id]);
    assert_eq!(rows[0].industries, ["반도체"]);
    assert_eq!(rows[0].macro_topics, ["환율"]);
    assert_eq!(rows[1].row.id, macro_report.id);
    assert!(rows[1].stocks.is_empty());
    Ok(())
}

#[test]
fn import_100_pdfs_and_background_reader() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut db = Database::open(t.path())?;
    let bytes = std::fs::read(fixture())?;
    let p = t.path().join("sample.pdf");
    let start = Instant::now();
    let mut duplicate = 0;
    for i in 0..100 {
        let mut raw = bytes.clone();
        raw.extend_from_slice(format!("\n% case {}\n", i % 90).as_bytes());
        std::fs::write(&p, raw)?;
        if matches!(
            import(&mut db, Prepared::open(&p)?, None, false)?,
            Imported::Duplicate(_)
        ) {
            duplicate += 1
        }
    }
    assert_eq!(duplicate, 10);
    assert_eq!(listing(&db, &Filter::default())?.len(), 90);
    let image = pdf::render(&p, 2, 400)?;
    assert_eq!(image.size[0], 400);
    assert!(image.pixels.iter().any(|p| p.r() < 100));
    let f = Prepared::open(&p)?;
    assert_eq!(f.index.outline.len(), 2);
    assert!(f.index.pages[1].contains("Forecast"));
    println!(
        "100 queued inputs, 90 distinct, 10 duplicates and 2-page render: {:?}",
        start.elapsed()
    );
    Ok(())
}
#[test]
fn report_links_citations_backup_and_corruption() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut db = Database::open(t.path())?;
    let s = Stock {
        name: "삼성전자".into(),
        ticker: "005930".into(),
        holding: true,
        ..Default::default()
    };
    let other = Stock {
        name: "Micron".into(),
        ticker: "MU".into(),
        ..Default::default()
    };
    db.save_stock(&s)?;
    db.save_stock(&other)?;
    let id = imported(&mut db)?;
    let mut r = load(&db.conn, &id)?;
    r.stocks = vec![s.id.clone(), other.id.clone()];
    r.analysis = "## 핵심\n| 구분 | 전망 |\n|---|---|\n| 수요 | 회복 |\n".repeat(1500);
    r.meta
        .insert("industries".into(), json!(["반도체", "AI 인프라"]));
    save(&mut db, &r, "새 분석 버전")?;
    let h = r.hash.clone().unwrap();
    assert_eq!(std::fs::read_dir(t.path().join("attachments"))?.count(), 1);
    for q in [
        "삼성전자",
        "Samsung Electronics",
        "005930",
        "회복",
        "inventory",
    ] {
        let rows = listing(
            &db,
            &Filter {
                query: q.into(),
                ..Default::default()
            },
        )?;
        assert_eq!(rows[0].id, id, "{q}");
    }
    for f in [
        Filter {
            stock: s.id.clone(),
            ..Default::default()
        },
        Filter {
            shelf: "보유 종목 관련 리포트".into(),
            ..Default::default()
        },
    ] {
        assert_eq!(listing(&db, &f)?[0].id, id);
    }
    let doc = cite(
        &mut db,
        &id,
        None,
        Kind::Note,
        Citation {
            page: 2,
            quote: "인용",
            comment: "해석",
            role: "기업 연구 노트",
        },
    )?;
    assert_eq!(
        doc,
        cite(
            &mut db,
            &id,
            None,
            Kind::Note,
            Citation {
                page: 2,
                quote: "인용",
                comment: "해석",
                role: "기업 연구 노트"
            },
        )?
    );
    let page: i32 = db.conn.query_row(
        "SELECT page FROM research_citations WHERE doc=?",
        [doc],
        |r| r.get(0),
    )?;
    assert_eq!(page, 2);
    let v = versions(&db.conn, &id)?;
    assert_eq!(old(&db.conn, &id, v[0].0)?.analysis, r.analysis);
    assert!(old(&db.conn, &id, v[1].0)?.analysis.is_empty());
    let b = backup::create(&db, &t.path().join("snapshots"), 1)?;
    let n = tempfile::tempdir()?;
    let mut fresh = Database::open(n.path())?;
    backup::restore(&mut fresh, &b.path, &n.path().join("backup"))?;
    assert_eq!(load(&fresh.conn, &id)?.analysis, r.analysis);
    assert_eq!(
        std::fs::read(file_path(n.path(), &h)?)?,
        std::fs::read(fixture())?
    );
    std::fs::write(file_path(&b.path, &h)?, b"corrupted")?;
    assert!(backup::verify(&b.path).is_err());
    assert!(pdf::index(b"%PDF-corrupt").is_err());
    Ok(())
}
#[test]
fn structured_proposals_notes_and_consensus() -> Result<()> {
    assert!(extract("{invalid").is_err());
    assert!(extract(r#"{"schema_version":99}"#).is_err());
    let sample = json!({"schema_version":1,"companies":["005930"],"institution":"기관1","published_date":"2026-10-09","report_type":"company","target_price":0,"financial_estimates":[{"company":"005930","fiscal_year":2027,"metric":"영업이익","kind":"estimate","unit":"억원","basis":"IFRS 연결","currency":"KRW","value":0.0}]});
    let m = extract(&sample.to_string())?;
    assert_eq!(m["target_price"], 0);
    assert_eq!(list(&m, "companies"), ["005930"]);
    assert_eq!(parsed("report_type", "company")?, "종목");
    assert_eq!(
        extract("# 반도체 전망\n| 증권사 | 기관A |\n## 위험 요소\n공급 증가")?["institution"],
        "기관A"
    );
    let txt=standardize_paste("<h2>핵심</h2><script>alert(1)</script><table><tr><th>구분</th></tr><tr><td>0</td></tr></table>");
    assert!(txt.contains("## 핵심") && txt.contains("| --- |") && !txt.contains("alert"));
    let t = tempfile::tempdir()?;
    let mut db = Database::open(t.path())?;
    let s = Stock {
        name: "삼성전자".into(),
        ticker: "005930".into(),
        ..Default::default()
    };
    db.save_stock(&s)?;
    for (org, date, amount, unit) in [
        ("기관1", "2026-10-02", 100., "억원"),
        ("기관1", "2026-10-09", 0., "억원"),
        ("기관2", "2026-10-02", 20., "억원"),
        ("기관3", "2026-10-02", 999., "원"),
    ] {
        let mut r = Report::new();
        r.meta.extend(m.clone());
        r.meta.insert("title".into(), json!("예시"));
        r.meta.insert("institution".into(), json!(org));
        r.meta.insert("published_date".into(), json!(date));
        r.meta.get_mut("financial_estimates").unwrap()[0]["value"] = json!(amount);
        r.meta.get_mut("financial_estimates").unwrap()[0]["unit"] = json!(unit);
        r.stocks.push(s.id.clone());
        save(&mut db, &r, "등록")?;
    }
    let samples = consensus(&db, &s.id, "", "", "")?;
    assert_eq!(samples.len(), 2);
    let v = samples.iter().find(|s| s.n == 2).unwrap();
    assert_eq!((v.mean, v.median, v.variance), (10., 10., 100.));
    Ok(())
}
#[test]
fn thousands_of_reports_and_transactional_edits() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut db = Database::open(t.path())?;
    for i in 0..2200 {
        let mut r = Report::new();
        r.meta
            .insert("title".into(), json!(format!("공급 전망 {i}")));
        r.analysis = if i % 20 == 0 {
            "Inventory inflection"
        } else {
            "일반 전망"
        }
        .into();
        save(&mut db, &r, "성능 표본")?;
    }
    let start = Instant::now();
    let hits = listing(
        &db,
        &Filter {
            query: "inflection".into(),
            ..Default::default()
        },
    )?;
    assert_eq!(hits.len(), 110);
    println!(
        "2,200 reports, FTS and 110 matching summaries: {:?}",
        start.elapsed()
    );
    let ids = hits
        .iter()
        .take(3)
        .map(|r| r.id.clone())
        .collect::<Vec<_>>();
    bulk(&mut db, &ids, "태그 추가", "HBM")?;
    bulk(&mut db, &ids, "휴지통", "")?;
    assert_eq!(
        listing(
            &db,
            &Filter {
                shelf: "휴지통".into(),
                ..Default::default()
            }
        )?
        .len(),
        3
    );
    bulk(&mut db, &ids, "복원", "")?;
    let mut bad = ids.clone();
    bad.push("missing".into());
    assert!(bulk(&mut db, &bad, "휴지통", "").is_err());
    assert!(!load(&db.conn, &ids[0])?.deleted);
    db.integrity()?;
    Ok(())
}

#[test]
fn company_report_tab_no_longer_pulls_library_industry_or_macro_reports() -> Result<()> {
    use eframe::{egui, App};
    use investment_atlas::{
        app::{Atlas, Page},
        library::view,
        ui, workspace,
    };

    let directory = tempfile::tempdir()?;
    let mut db = Database::open(directory.path())?;
    let company = Stock {
        name: "검증 반도체".into(),
        industry: "반도체 / Semiconductor".into(),
        ..Default::default()
    };
    db.save_stock(&company)?;
    for (title, report_type, industry, direct) in [
        ("직접 등록", "산업", "반도체/HBM", true),
        ("산업 추적", "산업", "반도체/DRAM", false),
        ("공급 거시", "매크로", "반도체/HBM", false),
    ] {
        let mut report = Report::new();
        report.meta.insert("title".into(), json!(title));
        report.meta.insert("report_type".into(), json!(report_type));
        TopicKind::Industry.set_names(&mut report.meta, &[industry.into()]);
        if direct {
            report.stocks.push(company.id.clone());
        }
        save(&mut db, &report, "연결 검사")?;
    }

    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1600., 940.),
        )),
        ..Default::default()
    };
    let frame = |app: &mut Atlas| {
        let _ = ctx.run(input.clone(), |ctx| {
            app.poll();
            view::tick(app, ctx);
            ui::render(app, ctx);
        });
        std::thread::sleep(std::time::Duration::from_millis(4));
    };
    let started = Instant::now();
    while app.stocks.is_empty() && started.elapsed().as_secs() < 3 {
        frame(&mut app);
    }
    workspace::open_stock(&mut app, &company.id);
    assert_eq!(app.active_stock.as_deref(), Some(company.id.as_str()));
    // The company reports tab lists the company's own reports; it no longer
    // asks the library for related industry or macro reports.
    app.desk.tab = 7;
    for _ in 0..40 {
        frame(&mut app);
    }
    assert!(app.library.related.is_empty());
    assert!(app.library.related_key.is_empty());
    assert_eq!(app.prefs.page, Page::Stocks(false));
    assert_eq!(app.active_stock.as_deref(), Some(company.id.as_str()));
    app.on_exit(None);
    Ok(())
}

#[test]
fn native_library_drop_queue_company_and_shortcuts() -> Result<()> {
    use eframe::{egui, App};
    use investment_atlas::{
        app::{Atlas, Page},
        library::view,
        ui, workspace,
    };
    let t = tempfile::tempdir()?;
    let db = Database::open(t.path())?;
    let ctx = egui::Context::default();
    let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1600., 900.),
        )),
        ..Default::default()
    };
    for _ in 0..100 {
        raw.dropped_files.push(egui::DroppedFile {
            path: Some(fixture().to_owned()),
            ..Default::default()
        });
    }
    let frame = |a: &mut Atlas, input| {
        ctx.run(input, |ctx| {
            a.poll();
            view::tick(a, ctx);
            ui::render(a, ctx);
        })
    };
    frame(&mut a, raw.clone());
    raw.dropped_files.clear();
    let start = Instant::now();
    loop {
        frame(&mut a, raw.clone());
        if a.library.duplicates.len() == 99 {
            break;
        }
        assert!(
            start.elapsed().as_secs() < 25,
            "{}",
            a.library.import_log.join("\n")
        );
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    assert_eq!(a.prefs.page, Page::Library);
    assert_eq!(a.library.rows.len(), 1);
    assert!(a.library.rows[0].has_pdf);
    let id = a.library.rows[0].id.clone();
    a.library.duplicates.clear();
    view::open(&mut a, id.clone(), None);
    let started = Instant::now();
    while a.library.report.is_none() {
        assert!(started.elapsed().as_secs() < 4);
        frame(&mut a, raw.clone());
    }
    assert_eq!(
        a.library.tab, 1,
        "report selection starts with the AI summary"
    );
    let summary = frame(&mut a, raw.clone());
    assert!(summary
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "‹ 목록")));
    assert!(!summary
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if matches!(t.galley.job.text.as_str(), "열린 작업" | "Markdown 편집" | "연구 데스크"))));
    view::open(&mut a, id.clone(), Some(2));
    while a.library.report.is_none() {
        frame(&mut a, raw.clone());
    }
    assert_eq!(a.library.reader.page, 2);
    assert_eq!(a.library.tab, 2, "a cited page opens the PDF directly");
    view::open(&mut a, id.clone(), None);
    while a.library.report.is_none() {
        frame(&mut a, raw.clone());
    }
    assert_eq!(
        a.library.tab, 1,
        "report selection always starts at AI summary"
    );
    view::open_pdf(&mut a, id);
    while a.library.report.is_none() {
        frame(&mut a, raw.clone());
    }
    assert_eq!(a.library.tab, 2, "the separate PDF action opens the reader");
    assert_eq!(
        a.library.reader.page, 2,
        "the reader resumes the saved page"
    );
    for (w, h, dpi) in [
        (1920., 1080., 1.),
        (3840., 2160., 2.),
        (3440., 1440., 1.25),
        (1440., 900., 1.5),
    ] {
        let mut input = raw.clone();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w / dpi, h / dpi),
        ));
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(dpi);
        let f = frame(&mut a, input);
        assert!(f.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text.contains("원본 PDF"))
        ));
    }
    let mut keys = raw.clone();
    keys.events = vec![egui::Event::Key {
        key: egui::Key::F,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::CTRL,
    }];
    let search = frame(&mut a, keys);
    assert!(search.shapes.iter().any(
        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text.contains("PDF 본문 검색"))
    ));
    a.on_exit(None);
    let mut db = Database::open(t.path())?;
    let s = Stock {
        name: "검증기업".into(),
        holding: true,
        ..Default::default()
    };
    db.save_stock(&s)?;
    let mut rep = load(&db.conn, &listing(&db, &Filter::default())?[0].id)?;
    rep.stocks.push(s.id.clone());
    save(&mut db, &rep, "연결")?;
    let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    a.navigate(Page::Stocks(true));
    for _ in 0..60 {
        frame(&mut a, raw.clone());
        if !a.library.related.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4))
    }
    assert_eq!(a.library.related[0].1.id, rep.id);
    workspace::open_stock(&mut a, &s.id);
    a.desk.tab = 7;
    for _ in 0..60 {
        frame(&mut a, raw.clone());
        if a.library.related_key.contains(&s.id) && !a.library.related.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4))
    }
    assert_eq!(a.library.related[0].1.id, rep.id);
    a.on_exit(None);
    Ok(())
}
#[test]
fn note_pdf_roundtrip_and_image_export() -> Result<()> {
    use investment_atlas::library::note_pdf;
    let t = tempfile::tempdir()?;
    let p = t.path().join("analysis.pdf");
    note_pdf::export(
        &p,
        "한국어 테스트",
        &"개인 분석과 확정 수치 123\n".repeat(83),
    )?;
    let index = pdf::index(&std::fs::read(&p)?)?;
    assert_eq!(index.pages.len(), 2);
    assert!(index.pages[0].contains("123"));
    let mut db = Database::open(t.path())?;
    let mut r = Report::new();
    save(&mut db, &r, "초기")?;
    let image = t.path().join("note.png");
    image::RgbImage::from_pixel(5, 5, image::Rgb([20u8, 50, 80])).save(&image)?;
    let uri = add_note_image(&mut db, &r.id, &image)?;
    r = load(&db.conn, &r.id)?;
    r.analysis = format!("![차트]({uri})");
    save(&mut db, &r, "이미지")?;
    let out = t.path().join("export");
    std::fs::create_dir(&out)?;
    export(&db, &[r.id.clone()], &out, "{title}")?;
    let dir = std::fs::read_dir(out)?.next().unwrap()?.path().join(r.id);
    assert!(dir.join(uri.trim_start_matches("bytes://")).is_file());
    assert!(!std::fs::read_to_string(dir.join("analysis.md"))?.contains("bytes://"));
    Ok(())
}
#[test]
fn profile_rename_affiliation_and_alias_history() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut db = Database::open(t.path())?;
    let stock = Stock {
        name: "테스트전자".into(),
        english_name: "Sample Electronics".into(),
        aliases: "SampleCo, SE".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;
    let mut ids = vec![];
    for institution in ["이전 기관", "새 기관"] {
        let mut r = Report::new();
        r.stocks.push(stock.id.clone());
        r.meta.insert("institution".into(), json!(institution));
        r.meta.insert("analysts".into(), json!(["검증 작성자"]));
        r.meta.insert("tags".into(), json!(["원래 태그"]));
        save(&mut db, &r, "검증")?;
        ids.push(r.id);
        if institution == "이전 기관" {
            db.conn.execute("INSERT INTO research_affiliations SELECT id,'새 기관','2026-01-01' FROM research_entities WHERE kind='analysts' AND name='검증 작성자'",[])?;
        }
    }
    assert_eq!(
        listing(
            &db,
            &Filter {
                query: "SampleCo".into(),
                ..Default::default()
            }
        )?
        .len(),
        2
    );
    let tag: String = db.conn.query_row(
        "SELECT id FROM research_entities WHERE kind='tags' AND name='원래 태그'",
        [],
        |r| r.get(0),
    )?;
    rename_entity(&mut db, &tag, "tags", "수정 태그", "{}")?;
    let author: String = db.conn.query_row(
        "SELECT id FROM research_entities WHERE kind='analysts' AND name='검증 작성자'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(
        listing(
            &db,
            &Filter {
                entity: author,
                ..Default::default()
            }
        )?
        .len(),
        2
    );
    for id in &ids {
        assert_eq!(load(&db.conn, id)?.get("tags"), "수정 태그");
    }
    assert_eq!(load(&db.conn, &ids[0])?.get("institution"), "이전 기관");
    assert_eq!(load(&db.conn, &ids[1])?.get("institution"), "새 기관");
    Ok(())
}

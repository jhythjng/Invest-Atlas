use investment_atlas::{
    database::Database,
    domain::{Document, Kind, Stock},
    review_compare::PAGE_SIZE,
};
use tempfile::tempdir;

#[test]
fn compare_screen_renders_saved_values_from_worker() {
    use eframe::{egui, App};
    use investment_atlas::app::{Atlas, Command, Page};
    use std::time::{Duration, Instant};
    let folder = tempdir().unwrap();
    let mut db = Database::open(folder.path()).unwrap();
    let stock = Stock {
        name: "화면 검증 회사".into(),
        ..Default::default()
    };
    db.save_stock(&stock).unwrap();
    for (title, value) in [("첫 기록", 2.), ("후속 기록", 12.)] {
        let mut d = Document::new(Kind::Review);
        d.title = title.to_owned();
        d.expected_return_pct = Some(value);
        d.stock_ids.push(stock.id.clone());
        db.save_document(&d, "화면 테스트").unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    app.navigate(Page::Compare);
    app.switch_comparison_company(stock.id.clone());
    let start = Instant::now();
    while app.picker.entries.len() != 2 {
        app.poll();
        assert!(start.elapsed() < Duration::from_secs(12));
        std::thread::sleep(Duration::from_millis(5));
    }
    for side in 0..2 {
        let id = app.picker.entries[side].version;
        app.picker.selected[side] = Some(id);
        app.send(Command::ReviewSnapshot(side, stock.id.clone(), id));
    }
    while app.picker.pair.iter().any(Option::is_none) {
        app.poll();
        assert!(start.elapsed() < Duration::from_secs(12));
        std::thread::sleep(Duration::from_millis(5));
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1920., 1080.),
        )),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| investment_atlas::ui::render(&mut app, ctx));
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        labels.iter().any(|s| s.contains("기대수익률")),
        "{labels:?}"
    );
    assert!(labels.contains(&"+10%p"), "{labels:?}");
    app.on_exit(None);
}

#[test]
fn company_comparison_preserves_historical_membership_and_values() {
    let folder = tempdir().unwrap();
    let mut db = Database::open(folder.path()).unwrap();
    let stock = Stock {
        name: "가상 반도체".into(),
        ..Default::default()
    };
    let other = Stock {
        name: "다른 기업".into(),
        ..Default::default()
    };
    db.save_stock(&stock).unwrap();
    db.save_stock(&other).unwrap();
    let mut first = Document::new(Kind::Review);
    first.stock_ids = vec![stock.id.clone()];
    first.title = "반도체 첫 검토".into();
    first.expected_return_pct = Some(-3.5);
    db.save_document(&first, "초기 가정").unwrap();
    let first_version = db.review_entries(&stock.id, "도체", 0).unwrap()[0].version;
    first.stock_ids = vec![other.id.clone()];
    first.expected_return_pct = Some(28.);
    db.save_document(&first, "연결 수정").unwrap();
    let mut second = Document::new(Kind::Review);
    second.stock_ids = vec![stock.id.clone()];
    second.title = "후속 검토".into();
    second.portfolio_weight_pct = Some(0.);
    db.save_document(&second, "후속 가정").unwrap();
    let results = db.review_entries(&stock.id, "검토", 0).unwrap();
    assert_eq!(results.len(), 2);
    let older = db.review_snapshot(&stock.id, first_version).unwrap();
    let newer = db.review_snapshot(&stock.id, results[0].version).unwrap();
    assert_ne!(older.document.id, newer.document.id);
    assert_eq!(older.document.expected_return_pct, Some(-3.5));
    assert_eq!(newer.document.portfolio_weight_pct, Some(0.));
    assert_eq!(older.document.portfolio_weight_pct, None);
    assert!(db.review_snapshot(&other.id, first_version).is_err());
    second.deleted = true;
    db.save_document(&second, "휴지통").unwrap();
    assert!(db.review_snapshot(&stock.id, newer.id).is_err());
}

#[test]
fn historical_picker_pages_and_excludes_journals() {
    let folder = tempdir().unwrap();
    let mut db = Database::open(folder.path()).unwrap();
    let stock = Stock {
        name: "가상 기업".into(),
        ..Default::default()
    };
    db.save_stock(&stock).unwrap();
    for i in 0..PAGE_SIZE + 2 {
        let mut d = Document::new(Kind::Review);
        d.title = format!("기록 {i}");
        d.stock_ids.push(stock.id.clone());
        db.save_document(&d, "test").unwrap();
    }
    let mut journal = Document::new(Kind::Journal);
    journal.stock_ids.push(stock.id.clone());
    db.save_document(&journal, "test").unwrap();
    let first = db.review_entries(&stock.id, "", 0).unwrap();
    let next = db.review_entries(&stock.id, "", PAGE_SIZE).unwrap();
    assert_eq!(first.len(), PAGE_SIZE + 1);
    assert_eq!(next.len(), 2);
    assert_eq!(first[PAGE_SIZE].version, next[0].version);
}

#[test]
fn legacy_review_opens_without_inventing_new_values() {
    let mut legacy = serde_json::to_value(Document::new(Kind::Review)).unwrap();
    for key in [
        "market_cap",
        "portfolio_weight_pct",
        "expected_return_pct",
        "thesis_at_review",
        "decision_at_review",
        "emotion_at_review",
    ] {
        legacy.as_object_mut().unwrap().remove(key);
    }
    let mut review: Document = serde_json::from_value(legacy).unwrap();
    assert_eq!(review.market_cap, None);
    assert_eq!(review.expected_return_pct, None);
    assert!(review.thesis_at_review.is_empty());
    review.portfolio_weight_pct = Some(101.);
    assert!(investment_atlas::database::validate_document(&review).is_err());
}

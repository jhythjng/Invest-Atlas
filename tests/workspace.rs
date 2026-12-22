use eframe::{egui, App};
use investment_atlas::{
    app::{Atlas, Preferences},
    database::Database,
    domain::{Document, Kind, Place, Stock},
    tracking, ui, workspace, writing,
};
fn input(w: f32, h: f32, scale: f32, events: Vec<egui::Event>) -> egui::RawInput {
    let mut i = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w / scale, h / scale),
        )),
        events,
        ..Default::default()
    };
    i.viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    i
}
#[test]
fn personal_market_outlook_persists_in_existing_workspace_settings() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    db.set_setting("preferences", r#"{"layout":{"home_order":[1,0,2,3]}}"#)
        .unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx);
    let mut app = Atlas::new(&cc, db);
    assert_eq!(app.prefs.layout.market_outlook.rates.score, None);
    assert_eq!(app.prefs.layout.home_order, [1, 0, 2, 3]);
    app.prefs.layout.market_outlook.rates.score = Some(18);
    app.prefs.layout.market_outlook.rates.note = "금리 부담을 관찰 중".into();
    app.prefs.layout.market_outlook.industry.score = Some(89);
    app.prefs.layout.market_outlook.updated_on = chrono::NaiveDate::from_ymd_opt(2026, 11, 26);
    app.on_exit(None);

    let mut restored = Atlas::new(&cc, Database::open(dir.path()).unwrap());
    let outlook = &restored.prefs.layout.market_outlook;
    assert_eq!(outlook.rates.score, Some(18));
    assert_eq!(outlook.rates.note, "금리 부담을 관찰 중");
    assert_eq!(outlook.liquidity.score, None);
    assert_eq!(outlook.politics.score, None);
    assert_eq!(outlook.industry.score, Some(89));
    assert_eq!(
        outlook.updated_on,
        chrono::NaiveDate::from_ymd_opt(2026, 11, 26)
    );
    assert_eq!(restored.prefs.layout.home_order, [1, 0, 2, 3]);
    restored.on_exit(None);
}

#[test]
fn ticker_autocomplete_opens_a_saved_company_from_registration() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    let company = Stock {
        name: "검증 종목".into(),
        ticker: "QA18".into(),
        ..Default::default()
    };
    db.save_stock(&company).unwrap();
    let ctx = egui::Context::default();
    let mut atlas = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !atlas.stocks.iter().any(|stock| stock.id == company.id) {
        atlas.poll();
        assert!(std::time::Instant::now() < limit);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    atlas.stock_editor = Some(Stock::default());
    let render = |atlas: &mut Atlas, events| {
        ctx.run(input(1440., 900., 1., events), |ctx| ui::render(atlas, ctx))
    };
    render(&mut atlas, vec![]);
    let form = render(&mut atlas, vec![]);
    let ticker = form
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == "종목명 또는 종목코드 (예: 삼성전자, 005930)" =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("the ticker hint should be visible");
    let pointer = |pressed| egui::Event::PointerButton {
        pos: ticker,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    render(
        &mut atlas,
        vec![egui::Event::PointerMoved(ticker), pointer(true)],
    );
    render(&mut atlas, vec![pointer(false)]);
    render(&mut atlas, vec![egui::Event::Text("qa1".into())]);
    render(&mut atlas, vec![]);
    render(
        &mut atlas,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    // A saved company is shown, not added again; opening it closes the dialog.
    assert_eq!(
        atlas.stocks.iter().filter(|s| s.ticker == "QA18").count(),
        1
    );
    let frame = render(&mut atlas, vec![]);
    rendered_text_center(&frame, "검증 종목은 이미 관심 종목에 있습니다.");
    render(
        &mut atlas,
        click_at(rendered_text_center(&frame, "종목 열기")),
    );
    assert_eq!(atlas.active_stock.as_deref(), Some(company.id.as_str()));
    assert!(atlas.stock_editor.is_none());
    atlas.on_exit(None);
}

#[test]
fn editor_body_and_context_fit_all_requested_displays() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut a = Atlas::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Database::open(dir.path()).unwrap(),
    );
    workspace::compose(&mut a, Kind::Journal);
    a.editor.as_mut().unwrap().body = "본문 렌더링 확인".into();
    for (w, h) in [
        (1366., 768.),
        (1920., 1080.),
        (2560., 1440.),
        (3440., 1440.),
        (3840., 2160.),
        (5120., 2160.),
    ] {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let out = ctx.run(input(w, h, scale, vec![]), |ctx| ui::render(&mut a, ctx));
            let text: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|f| match &f.shape {
                    egui::Shape::Text(t) if f.clip_rect.intersects(t.visual_bounding_rect()) => {
                        Some(t.galley.job.text.as_str())
                    }
                    _ => None,
                })
                .collect();
            assert!(
                text.contains(&"본문 렌더링 확인"),
                "{w}x{h} / {scale}: {text:?}"
            );
            assert_eq!(text.contains(&"문서 정보"), w / scale > 1240.);
        }
    }
    a.on_exit(None);
}

#[test]
fn workspace_shortcuts_cycle_between_company_document_and_report() {
    use investment_atlas::app::Page;
    use investment_atlas::library::store::{self, Report};
    let folder = tempfile::tempdir().unwrap();
    let mut db = Database::open(folder.path()).unwrap();
    let company = Stock {
        name: "통합 탭 검증 기업".into(),
        ..Default::default()
    };
    db.save_stock(&company).unwrap();
    let report = Report::new();
    store::save(&mut db, &report, "검증").unwrap();
    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    app.stocks.push(company.clone());
    workspace::open_stock(&mut app, &company.id);
    workspace::compose(&mut app, Kind::Journal);
    let document = app.selected.clone().unwrap();
    app.editor.as_mut().unwrap().body = "탭 전환을 확인하는 기존 기록".into();
    app.mark_edited();
    app.flush("탭 전환 전 저장");
    app.prefs
        .library
        .tabs
        .push((report.id.clone(), report.title()));

    let shortcut = |app: &mut Atlas, shift| {
        let modifier = if shift {
            egui::Modifiers::CTRL | egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::CTRL
        };
        let _ = ctx.run(
            input(
                1600.,
                900.,
                1.,
                vec![egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: modifier,
                }],
            ),
            |ctx| {
                investment_atlas::library::view::tick(app, ctx);
                ui::render(app, ctx);
            },
        );
    };
    shortcut(&mut app, false);
    assert_eq!(app.active_stock.as_deref(), Some(company.id.as_str()));
    shortcut(&mut app, false);
    assert_eq!(app.prefs.page, Page::Library);
    assert_eq!(app.prefs.library.selected, report.id);
    shortcut(&mut app, true);
    assert_eq!(app.active_stock.as_deref(), Some(company.id.as_str()));
    shortcut(&mut app, true);
    assert_eq!(app.selected.as_deref(), Some(document.as_str()));
    app.on_exit(None);
}
#[test]
fn korean_composition_survives_save_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut a = Atlas::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Database::open(dir.path()).unwrap(),
    );
    workspace::compose(&mut a, Kind::Journal);
    let id = a.selected.clone().unwrap();
    let mut native_frame = eframe::Frame::_new_kittest();
    let mut frame = |a: &mut Atlas, events| {
        let _ = ctx.run(input(1440., 900., 1., events), |ctx| {
            a.update(ctx, &mut native_frame)
        });
    };
    frame(&mut a, vec![]);
    a.flush("initial");
    for e in [
        egui::ImeEvent::Enabled,
        egui::ImeEvent::Preedit("ㅎ".into()),
        egui::ImeEvent::Preedit("하".into()),
        egui::ImeEvent::Commit("한".into()),
        egui::ImeEvent::Disabled,
    ] {
        frame(&mut a, vec![egui::Event::Ime(e)]);
        a.flush("자동 저장");
        if a.desk.ime_preedit {
            let db = Database::open(dir.path()).unwrap();
            assert!(db.document(&id).is_err());
        }
    }
    frame(&mut a, vec![egui::Event::Text("글 기록".into())]);
    assert_eq!(a.editor.as_ref().unwrap().body, "한글 기록");
    a.on_exit(None);
    assert_eq!(
        Database::open(dir.path())
            .unwrap()
            .document(&id)
            .unwrap()
            .body,
        "한글 기록"
    );
}
#[test]
fn slash_menu_inserts_block_with_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut a = Atlas::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Database::open(dir.path()).unwrap(),
    );
    workspace::compose(&mut a, Kind::Journal);
    let render = |a: &mut Atlas, events| {
        let _ = ctx.run(input(1440., 900., 1., events), |ctx| ui::render(a, ctx));
    };
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    render(&mut a, vec![]);
    render(&mut a, vec![egui::Event::Text("/".into())]);
    render(&mut a, vec![key(egui::Key::ArrowDown)]);
    render(&mut a, vec![key(egui::Key::ArrowDown)]);
    render(&mut a, vec![key(egui::Key::Enter)]);
    assert_eq!(a.editor.as_ref().unwrap().body, "- [ ] ");
    a.on_exit(None);
}

#[test]
fn review_inspector_shows_prior_values_and_linked_indicator() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    let stock = Stock {
        name: "소재 기업".into(),
        ..Default::default()
    };
    db.save_stock(&stock).unwrap();

    let mut previous = Document::new(Kind::Review);
    previous.title = "이전 연구".into();
    previous.date = "2026-01-01".into();
    previous.decision_at_review = "이전 판단은 보류".into();
    previous.expected_profit = Some(120.);
    previous.stock_ids.push(stock.id.clone());
    db.save_document(&previous, "이전 리뷰").unwrap();

    let mut current = Document::new(Kind::Review);
    current.title = "현재 연구".into();
    current.date = "2026-06-01".into();
    current.expected_profit = Some(140.);
    current.sections[0].next_review = "2099-12-30".into();
    current.stock_ids.push(stock.id.clone());
    db.save_document(&current, "현재 리뷰").unwrap();

    let mut indicator = Document::new(Kind::Note);
    indicator.indicator = Some(tracking::Observation {
        name: "재고 일수".into(),
        unit: "일".into(),
        value: Some(26.0),
    });
    indicator.stock_ids.push(stock.id);
    db.save_document(&indicator, "지표").unwrap();

    let ctx = egui::Context::default();
    let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    a.navigate(investment_atlas::app::Page::Documents(Kind::Review));
    a.open(current.id);
    let mut frame = eframe::Frame::_new_kittest();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let out = ctx.run(input(1920., 1080., 1., vec![]), |ctx| {
            a.update(ctx, &mut frame)
        });
        if a.desk
            .related
            .iter()
            .any(|document| document.id == indicator.id)
        {
            let text: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(text.contains(&"이전 판단은 보류"));
            assert!(text.contains(&"예상 순이익  120.00 → 140.00"));
            assert!(text.contains(&"재고 일수"));
            assert!(text.contains(&"2099-12-30"));
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "inspector did not receive related documents"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    a.on_exit(None);
}

#[test]
fn historical_settings_copies_and_user_measurements() {
    let prefs: Preferences = serde_json::from_str(r#"{"dark":false,"font":19}"#).unwrap();
    assert!(!prefs.dark);
    // Settings saved before shortcuts existed get the full default list.
    assert_eq!(
        prefs.layout.shortcuts,
        investment_atlas::workspace::default_keys()
    );
    assert_eq!(
        prefs.layout.shortcuts.last().map(String::as_str),
        Some("F12")
    );
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    let stock = Stock {
        name: "검증".into(),
        holding: true,
        industry: "소재".into(),
        ..Default::default()
    };
    db.save_stock(&stock).unwrap();
    let mut d = Document::new(Kind::Review);
    d.body = "첫 리뷰".into();
    d.stock_ids.push(stock.id.clone());
    d.portfolio_weight_pct = Some(3.);
    db.save_document(&d, "기존").unwrap();
    let mut copy = writing::cloned_review(&d);
    assert_ne!(copy.id, d.id);
    copy.body = "후속 리뷰".into();
    db.save_document(&copy, "복제").unwrap();
    assert_eq!(db.document(&d.id).unwrap().body, "첫 리뷰");
    let mut obs = Document::new(Kind::Note);
    obs.stock_ids = d.stock_ids;
    obs.indicator = Some(tracking::Observation {
        name: "재고 일수".into(),
        unit: "일".into(),
        value: Some(24.),
    });
    db.save_document(&obs, "직접 입력").unwrap();
    let matching = db
        .list(Some(Kind::Note), None, "재고 일수", false, 0)
        .unwrap();
    assert_eq!(matching[0].id, obs.id);
    assert!(matching[0].has_indicator);
    assert_eq!(
        tracking::samples(&db, Some(&stock.id)).unwrap()[0]
            .indicator
            .value,
        Some(24.)
    );
    assert_eq!(tracking::weights(&db).unwrap()[0].weight, Some(3.));
}

#[test]
fn palette_keyboard_selects_command_and_korean_search_opens_document() {
    let path = tempfile::tempdir().unwrap();
    let mut db = Database::open(path.path()).unwrap();
    let mut doc = Document::new(Kind::Thesis);
    doc.title = "분기 재고 점검".into();
    db.save_document(&doc, "검증").unwrap();
    let ctx = egui::Context::default();
    let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let frame = |a: &mut Atlas, events| {
        let _ = ctx.run(input(1440., 900., 1., events), |ctx| ui::render(a, ctx));
    };
    let key = |key| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    workspace::open_palette(&mut a);
    frame(&mut a, vec![]);
    frame(&mut a, vec![key(egui::Key::ArrowDown)]);
    assert_eq!(a.desk.hit_index, 1);
    frame(&mut a, vec![key(egui::Key::Enter)]);
    assert_eq!(a.editor.as_ref().map(|d| d.kind), Some(Kind::Review));
    workspace::open_palette(&mut a);
    frame(&mut a, vec![]);
    frame(&mut a, vec![egui::Event::Text("읽기 모드".into())]);
    frame(&mut a, vec![key(egui::Key::Enter)]);
    assert!(a.desk.read);
    workspace::open_palette(&mut a);
    frame(&mut a, vec![]);
    frame(&mut a, vec![egui::Event::Text("재고".into())]);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !a.desk.hits.iter().any(|hit| hit.id == doc.id) {
        a.poll();
        assert!(std::time::Instant::now() < limit);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    frame(&mut a, vec![key(egui::Key::Enter)]);
    assert_eq!(a.selected.as_deref(), Some(doc.id.as_str()));
    a.on_exit(None);
}
#[test]
fn new_menu_opens_the_requested_document_on_a_compact_window() {
    let path = tempfile::tempdir().unwrap();
    let db = Database::open(path.path()).unwrap();
    let ctx = egui::Context::default();
    let mut atlas = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let render = |atlas: &mut Atlas, events| {
        ctx.run(input(900., 650., 1.25, events), |ctx| {
            ui::render(atlas, ctx)
        })
    };
    let position = |output: &egui::FullOutput, title: &str| {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == title => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            // The equivalent sidebar item is farther left than the toolbar menu.
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .unwrap_or_else(|| panic!("Missing menu item {title}"))
    };
    let click = |atlas: &mut Atlas, pos: egui::Pos2| {
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        render(atlas, vec![egui::Event::PointerMoved(pos), pointer(true)]);
        render(atlas, vec![pointer(false)])
    };

    let home = render(&mut atlas, vec![]);
    click(&mut atlas, position(&home, "＋ 새 기록 ▼"));
    let menu = render(&mut atlas, vec![]);
    click(&mut atlas, position(&menu, "투자 가설"));
    assert_eq!(
        atlas.editor.as_ref().map(|document| document.kind),
        Some(Kind::Thesis)
    );
    atlas.on_exit(None);
}

#[test]
fn settings_menu_switches_to_a_compact_selector_at_900_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut atlas = Atlas::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Database::open(dir.path()).unwrap(),
    );
    atlas.navigate(investment_atlas::app::Page::Settings);
    let output = ctx.run(input(900., 700., 1., vec![]), |ctx| {
        ui::render(&mut atlas, ctx)
    });
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if shape.clip_rect.intersects(text.visual_bounding_rect()) => {
                Some(text.galley.job.text.as_str())
            }
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"외관"));
    assert!(labels.contains(&"Studio"));
    assert!(
        !labels.contains(&"연구 도구"),
        "Wide navigation appeared in the compact view"
    );
    atlas.on_exit(None);
}

#[test]
fn archive_and_dated_timeline_preserve_records() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    let mut d = Document::new(Kind::Journal);
    d.title = "이전 일기".into();
    d.date = "2025-01-01".into();
    d.archived = true;
    db.save_document(&d, "보관").unwrap();
    let mut recent = Document::new(Kind::Note);
    recent.title = "새 소식".into();
    db.save_document(&recent, "검증").unwrap();
    let filter = investment_atlas::app::Filter {
        chronological: true,
        ..Default::default()
    };
    let all = db.list_view(&filter, None).unwrap();
    assert_eq!(all[0].id, recent.id);
    assert_eq!(all[1].id, d.id);
    assert_eq!(db.list_view(&filter, Some(true)).unwrap().len(), 1);
    assert_eq!(db.list_view(&filter, Some(false)).unwrap()[0].id, recent.id);
    d.archived = false;
    db.save_document(&d, "보관 해제").unwrap();
    assert_eq!(db.versions(&d.id).unwrap().len(), 2);
}

#[test]
fn capture_classification_preserves_legacy_notes_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    let mut legacy = Document::new(Kind::Note);
    legacy.title = "기존 자료".into();
    db.save_document(&legacy, "0.2.0 note").unwrap();

    let mut captured = Document::new(Kind::Note);
    captured.title = "새 수집 자료".into();
    captured.capture = Some(Default::default());
    db.save_document(&captured, "수집").unwrap();

    let mut filter = investment_atlas::app::Filter {
        kind: Some(Kind::Note),
        unclassified_only: true,
        ..Default::default()
    };
    let inbox = db.list_view(&filter, None).unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].id, captured.id);

    let details = captured.capture.as_mut().unwrap();
    details.classified = true;
    details.industry = "반도체".into();
    db.save_document(&captured, "분류").unwrap();
    assert!(db.list_view(&filter, None).unwrap().is_empty());
    filter.unclassified_only = false;
    assert_eq!(db.list_view(&filter, None).unwrap().len(), 2);
    assert_eq!(db.document(&legacy.id).unwrap(), legacy);
    assert_eq!(db.document(&captured.id).unwrap(), captured);
    assert_eq!(db.versions(&captured.id).unwrap().len(), 2);
}

#[test]
fn open_document_tabs_and_last_selection_persist() {
    let dir = tempfile::tempdir().unwrap();
    let context = egui::Context::default();
    let new_atlas = || {
        Atlas::new(
            &eframe::CreationContext::_new_kittest(context.clone()),
            Database::open(dir.path()).unwrap(),
        )
    };
    let mut app = new_atlas();
    workspace::compose(&mut app, Kind::Journal);
    let journal = app.selected.clone().unwrap();
    app.editor.as_mut().unwrap().body = "업데이트 전 마지막 기록".into();
    app.mark_edited();
    workspace::compose(&mut app, Kind::Review);
    let review = app.selected.clone().unwrap();
    app.on_exit(None);

    let mut restored = new_atlas();
    assert_eq!(restored.selected.as_ref(), Some(&review));
    assert_eq!(restored.prefs.layout.document_tabs.len(), 2);
    workspace::close_document_tab(&mut restored, &review);
    assert_eq!(restored.selected.as_ref(), Some(&journal));
    workspace::reopen_document_tab(&mut restored);
    assert_eq!(restored.selected.as_ref(), Some(&review));
    restored.on_exit(None);

    let db = Database::open(dir.path()).unwrap();
    assert_eq!(
        db.document(&journal).unwrap().body,
        "업데이트 전 마지막 기록"
    );
}

fn rendered_text_center(frame: &egui::FullOutput, label: &str) -> egui::Pos2 {
    frame
        .shapes
        .iter()
        .rev()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == label
                    && shape.clip_rect.intersects(text.visual_bounding_rect()) =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing visible label {label}"))
}

/// The delete buttons on screen. They are the only × drawn at this size, faint
/// until the pointer is on one, which then turns red.
fn delete_icons(frame: &egui::FullOutput, ctx: &egui::Context) -> Vec<egui::Pos2> {
    let visuals = ctx.style().visuals.clone();
    let colors = [visuals.error_fg_color, visuals.weak_text_color()];
    frame
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == "×"
                    && text.galley.job.sections.iter().any(|section| {
                        section.format.font_id.size == 17. && colors.contains(&section.format.color)
                    })
                    && shape.clip_rect.intersects(text.visual_bounding_rect()) =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .collect()
}

fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![egui::Event::PointerMoved(pos), button(true), button(false)]
}

#[test]
fn kind_choice_adds_to_the_chosen_list_and_flags_a_second_add() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    app.stock_editor = Some(Stock {
        tags: "장기 관찰".into(),
        ..Stock::default()
    });
    let render = |app: &mut Atlas, events| {
        ctx.run(input(1920., 1080., 1., events), |ctx| ui::render(app, ctx))
    };
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    // The list choice comes first; holdings is picked here.
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "보유 종목")),
    );
    let frame = render(&mut app, vec![]);
    let search = rendered_text_center(&frame, "종목명 또는 종목코드 (예: 삼성전자, 005930)");
    render(&mut app, click_at(search));
    render(&mut app, vec![egui::Event::Text("삼성전자".into())]);
    let results = render(&mut app, vec![]);
    let samsung = rendered_text_center(&results, "삼성전자  ·  005930  KOSPI");
    render(&mut app, click_at(samsung));
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "005930 · KOSPI · 통신 및 방송 장비 제조업");
    assert!(app.stocks.iter().all(|s| s.ticker != "005930"));
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "보유 종목에 추가")),
    );
    let added: Vec<_> = app.stocks.iter().filter(|s| s.ticker == "005930").collect();
    assert_eq!(added.len(), 1);
    assert!(added[0].holding);
    // The dialog stays open with a fresh draft for the next company.
    let next = app.stock_editor.as_ref().expect("the dialog stays open");
    assert_ne!(next.id, added[0].id);
    assert!(next.holding);
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "✓ 삼성전자를 보유 종목에 추가했습니다");
    let search = rendered_text_center(&frame, "종목명 또는 종목코드 (예: 삼성전자, 005930)");
    render(&mut app, click_at(search));
    render(&mut app, vec![egui::Event::Text("005930".into())]);
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "삼성전자는 이미 보유 종목에 있습니다.");
    // The same company can go on the watchlist as well, still one record.
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "관심 종목")),
    );
    let frame = render(&mut app, vec![]);
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "관심 종목에도 추가")),
    );
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "✓ 삼성전자를 관심 종목에도 담았습니다");
    rendered_text_center(&frame, "삼성전자는 이미 보유 종목, 관심 종목에 있습니다.");
    render(&mut app, click_at(rendered_text_center(&frame, "닫기")));
    assert!(app.stock_editor.is_none());
    app.on_exit(None);
    let stored = Database::open(dir.path()).unwrap().stocks().unwrap();
    let saved: Vec<_> = stored.iter().filter(|s| s.ticker == "005930").collect();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].holding);
    assert_eq!(
        saved[0].also,
        [Place {
            holding: false,
            category: String::new()
        }]
    );
    assert_eq!(saved[0].industry, "통신 및 방송 장비 제조업");
    assert_eq!(saved[0].tags, "장기 관찰");
}

fn text_starting(frame: &egui::FullOutput, prefix: &str) -> egui::Pos2 {
    frame
        .shapes
        .iter()
        .rev()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text.starts_with(prefix)
                    && shape.clip_rect.intersects(text.visual_bounding_rect()) =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing visible text starting with {prefix}"))
}

fn text_rect(frame: &egui::FullOutput, label: &str) -> egui::Rect {
    frame
        .shapes
        .iter()
        .rev()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == label
                    && shape.clip_rect.intersects(text.visual_bounding_rect()) =>
            {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing visible label {label}"))
}

fn key(key: egui::Key) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

#[test]
fn watchlist_adds_from_the_market_and_keeps_the_users_order() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    // Categories come from the companies that carry them.
    for (name, ticker, category) in [("검증 장비", "QA31", "반도체"), ("검증 소재", "QA32", "")]
    {
        db.save_stock(&Stock {
            name: name.into(),
            ticker: ticker.into(),
            category: category.into(),
            ..Stock::default()
        })
        .unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let wait = |app: &mut Atlas, done: &dyn Fn(&Atlas) -> bool| {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !done(app) {
            app.poll();
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    wait(&mut app, &|app| app.stocks.len() >= 2);
    app.navigate(investment_atlas::app::Page::Stocks(false));
    let render = |app: &mut Atlas, events| {
        ctx.run(input(1920., 1080., 1., events), |ctx| ui::render(app, ctx))
    };
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    // A tab reads its name and count, e.g. "반도체1".
    render(&mut app, click_at(rendered_text_center(&frame, "반도체1")));
    let frame = render(&mut app, vec![]);
    let field = text_starting(&frame, "＋ 종목 추가 · 종목명이나 종목코드를 입력하세요");
    render(&mut app, click_at(field));
    render(&mut app, vec![egui::Event::Text("SK하이닉스".into())]);
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    // The field searches the market; the saved list stays as it is.
    rendered_text_center(&frame, "000660 · KOSPI · 반도체 제조업");
    rendered_text_center(&frame, "검증 장비");
    render(&mut app, key(egui::Key::Enter));
    let added = app.stocks.iter().find(|s| s.ticker == "000660").unwrap();
    assert_eq!((added.category.as_str(), added.holding), ("반도체", false));
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "✓ SK하이닉스를 관심 종목 · 반도체에 추가했습니다");

    // A saved company shows as added instead of being added twice.
    render(&mut app, vec![egui::Event::Text("000660".into())]);
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "✓ 추가됨");
    render(&mut app, key(egui::Key::Enter));
    assert_eq!(
        app.stocks.iter().filter(|s| s.ticker == "000660").count(),
        1
    );
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "SK하이닉스는 이미 관심 종목 · 반도체에 있습니다.");

    // Edit mode picks two companies and moves both to holdings at once.
    render(&mut app, click_at(rendered_text_center(&frame, "전체3")));
    let frame = render(&mut app, vec![]);
    render(&mut app, click_at(rendered_text_center(&frame, "편집")));
    let frame = render(&mut app, vec![]);
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "검증 장비")),
    );
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "검증 소재")),
    );
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "2개 선택");
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "보유 종목으로 옮기기")),
    );
    let held: Vec<_> = app
        .stocks
        .iter()
        .filter(|s| s.holding)
        .map(|s| s.ticker.as_str())
        .collect();
    assert_eq!(held.len(), 2);
    assert!(held.contains(&"QA31") && held.contains(&"QA32"));
    let frame = render(&mut app, vec![]);
    render(&mut app, click_at(rendered_text_center(&frame, "완료")));

    // Several codes at once, on 전체, so without a category.
    let frame = render(&mut app, vec![]);
    let field = text_starting(&frame, "＋ 종목 추가 · 종목명이나 종목코드를 입력하세요");
    render(&mut app, click_at(field));
    render(
        &mut app,
        vec![egui::Event::Text("035420, 005380, 없는회사".into())],
    );
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "3개 중 2개 종목을 찾았습니다");
    rendered_text_center(&frame, "정확히 맞는 종목이 없음: 없는회사");
    render(&mut app, key(egui::Key::Enter));
    let watched: Vec<&str> = app
        .stocks
        .iter()
        .filter(|s| !s.deleted && !s.holding)
        .map(|s| s.ticker.as_str())
        .collect();
    assert_eq!(watched, ["000660", "035420", "005380"]);
    assert!(app
        .stocks
        .iter()
        .filter(|s| s.ticker == "035420" || s.ticker == "005380")
        .all(|s| s.category.is_empty()));
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "✓ 종목 2개를 관심 종목에 추가했습니다");

    // New companies sit at the end; dragging the last one to the top
    // keeps that order.
    render(&mut app, key(egui::Key::Escape));
    let frame = render(&mut app, vec![]);
    let first = text_rect(&frame, "SK하이닉스");
    let last = text_rect(&frame, "현대자동차");
    assert!(first.top() < text_rect(&frame, "NAVER").top());
    assert!(text_rect(&frame, "NAVER").top() < last.top());
    let grip = egui::pos2(last.left() - 55., last.center().y + 6.);
    let target = egui::pos2(grip.x, first.top() - 6.);
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    render(&mut app, vec![egui::Event::PointerMoved(grip)]);
    render(&mut app, vec![press(grip, true)]);
    render(
        &mut app,
        vec![egui::Event::PointerMoved(grip - egui::vec2(0., 20.))],
    );
    render(&mut app, vec![egui::Event::PointerMoved(target)]);
    render(&mut app, vec![press(target, false)]);
    // The saved order spans both lists; on this one 현대자동차 now leads.
    let place = |ticker: &str| {
        let id = &app.stocks.iter().find(|s| s.ticker == ticker).unwrap().id;
        app.prefs
            .layout
            .stock_order
            .iter()
            .position(|x| x == id)
            .unwrap()
    };
    assert!(place("005380") < place("000660") && place("000660") < place("035420"));
    let frame = render(&mut app, vec![]);
    assert!(text_rect(&frame, "현대자동차").top() < text_rect(&frame, "SK하이닉스").top());

    // Hovering a row shows its × without moving the rows below it.
    let gap = |frame: &egui::FullOutput| {
        text_rect(frame, "NAVER").top() - text_rect(frame, "SK하이닉스").top()
    };
    render(&mut app, vec![egui::Event::PointerGone]);
    let frame = render(&mut app, vec![]);
    let apart = gap(&frame);
    render(
        &mut app,
        vec![egui::Event::PointerMoved(
            text_rect(&frame, "SK하이닉스").center(),
        )],
    );
    let frame = render(&mut app, vec![]);
    let hovered = text_rect(&frame, "SK하이닉스");
    assert!(delete_icons(&frame, &ctx)
        .iter()
        .any(|pos| (pos.y - hovered.center().y).abs() < 30.));
    assert_eq!(gap(&frame), apart);

    // The row's × takes a listed company off at once, with undo; it stays
    // on no list so its research survives.
    let naver = text_rect(&frame, "NAVER");
    render(&mut app, vec![egui::Event::PointerMoved(naver.center())]);
    let frame = render(&mut app, vec![]);
    let remove = delete_icons(&frame, &ctx)
        .into_iter()
        .find(|pos| (pos.y - naver.center().y).abs() < 30.)
        .expect("the hovered row shows its ×");
    render(&mut app, click_at(remove));
    wait(&mut app, &|app| {
        app.stocks
            .iter()
            .any(|s| s.ticker == "035420" && s.unlisted)
    });
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "되돌리기");
    assert!(
        !frame.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == "NAVER"
        )),
        "the row leaves the watchlist"
    );
    // A company without a KRX code on its last list goes to the trash.
    app.navigate(investment_atlas::app::Page::Stocks(true));
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    let manual = text_rect(&frame, "검증 소재");
    render(&mut app, vec![egui::Event::PointerMoved(manual.center())]);
    let frame = render(&mut app, vec![]);
    let remove = delete_icons(&frame, &ctx)
        .into_iter()
        .find(|pos| (pos.y - manual.center().y).abs() < 30.)
        .expect("the hovered holding shows its ×");
    render(&mut app, click_at(remove));
    wait(&mut app, &|app| {
        app.stocks.iter().any(|s| s.ticker == "QA32" && s.deleted)
    });
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "삭제 취소");

    app.on_exit(None);
    let stored = Database::open(dir.path()).unwrap().stocks().unwrap();
    let find = |ticker: &str| stored.iter().find(|s| s.ticker == ticker).unwrap();
    assert_eq!(find("000660").category, "반도체");
    assert!(find("QA31").holding && find("QA32").holding && !find("000660").holding);
    assert!(find("QA32").deleted && !find("QA32").unlisted && !find("QA31").deleted);
    assert_eq!(find("QA31").category, "반도체");
    assert!(find("035420").unlisted && !find("035420").deleted);
    assert!(!find("005380").deleted);
}

#[test]
fn one_company_goes_on_both_lists_and_in_several_categories() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    for (name, ticker, category) in [
        ("SK하이닉스", "000660", "반도체"),
        ("검증 AI", "QA41", "AI"),
    ] {
        db.save_stock(&Stock {
            name: name.into(),
            ticker: ticker.into(),
            exchange: "KOSPI".into(),
            category: category.into(),
            ..Stock::default()
        })
        .unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let wait = |app: &mut Atlas, done: &dyn Fn(&Atlas) -> bool| {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !done(app) {
            app.poll();
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    wait(&mut app, &|app| app.stocks.len() >= 2);
    let render = |app: &mut Atlas, events| {
        ctx.run(input(1920., 1080., 1., events), |ctx| ui::render(app, ctx))
    };
    let hynix = |app: &Atlas| {
        app.stocks
            .iter()
            .find(|s| s.ticker == "000660")
            .unwrap()
            .clone()
    };
    let type_in = |app: &mut Atlas, text: &str| {
        let frame = render(app, vec![]);
        let field = text_starting(&frame, "＋ 종목 추가 · 종목명이나 종목코드를 입력하세요");
        render(app, click_at(field));
        render(app, vec![egui::Event::Text(text.into())]);
        render(app, vec![]);
        render(app, vec![])
    };

    // On holdings the watched company is offered with where it already is.
    app.navigate(investment_atlas::app::Page::Stocks(true));
    render(&mut app, vec![]);
    let frame = type_in(&mut app, "SK하이닉스");
    text_starting(&frame, "000660 · KOSPI · 관심 종목 · 반도체에 있음");
    rendered_text_center(&frame, "＋ 추가");
    render(&mut app, key(egui::Key::Enter));
    let both = hynix(&app);
    assert!(both.holding && both.category.is_empty());
    assert_eq!(
        both.also,
        [Place {
            holding: false,
            category: "반도체".into()
        }]
    );
    assert_eq!(
        app.stocks.iter().filter(|s| s.ticker == "000660").count(),
        1
    );
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "✓ SK하이닉스를 보유 종목에 추가했습니다");

    // On the watchlist's AI tab it goes into a second category.
    app.navigate(investment_atlas::app::Page::Stocks(false));
    render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    render(&mut app, click_at(rendered_text_center(&frame, "AI1")));
    let frame = type_in(&mut app, "000660");
    text_starting(
        &frame,
        "000660 · KOSPI · 보유 종목, 관심 종목 · 반도체에 있음",
    );
    render(&mut app, key(egui::Key::Enter));
    let places = |stock: &Stock| {
        std::iter::once((stock.holding, stock.category.clone()))
            .chain(stock.also.iter().map(|p| (p.holding, p.category.clone())))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        places(&hynix(&app)),
        [
            (true, String::new()),
            (false, "반도체".into()),
            (false, "AI".into())
        ]
    );
    // Both category tabs count it, and the All tab lists it once.
    render(&mut app, key(egui::Key::Escape));
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "AI2");
    rendered_text_center(&frame, "반도체1");
    rendered_text_center(&frame, "전체2");

    // In the AI tab the row's × takes it out of AI only, with an undo.
    let row = text_rect(&frame, "SK하이닉스");
    render(&mut app, vec![egui::Event::PointerMoved(row.center())]);
    let frame = render(&mut app, vec![]);
    let remove = delete_icons(&frame, &ctx)
        .into_iter()
        .find(|pos| (pos.y - row.center().y).abs() < 30.)
        .expect("the hovered row shows its ×");
    render(&mut app, click_at(remove));
    assert_eq!(
        places(&hynix(&app)),
        [(true, String::new()), (false, "반도체".into())]
    );
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "SK하이닉스를 관심 종목 · AI에서 뺐습니다");
    render(&mut app, click_at(rendered_text_center(&frame, "되돌리기")));
    assert_eq!(places(&hynix(&app)).len(), 3);

    // On the All tab the × takes it off the watchlist; holdings keep it.
    let frame = render(&mut app, vec![]);
    render(&mut app, click_at(rendered_text_center(&frame, "전체2")));
    let frame = render(&mut app, vec![]);
    let row = text_rect(&frame, "SK하이닉스");
    render(&mut app, vec![egui::Event::PointerMoved(row.center())]);
    let frame = render(&mut app, vec![]);
    let remove = delete_icons(&frame, &ctx)
        .into_iter()
        .find(|pos| (pos.y - row.center().y).abs() < 30.)
        .expect("the hovered row shows its ×");
    render(&mut app, click_at(remove));
    let kept = hynix(&app);
    assert!(!kept.deleted && kept.holding && kept.also.is_empty());
    let frame = render(&mut app, vec![]);
    rendered_text_center(&frame, "SK하이닉스를 관심 종목에서 뺐습니다");

    app.on_exit(None);
    let stored = Database::open(dir.path()).unwrap().stocks().unwrap();
    let saved = stored.iter().find(|s| s.ticker == "000660").unwrap();
    assert!(saved.holding && !saved.deleted && saved.also.is_empty());
    assert!(saved.category.is_empty());
}

#[test]
fn home_comments_edit_four_independent_notes_and_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Atlas::new(&cc, Database::open(dir.path()).unwrap());
    let mut native = eframe::Frame::_new_kittest();
    let mut render = |app: &mut Atlas, events| {
        ctx.run(input(1920., 1080., 1., events), |ctx| {
            app.update(ctx, &mut native)
        })
    };
    let frame = render(&mut app, vec![]);
    render(
        &mut app,
        click_at(rendered_text_center(&frame, "나의 시장 평가")),
    );
    for (index, text) in ["금리 경로", "자금 유입", "정책 발표", "업종 수요"]
        .iter()
        .enumerate()
    {
        render(&mut app, vec![]);
        let id = egui::Id::new(("market-comment", index));
        ctx.memory_mut(|m| m.request_focus(id));
        if index == 0 {
            for event in [
                egui::ImeEvent::Enabled,
                egui::ImeEvent::Preedit("ㄱ".into()),
            ] {
                render(&mut app, vec![egui::Event::Ime(event)]);
            }
            assert!(app.prefs.layout.market_outlook.rates.note.is_empty());
            render(
                &mut app,
                vec![egui::Event::Ime(egui::ImeEvent::Commit((*text).into()))],
            );
            render(&mut app, vec![egui::Event::Ime(egui::ImeEvent::Disabled)]);
        } else {
            render(&mut app, vec![egui::Event::Text((*text).into())]);
        }
    }
    app.on_exit(None);
    let mut restored = Atlas::new(&cc, Database::open(dir.path()).unwrap());
    let o = &restored.prefs.layout.market_outlook;
    assert_eq!(
        [
            o.rates.note.as_str(),
            &o.liquidity.note,
            &o.politics.note,
            &o.industry.note
        ],
        ["금리 경로", "자금 유입", "정책 발표", "업종 수요"]
    );
    assert_eq!(o.rates.score, None);
    assert_eq!(o.updated_on, Some(chrono::Local::now().date_naive()));
    restored.on_exit(None);
}

#[test]
fn journal_delete_can_be_cancelled_or_undone_without_a_trash_view() {
    use investment_atlas::app::Page;
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    let mut doc = Document::new(Kind::Journal);
    doc.title = "삭제 복구 검증".into();
    db.save_document(&doc, "최초 작성").unwrap();
    let ctx = egui::Context::default();
    let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let render = |a: &mut Atlas, events| {
        a.poll();
        ctx.run(input(1440., 900., 1., events), |ctx| ui::render(a, ctx))
    };
    let wait = |a: &mut Atlas, condition: &dyn Fn(&Atlas) -> bool| {
        let start = std::time::Instant::now();
        while !condition(a) {
            render(a, vec![]);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        render(a, vec![]);
    };
    a.navigate(Page::Documents(Kind::Journal));
    wait(&mut a, &|a| a.documents.iter().any(|s| s.id == doc.id));
    let click = |a: &mut Atlas, label: &str| {
        render(a, vec![]);
        let frame = render(a, vec![]);
        let pos = rendered_text_center(&frame, label);
        render(a, click_at(pos));
    };
    a.desk.multi = true;
    a.desk
        .chosen
        .push((doc.id.clone(), Kind::Journal, doc.title.clone()));
    let frame = render(&mut a, vec![]);
    assert!(delete_icons(&frame, &ctx).is_empty());
    assert!(rendered_text_center(&frame, "선택 삭제").y > 0.);
    a.desk.multi = false;
    a.desk.chosen.clear();
    let frame = render(&mut a, vec![]);
    let [delete] = delete_icons(&frame, &ctx)[..] else {
        panic!("the journal row must expose one delete button");
    };
    render(&mut a, click_at(delete));
    assert!(a.removal.is_some());
    click(&mut a, "취소");
    assert!(a.removal.is_none());
    let check = Database::open(dir.path()).unwrap();
    assert!(!check.document(&doc.id).unwrap().deleted);
    click(&mut a, &doc.title);
    wait(&mut a, &|a| a.editor.is_some());
    assert!(!a.desk.read);
    assert_eq!(a.editor.as_ref().map(|d| &d.id), Some(&doc.id));
    assert!(rendered_text_center(&render(&mut a, vec![]), "저장").y > 0.);
    a.editor.as_mut().unwrap().body = "마지막으로 편집한 본문".into();
    a.mark_edited();
    let frame = render(&mut a, vec![]);
    render(&mut a, click_at(delete_icons(&frame, &ctx)[0]));
    click(&mut a, "삭제"); // named modal
    wait(&mut a, &|a| a.removal.is_none() && a.editor.is_none());
    let stored = check.document(&doc.id).unwrap();
    assert!(stored.deleted);
    assert_eq!(stored.body, "마지막으로 편집한 본문");
    let frame = render(&mut a, vec![]);
    assert!(!frame.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(t) if t.galley.job.text == "휴지통"
    )));
    assert!(!a.documents.iter().any(|s| s.id == doc.id));
    click(&mut a, "삭제 취소");
    wait(&mut a, &|a| {
        !a.removal_pending && a.documents.iter().any(|s| s.id == doc.id && !s.deleted)
    });
    a.on_exit(None);
    assert!(!check.document(&doc.id).unwrap().deleted);
    assert_eq!(check.document(&doc.id).unwrap().body, stored.body);
    assert!(check.versions(&doc.id).unwrap().len() >= 4);
}

#[test]
fn scenario_middle_row_delete_persists_and_market_clear_can_be_cancelled() {
    use investment_atlas::app::Page;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut a = Atlas::new(&cc, Database::open(dir.path()).unwrap());
    let render =
        |a: &mut Atlas, events| ctx.run(input(1600., 960., 1., events), |ctx| ui::render(a, ctx));
    let click = |a: &mut Atlas, label: &str| {
        render(a, vec![]);
        let frame = render(a, vec![]);
        render(a, click_at(rendered_text_center(&frame, label)));
    };
    a.navigate(Page::Scenarios);
    // The comparison grid measures its columns before exposing their final positions.
    render(&mut a, vec![]);
    let frame = render(&mut a, vec![]);
    let menus: Vec<_> = frame
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t)
                if t.galley.job.text == "⋯"
                    && shape.clip_rect.intersects(t.visual_bounding_rect()) =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .collect();
    assert_eq!(menus.len(), 3);
    render(&mut a, click_at(menus[1]));
    click(&mut a, "삭제");
    assert_eq!(a.removal.as_ref().unwrap().title, "기준");
    click(&mut a, "삭제");
    let rows = serde_json::to_value(&a.scenario_form).unwrap();
    assert_eq!(rows["rows"].as_array().unwrap().len(), 2);
    assert_eq!(rows["rows"][1]["name"], "비관");
    a.navigate(Page::Dashboard);
    a.prefs.layout.market_outlook.rates.score = Some(19);
    a.prefs.layout.market_outlook.rates.note = "기존 금리 평가".into();
    click(&mut a, "나의 시장 평가");
    click(&mut a, "평가 편집");
    let frame = render(&mut a, vec![]);
    render(&mut a, click_at(delete_icons(&frame, &ctx)[0]));
    click(&mut a, "취소");
    assert_eq!(a.prefs.layout.market_outlook.rates.score, Some(19));
    click(&mut a, "평가 편집");
    let frame = render(&mut a, vec![]);
    render(&mut a, click_at(delete_icons(&frame, &ctx)[0]));
    click(&mut a, "저장");
    a.on_exit(None);
    let mut again = Atlas::new(&cc, Database::open(dir.path()).unwrap());
    assert_eq!(again.prefs.layout.market_outlook.rates.score, None);
    assert!(again.prefs.layout.market_outlook.rates.note.is_empty());
    assert_eq!(serde_json::to_value(&again.scenario_form).unwrap(), rows);
    again.on_exit(None);
}

#[test]
fn blank_journals_do_not_become_records_after_navigation_or_restart() {
    use investment_atlas::app::Page;
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let db = Database::open(root.path()).unwrap();
    let mut app = Atlas::new(&cc, db);
    let reader = Database::open(root.path()).unwrap();
    let save_key = || egui::Event::Key {
        key: egui::Key::S,
        physical_key: Some(egui::Key::S),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::CTRL,
    };
    let frame = |app: &mut Atlas, events| {
        let mut raw = input(900., 600., 1., events);
        raw.modifiers = egui::Modifiers::CTRL;
        let _ = ctx.run(raw, |ctx| {
            workspace::keyboard(app, ctx);
            ui::render(app, ctx);
        });
    };
    for n in 0..3 {
        workspace::compose(&mut app, Kind::Journal);
        frame(&mut app, vec![]);
        if n == 1 {
            app.editor.as_mut().unwrap().body = " \n ".into();
            app.mark_edited();
        }
        frame(&mut app, vec![save_key()]);
        app.navigate(Page::Intelligence);
        assert!(app.prefs.layout.document_tabs.is_empty());
        assert!(app.prefs.layout.recent.is_empty());
    }
    app.on_exit(None);
    assert!(reader.export().unwrap().documents.is_empty());
    let mut app = Atlas::new(&cc, Database::open(root.path()).unwrap());
    assert!(app.prefs.last_document.is_none());
    assert!(app.prefs.layout.recent.is_empty());
    app.navigate(Page::Documents(Kind::Journal));
    for n in 0..3 {
        app.new_document(Kind::Journal);
        let draft = app.editor.as_mut().unwrap();
        match n {
            0 => draft.title = "제목만 기록".into(),
            1 => draft.body = "본문만 기록".into(),
            _ => draft.mood = "집중함".into(),
        }
        app.mark_edited();
        app.flush("자동 저장");
        frame(&mut app, vec![save_key()]);
        app.navigate(Page::Intelligence);
    }
    app.on_exit(None);
    let stored = reader.export().unwrap().documents;
    assert_eq!(stored.len(), 3);
    assert!(stored.iter().all(|d| d.kind == Kind::Journal && !d.deleted));
    assert_eq!(
        stored.iter().filter(|d| d.title == "제목만 기록").count(),
        1
    );
    assert_eq!(stored.iter().filter(|d| d.body == "본문만 기록").count(), 1);
    assert_eq!(stored.iter().filter(|d| d.mood == "집중함").count(), 1);
}

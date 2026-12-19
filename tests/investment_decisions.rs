use eframe::{egui, App};
use investment_atlas::{
    app::{Atlas, Command, Filter, Page},
    backup,
    database::Database,
    decision_process::{default_questions, Action, Assessment, QuestionSpec, MAX_SCORE},
    domain::{now, Document, Kind, Stock},
};
use std::{
    fs,
    time::{Duration, Instant},
};

fn wait_for_save(app: &mut Atlas) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.pending > 0 {
        app.poll();
        assert!(
            Instant::now() < deadline,
            "the document save did not finish"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.error.is_none(), "{:?}", app.error);
}

#[test]
fn decision_drafts_and_snapshot_survive_further_edits_trash_and_backup() -> anyhow::Result<()> {
    let source = tempfile::tempdir()?;
    let archives = tempfile::tempdir()?;
    let restored = tempfile::tempdir()?;
    let db = Database::open(source.path())?;
    let stock = Stock {
        name: "검증용 소재 기업".into(),
        ticker: "QA09".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;
    let ctx = egui::Context::default();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    app.navigate(Page::Documents(Kind::Decision));
    app.new_document(Kind::Decision);

    let document = app.editor.as_mut().unwrap();
    let document_id = document.id.clone();
    document.title = "소재 기업 비중 판단".into();
    document.stock_ids.push(stock.id.clone());
    let process = document.decision_process.get_or_insert_default();
    process.action = Some(Action::Buy);
    let buy = process.assessment_mut(Action::Buy);
    buy.answer_mut("buy_thesis").note = "증설 계약원문열람 결과를 기록했습니다.".into();
    buy.answer_mut("buy_thesis").score = Some(4);
    buy.answer_mut("buy_driver").note = "회사 답변이 오면 점수를 매깁니다.".into();
    buy.answer_mut("buy_range").score = Some(0);
    let sell = process.assessment_mut(Action::Sell);
    sell.answer_mut("sell_reason").note = "현금흐름 악화 시에만 축소를 검토합니다.".into();
    sell.answer_mut("sell_reason").score = Some(2);
    let first_draft = process.clone();
    app.edited_at = Instant::now() - Duration::from_secs(1);
    let mut frame = eframe::Frame::_new_kittest();
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1366., 900.),
            )),
            ..Default::default()
        },
        |ctx| app.update(ctx, &mut frame),
    );
    assert!(!app.dirty, "the normal editor update scheduled autosave");
    wait_for_save(&mut app);

    let process = app
        .editor
        .as_mut()
        .unwrap()
        .decision_process
        .as_mut()
        .unwrap();
    process.action = Some(Action::Hold);
    let hold = process.assessment_mut(Action::Hold);
    for question in Action::Hold.questions() {
        hold.answer_mut(question.id).score = Some(MAX_SCORE);
    }
    hold.answer_mut("hold_concentration").note = "동일 업종 비중을 확인했습니다.".into();
    hold.conclusion = "검토일까지 현재 비중을 유지합니다.".into();
    hold.recheck_condition = "영업 현금흐름이 두 분기 연속 감소할 때 다시 판단합니다.".into();
    hold.review_date = "2026-12-18".into();
    hold.last_snapshot = now();
    let confirmed = process.clone();
    app.mark_edited();
    app.flush("투자 판단 확정 / Final decision");
    wait_for_save(&mut app);

    let process = app
        .editor
        .as_mut()
        .unwrap()
        .decision_process
        .as_mut()
        .unwrap();
    process.action = Some(Action::Sell);
    process.assessment_mut(Action::Hold).conclusion = "새 공시 이후 재검토합니다.".into();
    let edited = process.clone();
    app.mark_edited();
    app.on_exit(None);

    let mut db = Database::open(source.path())?;
    let attachment_path = source.path().join("공시근거.txt");
    let attachment_text = "2026년 검토의 공시 근거";
    fs::write(&attachment_path, attachment_text)?;
    let attachment = db.attach(&document_id, &attachment_path)?;
    let document = db.document(&document_id)?;
    assert_eq!(document.decision_process.as_ref(), Some(&edited));
    assert_eq!(
        document.stock_ids.as_slice(),
        std::slice::from_ref(&stock.id)
    );
    let history = db.versions(&document_id)?;
    assert_eq!(history.len(), 3);
    assert_eq!(history[0].document.decision_process.as_ref(), Some(&edited));
    assert_eq!(history[1].reason, "투자 판단 확정 / Final decision");
    assert_eq!(
        history[1].document.decision_process.as_ref(),
        Some(&confirmed)
    );
    assert_eq!(
        history[2].document.decision_process.as_ref(),
        Some(&first_draft)
    );
    assert_eq!(history[2].reason, "자동 저장");

    let summary = confirmed.assessment(Action::Hold).summary(Action::Hold);
    assert!(summary.complete());
    assert_eq!((summary.earned, summary.possible), (100, 100));
    let buy = document
        .decision_process
        .as_ref()
        .unwrap()
        .assessment(Action::Buy);
    assert_eq!(buy.answer("buy_range").unwrap().score, Some(0));
    assert_eq!(buy.answer("buy_driver").unwrap().score, None);
    assert!(document.markdown().contains(&edited.hold.recheck_condition));
    assert!(document.markdown().contains("계약원문열람"));
    let search = |db: &Database, trash| {
        db.list(
            Some(Kind::Decision),
            Some(&stock.id),
            "계약원문열람",
            trash,
            0,
        )
    };
    assert_eq!(search(&db, false)?[0].id, document_id);

    db.set_documents_deleted(std::slice::from_ref(&document_id), true)?;
    assert!(search(&db, false)?.is_empty());
    assert_eq!(search(&db, true)?[0].id, document_id);
    db.set_documents_deleted(std::slice::from_ref(&document_id), false)?;
    assert_eq!(search(&db, false)?[0].id, document_id);
    assert_eq!(
        db.document(&document_id)?.decision_process,
        document.decision_process
    );

    let archived = backup::create(&db, archives.path(), 2)?;
    backup::verify(&archived.path)?;
    let mut checked = Database::open(restored.path())?;
    backup::restore(&mut checked, &archived.path, archives.path())?;
    let restored_schema: i64 = checked
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(restored_schema, investment_atlas::database::SCHEMA_VERSION);
    assert_eq!(
        checked.document(&document_id)?.decision_process.as_ref(),
        Some(&edited)
    );
    assert_eq!(search(&checked, false)?[0].id, document_id);
    let version = checked
        .versions(&document_id)?
        .into_iter()
        .find(|version| version.reason == "투자 판단 확정 / Final decision")
        .expect("the confirmed snapshot survives backup and restore");
    assert_eq!(version.document.decision_process.as_ref(), Some(&confirmed));
    assert_eq!(checked.attachments(&document_id)?[0].id, attachment.id);
    assert_eq!(
        fs::read_to_string(
            checked
                .root
                .join("attachments")
                .join(attachment.stored_name)
        )?,
        attachment_text
    );
    checked.integrity()?;
    Ok(())
}

#[test]
fn pre_questionnaire_decision_keeps_legacy_fields_and_history() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let mut db = Database::open(root.path())?;
    let mut legacy = Document::new(Kind::Decision);
    legacy.decision_process = None;
    legacy.title = "기존 의사결정 기록".into();
    legacy.body = "종목 비중을 확인하고 다시 논의하기로 했습니다.".into();
    legacy.facts = "공시 날짜를 수기로 남긴 이전 기록".into();
    legacy.thesis_at_review = "기존 산업 성장 가설".into();
    legacy.decision_at_review = "계획한 일부 비중만 매도".into();
    legacy.status = "일부 매도".into();
    db.save_document(&legacy, "이전 의사결정")?;
    let field: Option<String> = db.conn.query_row(
        "SELECT json_type(json, '$.decision_process') FROM documents WHERE id=?1",
        [&legacy.id],
        |row| row.get(0),
    )?;
    assert!(
        field.is_none(),
        "the saved pre-questionnaire record has no new JSON key"
    );
    drop(db);

    let mut reopened = Database::open(root.path())?;
    assert_eq!(reopened.document(&legacy.id)?, legacy);
    let mut next = legacy.clone();
    let process = next.decision_process.get_or_insert_default();
    process.action = Some(Action::Sell);
    process
        .assessment_mut(Action::Sell)
        .answer_mut("sell_reason")
        .score = Some(3);
    reopened.save_document(&next, "질문지에 답변 추가")?;
    let history = reopened.versions(&legacy.id)?;
    assert_eq!(history[1].document, legacy);
    assert_eq!(history[0].document, next);
    next.decision_process = None;
    assert_eq!(next, legacy);
    Ok(())
}

#[test]
fn template_updates_only_change_new_decisions_and_restore_through_workspace_backup(
) -> anyhow::Result<()> {
    let source = tempfile::tempdir()?;
    let backups = tempfile::tempdir()?;
    let destination = tempfile::tempdir()?;
    let mut db = Database::open(source.path())?;
    let mut old_document = Document::new(Kind::Decision);
    old_document.title = "0.9의 기본 매수 검토".into();
    let mut old_json = serde_json::to_value(&old_document)?;
    old_json["decision_process"] = serde_json::json!({
        "action": "buy",
        "buy": {
            "answers": {
                "buy_thesis": { "score": 3, "note": "기존 저장된 근거" }
            }
        }
    });
    let old_document: Document = serde_json::from_value(old_json)?;
    db.save_document(&old_document, "0.9 질문지 기록")?;

    let base = QuestionSpec::new("가격", "시나리오 여유", "세 가지 가치 범위를 적으세요.", 30);
    let original_buy = [
        base.clone(),
        QuestionSpec::new("위험", "업종 쏠림", "같은 산업 노출을 비교하세요.", 70),
    ];
    let original_sell = QuestionSpec::new("매도", "청산 근거", "축소 이유를 적으세요.", 45);
    let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    let mut app = Atlas::new(&cc, db);
    let templates = &mut app.prefs.layout.decision_templates;
    templates.set_questions(Action::Buy, original_buy.to_vec())?;
    templates.set_questions(Action::Sell, vec![original_sell.clone()])?;
    app.persist();
    app.on_exit(None);

    let mut app = Atlas::new(&cc, Database::open(source.path())?);
    assert_eq!(
        app.prefs.layout.decision_templates.questions(Action::Buy),
        original_buy.as_slice()
    );
    app.navigate(Page::Documents(Kind::Decision));
    app.new_document(Kind::Decision);
    let doc = app.editor.as_mut().unwrap();
    doc.title = "수정 전 질문지 기록".into();
    let earlier_id = doc.id.clone();
    let process = doc.decision_process.as_mut().unwrap();
    process.action = Some(Action::Buy);
    let buy = process.assessment_mut(Action::Buy);
    assert_eq!(buy.questions(Action::Buy), original_buy.as_slice());
    buy.answer_mut(&base.id).score = Some(4);
    buy.answer_mut(&base.id).note = "초기 가정의 가격 여유를 확인했습니다.".into();
    buy.answer_mut(&original_buy[1].id).score = Some(0);
    buy.last_snapshot = now();
    app.flush("질문지 스냅샷 저장");
    wait_for_save(&mut app);
    app.editor.as_mut().unwrap().archived = true;
    app.mark_edited();
    app.flush("기록 보관");
    wait_for_save(&mut app);

    let revised_buy = [
        QuestionSpec::new("대안", "현금 대안", "현금 유지와 비교하세요.", 15),
        QuestionSpec {
            title: "시나리오 가격 범위".into(),
            prompt: "가격 범위와 보수 시나리오를 적으세요.".into(),
            weight: 60,
            ..base.clone()
        },
    ];
    let templates = &mut app.prefs.layout.decision_templates;
    templates.set_questions(Action::Buy, revised_buy.to_vec())?;
    templates.reset(Action::Sell);
    app.persist();
    app.new_document(Kind::Decision);
    let doc = app.editor.as_mut().unwrap();
    doc.title = "수정 후 질문지 기록".into();
    let later_id = doc.id.clone();
    let process = doc.decision_process.as_mut().unwrap();
    process.action = Some(Action::Buy);
    let buy = process.assessment_mut(Action::Buy);
    assert_eq!(buy.questions(Action::Buy), revised_buy.as_slice());
    buy.answer_mut(&base.id).score = Some(4);
    app.on_exit(None);

    let db = Database::open(source.path())?;
    let backup = backup::create(&db, backups.path(), 2)?;
    backup::verify(&backup.path)?;
    drop(db);

    let mut app = Atlas::new(&cc, Database::open(destination.path())?);
    assert_eq!(
        app.prefs.layout.decision_templates.questions(Action::Buy),
        default_questions(Action::Buy)
    );
    app.restoring = true;
    app.send(Command::Restore(backup.path));
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.restoring {
        app.poll();
        assert!(
            Instant::now() < deadline,
            "workspace restore did not finish"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(
        app.prefs.layout.decision_templates.questions(Action::Buy),
        revised_buy.as_slice()
    );
    assert_eq!(
        app.prefs.layout.decision_templates.questions(Action::Sell),
        default_questions(Action::Sell)
    );
    app.on_exit(None);

    fn assessment(doc: &Document, action: Action) -> &Assessment {
        doc.decision_process.as_ref().unwrap().assessment(action)
    }

    let restored = Database::open(destination.path())?;
    let earlier = restored.document(&earlier_id)?;
    assert!(earlier.archived);
    assert_eq!(
        assessment(&earlier, Action::Sell).questions(Action::Sell),
        std::slice::from_ref(&original_sell)
    );
    let archived_list = restored.list_view(
        &Filter {
            kind: Some(Kind::Decision),
            ..Default::default()
        },
        Some(true),
    )?;
    let archived_score = archived_list
        .into_iter()
        .find(|doc| doc.id == earlier_id)
        .and_then(|doc| doc.decision)
        .expect("the archive shows the score for the saved template");
    assert_eq!((archived_score.earned, archived_score.possible), (24, 100));
    let history = restored.versions(&earlier_id)?;
    assert_eq!(history.len(), 2);
    assert!(!history[1].document.archived);
    for doc in std::iter::once(&earlier).chain(history.iter().map(|version| &version.document)) {
        let buy = assessment(doc, Action::Buy);
        let summary = buy.summary(Action::Buy);
        assert_eq!(buy.questions(Action::Buy), original_buy.as_slice());
        assert_eq!((summary.earned, summary.possible), (24, 100));
        assert!(summary.complete());
        assert_eq!(
            buy.answer(&base.id).unwrap().note,
            "초기 가정의 가격 여유를 확인했습니다."
        );
    }
    let later = restored.document(&later_id)?;
    let new_buy = assessment(&later, Action::Buy);
    let score = new_buy.summary(Action::Buy);
    assert_eq!(new_buy.questions(Action::Buy), revised_buy.as_slice());
    assert_eq!((score.earned, score.possible, score.answered), (48, 75, 1));
    let legacy = restored.document(&old_document.id)?;
    let old_buy = assessment(&legacy, Action::Buy);
    assert_eq!(
        old_buy.questions(Action::Buy),
        default_questions(Action::Buy)
    );
    let old_score = old_buy.summary(Action::Buy);
    assert_eq!((old_score.earned, old_score.possible), (6, 100));
    assert_eq!(
        old_buy.answer("buy_thesis").unwrap().note,
        "기존 저장된 근거"
    );
    restored.integrity()?;
    Ok(())
}

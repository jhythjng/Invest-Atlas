use crate::{
    app::Preferences,
    database::Database,
    domain::{Document, Kind, Stock},
    intelligence::store::{self, Input},
    library::store as library,
    telegram,
};
use anyhow::Result;

pub(super) struct Fixtures {
    pub stock: String,
    pub journal: String,
    pub thesis: String,
    pub event: String,
    pub decision: String,
    pub decision_sample: String,
    pub pdf: String,
    pub telegram: String,
    pub daily: String,
}

const MANUFACTURING_REPORT: &str = include_str!("../../tests/fixtures/premium-reader.md");

pub(super) const READER_TAG: &str = "합성메타전용분류";

pub(super) fn seed(db: &mut Database) -> Result<Fixtures> {
    let stock = Stock {
        name: "가온소재".into(),
        ticker: "QA01".into(),
        industry: "첨단 소재".into(),
        holding: true,
        exchange: "AUDIT".into(),
        currency: "KRW".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;
    let mut sample = crate::decision_engine::DecisionCase::new(stock.id.clone());
    sample.title = "공급망 투자 검토".into();
    sample.stage = crate::decision_engine::Stage::Thesis;
    sample
        .stage_mut(crate::decision_engine::Stage::Macro)
        .status = crate::decision_engine::StageStatus::Done;
    sample
        .stage_mut(crate::decision_engine::Stage::Company)
        .status = crate::decision_engine::StageStatus::Active;
    sample
        .stage_mut(crate::decision_engine::Stage::Thesis)
        .status = crate::decision_engine::StageStatus::Research;
    sample
        .stage_mut(crate::decision_engine::Stage::Portfolio)
        .status = crate::decision_engine::StageStatus::Blocked;
    sample.status = crate::decision_engine::ReviewStatus::Research;
    sample.holding = Some(true);
    for (id, value) in [
        ("emo_rush", 1),
        ("emo_anchor", -1),
        ("emo_confirm", 0),
        ("emo_crowd", -1),
        ("macro_rates", 1),
        ("macro_cycle", 0),
        ("macro_fx", 1),
        ("liq_market", 0),
        ("liq_flow", -1),
        ("policy_regulation", 1),
        ("policy_geo", -1),
        ("ind_demand", 2),
        ("ind_supply", 1),
        ("ind_cycle", 1),
        ("co_earnings", 1),
        ("co_cash", 1),
        ("co_moat", 2),
        ("co_thesis", 1),
        ("val_level", -1),
        ("val_expect", 0),
        ("risk_downside", 1),
        ("risk_portfolio", -1),
    ] {
        sample.compass.set(id, Some(value));
    }
    sample.compass.notes.insert(
        "ind_demand".into(),
        "합성 자료: 신규 주문이 두 분기 연속 증가".into(),
    );
    crate::decision_engine::save(db, &mut sample)?;
    crate::decision_engine::save_policy(
        db,
        crate::decision_engine::Policy {
            name: "합성 투자 원칙".into(),
            max_position: Some(20.),
            ..Default::default()
        },
    )?;
    db.save_stock(&Stock {
        name: "해솔인프라".into(),
        ticker: "QA02".into(),
        industry: "전력 인프라".into(),
        exchange: "AUDIT".into(),
        ..Default::default()
    })?;
    let industries = [
        "전력 인프라",
        "첨단 소재",
        "산업 자동화",
        "헬스케어",
        "소프트웨어",
    ];
    for index in 3..=42 {
        let industry = industries[index % industries.len()];
        db.save_stock(&Stock {
            name: format!("{industry} 검토 기업 {index:02}"),
            ticker: format!("QA{index:02}"),
            industry: industry.into(),
            exchange: "AUDIT".into(),
            currency: "KRW".into(),
            holding: index <= 11,
            ..Stock::default()
        })?;
    }
    let mut journal = String::new();
    let mut thesis = String::new();
    let mut event = String::new();
    let mut decision = String::new();
    for (kind, title) in [
        (Kind::Journal, "검토용 투자 일기"),
        (Kind::Review, "검토용 보유 비중"),
        (Kind::Decision, "검토용 투자 판단"),
        (Kind::Macro, "설비 투자와 금리 점검"),
        (Kind::Industry, "첨단 소재 수요 점검"),
        (Kind::Event, "검토용 분기 보고서"),
        (Kind::Note, "공급망을 검토한 연구 노트"),
        (Kind::Thesis, "검토용 재고 정상화 가설"),
    ] {
        let mut doc = Document::new(kind);
        doc.title = title.into();
        doc.body = format!("## 검토 목적\n{title}의 근거를 기록합니다. 모든 수량과 금액은 합성 데이터입니다.\n\n## 다음 작업\n- [ ] 신규 주문을 다음 분기에 확인합니다.");
        doc.tags = "검토용, 분기".into();
        doc.stock_ids = vec![stock.id.clone()];
        if kind == Kind::Review {
            doc.portfolio_weight_pct = Some(18.4);
            doc.price = Some(12_400.);
        }
        if kind == Kind::Journal {
            journal.clone_from(&doc.id);
        }
        if kind == Kind::Thesis {
            thesis.clone_from(&doc.id);
        }
        if kind == Kind::Decision {
            decision.clone_from(&doc.id);
        } else if kind == Kind::Event {
            event.clone_from(&doc.id);
        }
        db.save_document(&doc, "합성 UI 검토 자료")?;
    }
    let file = db.root.join("audit-synthetic-report.pdf");
    std::fs::write(
        &file,
        include_bytes!("../../tests/fixtures/research-sample.pdf"),
    )?;
    let library::Imported::Created(pdf) =
        library::import(db, library::Prepared::open(&file)?, None, false)?
    else {
        anyhow::bail!("Synthetic PDF import returned no report");
    };
    let mut report = library::load(&db.conn, &pdf)?;
    report
        .meta
        .insert("title".into(), serde_json::json!("검토용 공급망 리포트"));
    report
        .meta
        .insert("analysts".into(), serde_json::json!("합성 리서치 팀"));
    report
        .meta
        .insert("published_date".into(), serde_json::json!("2026-11-30"));
    report.stocks = vec![stock.id.clone()];
    report.analysis = MANUFACTURING_REPORT.to_owned();
    for index in 1..=18 {
        report.analysis.push_str(&format!("\n## 분기별 추가 근거 {index}\n재고, 신규 주문, 생산 비용과 자본 배분을 추가로 검토합니다.\n"));
    }
    for index in 1..=105usize {
        let mut entry = library::Report::new();
        let industry = industries[index % industries.len()];
        let title = if index % 4 == 0 {
            format!("{industry} 수급과 자본 배분 시나리오를 비교하고 중장기 수익성 개선의 검증 조건을 정리한 합성 리서치 {index:03}")
        } else {
            format!("{industry} 점검 {index:03}")
        };
        for (label, value) in [
            ("title", title),
            ("analysts", format!("합성 리서치 팀 {}", 1 + index % 7)),
            ("industry", industry.to_owned()),
            ("published_date", format!("2026-11-{:02}", 1 + index % 28)),
            (
                "status",
                if index % 3 == 0 {
                    "AI 분석 대기"
                } else {
                    "분석 완료"
                }
                .into(),
            ),
        ] {
            entry.meta.insert(label.into(), serde_json::json!(value));
        }
        if index % 3 != 0 {
            entry.analysis =
                format!("## 확인할 신호\n{industry} 신규 주문과 재고 회전률을 비교합니다.");
        }
        if index % 6 == 0 {
            entry.stocks.push(stock.id.clone());
        }
        library::save(db, &entry, "합성 리서치 목록")?;
    }
    let mut revision = library::Report::new();
    revision
        .meta
        .insert("title".into(), serde_json::json!("합성 버전 검증 보고서"));
    revision.analysis = "# 합성 버전 검증 보고서

기존 분석의 원문을 유지하는 테스트입니다."
        .into();
    library::save(db, &revision, "버전 변경 전 합성 문서")?;
    library::save(db, &report, "합성 UI 검토 자료")?;
    for index in 1..=8 {
        for kind in [Kind::Thesis, Kind::Decision, Kind::Review] {
            let mut record = Document::new(kind);
            record.title = format!("{} 합성 분기 점검 {index}", kind.label(false));
            record.stock_ids.push(stock.id.clone());
            record.date = format!("2026-11-{index:02}");
            record.body = "## 가설 검증\n신규 주문과 출하량 차이를 점검합니다.".into();
            if kind == Kind::Review {
                let step = f64::from(index);
                record.price = Some(11_200. + 260. * step - 45. * step * step);
                record.expected_profit = Some(780. + 12. * step);
                record.expected_return_pct = Some(18. - 1.4 * step);
            }
            db.save_document(&record, "합성 기록 이전 분기")?;
        }
    }
    let valuation = serde_json::json!({
        "profit": 840., "unit": 1, "multiple": 14., "shares": 56_000_000.,
        "current": 17500., "years": 2., "dividend": 500., "dilution": 1.2
    });
    let scenarios = serde_json::json!({
        "current": 17500., "years": 2., "rows": [
            {"name": "낙관", "probability": 25., "target": 24900., "dividend": 520.},
            {"name": "기준", "probability": 55., "target": 20900., "dividend": 480.},
            {"name": "비관", "probability": 20., "target": 14400., "dividend": 320.}
        ]
    });
    db.set_setting("valuation", &valuation.to_string())?;
    db.set_setting("scenario_form", &scenarios.to_string())?;
    let mut entry = telegram::store::Entry::new(
        MANUFACTURING_REPORT.replace("검토용 공급망 리포트", "검토용 시장 요약"),
    );
    entry.channel = "합성 리서치 팀".into();
    let telegram::Reply::Saved(entry) = telegram::work(&db.conn, telegram::Job::Save(entry))?
    else {
        anyhow::bail!("Synthetic report was not saved");
    };
    let daily = store::stage_daily(
        db,
        vec![Input {
            name: "합성 UI 검토 자료".into(),
            text: format!(
                "---\nindustries: [{READER_TAG}]\nkeywords: [{READER_TAG}]\n---\n{}",
                MANUFACTURING_REPORT.replace("검토용 공급망 리포트", "검토용 일간 리서치"),
            ),
            json_only: false,
        }],
    )?;
    store::save_reading(db, &daily)?;
    // 리서치 허브: 합성 X 게시물 한 건을 종목에 직접 연결한다.
    let posts = store::stage_daily(
        db,
        vec![Input {
            name: "합성 X 게시물".into(),
            text: "합성 공급망 점검 메모\nhttps://x.com/atlas_sample/status/1741610183685046272"
                .into(),
            json_only: false,
        }],
    )?;
    store::save_reading(db, &posts)?;
    let post: String = db.conn.query_row(
        "SELECT id FROM intel_report WHERE external_id='x:1741610183685046272'",
        [],
        |r| r.get(0),
    )?;
    crate::hub::items::link(
        &db.conn,
        crate::hub::items::ItemKind::Intel,
        &post,
        &crate::hub::items::Target::Stock(stock.id.clone()),
    )?;
    // 리서치 허브 도구: 표가 있고 다른 종목 이름이 나오는 메모 한 건.
    let mut table_note = Document::new(Kind::Note);
    table_note.title = "합성 지표 표".into();
    table_note.body = "산업 자동화 검토 기업 12의 납품 단가를 함께 본다.\n\n| 날짜 | 단가 |\n| --- | --- |\n| 2026-10-31 | 1,250 |\n| 2026-11-30 | 1,310 |\n| 미정 | 확인 중 |\n".into();
    table_note.stock_ids = vec![stock.id.clone()];
    db.save_document(&table_note, "합성 UI 검토 자료")?;
    let mut prefs = Preferences::default();
    prefs.library.mode = 1;
    prefs.pinned.push(stock.id.clone());
    prefs
        .layout
        .company_valuations
        .insert(stock.id.clone(), serde_json::from_value(valuation)?);
    prefs
        .layout
        .company_scenarios
        .insert(stock.id.clone(), serde_json::from_value(scenarios)?);
    // The audit applies its own preset at runtime, in a fresh data directory.
    db.set_setting("preferences", &serde_json::to_string(&prefs)?)?;
    Ok(Fixtures {
        stock: stock.id,
        journal,
        thesis,
        event,
        decision,
        decision_sample: sample.id,
        pdf,
        telegram: entry.id,
        daily: daily[0].clone(),
    })
}

//! Capture the native renderer using a disposable research library.
use eframe::{egui, App};
use investment_atlas::{
    app::{Atlas, Command, Page},
    database::Database,
    domain::{Document, Kind, Stock},
    workspace,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
const MARKET_START: usize = 50;
const DECISION_START: usize = 55;
const NAMES: &[&str] = &[
    "home",
    "company",
    "journal-list",
    "writing",
    "quick-review",
    "deep-review",
    "compare",
    "theses",
    "valuation",
    "palette",
    "settings",
    "backup",
    "light-home",
    "financial-table",
    "decision",
    "focus",
    "inbox",
    "inline-attachment",
    "analysis-editor",
    "capture-thesis",
    "trend-comparison",
    "slash-menu",
    "settings-editor",
    "settings-data",
    "midnight-home",
    "portfolio",
    "compact-nav",
    "market-outlook",
    "market-outlook-edit",
    "stock-registration",
    "delete-confirmation",
    "recovery-list",
    "daily-prices",
    "company-price",
    "holding-prices",
    "library-overview",
    "library-analysis",
    "library-pdf",
    "library-review",
    "library-company",
    "research-collection",
    "block-editor",
    "research-board",
    "research-library-list",
    "research-library-industries",
    "research-library-macro",
    "research-library-connections",
    "research-library-company",
    "research-library-company-overview",
    "research-library-light",
    "market-workspace",
    "market-watchlist",
    "market-company",
    "market-portfolio",
    "market-watchlist-light",
    "decision-list",
    "decision-buy",
    "decision-sell",
    "decision-hold",
    "decision-read",
    "pdf-reading",
    "pdf-library-list",
    "pdf-analysis",
    "pdf-embedded",
];
struct Gallery {
    atlas: Atlas,
    library_id: String,
    out: PathBuf,
    stock: String,
    journal: String,
    review: String,
    decision: String,
    decisions: [String; 3],
    image_note: String,
    end: usize,
    versions: [i64; 2],
    stage: usize,
    since: Instant,
    requested: bool,
    started: bool,
    slash_entered: bool,
    capture_delay: Duration,
    outlook_editor_opened: bool,
}
impl Gallery {
    fn advance(&mut self) {
        let a = &mut self.atlas;
        match self.stage {
            1 => workspace::open_stock(a, &self.stock),
            2 => a.navigate(Page::Documents(Kind::Journal)),
            3 => workspace::open_doc(a, self.journal.clone(), Kind::Journal),
            4 => workspace::open_doc(a, self.review.clone(), Kind::Review),
            5 => a.desk.review_mode = 2,
            6 => {
                a.navigate(Page::Compare);
                a.desk.differences = true;
                a.switch_comparison_company(self.stock.clone());
                for (side, id) in self.versions.into_iter().enumerate() {
                    a.picker.selected[side] = Some(id);
                    a.send(Command::ReviewSnapshot(side, self.stock.clone(), id));
                }
            }
            7 => a.navigate(Page::Documents(Kind::Thesis)),
            8 => a.navigate(Page::Valuation),
            9 => {
                a.navigate(Page::Dashboard);
                workspace::open_palette(a);
            }
            10 => {
                a.palette = false;
                a.navigate(Page::Settings);
            }
            11 => a.desk.settings_tab = 1,
            12 => {
                a.prefs.layout.theme = investment_atlas::theme::Theme::Paper;
                a.prefs.dark = false;
                a.navigate(Page::Dashboard);
            }
            13 => {
                a.prefs.layout.theme = investment_atlas::theme::Theme::Studio;
                a.prefs.dark = false;
                workspace::open_stock(a, &self.stock);
                a.desk.tab = 3;
                a.desk.show_finance_table = true;
            }
            14 => workspace::open_doc(a, self.decision.clone(), Kind::Decision),
            15 => {
                workspace::open_doc(a, self.journal.clone(), Kind::Journal);
                a.focus = true;
            }
            16 => {
                a.navigate(Page::Documents(Kind::Note));
                a.desk.quick = true;
            }
            17 => {
                a.desk.quick = false;
                workspace::open_doc(a, self.image_note.clone(), Kind::Note);
                a.desk.read = true;
            }
            18 => {
                workspace::open_doc(a, self.review.clone(), Kind::Review);
                a.desk.block_edit = true;
            }
            19 => {
                a.desk.block_edit = false;
                workspace::open_doc(a, self.image_note.clone(), Kind::Note);
            }
            20 => {
                workspace::open_stock(a, &self.stock);
                a.desk.tab = 3;
                a.desk.show_finance_table = false;
                a.desk.compare_finance_trends = true;
            }
            21 => {
                a.desk.block_edit = false;
                workspace::compose(a, Kind::Journal);
                let document = a.editor.as_mut().unwrap();
                document.title = "다음 검토를 준비하며".into();
                document.body = "자료에서 확인한 사실과 다음 검토 항목을 나눠 쓴다.\n\n".into();
            }
            22 | 23 => {
                a.navigate(Page::Settings);
                a.desk.settings_tab = if self.stage == 22 { 4 } else { 7 };
            }
            24 => {
                a.navigate(Page::Dashboard);
                a.prefs.layout.theme = investment_atlas::theme::Theme::Midnight;
                a.prefs.dark = true;
            }
            25 => {
                a.prefs.layout.theme = investment_atlas::theme::Theme::Studio;
                a.prefs.dark = false;
                a.navigate(Page::Stocks(true));
            }
            26 => {
                a.navigate(Page::Dashboard);
                a.prefs.sidebar = false;
            }
            27 | 28 => {
                a.prefs.sidebar = true;
                a.navigate(Page::Dashboard);
                a.prefs.layout.market_outlook = example_outlook();
            }
            29 => {
                a.navigate(Page::Stocks(false));
                a.stock_editor = Some(Stock::default());
            }
            30 => {
                a.navigate(Page::Documents(Kind::Journal));
                investment_atlas::deletion::doc(a, &self.journal, "가격보다 먼저 살펴볼 것", false);
            }
            31 => a.navigate(Page::Documents(Kind::Journal)),
            32..=34 => {
                a.navigate(Page::Stocks(self.stage == 34));
                if self.stage == 33 {
                    if let Some(id) = a
                        .stocks
                        .iter()
                        .find(|s| s.ticker == "005930")
                        .map(|s| s.id.clone())
                    {
                        workspace::open_stock(a, &id);
                    }
                }
            }
            35..=39 => {
                a.prefs.layout.theme = investment_atlas::theme::Theme::Midnight;
                a.prefs.dark = true;
                if self.stage == 39 {
                    workspace::open_stock(a, &self.stock);
                    a.desk.tab = 7;
                } else {
                    a.navigate(Page::Library);
                    investment_atlas::library::view::open(a, self.library_id.clone(), None);
                    a.library.tab = match self.stage {
                        36 => 1,
                        37 => 4,
                        _ => 0,
                    };
                }
            }
            40 => {
                let id = "gallery-collection".to_owned();
                a.prefs.layout.folders.push(workspace::Folder {
                    id: id.clone(),
                    name: "반도체 수급 추적".into(),
                    purpose: "분기마다 재고, 출하, 고객 수주를 교차 확인하고 추정 변경의 근거를 남깁니다.".into(),
                    pinned: true,
                    stocks: vec![self.stock.clone()],
                    reports: vec![self.library_id.clone()],
                    docs: vec![
                        (self.review.clone(),Kind::Review,"최근 연구 리뷰".into()),
                        (self.journal.clone(),Kind::Journal,"투자 일기".into()),
                        (self.decision.clone(),Kind::Decision,"보류 판단".into()),
                    ],
                });
                investment_atlas::collections::open(a, &id);
            }
            41 => {
                workspace::open_doc(a, self.review.clone(), Kind::Review);
                a.desk.block_edit = true;
            }
            42 => {
                a.navigate(Page::Library);
                a.prefs.library.selected.clear();
                a.prefs.library.mode = 4;
                a.library = Default::default();
            }
            43..=49 => {
                use investment_atlas::library::view::{open, open_scope, Scope};
                let dark = self.stage != 49;
                a.prefs.layout.theme = if dark {
                    investment_atlas::theme::Theme::ProfessionalDark
                } else {
                    investment_atlas::theme::Theme::ProfessionalLight
                };
                a.prefs.dark = dark;
                a.prefs.sidebar = true;
                a.prefs.library.mode = 1;
                match self.stage {
                    43 => open_scope(a, Scope::Library),
                    44 => open_scope(a, Scope::Industries),
                    45 => open_scope(a, Scope::MacroTopic("설비 투자".into())),
                    46 => {
                        open_scope(a, Scope::Library);
                        open(a, self.library_id.clone(), None);
                        a.library.tab = 7;
                    }
                    47 => {
                        workspace::open_stock(a, &self.stock);
                        a.desk.tab = 7;
                    }
                    48 => workspace::open_stock(a, &self.stock),
                    49 => open_scope(a, Scope::Industry("첨단 소재".into())),
                    _ => unreachable!(),
                }
            }
            MARKET_START..=54 => {
                use investment_atlas::theme::Theme;
                a.prefs.dark = self.stage != 54;
                a.prefs.layout.theme = if a.prefs.dark {
                    Theme::ProfessionalDark
                } else {
                    Theme::ProfessionalLight
                };
                a.prefs.sidebar = true;
                if let Some(id) = a
                    .stocks
                    .iter()
                    .find(|stock| stock.ticker == "005930")
                    .map(|stock| stock.id.clone())
                {
                    if !a.prefs.pinned.contains(&id) {
                        a.prefs.pinned.push(id.clone());
                    }
                    if self.stage == 52 {
                        workspace::open_stock(a, &id);
                        return;
                    }
                }
                match self.stage {
                    MARKET_START => {
                        a.navigate(Page::Dashboard);
                        a.prefs.layout.market_outlook = example_outlook();
                        a.prefs.layout.home_order = vec![1, 0, 2, 3];
                    }
                    53 => a.navigate(Page::Stocks(true)),
                    _ => a.navigate(Page::Stocks(false)),
                }
            }
            DECISION_START..=59 => {
                a.prefs.layout.theme = investment_atlas::theme::Theme::ProfessionalDark;
                a.prefs.dark = true;
                a.prefs.sidebar = true;
                a.desk.block_edit = false;
                if self.stage == DECISION_START {
                    a.navigate(Page::Documents(Kind::Decision));
                } else {
                    let index = (self.stage - DECISION_START - 1).min(2);
                    workspace::open_doc(a, self.decisions[index].clone(), Kind::Decision);
                    a.desk.read = self.stage == DECISION_START + 4;
                }
            }
            60..=63 => {
                a.navigate(Page::Library);
                if self.stage == 60 {
                    investment_atlas::library::view::open_pdf(a, self.library_id.clone());
                } else if self.stage >= 62 {
                    investment_atlas::library::view::open(a, self.library_id.clone(), None);
                }
            }
            _ => {}
        }
    }
}
impl App for Gallery {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.stage >= self.end {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if !self.started {
            self.atlas.update(ctx, frame);
            if !self.atlas.stocks.is_empty() {
                self.advance();
                self.started = true;
                self.since = Instant::now();
            }
            ctx.request_repaint_after(Duration::from_millis(60));
            return;
        }
        if self.stage == 38 && !self.slash_entered && self.atlas.library.report.is_some() {
            use investment_atlas::library::{
                analysis::{editable, extract},
                view::Review,
            };
            let text="# 메모리 수요와 공급 전망\n| 증권사 | 서린리서치 |\n| 발행일 | 2026-11-26 |\n| 산업 | 반도체 |\n| 투자 의견 | 관찰 |\n## 위험 요소\n증설 시점과 신규 주문을 점검한다.";
            self.atlas.library.review = Some(Review {
                text: text.into(),
                mode: 0,
                fields: extract(text)
                    .unwrap()
                    .into_iter()
                    .map(|(k, v)| (k, editable(&v), true))
                    .collect(),
                extracted: true,
                error: String::new(),
            });
            self.slash_entered = true;
        }
        if matches!(self.stage, 12 | 13 | 24 | 25 | 35..=49 | DECISION_START..=59) {
            workspace::apply_layout(&self.atlas, ctx);
        }
        if self.stage == 28 && !self.outlook_editor_opened {
            investment_atlas::market_outlook::open_editor(&self.atlas, ctx);
            self.outlook_editor_opened = true;
        }
        if self.stage == 21 && !self.slash_entered {
            let document = self.atlas.editor.as_ref().unwrap();
            let field = egui::Id::new(("writing-body", &document.id));
            if !ctx.input(|input| input.focused) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else if ctx.memory(|memory| memory.has_focus(field)) {
                ctx.input_mut(|input| input.events.push(egui::Event::Text("/".into())));
                self.slash_entered = true;
            }
        }
        self.atlas.update(ctx, frame);
        let capture = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = capture {
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            image::save_buffer(
                self.out.join(format!("{}.png", NAMES[self.stage])),
                &bytes,
                img.width() as u32,
                img.height() as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            self.stage += 1;
            if self.stage < self.end {
                self.advance();
            }
            self.since = Instant::now();
            self.requested = false;
        } else if !self.requested
            && self.since.elapsed() > self.capture_delay
            && !self.atlas.stocks.is_empty()
            && (self.stage != 21 || ctx.memory(|memory| memory.any_popup_open()))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            self.requested = true;
        }
        ctx.request_repaint_after(Duration::from_millis(60));
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.atlas.on_exit(gl);
    }
}
fn example_outlook() -> investment_atlas::market_outlook::MarketOutlook {
    use investment_atlas::market_outlook::{MarketAssessment, MarketOutlook};
    MarketOutlook {
        rates: MarketAssessment {
            score: Some(18),
            note: "차입 비용과 만기 분포를 한 번 더 확인한다.".into(),
        },
        liquidity: MarketAssessment {
            score: Some(66),
            note: "회사채 발행과 투자 자금 흐름을 함께 본다.".into(),
        },
        politics: MarketAssessment {
            score: Some(46),
            note: "정책 발표 후 적용 범위와 시점을 점검한다.".into(),
        },
        industry: MarketAssessment {
            score: Some(83),
            note: "다음 실적에서 수주와 재고 변화를 비교한다.".into(),
        },
        updated_on: Some(chrono::Local::now().date_naive()),
    }
}

fn seed_market(db: &mut Database, cached: Option<&Path>) -> anyhow::Result<()> {
    use investment_atlas::library::store::{self, Report, TopicKind};
    let positions = [
        ("삼성전자", "005930", "반도체", false, None),
        ("SK하이닉스", "000660", "반도체", false, None),
        ("카카오", "035720", "인터넷", false, None),
        ("KT&G", "033780", "필수 소비재", false, None),
        ("우리금융지주", "316140", "금융", false, None),
        ("NAVER", "035420", "인터넷", false, None),
        ("현대차", "005380", "자동차", true, Some(24.5)),
        ("기아", "000270", "자동차", true, Some(12.0)),
        ("KB금융", "105560", "금융", true, Some(15.2)),
        ("CJ제일제당", "097950", "필수 소비재", true, Some(18.4)),
        ("삼성바이오로직스", "207940", "바이오", true, None),
    ];
    for (name, ticker, industry, holding, weight) in positions {
        let company = Stock {
            name: name.into(),
            ticker: ticker.into(),
            industry: industry.into(),
            country: "KR".into(),
            currency: "KRW".into(),
            exchange: "KOSPI".into(),
            holding,
            ..Default::default()
        };
        db.save_stock(&company)?;
        if let Some(source) = cached {
            for folder in ["naver-daily-v1", "naver-price-history-v1"] {
                let filename = format!("{ticker}.json");
                let src = source.join(folder).join(&filename);
                if src.is_file() {
                    let dest = db.root.join("cache").join(folder);
                    std::fs::create_dir_all(&dest)?;
                    std::fs::copy(src, dest.join(filename))?;
                }
            }
        }
        if holding || ticker == "005930" {
            let mut review = Document::new(Kind::Review);
            review.title = if holding {
                format!("예시 · {name} 보유 비중 점검")
            } else {
                "예시 · 메모리 수급 검토".into()
            };
            review.body =
                "화면 검증을 위한 가상의 리뷰이며 실제 보유나 투자 판단을 나타내지 않는다.".into();
            review.stock_ids.push(company.id.clone());
            review.portfolio_weight_pct = weight;
            review.decision_at_review = "관찰".into();
            review.confidence = 62.;
            db.save_document(&review, "화면 검증용 연구 기록")?;
        }
        if ticker == "005930" {
            let mut note = Document::new(Kind::Note);
            note.title = "예시 · 분기 재고 추가 확인".into();
            note.body = "분기 보고서에서 채널 재고 기준과 공시 주석을 함께 확인한다.".into();
            note.stock_ids.push(company.id.clone());
            db.save_document(&note, "화면 검증용 연구 노트")?;

            let mut event = Document::new(Kind::Event);
            event.title = "예시 · 산업 자료 재검토".into();
            event.date =
                (chrono::Local::now().date_naive() + chrono::Duration::days(7)).to_string();
            event.stock_ids.push(company.id.clone());
            db.save_document(&event, "화면 검증용 검토 일정")?;
        }
        let report_title = match ticker {
            "005930" => Some("예시 · 메모리 재고와 주문 추적"),
            "005380" => Some("예시 · 완성차 판매와 재고 검토"),
            "105560" => Some("예시 · 은행 이자 이익 점검"),
            _ => None,
        };
        if let Some(title) = report_title {
            let mut report = Report::new();
            report.stocks.push(company.id);
            report.meta.insert("title".into(), serde_json::json!(title));
            report
                .meta
                .insert("institution".into(), serde_json::json!("예시 리서치"));
            report
                .meta
                .insert("published_date".into(), serde_json::json!("2026-11-27"));
            report
                .meta
                .insert("report_type".into(), serde_json::json!("종목"));
            report
                .meta
                .insert("status".into(), serde_json::json!("분석 완료"));
            TopicKind::Industry.set_names(&mut report.meta, &[industry.into()]);
            TopicKind::Macro.set_names(&mut report.meta, &["설비 투자".into()]);
            store::save(db, &report, "화면 검증용 리포트")?;
        }
    }
    Ok(())
}

fn seed_decisions(db: &mut Database, buy_stock: &Stock) -> anyhow::Result<[String; 3]> {
    use investment_atlas::decision_process::Action;

    let companies = db.stocks()?;
    if let Some(mut held) = companies
        .iter()
        .find(|company| company.ticker == "QA03")
        .cloned()
    {
        held.holding = true;
        db.save_stock(&held)?;
    }
    let company = |ticker: &str| {
        companies
            .iter()
            .find(|company| company.ticker == ticker)
            .map(|company| company.id.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing decision gallery company {ticker}"))
    };
    let today = chrono::Local::now().date_naive();
    let cases = [
        (
            buy_stock.id.as_str(),
            "가온소재 · 증설 이후 신규 진입 검토",
            [Some(4), Some(2), Some(5), Some(3), Some(1), Some(4), Some(3), None, None, None],
            [
                "향후 두 분기 동안 반복 주문이 늘고 재고 일수가 단축되는지 확인한다.",
                "수주 회복 일부는 가격에 반영됐다. 신규 라인의 수율과 가동률은 아직 확인이 필요하다.",
                "3분기 공시 주석에서 재고, 차입금 만기, 영업현금흐름을 대조했다.",
                "보수·기준·낙관 추정에 가동률 55%, 70%, 80%를 각각 적용했다.",
                "납품 지연과 재고 증가가 동시에 나타날 때의 하락 범위를 더 점검한다.",
                "증설 사이클에 노출된 관련 업종 보유분을 포함해 총 비중을 계산했다.",
                "발주 공시 확인 후 진입하는 대안과 신규 라인 가동 전에 진입하는 대안을 비교했다.",
                "첫 주문 전에 목표 비중과 슬리피지 한도를 정한다.",
                "반복 발주가 취소되거나 납품이 한 분기 이상 늦어지면 가설을 다시 확인한다.",
                "다음 분기 실적 발표일을 확인한다.",
            ],
            "다음 수주 공시와 재고 일수 확인 후 진입 여부를 다시 검토한다.",
            "가동률 예상 범위 이탈 또는 두 달 연속 주문 감소.",
        ),
        (
            company("QA04")?,
            "온결에너지 · 비중 축소 조건 검토",
            [Some(5), Some(4), Some(4), Some(3), Some(4), Some(2), Some(4), Some(5), Some(4), Some(4)],
            [
                "주된 이유는 업종 집중도 증가다. 기존 운용 범위와 현재 보유 비중을 비교했다.",
                "프로젝트 일정은 유지되지만 조달 조건이 바뀌며 현금 유입 시점이 늦어질 수 있다.",
                "공시된 자금조달 조건과 사업 일정에 대한 두 자료를 함께 대조했다.",
                "남은 상승 여력은 기준 수주가 유지되는 경우로 제한하고 하락 시나리오와 함께 본다.",
                "전량 처분, 일부 축소, 유지 시 업종 비중과 현금 여유를 나눠 비교했다.",
                "호가 간격과 수수료는 계산했다. 과세 조건과 실제 주문 체결 비용은 재확인이 필요하다.",
                "축소분은 다음 분기 공시까지 현금으로 두는 경우와 대체 종목을 비교했다.",
                "목표 비중과 분할 검토 시점, 최저 거래량 기준을 기록했다.",
                "계약 일정이 앞당겨지거나 조달 비용이 낮아지면 축소 계획을 먼저 재검토한다.",
                "실행 후 30일에 결과와 당시 판단 근거를 별도로 기록한다.",
            ],
            "공시를 확인하고 체결 여건과 세금을 다시 계산한 뒤 비중 축소 범위를 판단한다.",
            "계약 일정 단축 또는 조달 비용 하락이 공시될 때.",
        ),
        (
            company("QA03")?,
            "푸른데이터 · 분기 실적 후 보유 재평가",
            [Some(4), Some(5), Some(4), Some(3), Some(4), Some(3), Some(3), Some(5), Some(5), Some(4)],
            [
                "가설의 핵심은 계약 갱신율과 데이터센터 단위 수익성이다.",
                "지난 분기에서 정한 이탈률과 설비 활용률 기준을 모두 대조했다.",
                "매출보다 영업현금흐름의 변화를 먼저 확인했다. 신규 시설 금융비용도 함께 봤다.",
                "매입 단가를 제외하고 현재 가격으로 현금흐름 민감도를 다시 계산했다.",
                "동일 고객군에 의존하는 보유 종목의 비중을 합산해 감내 범위와 비교했다.",
                "일부 축소, 대체 후보, 현금 유지의 세 가지 경우를 비교했다.",
                "갱신율 하락이 일시적이라는 가정에 반하는 사례를 별도 기록했다.",
                "갱신율과 고객 집중도는 월별, 현금흐름과 차입금은 분기별로 확인한다.",
                "갱신율이 두 달 연속 범위를 벗어나면 현재 비중을 다시 평가한다.",
                "다음 분기 발표일을 기준으로 잡고 고객 계약 공시 발생 시 앞당긴다.",
            ],
            "기존 비중을 점검하며 고객 계약 갱신율과 현금흐름을 추적한다.",
            "계약 갱신율이 설정한 범위를 두 달 연속 벗어날 때.",
        ),
    ];
    let mut ids = [String::new(), String::new(), String::new()];
    for ((i, action), (stock, title, scores, notes, conclusion, trigger)) in
        Action::ALL.into_iter().enumerate().zip(cases)
    {
        let mut document = Document::new(Kind::Decision);
        document.title = title.into();
        document.date = (today - chrono::Duration::days(i as i64)).to_string();
        document.stock_ids.push(stock.into());
        document.body = "화면 검증을 위한 가상의 회사와 투자 판단 예시입니다.".into();
        let process = document
            .decision_process
            .get_or_insert_with(Default::default);
        process.action = Some(action);
        let assessment = process.assessment_mut(action);
        assessment.conclusion = conclusion.into();
        assessment.recheck_condition = trigger.into();
        assessment.review_date = (today + chrono::Duration::days(15 + i as i64)).to_string();
        for ((question, score), note) in action.questions().iter().zip(scores).zip(notes) {
            let answer = assessment.answer_mut(question.id);
            answer.score = score;
            answer.note = note.into();
        }
        let first_question = action.questions()[0].id;
        let score = scores[0].expect("each fixture answers the first question");
        assessment.answer_mut(first_question).score = Some(score - 1);
        db.save_document(&document, "검증용 초안")?;
        let process = document.decision_process.as_mut().unwrap();
        let assessment = process.assessment_mut(action);
        assessment.answer_mut(first_question).score = Some(score);
        assessment.last_snapshot = investment_atlas::domain::now();
        if assessment.summary(action).complete() {
            document.status = action.label().into();
        }
        document.updated = investment_atlas::domain::now();
        db.save_document(&document, "검증용 판단 스냅샷")?;
        ids[i] = document.id;
    }
    Ok(ids)
}

fn main() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = Database::open(temp.path())?;
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .unwrap_or_else(|| "docs/screenshots".into()),
    );
    std::fs::create_dir_all(&out)?;
    let stock = Stock {
        name: "가온소재".into(),
        ticker: "QA01".into(),
        exchange: "KOSPI".into(),
        industry: "첨단 소재".into(),
        ..Default::default()
    };
    db.save_stock(&stock)?;
    for (name, ticker, industry, holding) in [
        ("해솔리서치", "QA02", "산업 자동화", false),
        ("푸른데이터", "QA03", "데이터 인프라", false),
        ("온결에너지", "QA04", "재생 에너지", true),
    ] {
        let company = Stock {
            name: name.into(),
            ticker: ticker.into(),
            industry: industry.into(),
            holding,
            ..Default::default()
        };
        db.save_stock(&company)?;
        if holding {
            let mut review = Document::new(Kind::Review);
            review.title = "보유 비중 점검".into();
            review.body = "분기 검토에서 확인한 포트폴리오 비중을 기록했다.".into();
            review.stock_ids.push(company.id);
            review.portfolio_weight_pct = Some(11.5);
            db.save_document(&review, "포트폴리오 화면 검증용 기록")?;
        }
    }
    let mut journal = String::new();
    let mut review = String::new();
    let mut decision = String::new();
    let mut thesis_id = None;
    for (k,title,body) in [
        (Kind::Journal,"가격보다 먼저 살펴볼 것","장 마감 후 오늘의 메모를 다시 읽었다. 가격이 움직인 이유와 내가 확인한 사실을 구분해 보기로 했다.\n\n다음 실적 발표에서는 재고 일수와 수주 잔고의 방향을 함께 확인한다."),
        (Kind::Review,"지난 분기 연구의 출발점","증설 이후 재고가 어떤 속도로 소진되는지 확인할 필요가 있다."),
        (Kind::Review,"재고와 수주 흐름 다시 읽기","재고 흐름은 개선됐지만 반복 주문 여부는 다음 분기까지 살펴보기로 했다."),
        (Kind::Thesis,"재고 정상화 가설","분기마다 같은 기준으로 재고 일수를 비교한다."),
        (Kind::Event,"분기 보고서 검토","주석에서 수주 잔고의 구성과 매출 인식 기준을 확인한다."),
        (Kind::Decision,"새로운 수주 공시까지 판단 보류","이전 검토에서 정한 조건에 변화가 있는지 먼저 확인한다."),
    ]{
        let mut d=Document::new(k);d.title=title.into();d.body=body.into();d.tags="분기 검토".into();d.stock_ids.push(stock.id.clone());
        if k == Kind::Journal {
            journal = d.id.clone();
            d.mood = "차분함".into();
        }
        if k == Kind::Thesis { thesis_id = Some(d.id.clone()); }
        if k == Kind::Decision {
            decision = d.id.clone();
            d.decision_process = None; // Exercise the decision format from earlier versions.
            d.status = "판단 보류".into();
            d.thesis_at_review = "반복 주문이 확인되면 설비 가동률을 다시 추정한다.".into();
            d.facts = "지난 분기의 재고 일수가 감소했다.".into();
            d.mood = "차분함".into();
        }
        if k == Kind::Review {
            let revision = !review.is_empty();
            d.date = (chrono::Local::now().date_naive() - chrono::Duration::days(if revision { 0 } else { 90 })).to_string();
            d.expected_return_pct = Some(if revision { 9.5 } else { 7.0 });
            d.expected_profit = Some(if revision { 140.0 } else { 126.0 });
            d.price = Some(if revision { 12_400.0 } else { 11_800.0 });
            d.reported_profit = Some(if revision { 105.0 } else { -12.0 });
            d.earnings_period = if revision { "2026 Q3" } else { "2026 Q2" }.into();
            d.earnings_source = "검증용 공시".into();
            d.fair_value = Some(if revision { 13_578.0 } else { 12_626.0 });
            d.decision_at_review = if revision { "판단 보류" } else { "관찰" }.into();
            d.sections[0].score = Some(if revision { 6.9 } else { 6.4 });
            if revision {
                d.sections[0].next_review =
                    (chrono::Local::now().date_naive() + chrono::Duration::days(30)).to_string();
                d.body.push_str("\n\n### 실적 추정\n| 연도 | 매출 | 순이익 | 단위 | 근거 |\n| --- | --- | --- | --- | --- |\n| 2027 | 1250 | 140 | 억원 | 공시 및 출하 추정 |\n| 2028 | 1420 | 165 | 억원 | 생산능력 증설 반영 |");
            }
            review = d.id.clone();
        }
        db.save_document(&d,"화면 검증용 기록")?;
    }
    let mut observation = Document::new(Kind::Note);
    observation.title = "4분기 재고 일수 점검".into();
    observation.indicator = Some(investment_atlas::tracking::Observation {
        name: "재고 일수".into(),
        unit: "일".into(),
        value: Some(24.),
    });
    observation.stock_ids.push(stock.id.clone());
    db.save_document(&observation, "추적 지표 검증용 기록")?;
    let mut note = Document::new(Kind::Note);
    note.title = "첨부 이미지가 포함된 연구 기록".into();
    note.capture = Some(investment_atlas::domain::Capture {
        thesis_id,
        industry: "첨단 소재".into(),
        source: "검증용 첨부".into(),
        ..Default::default()
    });
    db.save_document(&note, "화면 검증용 기록")?;
    let sample = temp.path().join("sample.png");
    let image = image::RgbImage::from_fn(440, 160, |x, y| {
        let bar_height = 24 + (x / 64) * 12;
        if (44..402).contains(&x) && x % 64 < 34 && (130 - bar_height..130).contains(&y) {
            image::Rgb([69, 169, 146])
        } else {
            image::Rgb([25, 45, 65])
        }
    });
    image.save(&sample)?;
    let file = db.attach(&note.id, &sample)?;
    note.body = format!(
        "본문에서 원본 첨부를 확인합니다.\n\n![검증 차트](<bytes://atlas-attachment-{}.png>)",
        file.id
    );
    db.save_document(&note, "첨부 이미지 삽입")?;
    let entries = db.review_entries(&stock.id, "", 0)?;
    let versions = [entries[1].version, entries[0].version];
    let width: f32 = std::env::args()
        .nth(2)
        .map_or(Ok(1920.), |value| value.parse())?;
    let height: f32 = std::env::args()
        .nth(3)
        .map_or(Ok(1080.), |value| value.parse())?;
    let single = std::env::args().nth(4);
    let start = match single.as_deref() {
        Some(name) => NAMES
            .iter()
            .position(|stage| *stage == name)
            .ok_or_else(|| anyhow::anyhow!("Unknown gallery stage: {name}"))?,
        None => 0,
    };
    if matches!(
        single.as_deref(),
        Some("daily-prices" | "company-price" | "holding-prices")
    ) {
        // A disposable watchlist uses actual listed codes for the online quote scenes.
        for mut s in db.stocks()? {
            s.deleted = true;
            db.save_stock(&s)?;
        }
        for (name, ticker, industry) in [
            ("삼성전자", "005930", "통신 및 방송 장비 제조업"),
            ("SK하이닉스", "000660", "반도체 제조업"),
            ("카카오", "035720", "포털 및 기타 인터넷 정보매개 서비스업"),
        ] {
            db.save_stock(&Stock {
                name: name.into(),
                ticker: ticker.into(),
                industry: industry.into(),
                holding: single.as_deref() == Some("holding-prices"),
                exchange: "KOSPI".into(),
                ..Default::default()
            })?;
        }
    }
    if (MARKET_START..DECISION_START).contains(&start) || single.is_none() {
        if single.is_some() {
            for mut stock in db.stocks()? {
                stock.deleted = true;
                db.save_stock(&stock)?;
            }
        }
        // Fixtures are optional public quotes, copied into only this disposable workspace.
        let cached = std::env::var_os("ATLAS_GALLERY_MARKET_CACHE").map(PathBuf::from);
        seed_market(&mut db, cached.as_deref())?;
    }
    let mut library_id = String::new();
    if (35..DECISION_START).contains(&start) || start >= 60 || single.is_none() {
        use investment_atlas::library::store::*;
        let companies = db.stocks()?;
        let seeds = [
            (
                "분기 재고와 메모리 수급 전망",
                "서린리서치",
                "2026-11-27",
                "종목",
                "분석 완료",
                &["가온소재", "푸른데이터"][..],
                &["첨단 소재/반도체 소재", "데이터 인프라/데이터센터"][..],
                &["설비 투자", "원자재 가격"][..],
            ),
            (
                "반도체 소재 공급망과 증설 일정",
                "해솔연구소",
                "2026-11-26",
                "산업",
                "분석 진행 중",
                &["가온소재"][..],
                &["첨단 소재/반도체 소재"][..],
                &["설비 투자"][..],
            ),
            (
                "11월 통화정책과 기업 자금조달",
                "온결연구원",
                "2026-11-24",
                "매크로",
                "분석 완료",
                &[][..],
                &["재생 에너지", "첨단 소재"][..],
                &["금리", "유동성"][..],
            ),
            (
                "데이터센터 투자와 전력 수요",
                "서린리서치",
                "2026-11-23",
                "산업",
                "AI 분석 대기",
                &["푸른데이터", "온결에너지"][..],
                &["데이터 인프라/데이터센터", "재생 에너지"][..],
                &["설비 투자", "에너지 정책"][..],
            ),
            (
                "설비 투자 사이클과 수주 선행지표",
                "해솔연구소",
                "2026-11-22",
                "매크로",
                "분석 완료",
                &[][..],
                &["첨단 소재/반도체 소재", "산업 자동화"][..],
                &["설비 투자", "금리"][..],
            ),
            (
                "온결에너지의 프로젝트 비용 추이",
                "서린리서치",
                "2026-11-20",
                "종목",
                "분석 진행 중",
                &["온결에너지"][..],
                &["재생 에너지"][..],
                &["에너지 정책", "금리"][..],
            ),
            (
                "첨단 소재의 수출 회복 신호",
                "온결연구원",
                "2026-11-19",
                "산업",
                "분석 완료",
                &[][..],
                &["첨단 소재/배터리 소재"][..],
                &["원자재 가격"][..],
            ),
            (
                "물류 자동화 신규 주문과 재고",
                "해솔연구소",
                "2026-11-18",
                "종목",
                "AI 분석 대기",
                &["해솔리서치"][..],
                &["산업 자동화/물류"][..],
                &["설비 투자"][..],
            ),
            (
                "11월 산업 수요 주간 메모",
                "온결연구원",
                "2026-11-17",
                "미분류",
                "미분류",
                &[][..],
                &[][..],
                &[][..],
            ),
        ];
        for (i, (name, org, published, kind, status, names, industries, topics)) in
            seeds.into_iter().enumerate().rev()
        {
            let mut r = if i == 0 {
                let p = Prepared::open(std::path::Path::new(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/research-sample.pdf"
                )))?;
                match import(&mut db, p, None, false)? {
                    Imported::Created(id) => {
                        library_id = id.clone();
                        load(&db.conn, &id)?
                    }
                    _ => unreachable!(),
                }
            } else {
                Report::new()
            };
            r.stocks.extend(
                companies
                    .iter()
                    .filter(|stock| names.contains(&stock.name.as_str()))
                    .map(|stock| stock.id.clone()),
            );
            for (k, v) in [
                ("title", name),
                ("institution", org),
                ("analysts", "한지우"),
                ("published_date", published),
                (
                    "executive_summary",
                    "채널 재고와 주문 흐름을 함께 확인한다.",
                ),
                ("status", status),
                ("report_type", kind),
                ("currency", "KRW"),
                ("tags", "메모리, 재고"),
            ] {
                r.meta.insert(k.into(), serde_json::json!(v));
            }
            r.meta.insert("companies".into(), serde_json::json!(names));
            for (kind, values) in [
                (TopicKind::Industry, industries),
                (TopicKind::Macro, topics),
            ] {
                let values = values
                    .iter()
                    .map(|name| (*name).into())
                    .collect::<Vec<String>>();
                kind.set_names(&mut r.meta, &values);
            }
            if kind == "종목" {
                r.meta
                    .insert("target_price".into(), serde_json::json!(18000 + i * 900));
                r.meta
                    .insert("previous_target_price".into(), serde_json::json!(17500));
                r.meta
                    .insert("investment_opinion".into(), serde_json::json!("관찰"));
            }
            r.analysis="## 핵심 요약\n출하 증가와 채널 재고 감소가 함께 이어지는지 확인한다.\n\n### 주요 근거\n| 지표 | 관찰 내용 | 다음 점검 |\n| --- | --- | --- |\n| 채널 재고 | 완만한 감소 | 분기 공시 |\n| 반복 주문 | 고객별 편차 | 수주 잔고 |\n\n### 원문 주장과 해석\n> 공급 증설 속도가 예상보다 빠르면 수급은 달라질 수 있다. (p.2)\n\n**나의 검토 사항** · 재고 감소의 원인이 가격 하락인지 출하 증가인지 구분한다.\n\n*화면 검증을 위한 가상 자료*".into();
            if i == 0 && start == 63 {
                r.analysis = concat!(
                    include_str!("../docs/research/interactive-report-example.md"),
                    "\n## 다음 점검\n\n- [ ] 채널 재고 다시 확인\n\n",
                    "<details>\n<summary>추가 검토 근거</summary>\n\n공시 이후 주문량을 비교합니다.\n\n</details>\n",
                ).into();
            }
            save(&mut db, &r, "검증용 연구 자료")?;
        }
    }
    let decisions = if start >= DECISION_START || single.is_none() {
        seed_decisions(&mut db, &stock)?
    } else {
        Default::default()
    };
    let end = if single.is_some() {
        start + 1
    } else {
        NAMES.len()
    };
    let capture_delay = Duration::from_millis(
        std::env::args()
            .nth(5)
            .map_or(Ok(750), |value| value.parse())?,
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([width, height]),
        persistence_path: Some(temp.path().join("window.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "Investment Atlas · UI verification",
        options,
        Box::new(move |cc| {
            let mut atlas = Atlas::new(cc, db);
            atlas.prefs.pinned.push(stock.id.clone());
            let gallery = Gallery {
                atlas,
                library_id,
                out,
                stock: stock.id,
                journal,
                review,
                decision,
                decisions,
                image_note: note.id,
                end,
                versions,
                stage: start,
                since: Instant::now(),
                requested: false,
                started: false,
                slash_entered: false,
                capture_delay,
                outlook_editor_opened: false,
            };
            Ok(Box::new(gallery))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

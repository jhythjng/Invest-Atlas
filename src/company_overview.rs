use crate::{
    analytics,
    app::Atlas,
    database::Database,
    domain::{Document, Kind, Stock},
    library::view,
    theme,
};
use chrono::Local;
use eframe::egui;

#[derive(Clone)]
struct LinkedRecord {
    id: String,
    kind: Kind,
    title: String,
    date: String,
}

#[derive(Clone)]
struct Overview {
    records: Vec<LinkedRecord>,
    reviews: Vec<LinkedRecord>,
    reports: u32,
    unreviewed: u32,
    recent_reports: Vec<(String, String)>,
    notes: Vec<(String, String)>,
}

impl Overview {
    fn load(db: &Database, stock: &str) -> anyhow::Result<Self> {
        let records = Self::linked_records(
            db,
            stock,
            "SELECT d.id,d.title,d.date,d.kind FROM documents d
             JOIN entity_links link ON link.document_id=d.id
             WHERE link.stock_id=?1 AND d.kind NOT IN ('review','event') AND d.deleted=0
               AND coalesce(json_extract(d.json,'$.archived'),0)=0
             ORDER BY d.updated DESC,d.id LIMIT 4",
        )?;
        let reviews = Self::linked_records(
            db,
            stock,
            "SELECT d.id,d.title,d.date,d.kind FROM documents d
             JOIN entity_links link ON link.document_id=d.id
             WHERE link.stock_id=?1 AND d.kind='event' AND d.deleted=0
               AND coalesce(json_extract(d.json,'$.archived'),0)=0
               AND coalesce(json_extract(d.json,'$.traded'),0)=0
             ORDER BY d.date ASC,d.updated DESC,d.id LIMIT 4",
        )?;
        let (reports, unreviewed) = db.conn.query_row(
            "SELECT count(*),count(CASE WHEN coalesce(json_extract(r.meta,'$.status'),'')
                       IN ('','미분류','AI 분석 대기','분석 진행 중') THEN 1 END)
             FROM research_reports r JOIN research_companies c ON c.report=r.id
             WHERE c.stock=?1 AND r.deleted=0 AND r.archived=0",
            [stock],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut stmt = db.conn.prepare(
            "SELECT r.id,coalesce(json_extract(r.meta,'$.title'),'') FROM research_reports r
             JOIN research_companies c ON c.report=r.id
             WHERE c.stock=?1 AND r.deleted=0 AND r.archived=0
             ORDER BY r.updated DESC,r.id LIMIT 2",
        )?;
        let recent_reports = stmt
            .query_map([stock], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut stmt=db.conn.prepare("SELECT json_extract(value,'$.quote'),json_extract(value,'$.memo') FROM settings WHERE key GLOB 'reader-note:*' AND json_valid(value) AND json_extract(value,'$.stock')=? ORDER BY rowid DESC LIMIT 8")?;
        let notes = stmt
            .query_map([stock], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            notes,
            records,
            reviews,
            reports,
            unreviewed,
            recent_reports,
        })
    }

    fn linked_records(
        db: &Database,
        stock: &str,
        sql: &str,
    ) -> rusqlite::Result<Vec<LinkedRecord>> {
        db.conn
            .prepare(sql)?
            .query_map([stock], |row| {
                let kind: String = row.get(3)?;
                Ok(LinkedRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    date: row.get(2)?,
                    kind: Kind::ALL
                        .into_iter()
                        .find(|k| k.key() == kind)
                        .unwrap_or(Kind::Note),
                })
            })?
            .collect()
    }
}

type Snapshot = (u64, Option<Result<Overview, String>>);

fn snapshot(a: &Atlas, ui: &egui::Ui, stock: &Stock) -> Option<Result<Overview, String>> {
    let key = ui.id().with(("company-overview-data", &a.root, &stock.id));
    let generation = a.filter.generation;
    if let Some((_, data)) = ui
        .ctx()
        .data(|data| data.get_temp::<Snapshot>(key))
        .filter(|(last_generation, _)| *last_generation == generation)
    {
        return data;
    }
    let id = stock.id.clone();
    let active_id = id.clone();
    let ctx = ui.ctx().clone();
    ctx.data_mut(|data| data.insert_temp::<Snapshot>(key, (generation, None)));
    view::job(
        a,
        move |db| Ok(Overview::load(db, &id).map_err(|error| error.to_string())),
        move |a, result| {
            if a.active_stock.as_ref() == Some(&active_id) && a.filter.generation == generation {
                ctx.data_mut(|data| data.insert_temp(key, (generation, Some(result))));
            }
        },
    );
    None
}

pub(super) fn show(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) {
    let review = a
        .desk
        .context
        .iter()
        .find(|doc| doc.kind == Kind::Review)
        .cloned();
    let snapshot = snapshot(a, ui, stock);
    let overview = snapshot.as_ref().and_then(|result| result.as_ref().ok());
    egui::ScrollArea::vertical()
        .id_salt(("company-overview", &stock.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(Err(error)) = &snapshot {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    a.t(
                        "연결된 자료를 불러오지 못했습니다.",
                        "Linked items could not be loaded.",
                    ),
                )
                .on_hover_text(error);
            } else if snapshot.is_none() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(a.t("연결된 자료를 불러오는 중", "Loading linked records"));
                });
            }
            if ui.available_width() >= 800. {
                // Prices and the company's own records on the left, the
                // latest review and the saved reports above the next
                // reviews; news, filings and brokers' reports on the right.
                // A company with no cards (listed abroad, or no code) keeps
                // the review and the reports on the right instead, so that
                // column is not left empty. The chart grows (up to
                // `TALLER`) so both columns end together.
                // Kept across companies, whose overviews are mostly alike,
                // so a newly opened one rarely changes size after a frame.
                let balance = egui::Id::new("company-overview-balance");
                let taller = ui.data(|d| d.get_temp::<f32>(balance)).unwrap_or(0.);
                let cards = crate::stock_news_view::code_of(stock).is_some();
                let (left, right) = ui
                    .horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.;
                        let width = ui.available_width() - ui.spacing().item_spacing.x;
                        let market_width = width * MARKET_SHARE;
                        let left = ui.allocate_ui_with_layout(
                            egui::vec2(market_width, 0.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(market_width);
                                let grown = price_history(a, ui, stock, taller);
                                ui.add_space(8.);
                                linked_records(a, ui, overview);
                                ui.add_space(8.);
                                if cards {
                                    review_summary(a, ui, stock, review.as_ref());
                                    ui.add_space(8.);
                                    linked_reports(a, ui, stock, overview);
                                    ui.add_space(8.);
                                }
                                next_reviews(a, ui, stock, overview);
                                grown
                            },
                        );
                        let research_width = width - market_width;
                        let right = ui.allocate_ui_with_layout(
                            egui::vec2(research_width, 0.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(research_width);
                                if cards {
                                    // No space after the last card, so the
                                    // column ends where the card does.
                                    crate::stock_news_view::cards(a, ui, stock);
                                } else {
                                    review_summary(a, ui, stock, review.as_ref());
                                    ui.add_space(8.);
                                    linked_reports(a, ui, stock, overview);
                                }
                            },
                        );
                        (
                            left.response.rect.height() - left.inner,
                            right.response.rect.height(),
                        )
                    })
                    .inner;
                let wanted = growth(left, right);
                if (wanted - taller).abs() >= 1. {
                    ui.data_mut(|d| d.insert_temp(balance, wanted));
                    ui.ctx().request_repaint();
                }
            } else {
                price_history(a, ui, stock, 0.);
                ui.add_space(8.);
                news(a, ui, stock);
                review_summary(a, ui, stock, review.as_ref());
                ui.add_space(8.);
                linked_reports(a, ui, stock, overview);
                ui.add_space(8.);
                linked_records(a, ui, overview);
                ui.add_space(8.);
                next_reviews(a, ui, stock, overview);
            }
            if let Some(sample) = overview.and_then(|_| a.desk.samples.first()).cloned() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(a.t("최근 추적 지표", "Latest indicator"));
                    let value = sample
                        .indicator
                        .value
                        .map_or_else(|| "—".into(), |v| format!("{v:.2}"));
                    if ui
                        .link(format!(
                            "{} · {} {}",
                            sample.indicator.name, value, sample.indicator.unit
                        ))
                        .clicked()
                    {
                        a.open(sample.doc);
                    }
                });
            }
            crate::knowledge_links::backlinks(
                a,
                ui,
                &crate::knowledge_links::Target::Stock(stock.id.clone()),
            );
        });
}

/// Share of the overview's width taken by the price column.
const MARKET_SHARE: f32 = 0.55;
/// The most the price chart grows to end with the column beside it.
const TALLER: f32 = 200.;

/// How much the chart grows so the left column, `left` long without the
/// growth, ends with the right one, `right` long: none when the left is the
/// longer one.
fn growth(left: f32, right: f32) -> f32 {
    (right - left).clamp(0., TALLER).round()
}

/// The price card; returns how much taller its chart was drawn.
fn price_history(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock, taller: f32) -> f32 {
    theme::panel(ui)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::market_history::show(a, ui, stock, taller)
        })
        .inner
}

fn review_summary(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock, review: Option<&Document>) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(theme::headline(
            a.t("최근 종목 리뷰", "Latest company review"),
            19.,
        ));
        let Some(review) = review else {
            ui.weak(a.t("저장된 종목 리뷰가 없습니다.", "No company reviews yet."));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            if ui.link(review.display_title()).clicked() {
                a.open(review.id.clone());
            }
            ui.weak(&review.date);
        });
        ui.separator();
        let number = |value: Option<f64>, precision: usize, suffix: &str| {
            value.map_or("—".into(), |n| format!("{n:.precision$}{suffix}"))
        };
        let metrics = [
            (
                a.t("투자 확신도", "Conviction"),
                number(Some(review.confidence), 0, "%"),
            ),
            (
                a.t("기대수익률", "Expected return"),
                number(review.expected_return_pct, 1, "%"),
            ),
            (
                a.t("기록 비중", "Recorded weight"),
                number(review.portfolio_weight_pct, 1, "%"),
            ),
            (
                a.t("투자 매력도", "Attractiveness"),
                number(
                    analytics::score(&review.sections).ok().and_then(|v| v.0),
                    1,
                    " / 100",
                ),
            ),
            (
                a.t("주당 적정가치", "Fair value"),
                number(
                    review.fair_value,
                    if stock.currency.trim() == "KRW" { 0 } else { 2 },
                    &format!(" {}", stock.currency.trim()),
                ),
            ),
        ];
        // Five to a row in a wide column, so the card stays short.
        let count = match ui.available_width() {
            width if width >= 880. => 5,
            width if width >= 530. => 3,
            _ => 2,
        };
        for row in metrics.chunks(count) {
            ui.columns(count, |columns| {
                for (column, (name, value)) in columns.iter_mut().zip(row) {
                    egui::Frame::new()
                        .fill(column.visuals().faint_bg_color)
                        .inner_margin(egui::Margin::symmetric(9, 7))
                        .corner_radius(7)
                        .show(column, |ui| {
                            ui.set_width(ui.available_width());
                            ui.small(egui::RichText::new(*name).weak());
                            ui.add(egui::Label::new(theme::headline(value, 20.)).truncate())
                                .on_hover_text(value);
                        });
                }
            });
        }
        if !review.decision_at_review.trim().is_empty() {
            review_excerpt(ui, a.t("현재 판단", "Decision"), &review.decision_at_review);
        }
        let notes = [
            (a.t("투자 가설", "Thesis"), &review.thesis_at_review),
            (a.t("반대 근거", "Counter-evidence"), &review.counter),
            (a.t("다음 확인", "Next question"), &review.next),
        ];
        if notes.iter().any(|(_, value)| !value.trim().is_empty()) {
            ui.add_space(4.);
            egui::CollapsingHeader::new(a.t("판단 근거", "Review rationale"))
                .id_salt((&stock.id, "review-rationale"))
                .show(ui, |ui| {
                    for (name, value) in notes {
                        if !value.trim().is_empty() {
                            review_excerpt(ui, name, value);
                        }
                    }
                });
        }
        if let [.., previous, current] = a.desk.points.as_slice() {
            if current.id == review.id
                && previous.earnings_period == current.earnings_period
                && !current.earnings_period.is_empty()
                && previous.values[3] != current.values[3]
            {
                ui.weak(format!(
                    "{} {} · {} → {}",
                    current.earnings_period,
                    a.t(
                        "순이익 추정 입력 변경",
                        "Recorded earnings estimate changed"
                    ),
                    previous.date,
                    current.date
                ));
            }
        }
    });
}

fn review_excerpt(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.add_space(4.);
    ui.strong(label);
    let mut excerpt: String = value.trim().chars().take(160).collect();
    if excerpt.len() < value.trim().len() {
        excerpt.push('…');
    }
    ui.label(excerpt);
}

fn next_reviews(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock, overview: Option<&Overview>) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(theme::headline(a.t("다음 검토", "Upcoming reviews"), 19.));
        if let Some(overview) = overview {
            if overview.reviews.is_empty() {
                ui.weak(a.t("예정된 검토 일정이 없습니다.", "No upcoming reviews."));
            }
            let today = Local::now().date_naive().to_string();
            for review in &overview.reviews {
                ui.horizontal_wrapped(|ui| {
                    if ui.link(record_title(review, a.prefs.english)).clicked() {
                        a.open(review.id.clone());
                    }
                    if review.date < today {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("{} · {}", review.date, a.t("지남", "Overdue")),
                        );
                    } else {
                        ui.weak(&review.date);
                    }
                });
            }
        }
        if ui
            .button(a.t("＋ 일정 추가", "＋ Add review date"))
            .clicked()
        {
            a.new_document(Kind::Event);
            if let Some(draft) = &mut a.editor {
                draft.title = if a.prefs.english {
                    format!("Review {}", stock.name)
                } else {
                    format!("{} 검토", stock.name)
                };
            }
        }
    });
}

fn record_title(record: &LinkedRecord, english: bool) -> &str {
    if record.title.trim().is_empty() {
        if english {
            "Untitled"
        } else {
            "제목 없음"
        }
    } else {
        &record.title
    }
}

fn linked_records(a: &mut Atlas, ui: &mut egui::Ui, overview: Option<&Overview>) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(theme::headline(a.t("연결된 기록", "Linked records"), 19.));
        if let Some(overview) = overview {
            if overview.records.is_empty() {
                ui.weak(a.t("기업에 연결된 기록이 없습니다.", "No linked records."));
            }
            for record in &overview.records {
                ui.horizontal_wrapped(|ui| {
                    theme::kind_label(ui, record.kind, record.kind.label(a.prefs.english));
                    if ui.link(record_title(record, a.prefs.english)).clicked() {
                        a.open(record.id.clone());
                    }
                    ui.weak(&record.date);
                });
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(a.t("기록 전체 보기", "Open timeline")).clicked() {
                super::select_company_tab(a, 6);
            }
            if ui.button(a.t("＋ 연구 노트", "＋ Research note")).clicked() {
                a.new_document(Kind::Note);
            }
        });
    });
}

/// The latest news, filings and brokers' reports of a domestic company, in a
/// card each with space below; nothing for a foreign one.
fn news(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) {
    let before = ui.cursor().top();
    crate::stock_news_view::cards(a, ui, stock);
    if ui.cursor().top() > before {
        ui.add_space(8.);
    }
}

fn linked_reports(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock, overview: Option<&Overview>) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::headline(a.t("리포트", "Reports"), 19.));
            if let Some(overview) = overview {
                ui.weak(if a.prefs.english {
                    format!(
                        "{} directly linked · {} awaiting analysis",
                        overview.reports, overview.unreviewed
                    )
                } else {
                    format!(
                        "직접 연결 {}건 · 분석 대기 {}건",
                        overview.reports, overview.unreviewed
                    )
                });
            }
        });
        if let Some(overview) = overview {
            if !overview.notes.is_empty() {
                ui.collapsing(
                    a.t("연결한 문장과 메모", "Linked highlights and notes"),
                    |ui| {
                        for (quote, memo) in &overview.notes {
                            ui.label(quote);
                            if !memo.is_empty() {
                                ui.weak(memo);
                            }
                            ui.separator();
                        }
                    },
                );
            }
            for (id, title) in &overview.recent_reports {
                if ui.link(title).clicked() {
                    super::select_company_tab(a, crate::stock_reports::TAB);
                    crate::stock_reports::select(a, &stock.id, id.clone());
                }
            }
        }
        if ui
            .link(a.t("리포트 탭에서 PDF와 분석 보기 →", "Open the reports tab →"))
            .clicked()
        {
            super::select_company_tab(a, crate::stock_reports::TAB);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::store;

    #[test]
    fn overview_limits_records_to_the_company_and_keeps_overdue_schedule() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock = Stock {
            name: "테스트 종목".into(),
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let mut event = Document::new(Kind::Event);
        event.stock_ids.push(stock.id.clone());
        event.date = "2021-01-02".into();
        event.title = "검토".into();
        db.save_document(&event, "테스트")?;

        let mut done = Document::new(Kind::Event);
        done.stock_ids.push(stock.id.clone());
        done.traded = true;
        db.save_document(&done, "테스트")?;

        let mut archived = Document::new(Kind::Note);
        archived.stock_ids.push(stock.id.clone());
        archived.archived = true;
        db.save_document(&archived, "테스트")?;
        let foreign = Document::new(Kind::Note);
        db.save_document(&foreign, "테스트")?;
        let mut note = Document::new(Kind::Note);
        note.stock_ids.push(stock.id.clone());
        db.save_document(&note, "테스트")?;

        let mut report = store::Report::new();
        report.stocks.push(stock.id.clone());
        store::save(&mut db, &report, "테스트")?;
        let mut archived_report = store::Report::new();
        archived_report.stocks.push(stock.id.clone());
        archived_report.archived = true;
        store::save(&mut db, &archived_report, "테스트")?;

        let actual = Overview::load(&db, &stock.id)?;
        assert_eq!(actual.reviews.len(), 1);
        assert_eq!(actual.reviews[0].id, event.id);
        assert_eq!(actual.records.len(), 1);
        assert_eq!(actual.records[0].id, note.id);
        assert_eq!((actual.reports, actual.unreviewed), (1, 1));
        assert_eq!(actual.recent_reports[0].0, report.id);
        Ok(())
    }

    /// One frame of the overview: its texts and its wide boxes.
    fn frame(
        ctx: &egui::Context,
        a: &mut Atlas,
        s: &Stock,
        width: f32,
    ) -> (Vec<(String, egui::Rect)>, Vec<egui::Rect>) {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 2000.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(a, ui, s));
            },
        );
        let mut texts = Vec::new();
        let mut boxes = Vec::new();
        // A card is its shadow and its rectangle in one group.
        let shapes = output
            .shapes
            .iter()
            .flat_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Vec(group) => group.iter().collect::<Vec<_>>(),
                shape => vec![shape],
            });
        for shape in shapes {
            match shape {
                egui::epaint::Shape::Text(text) => texts.push((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                // Cards, not the page behind them.
                egui::epaint::Shape::Rect(rect)
                    if rect.blur_width == 0.
                        && rect.rect.width() > 150.
                        && rect.rect.width() < width * 0.8 =>
                {
                    boxes.push(rect.rect)
                }
                _ => {}
            }
        }
        (texts, boxes)
    }

    #[test]
    fn the_review_and_reports_sit_above_the_next_reviews_and_each_card_lists_five() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let db = Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let s = Stock {
            name: "가상기업".into(),
            ticker: "900010".into(),
            exchange: "KOSDAQ".into(),
            tags: "로봇".into(),
            ..Stock::default()
        };
        a.stocks.push(s.clone());
        let now = chrono::Utc::now();
        // Seven of each, so the cards show how many they keep.
        let mut news = crate::stock_news::sample("900010", "가상기업", now);
        for list in &mut news {
            let first = list.items[0].clone();
            for n in list.items.len()..7 {
                let mut item = first.clone();
                item.id = format!("{}-{n}", first.id);
                item.title = format!("가상 {:?} 글 {n}", list.part);
                item.published = first.published - chrono::Duration::days(n as i64);
                list.items.push(item);
            }
        }
        let mut research = crate::broker_reports::sample("900010", "가상기업", now);
        let reports = &mut research[0].items;
        for n in reports.len()..7 {
            let mut report = reports[0].clone();
            report.id = 80_000 + n as u64;
            report.title = format!("가상 리포트 {n}");
            report.date -= chrono::Duration::days(100 + n as i64);
            reports.push(report);
        }
        let titles = |items: Vec<String>| (items[..5].to_vec(), items[5].clone());
        let shown: Vec<(Vec<String>, String)> = news
            .iter()
            .map(|list| titles(list.items.iter().map(|item| item.title.clone()).collect()))
            .chain([titles(
                research[0]
                    .items
                    .iter()
                    .map(|report| report.title.clone())
                    .collect(),
            )])
            .collect();
        a.news.install(news);
        a.research.install(research);
        a.market_history.install_sample("900010");
        let width = 1200.;
        for _ in 0..4 {
            frame(&ctx, &mut a, &s, width);
        }
        let (texts, boxes) = frame(&ctx, &mut a, &s, width);
        let find = |text: &str| {
            texts
                .iter()
                .find(|(t, _)| t == text)
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("{text}: {texts:?}"))
        };
        assert!(!texts.iter().any(|(t, _)| t == "종목 속성"));
        // The price column takes 55% of the width with the company's own
        // records, the latest review and the saved reports coming before
        // the next reviews; news, filings and brokers' reports fill the
        // other one.
        let prices = find("일별 가격");
        let split = find("뉴스").left();
        let share = (split - prices.left()) / (width - 2. * prices.left());
        assert!((0.55..0.58).contains(&share), "{share}");
        let mut above = 0.;
        for title in ["뉴스", "공시", "증권사 리포트"] {
            let at = find(title);
            assert!(at.left() >= split - 0.5 && at.top() > above, "{title}");
            above = at.bottom();
        }
        let mut above = 0.;
        for title in [
            "일별 가격",
            "연결된 기록",
            "최근 종목 리뷰",
            "리포트",
            "다음 검토",
        ] {
            let at = find(title);
            assert!(at.right() < split && at.top() > above, "{title}");
            above = at.bottom();
        }
        // Each card lists its five newest items and no more.
        for (five, sixth) in &shown {
            for title in five {
                assert!(find(title).left() >= split, "{title}");
            }
            assert!(!texts.iter().any(|(t, _)| t == sixth), "{sixth}");
        }
        // Five cards on the left and three on the right: here the left
        // is longer, so the chart keeps its height and the right column
        // ends a little higher, at its last card.
        let bottom = |right: bool| {
            boxes
                .iter()
                .filter(|r| (r.left() > split - 20.) == right)
                .map(|r| r.bottom())
                .fold(0., f32::max)
        };
        let taller = ctx
            .data(|d| d.get_temp::<f32>(egui::Id::new("company-overview-balance")))
            .unwrap_or(0.);
        assert_eq!(taller, 0.);
        let (left, right) = (bottom(false), bottom(true));
        assert!(
            right < left && left - right < 120.,
            "{left} {right} {boxes:?}"
        );
        assert!(
            (right - find("증권사 리포트 탭에서 모두 보기 →").bottom()) < 30.,
            "{right}"
        );
        // When the right column is the longer one the chart takes up the
        // difference, up to `TALLER`.
        assert_eq!(growth(500., 640.), 140.);
        assert_eq!(growth(500., 900.), TALLER);
        assert_eq!(growth(640., 500.), 0.);
    }

    #[test]
    fn a_wide_left_column_puts_the_review_figures_on_one_row() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let db = Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let s = Stock {
            name: "가상기업".into(),
            ticker: "900010".into(),
            exchange: "KOSDAQ".into(),
            ..Stock::default()
        };
        a.stocks.push(s.clone());
        let mut review = Document::new(Kind::Review);
        review.title = "가상 리뷰".into();
        review.stock_ids = vec![s.id.clone()];
        a.desk.context = vec![review];
        let rows = |a: &mut Atlas, width: f32| {
            frame(&ctx, a, &s, width);
            let (texts, _) = frame(&ctx, a, &s, width);
            let top = |label: &str| {
                texts
                    .iter()
                    .find(|(t, _)| t == label)
                    .map(|(_, r)| r.top())
                    .unwrap_or_else(|| panic!("{label}: {texts:?}"))
            };
            let mut tops: Vec<f32> = [
                "투자 확신도",
                "기대수익률",
                "기록 비중",
                "투자 매력도",
                "주당 적정가치",
            ]
            .iter()
            .map(|label| (top(label) / 4.).round())
            .collect();
            tops.dedup();
            tops.len()
        };
        // The user's window: the left column is about 1,040 wide.
        assert_eq!(rows(&mut a, 1900.), 1);
        // A 1440 window: about 650 wide, three to a row.
        assert_eq!(rows(&mut a, 1200.), 2);
    }

    #[test]
    fn a_company_without_cards_keeps_the_review_and_reports_on_the_right() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let db = Database::open(dir.path()).unwrap();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        // Listed abroad: no news, filings or brokers' reports.
        let s = Stock {
            name: "Example Corp".into(),
            ticker: "EXMP".into(),
            exchange: "NASDAQ".into(),
            currency: "USD".into(),
            ..Stock::default()
        };
        assert!(crate::stock_news_view::code_of(&s).is_none());
        a.stocks.push(s.clone());
        frame(&ctx, &mut a, &s, 1900.);
        let (texts, _) = frame(&ctx, &mut a, &s, 1900.);
        let at = |label: &str| {
            texts
                .iter()
                .find(|(t, _)| t == label)
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("{label}: {texts:?}"))
        };
        let split = 1900. * MARKET_SHARE;
        for label in ["일별 가격", "연결된 기록", "다음 검토"] {
            assert!(at(label).right() < split, "{label} on the left");
        }
        for label in ["최근 종목 리뷰", "리포트"] {
            assert!(at(label).left() > split, "{label} on the right");
        }
        assert!(at("최근 종목 리뷰").top() < at("리포트").top());
    }
}

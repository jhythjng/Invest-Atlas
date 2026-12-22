use crate::{
    app::Atlas,
    decision_process::{Action, DecisionProcess},
    deletion,
    domain::{DecisionFilter, Kind, Summary},
    theme, workspace,
};
use eframe::egui;

pub(crate) fn start(a: &mut Atlas, action: Action) {
    prepare(a, Some(action));
}

fn prepare(a: &mut Atlas, action: Option<Action>) {
    let filtered = (a.filter.kind == Some(Kind::Decision))
        .then_some(a.filter.stock.as_ref())
        .flatten();
    let stock = a
        .active_stock
        .as_ref()
        .or(filtered)
        .and_then(|id| {
            a.stocks
                .iter()
                .find(|stock| stock.id == *id && !stock.deleted)
        })
        .map(|stock| (stock.id.clone(), stock.name.clone()));
    let name = a.t("투자 판단", "Investment decision");
    a.new_document(Kind::Decision);
    let mut document = a.editor.take().expect("new decision is in the editor");
    let process = document
        .decision_process
        .get_or_insert_with(DecisionProcess::default);
    if let Some(action) = action {
        process.action = Some(action);
    }
    document.title = if let Some((id, company)) = stock {
        document.stock_ids = vec![id];
        format!("{company} · {name}")
    } else {
        name.to_owned()
    };
    workspace::remember_document(a, &document);
    a.editor = Some(document);
    a.desk.focus_body = false;
}

pub(crate) fn create_buttons(a: &mut Atlas, ui: &mut egui::Ui) {
    if theme::primary(ui, a.t("＋ 새 판단", "＋ New decision")).clicked() {
        match a.filter.decision {
            DecisionFilter::Action(action) => start(a, action),
            DecisionFilter::All | DecisionFilter::Unclassified => prepare(a, None),
        }
    }
    if ui
        .button(a.t("질문지 편집", "Edit questionnaire"))
        .clicked()
    {
        crate::questionnaire_editor::open(a, ui.ctx(), None);
    }
}

pub(crate) fn filters(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        let original = (a.filter.decision, a.filter.stock.clone());
        let mut next = a.filter.decision;
        egui::ComboBox::from_id_salt("decision-action-filter")
            .selected_text(filter_label(a, next))
            .show_ui(ui, |ui| {
                for scope in std::iter::once(DecisionFilter::All)
                    .chain(Action::ALL.map(DecisionFilter::Action))
                    .chain([DecisionFilter::Unclassified])
                {
                    ui.selectable_value(&mut next, scope, filter_label(a, scope));
                }
            });
        a.filter.decision = next;
        if a.active_stock.is_none() && !a.stocks.is_empty() {
            stock_filter(a, ui);
        }
        if (a.filter.decision, a.filter.stock.clone()) != original {
            a.filter.offset = 0;
            a.desk.chosen.clear();
            a.refresh();
        }
    });
}

fn filter_label(a: &Atlas, scope: DecisionFilter) -> &'static str {
    match scope {
        DecisionFilter::All => a.t("모든 유형", "All actions"),
        DecisionFilter::Action(action) => a.t(action.label(), action.label_en()),
        DecisionFilter::Unclassified => a.t("유형 미설정", "No action"),
    }
}

fn stock_filter(a: &mut Atlas, ui: &mut egui::Ui) {
    let label = a
        .filter
        .stock
        .as_ref()
        .and_then(|id| a.stocks.iter().find(|stock| stock.id == *id))
        .map_or_else(
            || a.t("모든 종목", "All companies").to_owned(),
            |stock| stock.name.clone(),
        );
    let search_id = ui.make_persistent_id("decision-company-filter-query");
    let mut search = ui
        .data(|data| data.get_temp::<String>(search_id))
        .unwrap_or_default();
    ui.menu_button(label, |ui| {
        ui.add(
            crate::theme::field(&mut search)
                .desired_width(200.)
                .hint_text(a.t("종목명 또는 종목코드", "Company or ticker")),
        );
        if ui
            .selectable_label(a.filter.stock.is_none(), a.t("모든 종목", "All companies"))
            .clicked()
        {
            a.filter.stock = None;
            search.clear();
            ui.close_menu();
        }
        let query = search.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .max_height(205.)
            .show(ui, |ui| {
                for stock in a.stocks.iter().filter(|stock| {
                    !stock.deleted
                        && (stock.name.to_lowercase().contains(&query)
                            || stock.ticker.to_lowercase().contains(&query))
                }) {
                    let label = if stock.ticker.trim().is_empty() {
                        stock.name.clone()
                    } else {
                        format!("{}  {}", stock.name, stock.ticker)
                    };
                    if ui
                        .selectable_label(a.filter.stock.as_deref() == Some(&stock.id), label)
                        .clicked()
                    {
                        a.filter.stock = Some(stock.id.clone());
                        search.clear();
                        ui.close_menu();
                    }
                }
            });
    });
    ui.data_mut(|data| data.insert_temp(search_id, search));
}

fn action_colors(action: Option<Action>, dark: bool) -> (egui::Color32, egui::Color32) {
    let kind = match action {
        Some(Action::Buy) => Kind::Review,
        Some(Action::Sell) => Kind::Decision,
        Some(Action::Hold) => Kind::Note,
        None => Kind::Event,
    };
    theme::kind_colors(kind, dark)
}

pub(crate) fn row(a: &mut Atlas, ui: &mut egui::Ui, d: &Summary, first: bool) {
    if !first {
        crate::page_kit::rule(ui);
    }
    let score = d.decision.as_ref();
    let action = score.and_then(|summary| summary.action);
    let title = if d.title.trim().is_empty() {
        a.t("제목 없는 의사결정", "Untitled decision")
    } else {
        &d.title
    };
    let action_label = match (action, score.is_some()) {
        (Some(action), _) => a.t(action.label(), action.label_en()),
        (None, true) => a.t("유형 미설정", "No action"),
        (None, false) => a.t("기존 기록", "Legacy"),
    };
    let (score_text, coverage) = score
        .filter(|summary| summary.action.is_some())
        .map(|summary| {
            let result = if summary.answered == 0 {
                a.t("미채점", "Unscored").to_owned()
            } else if a.prefs.english {
                format!("{} / {}", summary.earned, summary.possible)
            } else {
                format!("{} / {}점", summary.earned, summary.possible)
            };
            let coverage = if a.prefs.english {
                format!("{}/{} answered", summary.answered, summary.total)
            } else {
                format!("{}/{} 문항 응답", summary.answered, summary.total)
            };
            (result, coverage)
        })
        .unwrap_or_default();
    let selected = a.desk.multi && a.desk.chosen.iter().any(|entry| entry.0 == d.id);
    let symbol = if d.stock_names.is_empty() {
        a.t("연결 종목 없음", "No linked company")
    } else {
        &d.stock_names
    };
    let details = format!("{symbol}  ·  {}", d.date);
    let mut open = false;
    ui.push_id(&d.id, |ui| {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 40.).max(55.);
            let response = ui.add_sized(
                [width, if width >= 405. { 61. } else { 74. }],
                egui::Button::new("").frame(false),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, title)
            });
            if selected || response.hovered() || response.has_focus() {
                let visuals = ui.visuals();
                let fill = if selected {
                    visuals.selection.bg_fill
                } else {
                    visuals.widgets.hovered.weak_bg_fill
                };
                ui.painter().rect_filled(response.rect, 6., fill);
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        response.rect,
                        6.,
                        visuals.selection.stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
            let text_width = draw_record(
                ui,
                response.rect,
                action,
                action_label,
                title,
                &details,
                &score_text,
                &coverage,
            );
            let mut response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.hovered()
                && [
                    (title, theme::title_font(16.)),
                    (&details, egui::FontId::proportional(12.)),
                ]
                .into_iter()
                .any(|(text, font)| {
                    ui.painter()
                        .layout_no_wrap(text.to_owned(), font, ui.visuals().text_color())
                        .size()
                        .x
                        > text_width
                })
            {
                response = response.on_hover_text(format!("{title}\n{details}"));
            }
            open = response.clicked();
            if !a.desk.multi {
                let clicked = if d.deleted {
                    deletion::text_button(ui, a.prefs.english, true).clicked()
                } else {
                    deletion::post_button(ui, a.prefs.english, Some(title)).clicked()
                };
                if clicked {
                    deletion::doc(a, &d.id, title, d.deleted);
                }
            }
        });
    });
    if open {
        if !a.desk.multi {
            a.open(d.id.clone());
        } else if let Some(index) = a.desk.chosen.iter().position(|entry| entry.0 == d.id) {
            a.desk.chosen.remove(index);
        } else {
            a.desk.chosen.push((d.id.clone(), d.kind, title.to_owned()));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_record(
    ui: &egui::Ui,
    rect: egui::Rect,
    action: Option<Action>,
    label: &str,
    title: &str,
    details: &str,
    score: &str,
    coverage: &str,
) -> f32 {
    let (fill, ink) = action_colors(action, ui.visuals().dark_mode);
    let badge_width = if action.is_some() { 49. } else { 80. };
    let badge =
        egui::Rect::from_min_size(rect.min + egui::vec2(8., 13.), egui::vec2(badge_width, 25.));
    ui.painter().rect_filled(badge, 5., fill);
    ui.painter().text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        label,
        theme::title_font(12.),
        ink,
    );
    let wide = rect.width() >= 405.;
    let score_column = wide && !score.is_empty();
    let left = badge.right() + 12.;
    let right = rect.right() - if score_column { 138. } else { 9. };
    let strip = |top, bottom, x0, x1| {
        egui::Rect::from_min_max(
            egui::pos2(x0, rect.top() + top),
            egui::pos2(x1, rect.top() + bottom),
        )
    };
    let visuals = ui.visuals();
    theme::single_line(
        ui,
        strip(9., 31., left, right),
        title,
        theme::title_font(16.),
        visuals.text_color(),
    );
    theme::single_line(
        ui,
        strip(32., 51., left, right),
        details,
        egui::FontId::proportional(12.),
        visuals.weak_text_color(),
    );
    if score_column {
        let x0 = rect.right() - 130.;
        theme::single_line(
            ui,
            strip(9., 31., x0, rect.right() - 7.),
            score,
            theme::title_font(17.),
            visuals.text_color(),
        );
        theme::single_line(
            ui,
            strip(32., 51., x0, rect.right() - 7.),
            coverage,
            egui::FontId::proportional(12.),
            visuals.weak_text_color(),
        );
    } else if !score.is_empty() {
        theme::single_line(
            ui,
            strip(50., 70., left, right),
            format!("{score}  ·  {coverage}"),
            theme::title_font(12.),
            ink,
        );
    }
    right - left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Filter,
        database::Database,
        decision_process::QuestionnaireTemplates,
        domain::{Document, Stock},
    };

    #[test]
    fn new_decision_from_typed_company_filter_keeps_custom_questionnaire() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let db = Database::open(temp.path())?;
        let stock = Stock {
            name: "가온소재".into(),
            ..Stock::default()
        };
        db.save_stock(&stock)?;
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut a = Atlas::new(&cc, db);
        a.stocks.push(stock.clone());
        a.navigate(crate::app::Page::Documents(Kind::Decision));
        a.filter.stock = Some(stock.id.clone());
        a.filter.decision = DecisionFilter::Action(Action::Buy);
        let mut questions = QuestionnaireTemplates::default_questions(Action::Buy).to_vec();
        questions[0].title = "수주잔고와 단가 검증".into();
        questions[0].weight = 25;
        a.prefs
            .layout
            .decision_templates
            .set_questions(Action::Buy, questions)?;

        start(&mut a, Action::Buy);

        let document = a.editor.as_ref().unwrap();
        assert_eq!(document.stock_ids, [stock.id]);
        let process = document.decision_process.as_ref().unwrap();
        assert_eq!(process.action, Some(Action::Buy));
        let buy_question = &process.assessment(Action::Buy).questions(Action::Buy)[0];
        assert_eq!(buy_question.title, "수주잔고와 단가 검증");
        assert_eq!(buy_question.weight, 25);
        assert!(!a.desk.focus_body);
        Ok(())
    }

    #[test]
    fn action_filter_applies_before_pagination_and_retains_legacy_records() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let mut db = Database::open(temp.path())?;
        let stock = Stock {
            name: "가온소재".into(),
            ..Stock::default()
        };
        db.save_stock(&stock)?;
        let mut legacy = Document::new(Kind::Decision);
        legacy.title = "이전 판단 기록".into();
        legacy.date = "2025-01-01".into();
        legacy.stock_ids = vec![stock.id.clone()];
        legacy.decision_process = None;
        db.save_document(&legacy, "기존 형식")?;
        let mut buy = Document::new(Kind::Decision);
        buy.title = "매수 근거 평가".into();
        buy.date = "2025-01-02".into();
        buy.stock_ids = vec![stock.id.clone()];
        let question = &Action::Buy.questions()[0];
        let mut process = DecisionProcess {
            action: Some(Action::Buy),
            ..Default::default()
        };
        process
            .assessment_mut(Action::Buy)
            .answer_mut(question.id)
            .score = Some(3);
        buy.decision_process = Some(process);
        db.save_document(&buy, "평가 편집")?;
        for n in 0..60 {
            let mut hold = Document::new(Kind::Decision);
            hold.title = format!("최근 보유 검토 {n}");
            hold.date = "2025-02-01".into();
            hold.stock_ids = vec![stock.id.clone()];
            hold.decision_process = Some(DecisionProcess {
                action: Some(Action::Hold),
                ..Default::default()
            });
            db.save_document(&hold, "보유 근거")?;
        }
        let mut filter = Filter {
            kind: Some(Kind::Decision),
            stock: Some(stock.id.clone()),
            chronological: true,
            ..Default::default()
        };
        let all = db.list_view(&filter, None)?;
        assert_eq!(all.len(), 60);
        assert!(all.iter().all(|row| row.id != buy.id));
        filter.decision = DecisionFilter::Action(Action::Buy);
        let buys = db.list_view(&filter, None)?;
        assert_eq!(buys.len(), 1);
        assert_eq!(buys[0].stock_names, stock.name);
        let summary = buys[0].decision.as_ref().unwrap();
        assert_eq!(summary.action, Some(Action::Buy));
        assert_eq!(summary.earned, question.points(3));
        assert_eq!(summary.answered, 1);
        assert_eq!(summary.possible, 100);
        filter.decision = DecisionFilter::Unclassified;
        let unclassified = db.list_view(&filter, None)?;
        assert_eq!(unclassified.len(), 1);
        assert_eq!(unclassified[0].id, legacy.id);
        assert!(unclassified[0].decision.is_none());
        Ok(())
    }
}

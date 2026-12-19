use crate::{
    app::Atlas,
    decision_process::{
        Action, Assessment, DecisionProcess, QuestionSpec, ScoreSummary, MAX_SCORE,
    },
    domain::Document,
    stock_suggest, theme,
};
use chrono::NaiveDate;
use eframe::egui::{self, Color32, RichText, Stroke};

const BANDS: [Color32; 6] = [
    Color32::from_rgb(216, 76, 92),
    Color32::from_rgb(231, 124, 86),
    Color32::from_rgb(222, 159, 67),
    Color32::from_rgb(210, 183, 78),
    Color32::from_rgb(126, 176, 92),
    Color32::from_rgb(43, 161, 114),
];

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui, d: &mut Document) -> bool {
    stock_context(a, ui, d);
    let stock_count = d.stock_ids.len();
    let can_snapshot = stock_count == 1
        && a.stocks
            .iter()
            .any(|stock| !stock.deleted && d.stock_ids[0] == stock.id)
        && NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").is_ok()
        && !d.deleted;
    let jump_to_total = ui
        .horizontal_wrapped(|ui| {
            action_picker(ui, &mut d.decision_process);
            let Some((process, action)) = d
                .decision_process
                .as_ref()
                .and_then(|process| process.action.map(|action| (process, action)))
            else {
                return false;
            };
            let summary = process.assessment(action).summary(action);
            ui.link(format!("{}  ↓", total_text(summary)))
                .on_hover_text("종합 점수와 저장으로 이동")
                .clicked()
        })
        .inner;
    let Some((process, action)) = d
        .decision_process
        .as_mut()
        .and_then(|process| process.action.map(|action| (process, action)))
    else {
        ui.weak("검토할 행동을 선택하세요.");
        return false;
    };
    let assessment = process.assessment_mut(action);
    let questions = assessment.questions(action).to_vec();
    ui.weak("0 높은 위험  ·  5 낮은 위험");
    for questions in questions.chunk_by(|a, b| a.group == b.group) {
        if !questions[0].group.trim().is_empty() {
            ui.add_space(4.);
            ui.label(theme::headline(&questions[0].group, 15.).weak());
        }
        for question in questions {
            question_row(ui, question, assessment);
        }
    }

    let total = summary_card(ui, assessment.summary(action));
    if jump_to_total {
        total.scroll_to_me(Some(egui::Align::Center));
    }
    let has_plan = !assessment.conclusion.is_empty()
        || !assessment.recheck_condition.is_empty()
        || !assessment.review_date.is_empty();
    egui::CollapsingHeader::new("실행 계획과 다음 확인")
        .id_salt(("decision-plan", &d.id, action.key()))
        .default_open(has_plan)
        .show(ui, |ui| plan_fields(ui, &d.id, action, assessment));

    if !assessment.last_snapshot.is_empty() {
        egui::CollapsingHeader::new("사후 검증")
            .id_salt(("decision-outcomes", &d.id, action.key()))
            .show(ui, |ui| {
                for review in &assessment.reviews {
                    outcome(ui, review);
                }
                let key = ui.make_persistent_id(("observation", &d.id, action.key()));
                let cause_key = key.with("cause");
                let mut category = ui
                    .data(|data| data.get_temp::<String>(cause_key))
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt(cause_key)
                    .selected_text(if category.is_empty() {
                        "원인 분류 (선택)"
                    } else {
                        &category
                    })
                    .show_ui(ui, |ui| {
                        for cause in [
                            "",
                            "정보 부족",
                            "산업 전망",
                            "기업 실적 추정",
                            "밸류에이션",
                            "시장 환경 변화",
                            "투자 시점",
                            "실행·감정적 판단",
                        ] {
                            if ui
                                .selectable_value(
                                    &mut category,
                                    cause.to_owned(),
                                    if cause.is_empty() { "미분류" } else { cause },
                                )
                                .changed()
                            {
                                ui.data_mut(|data| data.insert_temp(cause_key, category.clone()));
                            }
                        }
                    });
                if let Some(expected) = &assessment.snapshot_conclusion {
                    if !expected.is_empty() {
                        ui.label(format!("저장한 예상 · {expected}"));
                    }
                }
                if !assessment.snapshot_market.is_empty() {
                    ui.weak(&assessment.snapshot_market);
                }
                let mut observed = ui
                    .data(|data| data.get_temp::<String>(key))
                    .unwrap_or_default();
                if ui
                    .add(
                        egui::TextEdit::multiline(&mut observed)
                            .hint_text("실제로 확인한 결과와 출처"),
                    )
                    .changed()
                {
                    ui.data_mut(|data| data.insert_temp(key, observed.clone()));
                }
                if ui
                    .add_enabled(
                        !observed.trim().is_empty(),
                        egui::Button::new("검증 기록 추가"),
                    )
                    .clicked()
                {
                    assessment.reviews.push(crate::decision_process::Outcome {
                        recorded: crate::domain::now(),
                        snapshot: assessment.last_snapshot.clone(),
                        expectation: assessment.snapshot_conclusion.clone().unwrap_or_default(),
                        observed,
                        category,
                        market: assessment.snapshot_market.clone(),
                    });
                    ui.data_mut(|data| {
                        data.remove::<String>(key);
                        data.remove::<String>(cause_key);
                    });
                }
            });
    }
    if !can_snapshot {
        ui.weak(if stock_count != 1 {
            "저장하려면 종목을 하나 연결하세요."
        } else if d.deleted {
            "삭제된 판단 기록입니다."
        } else {
            "연결 종목과 작성일을 확인하세요."
        });
    }
    ui.horizontal_wrapped(|ui| {
        let save = ui
            .add_enabled(
                can_snapshot && !a.desk.ime_preedit,
                theme::primary_button(ui, "판단 저장"),
            )
            .clicked();
        if !assessment.last_snapshot.is_empty() {
            snapshot_time(ui, &assessment.last_snapshot);
        }
        save
    })
    .inner
}

fn stock_context(a: &Atlas, ui: &mut egui::Ui, d: &mut Document) {
    let picker = ui.make_persistent_id(("decision-stock", &d.id));
    if let [id] = d.stock_ids.as_slice() {
        if let Some(stock) = a
            .stocks
            .iter()
            .find(|stock| &stock.id == id && !stock.deleted)
        {
            let name = if stock.ticker.is_empty() {
                stock.name.clone()
            } else {
                format!("{}  ·  {}", stock.name, stock.ticker)
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::headline("판단 대상 종목", 16.));
                theme::kind_label(ui, crate::domain::Kind::Decision, &name);
                if ui.small_button("연결 해제").clicked() {
                    d.stock_ids.clear();
                }
                date_field(ui, d);
            });
            return;
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::headline("판단 대상 종목", 16.));
        date_field(ui, d);
    });
    if d.stock_ids.len() > 1 {
        ui.weak("한 종목에 대한 판단을 기록하려면 다른 연결을 해제하세요.");
    }
    stock_suggest::links(
        ui,
        picker,
        &mut d.stock_ids,
        &a.stocks,
        a.desk.ime_preedit,
        a.prefs.english,
    );
}

fn date_field(ui: &mut egui::Ui, d: &mut Document) {
    ui.weak("작성일");
    ui.add(
        egui::TextEdit::singleline(&mut d.date)
            .id_salt(("decision-date", &d.id))
            .desired_width(106.)
            .hint_text("YYYY-MM-DD"),
    );
}

fn action_picker(ui: &mut egui::Ui, process: &mut Option<DecisionProcess>) {
    let current = process.as_ref().and_then(|process| process.action);
    let mut clicked = None;
    for action in Action::ALL {
        if ui
            .add_sized(
                egui::vec2(72., 32.),
                egui::Button::new(theme::headline(action.label(), 15.))
                    .selected(current == Some(action)),
            )
            .clicked()
        {
            clicked = Some(action);
        }
    }
    if let Some(action) = clicked {
        process.get_or_insert_with(DecisionProcess::default).action = Some(action);
    }
}

fn question_row(ui: &mut egui::Ui, question: &QuestionSpec, assessment: &mut Assessment) {
    let before = assessment.answer(&question.id).cloned().unwrap_or_default();
    let mut answer = before.clone();
    ui.push_id(&question.id, |ui| {
        let width = ui.available_width();
        if width >= 475. {
            let gutter = 16.;
            let rating_width = 203.;
            let detail_width = width - rating_width - gutter;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gutter;
                ui.allocate_ui_with_layout(
                    egui::vec2(detail_width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(detail_width);
                        question_context(ui, question, &mut answer.note);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(rating_width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(rating_width);
                        rating(ui, question, &mut answer.score);
                    },
                );
            });
        } else {
            question_context(ui, question, &mut answer.note);
            rating(ui, question, &mut answer.score);
        }
        ui.separator();
    });
    if answer != before {
        if answer.score.is_none() && answer.note.is_empty() {
            assessment.answers.remove(&question.id);
        } else {
            *assessment.answer_mut(&question.id) = answer;
        }
    }
}

fn question_context(ui: &mut egui::Ui, question: &QuestionSpec, note: &mut String) {
    ui.label(theme::headline(&question.title, 16.));
    if !question.prompt.trim().is_empty() {
        ui.label(RichText::new(&question.prompt).size(14.).weak());
    }
    ui.add(
        egui::TextEdit::multiline(note)
            .id_salt("answer-note")
            .hint_text("코멘트 또는 근거")
            .desired_rows(1)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(8, 5)),
    );
}

fn rating(ui: &mut egui::Ui, question: &QuestionSpec, score: &mut Option<u8>) {
    let buttons = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        for value in 0..=MAX_SCORE {
            let selected = *score == Some(value);
            if ui
                .add_sized(
                    egui::vec2(24., 27.),
                    egui::Button::new(theme::headline(value.to_string(), 14.)).selected(selected),
                )
                .on_hover_text(score_label(value))
                .clicked()
            {
                *score = Some(value);
            }
        }
    };
    if ui.available_width() >= 185. {
        ui.horizontal(buttons);
    } else {
        ui.horizontal_wrapped(buttons);
    }
    let valid = score.filter(|score| *score <= MAX_SCORE);
    let color = valid.map_or(ui.visuals().weak_text_color(), |score| {
        band_ink(ui, usize::from(score))
    });
    ui.horizontal_wrapped(|ui| {
        let label = valid.map_or_else(
            || format!("미평가 · 배점 {}점", question.weight),
            |score| {
                format!(
                    "{} · {}/{}점",
                    score_label(score),
                    question.points(score),
                    question.weight
                )
            },
        );
        ui.colored_label(color, label);
        if score.is_some()
            && ui
                .small_button("지우기")
                .on_hover_text("점수만 미평가로 되돌립니다.")
                .clicked()
        {
            *score = None;
        }
    });
    let score = score
        .filter(|score| *score <= MAX_SCORE)
        .map(|score| f32::from(score) / f32::from(MAX_SCORE));
    gauge(ui, score, if score.is_some() { 1. } else { 0. }, 13.);
}

fn score_label(score: u8) -> &'static str {
    match score {
        0 => "높은 위험",
        1 => "위험 큼",
        2 => "주의 필요",
        3 => "보통 위험",
        4 => "위험 관리됨",
        _ => "낮은 위험",
    }
}

fn band_ink(ui: &egui::Ui, index: usize) -> Color32 {
    let rgb = if ui.visuals().dark_mode {
        [0xFF9AA6, 0xFFB091, 0xF6CD89, 0xF3D590, 0xB4E2AD, 0x83E4B8][index]
    } else {
        [0x9F2941, 0x984322, 0x815118, 0x765A11, 0x3A6528, 0x12694B][index]
    };
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn total_text(summary: ScoreSummary) -> String {
    let earned = if summary.answered == 0 {
        "—".into()
    } else {
        summary.earned.to_string()
    };
    format!("{earned} / {}점", summary.possible)
}

fn summary_card(ui: &mut egui::Ui, summary: ScoreSummary) -> egui::Response {
    let fill = ui.visuals().faint_bg_color;
    let width = ui.available_width();
    egui::Frame::new()
        .fill(fill)
        .stroke(ui.visuals().window_stroke)
        .corner_radius(10)
        .inner_margin(15)
        .show(ui, |ui| {
            ui.set_width((width - 30.).max(0.));
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::headline("종합 점수", 18.));
                ui.label(theme::headline(total_text(summary), 29.));
                ui.weak(format!("{} / {}개 평가", summary.answered, summary.total));
            });
            let max = f32::from(summary.possible.max(1));
            let ratio = (summary.answered > 0).then(|| f32::from(summary.earned) / max);
            gauge(ui, ratio, f32::from(summary.assessed_possible) / max, 21.);
            ui.horizontal(|ui| {
                ui.small("0 · 높은 위험");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.small(format!("{} · 낮은 위험", summary.possible));
                });
            });
            ui.horizontal_wrapped(|ui| {
                if summary.complete() {
                    let band = (ratio.unwrap_or_default() * f32::from(MAX_SCORE)).round() as u8;
                    ui.colored_label(band_ink(ui, usize::from(band)), score_label(band));
                } else if summary.answered == 0 {
                    ui.weak("미평가");
                } else {
                    ui.weak(format!(
                        "미평가 배점 {}점",
                        summary.possible.saturating_sub(summary.assessed_possible),
                    ));
                }
            });
        })
        .response
}

fn gauge(ui: &mut egui::Ui, position: Option<f32>, coverage: f32, height: f32) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    response.on_hover_text("빨강은 높은 위험, 초록은 낮은 위험, 회색은 미평가입니다.");
    if !ui.is_rect_visible(rect) || rect.width() < 13. {
        return;
    }
    let painter = ui.painter();
    let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), height * 0.56));
    let step = bar.width() / BANDS.len() as f32;
    let evaluated_x = egui::lerp(bar.x_range(), coverage.clamp(0., 1.));
    for (index, color) in BANDS.into_iter().enumerate() {
        let start = bar.left() + index as f32 * step + 1.;
        let end = start + step - 2.;
        let segment = egui::Rect::from_x_y_ranges(start..=end, bar.y_range());
        painter.rect_filled(segment, 3., ui.visuals().window_stroke.color);
        if evaluated_x > start {
            let evaluated =
                egui::Rect::from_x_y_ranges(start..=end.min(evaluated_x), bar.y_range());
            painter.rect_filled(evaluated, 3., color);
        }
    }
    if let Some(position) = position {
        let radius = height * 0.34;
        let x = egui::lerp(
            bar.left() + radius..=bar.right() - radius,
            position.clamp(0., 1.),
        );
        let neutral = if coverage < 1. {
            ui.visuals().text_color()
        } else {
            let band = (position.clamp(0., 1.) * f32::from(MAX_SCORE)).round() as usize;
            BANDS[band]
        };
        painter.circle(
            egui::pos2(x, bar.center().y),
            radius,
            neutral,
            Stroke::new(2_f32, ui.visuals().window_fill),
        );
    }
}

fn plan_fields(ui: &mut egui::Ui, document: &str, action: Action, assessment: &mut Assessment) {
    let id = (document, action.key());
    let hint = match action {
        Action::Buy => "매수 이유, 가격 범위, 최초 또는 추가 매수 비중을 기록하세요.",
        Action::Sell => "매도 이유, 일부 또는 전량 및 실행 조건을 기록하세요.",
        Action::Hold => "계속 보유할 이유와 허용 비중을 기록하세요.",
    };
    ui.label("실행 계획");
    ui.add(
        egui::TextEdit::multiline(&mut assessment.conclusion)
            .id_salt((id, "conclusion"))
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    );
    ui.label("판단을 바꿀 조건");
    ui.add(
        egui::TextEdit::multiline(&mut assessment.recheck_condition)
            .id_salt((id, "recheck"))
            .desired_rows(1)
            .desired_width(f32::INFINITY)
            .hint_text("어떤 공시, 가격, 수치 또는 사건이 나오면 판단을 다시 볼까요?"),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label("다음 검토일");
        ui.add(
            egui::TextEdit::singleline(&mut assessment.review_date)
                .id_salt((id, "review-date"))
                .desired_width(118.)
                .hint_text("YYYY-MM-DD"),
        );
        if !assessment.review_date.is_empty()
            && NaiveDate::parse_from_str(&assessment.review_date, "%Y-%m-%d").is_err()
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "검토일은 YYYY-MM-DD 형식입니다.",
            );
        }
    });
}

pub(crate) fn readout(ui: &mut egui::Ui, d: &Document) {
    let Some((process, action)) = d
        .decision_process
        .as_ref()
        .and_then(|p| p.action.map(|a| (p, a)))
    else {
        return;
    };
    ui.label(theme::headline(format!("{} 판단", action.label()), 17.));
    let primary = process.assessment(action);
    summary_card(ui, primary.summary(action));
    read_assessment(ui, action, primary);
    for alternative in Action::ALL
        .into_iter()
        .filter(|candidate| *candidate != action)
    {
        let assessment = process.assessment(alternative);
        if assessment.is_empty() {
            continue;
        }
        egui::CollapsingHeader::new(format!("{} 검토", alternative.label()))
            .id_salt(alternative.key())
            .show(ui, |ui| {
                summary_card(ui, assessment.summary(alternative));
                read_assessment(ui, alternative, assessment);
            });
    }
}

fn snapshot_time(ui: &mut egui::Ui, value: &str) {
    let time = chrono::DateTime::parse_from_rfc3339(value).map_or_else(
        |_| value.to_owned(),
        |time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        },
    );
    ui.weak(format!("최근 저장한 스냅샷  {time}"));
}

fn outcome(ui: &mut egui::Ui, review: &crate::decision_process::Outcome) {
    ui.weak(format!(
        "판단 {} · 검증 {}",
        review.snapshot, review.recorded
    ));
    if !review.expectation.is_empty() {
        ui.label(format!("당시 예상 · {}", review.expectation));
    }
    ui.label(format!("확인한 결과 · {}", review.observed));
    if !review.market.is_empty() {
        ui.small(&review.market);
    }
    if !review.category.is_empty() {
        ui.small(format!("기록한 원인 · {}", review.category));
    }
}

fn read_assessment(ui: &mut egui::Ui, action: Action, assessment: &Assessment) {
    for (label, text) in [
        ("판단 근거와 실행 계획", &assessment.conclusion),
        ("판단을 바꿀 조건", &assessment.recheck_condition),
        ("다음 검토일", &assessment.review_date),
        ("저장 시 확인 가능한 시세", &assessment.snapshot_market),
    ] {
        if !text.trim().is_empty() {
            ui.label(theme::headline(label, 14.));
            ui.label(text);
        }
    }
    if !assessment.last_snapshot.is_empty() {
        snapshot_time(ui, &assessment.last_snapshot);
    }
    for review in &assessment.reviews {
        outcome(ui, review);
    }
    if assessment.answers.is_empty() {
        return;
    }
    egui::CollapsingHeader::new("질문별 점수와 코멘트")
        .id_salt(("decision-review-answers", action.key()))
        .show(ui, |ui| {
            for question in assessment.questions(action) {
                let Some(answer) = assessment.answer(&question.id) else {
                    continue;
                };
                let score = answer.valid_score();
                if score.is_none() && answer.note.trim().is_empty() {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::headline(&question.title, 15.));
                    if let Some(score) = score {
                        ui.colored_label(
                            band_ink(ui, usize::from(score)),
                            format!(
                                "{score}/{MAX_SCORE} · {}/{}점",
                                question.points(score),
                                question.weight,
                            ),
                        );
                    } else {
                        ui.weak("미평가");
                    }
                });
                if !answer.note.trim().is_empty() {
                    ui.label(&answer.note);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database::Database, domain::Kind};

    fn render(
        ctx: &egui::Context,
        atlas: &mut Atlas,
        document: &mut Document,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(840., 2200.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(atlas, ui, document);
                });
            },
        )
    }

    fn locate(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
    }

    fn click(ctx: &egui::Context, atlas: &mut Atlas, document: &mut Document, label: &str) {
        let output = render(ctx, atlas, document, Vec::new());
        let pos = locate(&output, label).unwrap_or_else(|| panic!("missing UI label: {label}"));
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        render(
            ctx,
            atlas,
            document,
            vec![egui::Event::PointerMoved(pos), pointer(true)],
        );
        render(ctx, atlas, document, vec![pointer(false)]);
    }

    #[test]
    fn custom_question_score_updates_total_and_survives_switching_paths() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut atlas = Atlas::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Database::open(root.path()).unwrap(),
        );
        let mut custom = crate::decision_process::default_questions(Action::Buy)[0].clone();
        custom.title = "신규 공시 검토".into();
        custom.weight = 25;
        atlas
            .prefs
            .layout
            .decision_templates
            .set_questions(Action::Buy, vec![custom.clone()])
            .unwrap();
        atlas.new_document(Kind::Decision);
        let mut document = atlas.editor.take().unwrap();

        click(&ctx, &mut atlas, &mut document, "매수");
        let buy = render(&ctx, &mut atlas, &mut document, Vec::new());
        assert!(locate(&buy, &custom.title).is_some());
        assert!(locate(&buy, "— / 25점").is_some());
        click(&ctx, &mut atlas, &mut document, "코멘트 또는 근거");
        render(
            &ctx,
            &mut atlas,
            &mut document,
            vec![egui::Event::Text("공시를 확인했다".into())],
        );
        click(&ctx, &mut atlas, &mut document, "5");
        let process = document.decision_process.as_ref().unwrap();
        let asked = process.assessment(Action::Buy).questions(Action::Buy)[0].clone();
        let first_sell = process.assessment(Action::Sell).questions(Action::Sell)[0]
            .title
            .clone();
        let score = |document: &Document| {
            document
                .decision_process
                .as_ref()
                .unwrap()
                .assessment(Action::Buy)
                .answer(&asked.id)
                .and_then(|answer| answer.valid_score())
        };
        assert_eq!(score(&document), Some(5));
        assert!(locate(
            &render(&ctx, &mut atlas, &mut document, Vec::new()),
            "25 / 25점"
        )
        .is_some());

        click(&ctx, &mut atlas, &mut document, "매도");
        assert_eq!(
            document.decision_process.as_ref().unwrap().action,
            Some(Action::Sell)
        );
        assert!(locate(
            &render(&ctx, &mut atlas, &mut document, Vec::new()),
            &first_sell
        )
        .is_some());
        click(&ctx, &mut atlas, &mut document, "보유");
        assert_eq!(
            document.decision_process.as_ref().unwrap().action,
            Some(Action::Hold)
        );

        click(&ctx, &mut atlas, &mut document, "매수");
        assert_eq!(score(&document), Some(5));
        click(&ctx, &mut atlas, &mut document, "0");
        assert_eq!(score(&document), Some(0));
        assert!(locate(
            &render(&ctx, &mut atlas, &mut document, Vec::new()),
            "0 / 25점"
        )
        .is_some());
        click(&ctx, &mut atlas, &mut document, "지우기");
        assert_eq!(score(&document), None);
        assert!(locate(
            &render(&ctx, &mut atlas, &mut document, Vec::new()),
            "— / 25점"
        )
        .is_some());
        assert_eq!(
            document
                .decision_process
                .as_ref()
                .unwrap()
                .assessment(Action::Buy)
                .answer(&asked.id)
                .unwrap()
                .note,
            "공시를 확인했다",
        );
    }
}

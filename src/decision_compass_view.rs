//! 판단 나침반 화면: 변수별 질문 카드, 실시간 판정 게이지, 변수별 방향 막대와 결과 요약.
use crate::{
    decision_compass::{
        Badge, Compass, Factor, Prompt, Reading, Signal, EMOTION_ALERT, MAX_ANSWER, MIN_COVERAGE,
    },
    decision_engine::{DecisionCase, DecisionSnapshot, FinalAction},
    theme::{self, Palette},
    ui_audit,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind,
};
use std::f32::consts::PI;

/// Index of the result page after the factor steps.
pub(crate) const RESULT_STEP: usize = Factor::ALL.len();

pub(crate) enum Request {
    /// Use the verdict as the final action draft and continue in the final judgement.
    Apply(FinalAction, String),
    OpenDetail,
}

pub(crate) fn show(
    ui: &mut egui::Ui,
    colors: Palette,
    case: &mut DecisionCase,
    step: &mut usize,
    editable: bool,
    last: Option<&DecisionSnapshot>,
) -> Option<Request> {
    *step = (*step).min(RESULT_STEP);
    let reading = case.compass.reading(case.holding);
    stepper(ui, colors, &case.compass, step);
    ui.add_space(10.);
    let mut request = None;
    if *step == RESULT_STEP {
        egui::ScrollArea::vertical()
            .id_salt(("compass-result", &case.id))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                request = result(ui, colors, &reading, editable, last, step);
            });
        return request;
    }
    let factor = Factor::ALL[*step];
    let width = ui.available_width();
    if width >= 880. {
        let side = (width * 0.34).clamp(300., 380.);
        let gap = 18.;
        let main = width - side - gap;
        let height = ui.available_height().max(120.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(main, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(main);
                question_column(ui, colors, case, factor, editable, step, height);
            });
            ui.allocate_ui_with_layout(vec2(side, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(side);
                egui::ScrollArea::vertical()
                    .id_salt(("compass-live", &case.id))
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| live(ui, colors, &reading));
            });
        });
    } else {
        compact_live(ui, colors, &reading);
        ui.add_space(8.);
        let height = ui.available_height().max(120.);
        question_column(ui, colors, case, factor, editable, step, height);
    }
    request
}

/// Scrolling question cards with the step navigation pinned underneath, so
/// "next" stays in reach however long the factor's questions are.
fn question_column(
    ui: &mut egui::Ui,
    colors: Palette,
    case: &mut DecisionCase,
    factor: Factor,
    editable: bool,
    step: &mut usize,
    height: f32,
) {
    const NAVIGATION: f32 = 46.;
    egui::ScrollArea::vertical()
        .id_salt(("compass-questions", &case.id, *step))
        .max_height((height - NAVIGATION).max(80.))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Keep the cards clear of the scroll bar.
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    right: 14,
                    ..Default::default()
                })
                .show(ui, |ui| {
                    questions(ui, colors, &mut case.compass, factor, editable);
                    ui.add_space(4.);
                });
        });
    ui.add_space(6.);
    navigation(ui, step);
}

/// Draft reason for the final judgement, built from the verdict and its drivers.
fn reason(reading: &Reading) -> String {
    let verdict = reading.verdict().unwrap_or("판정 보류");
    let score = reading.score.unwrap_or_default();
    let mut text = format!(
        "판단 나침반 {score:+} · {verdict}. {}",
        reading.explanation()
    );
    let list = |positive| {
        reading
            .supporting(positive, 3)
            .iter()
            .map(|driver| format!("{} {}", driver.prompt.title, driver.answer()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for (label, positive) in [("매수 쪽 근거", true), ("매도 쪽 근거", false)] {
        let items = list(positive);
        if !items.is_empty() {
            text.push_str(&format!("\n{label}: {items}"));
        }
    }
    text
}

fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().hyperlink_color
}

/// Colour of an answer: red toward selling, green toward buying. For the
/// emotion check a strong feeling is the warning side.
fn tone(colors: Palette, factor: Factor, value: i8) -> Color32 {
    let value = if factor.directional() { value } else { -value };
    match value {
        ..=-2 => colors.negative,
        -1 => theme::tint(colors.negative, colors.muted, 0.45),
        0 => colors.muted,
        1 => theme::tint(colors.positive, colors.muted, 0.45),
        _ => colors.positive,
    }
}

fn zone_color(colors: Palette, accent: Color32, signal: Signal) -> Color32 {
    match signal {
        Signal::Sell => colors.negative,
        Signal::Reduce => theme::tint(colors.negative, colors.muted, 0.4),
        Signal::Hold => accent,
        Signal::Accumulate => theme::tint(colors.positive, colors.muted, 0.4),
        Signal::Buy => colors.positive,
    }
}

fn stepper(ui: &mut egui::Ui, colors: Palette, compass: &Compass, step: &mut usize) {
    let count = RESULT_STEP + 1;
    let width = ui.available_width();
    let height = 52.;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let slot = width / count as f32;
    let y = rect.top() + 15.;
    let x = |index: usize| rect.left() + slot * (index as f32 + 0.5);
    let accent = accent(ui);
    let visuals = ui.visuals().clone();
    let painter = ui.painter().clone();
    painter.line_segment(
        [pos2(x(0), y), pos2(x(count - 1), y)],
        Stroke::new(2_f32, colors.line),
    );
    let done = |index: usize| {
        let (answered, total) = compass.progress(Factor::ALL[index]);
        answered == total
    };
    for index in 1..count {
        if index <= RESULT_STEP && done(index - 1) {
            painter.line_segment(
                [pos2(x(index - 1), y), pos2(x(index), y)],
                Stroke::new(2_f32, theme::tint(colors.line, accent, 0.7)),
            );
        }
    }
    for index in 0..count {
        let center = pos2(x(index), y);
        let current = *step == index;
        let (answered, total) = if index < RESULT_STEP {
            compass.progress(Factor::ALL[index])
        } else {
            (0, 0)
        };
        let complete = index < RESULT_STEP && answered == total;
        let name = if index < RESULT_STEP {
            Factor::ALL[index].short()
        } else {
            "결과"
        };
        let area =
            Rect::from_center_size(pos2(center.x, rect.center().y), vec2(slot.min(88.), height));
        let response = ui.interact(area, ui.id().with(("compass-step", index)), Sense::click());
        if current {
            painter.circle_filled(center, 16., accent.gamma_multiply(0.18));
        } else if response.hovered() {
            painter.circle_filled(center, 15., visuals.widgets.hovered.weak_bg_fill);
        }
        if complete {
            painter.circle_filled(center, 10.5, accent);
            let ink = theme::ink_on(accent);
            painter.line_segment(
                [center + vec2(-4.5, 0.), center + vec2(-1.2, 3.4)],
                Stroke::new(1.8_f32, ink),
            );
            painter.line_segment(
                [center + vec2(-1.2, 3.4), center + vec2(4.8, -3.6)],
                Stroke::new(1.8_f32, ink),
            );
        } else {
            painter.circle_filled(center, 10.5, visuals.window_fill);
            let ring = if current || answered > 0 {
                accent
            } else {
                colors.line
            };
            painter.circle_stroke(center, 10.5, Stroke::new(1.5_f32, ring));
            if index == RESULT_STEP {
                painter.circle_filled(center, 3.5, ring);
            } else {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    (index + 1).to_string(),
                    FontId::proportional(11.),
                    if current { accent } else { colors.muted },
                );
            }
            if answered > 0 && total > 0 {
                // Partial progress as an arc around the ring.
                let sweep = 2. * PI * answered as f32 / total as f32;
                let points: Vec<Pos2> = (0..=24)
                    .map(|k| {
                        let angle = -PI / 2. + sweep * k as f32 / 24.;
                        center + 14. * vec2(angle.cos(), angle.sin())
                    })
                    .collect();
                painter.add(Shape::line(points, Stroke::new(2_f32, accent)));
            }
        }
        let font = if current {
            theme::title_font(12.5)
        } else {
            FontId::proportional(12.5)
        };
        painter.text(
            pos2(center.x, rect.bottom() - 9.),
            Align2::CENTER_CENTER,
            name,
            font,
            if current {
                visuals.strong_text_color()
            } else {
                colors.muted
            },
        );
        let label = format!("나침반 단계: {name}");
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, current, &label)
        });
        ui_audit::mark(ui, &response, &label, "tab");
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let response = if index < RESULT_STEP {
            response.on_hover_text(format!(
                "{} · {answered}/{total} 답변",
                Factor::ALL[index].label()
            ))
        } else {
            response.on_hover_text("판정과 근거 보기")
        };
        if response.clicked() {
            *step = index;
        }
    }
}

fn questions(
    ui: &mut egui::Ui,
    colors: Palette,
    compass: &mut Compass,
    factor: Factor,
    editable: bool,
) {
    let (answered, total) = compass.progress(factor);
    ui.horizontal(|ui| {
        ui.label(theme::headline(factor.label(), 22.));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{answered}/{total} 답변")).color(colors.muted));
            if factor.directional() {
                ui.label(
                    RichText::new(format!("판정 비중 {}%", factor.weight()))
                        .small()
                        .color(colors.muted),
                );
            }
        });
    });
    ui.label(RichText::new(factor.summary()).color(colors.muted));
    ui.add_space(10.);
    ui.add_enabled_ui(editable, |ui| {
        for (index, prompt) in factor.prompts().enumerate() {
            question(ui, colors, compass, prompt, index + 1, total);
            ui.add_space(10.);
        }
    });
}

fn question(
    ui: &mut egui::Ui,
    colors: Palette,
    compass: &mut Compass,
    prompt: &'static Prompt,
    index: usize,
    total: usize,
) {
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(18, 15))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.;
            ui.horizontal(|ui| {
                ui.label(theme::overline(ui, format!("질문 {index} / {total}")));
                if prompt.critical {
                    ui.label(theme::overline(ui, "핵심 질문").color(colors.negative));
                }
            });
            ui.label(theme::headline(prompt.question, 16.));
            ui.label(RichText::new(prompt.hint).small().color(colors.muted));
            ui.add_space(4.);
            let mut value = compass.answer(prompt.id);
            if scale(ui, colors, prompt, &mut value) {
                compass.set(prompt.id, value);
            }
            let note_id = ui.make_persistent_id(("compass-note", prompt.id));
            let stored = compass.notes.get(prompt.id).cloned().unwrap_or_default();
            let mut open = ui
                .data(|data| data.get_temp::<bool>(note_id))
                .unwrap_or(!stored.trim().is_empty());
            ui.horizontal(|ui| {
                if value.is_some() {
                    let clear = ui.small_button("답 지우기");
                    ui_audit::mark_scrolled(
                        ui,
                        &clear,
                        &format!("{} 답 지우기", prompt.title),
                        "button",
                    );
                    if clear.clicked() {
                        compass.set(prompt.id, None);
                    }
                }
                if !open && ui.small_button("근거 메모").clicked() {
                    open = true;
                }
            });
            if open {
                let mut text = stored.clone();
                let response = ui.add(
                    theme::field(&mut text)
                        .hint_text("이 답의 근거 · 자료, 수치, 날짜")
                        .desired_width(f32::INFINITY)
                        .char_limit(2000),
                );
                ui_audit::mark_scrolled(
                    ui,
                    &response,
                    &format!("{} 메모", prompt.title),
                    "textbox",
                );
                if text != stored {
                    if text.trim().is_empty() {
                        compass.notes.remove(prompt.id);
                    } else {
                        compass.notes.insert(prompt.id.to_owned(), text);
                    }
                }
            }
            ui.data_mut(|data| data.insert_temp(note_id, open));
        });
}

/// Five-step answer scale. Returns true when the answer changed.
fn scale(ui: &mut egui::Ui, colors: Palette, prompt: &Prompt, value: &mut Option<i8>) -> bool {
    let width = ui.available_width();
    let gap = 6.;
    let cell = ((width - gap * 4.) / 5.).max(40.);
    let font = FontId::proportional(13.);
    let galleys: Vec<_> = prompt
        .scale
        .iter()
        .map(|label| {
            ui.painter().layout(
                label.to_string(),
                font.clone(),
                Color32::PLACEHOLDER,
                cell - 14.,
            )
        })
        .collect();
    let text_height = galleys.iter().map(|g| g.size().y).fold(0., f32::max);
    let height = (text_height + 20.).max(42.);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let enabled = ui.is_enabled();
    let visuals = ui.visuals().clone();
    let mut changed = false;
    for (index, galley) in galleys.into_iter().enumerate() {
        let answer = index as i8 - MAX_ANSWER;
        let area = Rect::from_min_size(
            pos2(rect.left() + index as f32 * (cell + gap), rect.top()),
            vec2(cell, height),
        );
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(
            area,
            ui.id().with(("compass-answer", prompt.id, index)),
            sense,
        );
        let selected = *value == Some(answer);
        let color = tone(colors, prompt.factor, answer);
        let (fill, stroke, ink) = if selected {
            (color, Stroke::new(1_f32, color), theme::ink_on(color))
        } else if enabled && (response.hovered() || response.has_focus()) {
            (
                visuals.widgets.hovered.weak_bg_fill,
                Stroke::new(1_f32, color),
                visuals.strong_text_color(),
            )
        } else {
            (
                visuals.widgets.inactive.weak_bg_fill,
                visuals.widgets.inactive.bg_stroke,
                visuals.widgets.inactive.fg_stroke.color,
            )
        };
        let painter = ui.painter();
        painter.rect(area, 8., fill, stroke, StrokeKind::Inside);
        if !selected {
            painter.circle_filled(area.left_top() + vec2(9., 9.), 2.6, color);
        }
        let size = galley.size();
        painter.galley(area.center() - size / 2., galley, ink);
        if response.has_focus() {
            painter.rect_stroke(
                area.expand(2.),
                9.,
                visuals.selection.stroke,
                StrokeKind::Outside,
            );
        }
        let label = prompt.scale[index];
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, selected, label)
        });
        ui_audit::mark_scrolled(
            ui,
            &response,
            &format!("{} · {label}", prompt.title),
            "radio",
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *value = if selected { None } else { Some(answer) };
            changed = true;
        }
    }
    changed
}

fn navigation(ui: &mut egui::Ui, step: &mut usize) {
    let width = ui.available_width();
    let row = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 34.), row, |ui| {
        if *step > 0 {
            let back = ui.add(egui::Button::new("‹ 이전").min_size(vec2(0., 32.)));
            ui_audit::mark_scrolled(ui, &back, "이전 질문", "button");
            if back.clicked() {
                *step -= 1;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if *step + 1 >= RESULT_STEP {
                "결과 보기 ›".to_owned()
            } else {
                format!("다음 · {} ›", Factor::ALL[*step + 1].label())
            };
            let next = theme::primary(ui, &label);
            ui_audit::mark(ui, &next, "다음 질문 단계", "button");
            if next.clicked() {
                *step += 1;
            }
        });
    });
}

fn live(ui: &mut egui::Ui, colors: Palette, reading: &Reading) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::overline(ui, "지금까지의 판정"));
        gauge(ui, colors, reading, ui.available_width());
        ui.add_space(4.);
        ui.separator();
        ui.label(theme::overline(ui, "변수별 방향"));
        factor_bars(ui, colors, reading);
        ui.add_space(6.);
        emotion_meter(ui, colors, reading);
        flags(ui, colors, reading);
    });
}

fn compact_live(ui: &mut egui::Ui, colors: Palette, reading: &Reading) {
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::overline(ui, "지금까지의 판정"));
                ui.label(
                    theme::headline(verdict_text(reading), 15.).color(verdict_color(
                        colors,
                        accent(ui),
                        reading,
                    )),
                );
                if let Some(score) = reading.score {
                    ui.label(RichText::new(format!("{score:+}")).color(colors.muted));
                }
                if reading.emotional() {
                    ui.label(
                        RichText::new("감정 과열")
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                if !reading.red_flags.is_empty() {
                    ui.label(
                        RichText::new("핵심 위험 신호")
                            .small()
                            .color(colors.negative),
                    );
                }
            });
            spectrum(ui, colors, reading.badge(), ui.available_width(), 10.);
        });
}

fn verdict_text(reading: &Reading) -> &'static str {
    if reading.score.is_none() {
        "답변을 기다리는 중"
    } else if reading.pending() {
        "판정 보류 · 답변 더 필요"
    } else {
        reading.verdict().unwrap_or("판정 보류")
    }
}

fn verdict_color(colors: Palette, accent: Color32, reading: &Reading) -> Color32 {
    match reading.signal {
        Some(signal) if !reading.pending() => zone_color(colors, accent, signal),
        _ => colors.muted,
    }
}

/// Semicircular gauge from sell (left) through hold (top) to buy (right).
fn gauge(ui: &mut egui::Ui, colors: Palette, reading: &Reading, width: f32) {
    let width = width.clamp(220., 440.);
    let radius = width * 0.40;
    let thickness = (radius * 0.13).clamp(10., 20.);
    // Room above the arc for the "보유" label.
    let label_band = 20.;
    let height = label_band + thickness / 2. + radius + 84.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let accent = accent(ui);
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect.expand(4.));
    let center = pos2(
        rect.center().x,
        rect.top() + label_band + thickness / 2. + radius,
    );
    let at = |score: f32, r: f32| {
        let angle = PI * (1. - (score + 100.) / 200.);
        center + vec2(r * angle.cos(), -r * angle.sin())
    };
    let active = reading.signal.filter(|_| !reading.pending());
    for signal in Signal::ALL {
        let (low, high) = signal.range();
        let (low, high) = (low as f32 + 1.2, high as f32 - 1.2);
        let points: Vec<Pos2> = (0..=24)
            .map(|k| at(low + (high - low) * k as f32 / 24., radius))
            .collect();
        let color = zone_color(colors, accent, signal);
        let alpha = match active {
            Some(chosen) if chosen == signal => 1.,
            Some(_) => 0.25,
            None => 0.4,
        };
        painter.add(Shape::line(
            points,
            Stroke::new(thickness, color.gamma_multiply(alpha)),
        ));
    }
    let label_font = theme::title_font(12.);
    painter.text(
        at(-100., radius) + vec2(0., thickness / 2. + 4.),
        Align2::CENTER_TOP,
        "매도",
        label_font.clone(),
        colors.negative,
    );
    painter.text(
        at(100., radius) + vec2(0., thickness / 2. + 4.),
        Align2::CENTER_TOP,
        "매수",
        label_font.clone(),
        colors.positive,
    );
    painter.text(
        at(0., radius + thickness / 2. + 3.),
        Align2::CENTER_BOTTOM,
        "보유",
        label_font,
        accent,
    );
    let ink = if reading.pending() {
        colors.muted
    } else {
        visuals.strong_text_color()
    };
    if let Some(score) = reading.score {
        let tip = at(score as f32, radius - thickness / 2. - 6.);
        painter.line_segment([center, tip], Stroke::new(3_f32, ink));
        painter.circle_filled(center, 7., ink);
        painter.circle_filled(center, 2.8, visuals.window_fill);
    } else {
        painter.circle_stroke(center, 7., Stroke::new(1.5_f32, colors.muted));
    }
    painter.text(
        center + vec2(0., 16.),
        Align2::CENTER_TOP,
        verdict_text(reading),
        theme::title_font(if reading.pending() { 17. } else { 24. }),
        verdict_color(colors, accent, reading),
    );
    let detail = match reading.score {
        Some(score) => format!(
            "점수 {score:+} · 판단 비중 {:.0}% 응답",
            reading.coverage * 100.
        ),
        None => "질문에 답하면 바늘이 움직입니다".into(),
    };
    painter.text(
        center + vec2(0., 50.),
        Align2::CENTER_TOP,
        detail,
        FontId::proportional(12.5),
        colors.muted,
    );
    response.on_hover_text(
        "매도(-100) ← 보유(0) → 매수(+100). 응답한 질문만 계산하며, 핵심 질문의 위험 신호는 판정을 비중 축소 이하로 제한합니다.",
    );
}

/// Slim five-zone bar with a marker, used in lists and narrow windows.
pub(crate) fn spectrum(
    ui: &mut egui::Ui,
    colors: Palette,
    badge: Option<Badge>,
    width: f32,
    height: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let accent = accent(ui);
    let painter = ui.painter_at(rect.expand(3.));
    let x = |score: f32| rect.left() + rect.width() * (score + 100.) / 200.;
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), (height * 0.5).max(4.)));
    for signal in Signal::ALL {
        let (low, high) = signal.range();
        let zone =
            Rect::from_x_y_ranges(x(low as f32) + 1.0..=x(high as f32) - 1.0, track.y_range());
        let active = badge.is_some_and(|b| !b.pending && b.signal == signal);
        let color = zone_color(colors, accent, signal);
        painter.rect_filled(
            zone,
            2.,
            color.gamma_multiply(if active { 1. } else { 0.3 }),
        );
    }
    if let Some(badge) = badge {
        let center = pos2(x(badge.score as f32), rect.center().y);
        let r = height * 0.5;
        let fill = if badge.pending {
            ui.visuals().window_fill
        } else {
            ui.visuals().strong_text_color()
        };
        painter.circle_filled(center, r, fill);
        painter.circle_stroke(
            center,
            r,
            Stroke::new(1.5_f32, ui.visuals().window_fill.gamma_multiply(0.9)),
        );
        if badge.pending {
            painter.circle_stroke(center, r - 1., Stroke::new(1.2_f32, colors.muted));
        }
    }
    response
}

fn factor_bars(ui: &mut egui::Ui, colors: Palette, reading: &Reading) {
    let visuals = ui.visuals().clone();
    let name_width = 76.;
    let value_width = 46.;
    let font = FontId::proportional(12.5);
    for (factor, score) in &reading.factors {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 24.), Sense::hover());
        let painter = ui.painter_at(rect);
        let y = rect.center().y;
        painter.text(
            pos2(rect.left(), y),
            Align2::LEFT_CENTER,
            factor.label(),
            font.clone(),
            visuals.text_color(),
        );
        let track = Rect::from_min_max(
            pos2(rect.left() + name_width, y - 4.),
            pos2(rect.right() - value_width, y + 4.),
        );
        painter.rect_filled(track, 4., visuals.widgets.inactive.weak_bg_fill);
        let mid = track.center().x;
        match score {
            Some(score) => {
                let end = mid + score * track.width() / 2.;
                let bar = Rect::from_x_y_ranges(mid.min(end)..=mid.max(end), track.y_range());
                let color = if *score >= 0. {
                    colors.positive
                } else {
                    colors.negative
                };
                painter.rect_filled(bar, 4., color);
                painter.text(
                    pos2(rect.right(), y),
                    Align2::RIGHT_CENTER,
                    format!("{:+}", (score * 100.).round() as i32),
                    theme::title_font(12.5),
                    color,
                );
            }
            None => {
                painter.text(
                    pos2(rect.right(), y),
                    Align2::RIGHT_CENTER,
                    "미응답",
                    font.clone(),
                    colors.muted,
                );
            }
        }
        painter.line_segment(
            [pos2(mid, rect.top() + 3.), pos2(mid, rect.bottom() - 3.)],
            Stroke::new(1_f32, colors.line),
        );
        response.on_hover_text(format!(
            "{} · 판정 비중 {}% · -100(매도 쪽) ~ +100(매수 쪽)",
            factor.label(),
            factor.weight()
        ));
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::hover());
    let painter = ui.painter_at(rect);
    let small = FontId::proportional(11.5);
    painter.text(
        pos2(rect.left() + name_width, rect.center().y),
        Align2::LEFT_CENTER,
        "← 매도 쪽",
        small.clone(),
        colors.muted,
    );
    painter.text(
        pos2(rect.right() - value_width, rect.center().y),
        Align2::RIGHT_CENTER,
        "매수 쪽 →",
        small,
        colors.muted,
    );
}

fn emotion_meter(ui: &mut egui::Ui, colors: Palette, reading: &Reading) {
    let warn = ui.visuals().warn_fg_color;
    ui.horizontal(|ui| {
        ui.label(theme::overline(ui, "감정 온도"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match reading.emotion {
                Some(value) => {
                    let (word, color) = if value >= EMOTION_ALERT {
                        ("과열", colors.negative)
                    } else if value >= 35 {
                        ("보통", warn)
                    } else {
                        ("차분", colors.positive)
                    };
                    ui.label(theme::headline(format!("{value} · {word}"), 13.).color(color));
                }
                None => {
                    ui.label(
                        RichText::new("감정 점검에 답하면 표시")
                            .small()
                            .color(colors.muted),
                    );
                }
            }
        });
    });
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 10.), Sense::hover());
    let painter = ui.painter_at(rect.expand(3.));
    let segments = 24;
    for k in 0..segments {
        let t = k as f32 / (segments - 1) as f32;
        let color = if t < 0.5 {
            theme::tint(colors.positive, warn, t * 2.)
        } else {
            theme::tint(warn, colors.negative, (t - 0.5) * 2.)
        };
        let left = rect.left() + rect.width() * k as f32 / segments as f32;
        let right = rect.left() + rect.width() * (k + 1) as f32 / segments as f32;
        painter.rect_filled(
            Rect::from_x_y_ranges(left..=right, rect.center().y - 3.0..=rect.center().y + 3.),
            0.,
            color.gamma_multiply(0.55),
        );
    }
    if let Some(value) = reading.emotion {
        let x = rect.left() + rect.width() * f32::from(value) / 100.;
        let center = pos2(x, rect.center().y);
        painter.circle_filled(center, 5.5, ui.visuals().strong_text_color());
        painter.circle_stroke(center, 5.5, Stroke::new(1.5_f32, ui.visuals().window_fill));
    }
}

fn callout(ui: &mut egui::Ui, color: Color32, title: &str, body: &str) {
    let fill = ui.visuals().window_fill;
    egui::Frame::new()
        .fill(theme::tint(fill, color, 0.10))
        .stroke(Stroke::new(1_f32, theme::tint(fill, color, 0.45)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.;
            ui.label(theme::headline(title, 13.5).color(color));
            ui.label(RichText::new(body).small());
        });
}

fn flags(ui: &mut egui::Ui, colors: Palette, reading: &Reading) {
    let warn = ui.visuals().warn_fg_color;
    if reading.emotional() {
        ui.add_space(6.);
        callout(
            ui,
            warn,
            "감정 온도가 높습니다",
            "결정을 하루 미루고 감정 점검 질문에 다시 답해 보세요. 판정 방향은 그대로 계산합니다.",
        );
    }
    for flag in &reading.red_flags {
        ui.add_space(6.);
        callout(
            ui,
            colors.negative,
            &format!("핵심 위험 신호 · {}", flag.title),
            &format!(
                "이 답이 있으면 판정은 '{}' 이하로 제한됩니다.",
                Signal::Reduce.label(reading.holding)
            ),
        );
    }
    if reading.score.is_some() && reading.pending() {
        ui.add_space(6.);
        callout(
            ui,
            colors.muted,
            "판정 보류",
            &format!(
                "판단 비중의 {:.0}% 이상 답하면 판정이 정해집니다. 지금 {:.0}%입니다.",
                MIN_COVERAGE * 100.,
                reading.coverage * 100.
            ),
        );
    }
}

fn result(
    ui: &mut egui::Ui,
    colors: Palette,
    reading: &Reading,
    editable: bool,
    last: Option<&DecisionSnapshot>,
    step: &mut usize,
) -> Option<Request> {
    let mut request = None;
    let accent = accent(ui);
    let wide = ui.available_width() >= 820.;
    if let Some(snapshot) = last {
        saved_judgement(ui, colors, reading, snapshot);
        ui.add_space(12.);
    }
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut verdict = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.label(theme::overline(ui, "나침반 판정"));
            ui.label(
                theme::headline(verdict_text(reading), 30.)
                    .color(verdict_color(colors, accent, reading)),
            );
            ui.label(
                RichText::new(match reading.holding {
                    Some(true) => "보유 중인 종목 기준",
                    Some(false) => "보유하지 않은 종목 기준",
                    None => "보유 여부를 고르면 판정 문구가 맞춰집니다",
                })
                .small()
                .color(colors.muted),
            );
            ui.label(reading.explanation());
            flags(ui, colors, reading);
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                let ready = editable && !reading.pending() && reading.signal.is_some();
                let label = "이 판정으로 최종 판단 작성";
                let response = ui.add_enabled(ready, theme::primary_button(ui, label));
                ui_audit::mark_scrolled(ui, &response, label, "button");
                if response.clicked() {
                    if let Some(signal) = reading.signal {
                        request = Some(Request::Apply(
                            signal.final_action(reading.holding),
                            reason(reading),
                        ));
                    }
                }
                let detail = ui.button("상세 검토 열기");
                ui_audit::mark_scrolled(ui, &detail, "상세 검토 열기", "button");
                if detail.clicked() {
                    request = Some(Request::OpenDetail);
                }
                let again = ui.button("질문 다시 보기");
                ui_audit::mark_scrolled(ui, &again, "질문 다시 보기", "button");
                if again.clicked() {
                    *step = 0;
                }
            });
            if reading.pending() {
                ui.label(
                    RichText::new(
                        "판정이 정해지면 최종 판단에 행동과 근거를 바로 옮길 수 있습니다.",
                    )
                    .small()
                    .color(colors.muted),
                );
            }
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 24.;
                ui.allocate_ui_with_layout(vec2(380., 0.), Layout::top_down(Align::Center), |ui| {
                    gauge(ui, colors, reading, 380.)
                });
                ui.vertical(|ui| verdict(ui));
            });
        } else {
            gauge(ui, colors, reading, ui.available_width());
            verdict(ui);
        }
    });
    ui.add_space(12.);
    let factors = |ui: &mut egui::Ui| {
        theme::panel(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::headline("변수별 방향", 17.));
            ui.label(
                RichText::new("막대가 오른쪽이면 매수 쪽, 왼쪽이면 매도 쪽으로 당기는 변수입니다.")
                    .small()
                    .color(colors.muted),
            );
            ui.add_space(4.);
            factor_bars(ui, colors, reading);
            ui.add_space(8.);
            emotion_meter(ui, colors, reading);
        });
    };
    let drivers = |ui: &mut egui::Ui| {
        theme::panel(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::headline("판정을 움직인 답", 17.));
            for (title, positive) in [("매수 쪽 근거", true), ("매도 쪽 근거", false)] {
                ui.add_space(6.);
                ui.label(theme::overline(ui, title));
                let items = reading.supporting(positive, 4);
                if items.is_empty() {
                    ui.label(
                        RichText::new("해당하는 답이 없습니다.")
                            .small()
                            .color(colors.muted),
                    );
                }
                for driver in items {
                    ui.horizontal(|ui| {
                        let color = if positive {
                            colors.positive
                        } else {
                            colors.negative
                        };
                        let (rect, _) = ui.allocate_exact_size(vec2(38., 18.), Sense::hover());
                        ui.painter().text(
                            rect.right_center(),
                            Align2::RIGHT_CENTER,
                            format!("{:+.0}", driver.points),
                            theme::title_font(13.),
                            color,
                        );
                        ui.label(theme::headline(driver.prompt.title, 13.5));
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                driver.prompt.factor.label(),
                                driver.answer()
                            ))
                            .small()
                            .color(colors.muted),
                        );
                    });
                }
            }
        });
    };
    if wide {
        ui.columns(2, |columns| {
            factors(&mut columns[0]);
            drivers(&mut columns[1]);
        });
    } else {
        factors(ui);
        ui.add_space(12.);
        drivers(ui);
    }
    ui.add_space(16.);
    request
}

/// The approved judgement, shown first when a finished review is reopened.
fn saved_judgement(
    ui: &mut egui::Ui,
    colors: Palette,
    reading: &Reading,
    snapshot: &DecisionSnapshot,
) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::overline(ui, "저장된 최종 판단"));
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::headline(snapshot.approval.action.label(), 18.));
            ui.label(
                RichText::new(crate::decision_workspace::local_timestamp(
                    &snapshot.approved_at,
                ))
                .color(colors.muted),
            );
        });
        if !snapshot.approval.reason.trim().is_empty() {
            ui.label(&snapshot.approval.reason);
        }
        let then = snapshot.case.compass.reading(snapshot.case.holding).score;
        match (then, reading.score) {
            (Some(then), Some(now)) => {
                ui.label(
                    RichText::new(format!(
                        "당시 나침반 {then:+} → 지금 {now:+} ({:+})",
                        now - then
                    ))
                    .color(colors.muted),
                );
            }
            (None, Some(now)) => {
                ui.label(
                    RichText::new(format!("당시에는 나침반 답이 없었습니다. 지금 {now:+}"))
                        .small()
                        .color(colors.muted),
                );
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_reason_names_verdict_and_both_sides() {
        let mut compass = Compass::default();
        for prompt in crate::decision_compass::PROMPTS
            .iter()
            .filter(|p| p.factor.directional())
        {
            compass.set(prompt.id, Some(1));
        }
        compass.set("val_level", Some(-2));
        let reading = compass.reading(Some(true));
        let text = reason(&reading);
        assert!(text.starts_with("판단 나침반 +"));
        assert!(text.contains(reading.verdict().unwrap()));
        assert!(text.contains("매도 쪽 근거: 가치 대비 가격 크게 고평가"));
        assert!(text.contains("매수 쪽 근거:"));
    }
}

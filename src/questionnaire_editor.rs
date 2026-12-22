use crate::{
    app::Atlas,
    decision_process::{
        default_questions, Action, QuestionSpec, QuestionnaireTemplates, MAX_QUESTIONS, MAX_WEIGHT,
        WEIGHT_STEP,
    },
    theme,
};
use eframe::egui::{self, Align, Button, Id, Layout, Modal, RichText, ScrollArea};

#[derive(Clone, Default)]
struct Draft {
    tab: usize,
    questions: [Vec<QuestionSpec>; 3],
    selected: [usize; 3],
    focus_title: bool,
    error: Option<String>,
}

fn draft_id() -> Id {
    Id::new("decision-questionnaire-draft")
}

pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<Draft>(draft_id()).is_some())
}

pub(crate) fn open(a: &Atlas, ctx: &egui::Context, action: Option<Action>) {
    if is_open(ctx) {
        return;
    }
    let questions =
        Action::ALL.map(|action| a.prefs.layout.decision_templates.questions(action).to_vec());
    let tab = Action::ALL
        .iter()
        .position(|item| Some(*item) == action)
        .unwrap_or_default();
    ctx.data_mut(|data| {
        data.insert_temp(
            draft_id(),
            Draft {
                tab,
                questions,
                ..Default::default()
            },
        );
    });
}

pub(crate) fn show(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut draft) = ctx.data_mut(|data| data.remove_temp::<Draft>(draft_id())) else {
        return;
    };
    let size = ctx.screen_rect().size();
    let width = (size.x - 56.).clamp(230., 760.);
    let modal = Modal::new(Id::new("decision-questionnaire-editor")).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(theme::headline(a.t("질문지 편집", "Edit questionnaires"), 24.));
        ui.label(a.t(
            "저장한 질문지는 새 투자 판단부터 적용됩니다. 기존 기록에는 당시 질문과 점수가 남습니다.",
            "Saved questions apply to new decisions. Earlier decisions keep their questions and scores.",
        ));
        ui.add_space(4.);
        ui.horizontal(|ui| {
            for (index, action) in Action::ALL.into_iter().enumerate() {
                if ui.selectable_value(&mut draft.tab, index, a.t(action.label(), action.label_en())).changed() {
                    draft.focus_title = false;
                }
            }
        });
        ui.separator();
        let compact = width < 570.;
        let body_height = (size.y - 220.).clamp(92., if compact { 575. } else { 430. });
        ScrollArea::vertical()
            .id_salt(("questionnaire-body", draft.tab))
            .max_height(body_height)
            .auto_shrink([false, true])
            .show(ui, |ui| edit_questions(a, ui, &mut draft, compact, body_height));
        ui.separator();
        if let Some(error) = &draft.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let save = ui
                .add_enabled(!a.desk.ime_preedit, theme::primary_button(ui, a.t("질문지 저장", "Save questions")))
                .clicked();
            let cancel = ui.button(a.t("취소", "Cancel")).clicked();
            (save, cancel)
        }).inner
    });
    let (save, cancel) = modal.inner;
    if save {
        match apply(&a.prefs.layout.decision_templates, &draft) {
            Ok(templates) => {
                if a.prefs.layout.decision_templates != templates {
                    a.prefs.layout.decision_templates = templates;
                    a.persist();
                }
                return;
            }
            Err((tab, message)) => {
                draft.tab = tab;
                draft.error = Some(message);
                if let Some(index) = draft.questions[tab]
                    .iter()
                    .position(|question| question.title.trim().is_empty())
                {
                    draft.selected[tab] = index;
                    draft.focus_title = true;
                }
            }
        }
    }
    let escape = !a.desk.ime_preedit
        && modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if !cancel && !escape {
        ctx.data_mut(|data| data.insert_temp(draft_id(), draft));
    }
}

fn apply(
    templates: &QuestionnaireTemplates,
    draft: &Draft,
) -> Result<QuestionnaireTemplates, (usize, String)> {
    let mut updated = templates.clone();
    for (tab, action) in Action::ALL.into_iter().enumerate() {
        let questions = &draft.questions[tab];
        if questions == default_questions(action) {
            updated.reset(action);
        } else if questions != templates.questions(action) {
            updated
                .set_questions(action, questions.clone())
                .map_err(|error| (tab, error.to_string()))?;
        }
    }
    Ok(updated)
}

fn edit_questions(a: &Atlas, ui: &mut egui::Ui, draft: &mut Draft, compact: bool, height: f32) {
    let tab = draft.tab;
    let questions = &mut draft.questions[tab];
    let selected = &mut draft.selected[tab];
    let focus_title = &mut draft.focus_title;
    let requested_focus = *focus_title;
    if compact {
        question_list(
            a,
            ui,
            tab,
            questions,
            selected,
            focus_title,
            (height * 0.33).clamp(75., 157.),
        );
        ui.separator();
        question_fields(a, ui, questions, selected, focus_title, requested_focus);
    } else {
        let list_width = (ui.available_width() * 0.37).min(276.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(list_width, height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(list_width);
                    question_list(
                        a,
                        ui,
                        tab,
                        questions,
                        selected,
                        focus_title,
                        (height - 85.).max(72.),
                    );
                },
            );
            ui.add_space(10.);
            ui.vertical(|ui| {
                question_fields(a, ui, questions, selected, focus_title, requested_focus)
            });
        });
    }
}

fn question_list(
    a: &Atlas,
    ui: &mut egui::Ui,
    tab: usize,
    questions: &mut Vec<QuestionSpec>,
    selected: &mut usize,
    focus_title: &mut bool,
    height: f32,
) {
    let total = questions
        .iter()
        .map(|question| u32::from(question.weight))
        .sum::<u32>();
    ui.label(theme::headline(a.t("질문 목록", "Questions"), 17.));
    ui.weak(if a.prefs.english {
        format!("{} questions · {total} points", questions.len())
    } else {
        format!("{}개 질문 · 총 {total}점", questions.len())
    });
    ScrollArea::vertical()
        .id_salt(("questionnaire-list", tab))
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, question) in questions.iter().enumerate() {
                let title = if question.title.trim().is_empty() {
                    a.t("제목 없는 질문", "Untitled question")
                } else {
                    &question.title
                };
                let points = if a.prefs.english {
                    format!("{} pts", question.weight)
                } else {
                    format!("{}점", question.weight)
                };
                ui.push_id(&question.id, |ui| {
                    let label = format!("{title}  ·  {points}");
                    let row = Button::new(label)
                        .selected(*selected == index)
                        .corner_radius(crate::theme::RADIUS_CONTROL)
                        .truncate();
                    let response = ui
                        .add_sized([ui.available_width(), 29.], row)
                        .on_hover_text(title);
                    if response.clicked() {
                        *selected = index;
                        *focus_title = false;
                    }
                    if *focus_title && *selected == index && !ui.is_rect_visible(response.rect) {
                        response.scroll_to_me(Some(Align::Center));
                    }
                });
            }
        });
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                questions.len() < MAX_QUESTIONS,
                Button::new(a.t("+ 질문 추가", "+ Add question")),
            )
            .clicked()
        {
            let group = questions
                .get(*selected)
                .map(|question| question.group.clone())
                .unwrap_or_default();
            let index = (*selected + 1).min(questions.len());
            questions.insert(index, QuestionSpec::new(group, "", "", WEIGHT_STEP * 2));
            *selected = index;
            *focus_title = true;
            ui.ctx().request_repaint();
        }
        if ui
            .button(a.t("기본 질문으로", "Restore default questions"))
            .clicked()
        {
            *questions = default_questions(Action::ALL[tab]).to_vec();
            *selected = 0;
            *focus_title = false;
        }
    });
}

fn question_fields(
    a: &Atlas,
    ui: &mut egui::Ui,
    questions: &mut Vec<QuestionSpec>,
    selected: &mut usize,
    focus_title: &mut bool,
    requested_focus: bool,
) {
    let len = questions.len();
    let Some(question) = questions.get_mut(*selected) else {
        return;
    };
    ui.label(theme::headline(
        a.t("선택한 질문", "Selected question"),
        17.,
    ));
    ui.label(a.t("질문 제목", "Title"));
    let title = ui.add(
        crate::theme::field(&mut question.title)
            .id_salt((&question.id, "title"))
            .hint_text(a.t(
                "예: 실적 변화의 근거",
                "Example: Evidence of earnings changes",
            ))
            .desired_width(f32::INFINITY),
    );
    if requested_focus && std::mem::take(focus_title) {
        title.request_focus();
    }
    ui.label(a.t("설명", "Details"));
    ui.add(
        crate::theme::area(&mut question.prompt)
            .id_salt((&question.id, "prompt"))
            .desired_width(f32::INFINITY)
            .desired_rows(4)
            .hint_text(a.t(
                "이 질문에서 확인할 내용을 적어 주세요.",
                "What should this question ask you to check?",
            )),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(a.t("배점", "Points"));
        if ui
            .add_enabled(question.weight > WEIGHT_STEP, Button::new("−"))
            .on_hover_text(a.t("5점 낮추기", "Subtract five points"))
            .clicked()
        {
            question.weight -= WEIGHT_STEP;
        }
        ui.label(RichText::new(question.weight.to_string()).strong());
        if ui
            .add_enabled(question.weight < MAX_WEIGHT, Button::new("+"))
            .on_hover_text(a.t("5점 높이기", "Add five points"))
            .clicked()
        {
            question.weight += WEIGHT_STEP;
        }
    });
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(*selected > 0, Button::new(a.t("↑ 위로", "↑ Move up")))
            .clicked()
        {
            questions.swap(*selected, *selected - 1);
            *selected -= 1;
        }
        if ui
            .add_enabled(
                *selected + 1 < len,
                Button::new(a.t("↓ 아래로", "↓ Move down")),
            )
            .clicked()
        {
            questions.swap(*selected, *selected + 1);
            *selected += 1;
        }
        if ui
            .add_enabled_ui(len > 1, |ui| {
                crate::deletion::icon(ui, a.t("질문 삭제", "Remove question")).clicked()
            })
            .inner
        {
            questions.remove(*selected);
            *selected = (*selected).min(len - 2);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_action_keeps_all_templates_unchanged() {
        let templates = QuestionnaireTemplates::default();
        let mut draft = Draft {
            questions: Action::ALL.map(|action| templates.questions(action).to_vec()),
            ..Draft::default()
        };
        draft.questions[0][0].title = "가치 판단".into();
        draft.questions[1][0].title = "  ".into();
        assert_eq!(apply(&templates, &draft).unwrap_err().0, 1);
        assert_eq!(
            templates.questions(Action::Buy),
            default_questions(Action::Buy)
        );

        draft.questions[1][0].title = "위험 점검".into();
        let updated = apply(&templates, &draft).unwrap();
        assert_eq!(updated.questions(Action::Buy)[0].title, "가치 판단");
        assert_eq!(updated.questions(Action::Sell)[0].title, "위험 점검");
        assert_eq!(
            updated.questions(Action::Hold),
            default_questions(Action::Hold)
        );
    }
}

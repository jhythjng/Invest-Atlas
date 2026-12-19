use chrono::{Local, NaiveDate};
use eframe::egui::{self, Color32, Stroke};
use serde::{Deserialize, Serialize};

use crate::{app::Atlas, theme};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketAssessment {
    pub score: Option<u8>,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketOutlook {
    pub rates: MarketAssessment,
    pub liquidity: MarketAssessment,
    pub politics: MarketAssessment,
    pub industry: MarketAssessment,
    pub updated_on: Option<NaiveDate>,
}

impl MarketOutlook {
    fn touch(&mut self) {
        self.updated_on = self
            .entries()
            .iter()
            .any(|field| field.score.is_some() || !field.note.trim().is_empty())
            .then(|| Local::now().date_naive());
    }

    fn entries(&self) -> [&MarketAssessment; 4] {
        [&self.rates, &self.liquidity, &self.politics, &self.industry]
    }

    fn entries_mut(&mut self) -> [&mut MarketAssessment; 4] {
        [
            &mut self.rates,
            &mut self.liquidity,
            &mut self.politics,
            &mut self.industry,
        ]
    }
}

fn names(english: bool) -> [&'static str; 4] {
    if english {
        ["Rates", "Liquidity", "Politics", "Industry"]
    } else {
        ["금리", "유동성", "정치", "산업"]
    }
}

const ZONES: [(&str, &str); 5] = [
    ("높은 위험", "High risk"),
    ("주의", "Caution"),
    ("중립", "Neutral"),
    ("안정", "Stable"),
    ("안전", "Safe"),
];
const BAND_COLORS: [Color32; 5] = [
    Color32::from_rgb(216, 76, 92),
    Color32::from_rgb(234, 137, 93),
    Color32::from_rgb(219, 176, 66),
    Color32::from_rgb(117, 173, 94),
    Color32::from_rgb(38, 151, 104),
];

fn band(score: u8) -> usize {
    usize::from((score / 20).min(4))
}

fn status_color(dark: bool, zone: usize) -> Color32 {
    let rgb = if dark {
        [0xFF9AA6, 0xFFB091, 0xF2D68C, 0xB4E2AD, 0x83E4B8][zone]
    } else {
        [0x9F2941, 0x984322, 0x765A11, 0x3A6528, 0x12694B][zone]
    };
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn score_card(
    ui: &mut egui::Ui,
    index: usize,
    assessment: &mut MarketAssessment,
    english: bool,
    composing: bool,
) -> bool {
    let title = names(english)[index];
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().window_stroke)
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(13, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            ui.label(theme::headline(title, 15.));
            let score = assessment.score.map(|value| value.min(100));
            ui.horizontal(|ui| {
                ui.set_min_height(34.);
                if let Some(score) = score {
                    let zone = band(score);
                    let color = status_color(ui.visuals().dark_mode, zone);
                    ui.label(theme::headline(score.to_string(), 26.).color(color));
                    ui.label(
                        egui::RichText::new(if english {
                            ZONES[zone].1
                        } else {
                            ZONES[zone].0
                        })
                        .color(color),
                    );
                } else {
                    ui.label(theme::headline("—", 25.).weak());
                    ui.small(if english { "Unrated" } else { "미평가" });
                }
            });
            gauge(ui, score, english);
            ui.add_space(2.);
            ui.separator();
            ui.small(if english {
                "My comment"
            } else {
                "내 코멘트"
            });
            let hint = if english {
                [
                    "How are rates affecting the market?",
                    "Where is liquidity moving?",
                    "Which policy changes matter?",
                    "What is changing in the industry?",
                ]
            } else {
                [
                    "금리 변화가 시장에 미치는 영향은?",
                    "자금 흐름에서 눈에 띄는 점은?",
                    "주목하고 있는 정책 변화는?",
                    "업종의 수요나 실적 흐름은?",
                ]
            };
            let id = egui::Id::new(("market-comment", index));
            let preedit = id.with("preedit");
            let mut note = ui
                .memory(|m| m.has_focus(id))
                .then(|| ui.data(|d| d.get_temp::<String>(preedit)))
                .flatten()
                .unwrap_or_else(|| assessment.note.clone());
            let height = ui.text_style_height(&egui::TextStyle::Body) * 3. + 12.;
            let response = egui::ScrollArea::vertical()
                .id_salt(id.with("scroll"))
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut note)
                            .id(id)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .margin(egui::Margin::symmetric(6, 5))
                            .char_limit(240)
                            .hint_text(hint[index]),
                    )
                })
                .inner;
            if composing && response.has_focus() {
                ui.data_mut(|d| d.insert_temp(preedit, note));
            } else {
                ui.data_mut(|d| d.remove::<String>(preedit));
                if response.changed() && note != assessment.note {
                    assessment.note = note;
                    return true;
                }
            }
            false
        })
        .inner
}

fn gauge(ui: &mut egui::Ui, score: Option<u8>, english: bool) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 13.), egui::Sense::hover());
    response.on_hover_text(if english {
        "0 risk   50 neutral   100 safe"
    } else {
        "0 위험   50 중립   100 안전"
    });
    let painter = ui.painter();
    let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 6.));
    let step = bar.width() / BAND_COLORS.len() as f32;
    for (index, &color) in BAND_COLORS.iter().enumerate() {
        let start = bar.left() + step * index as f32;
        let segment = egui::Rect::from_min_max(
            egui::pos2(start + 1., bar.top()),
            egui::pos2(start + step - 1., bar.bottom()),
        );
        painter.rect_filled(
            segment,
            3.,
            if score.is_some() {
                color
            } else {
                ui.visuals().window_stroke.color
            },
        );
    }
    if let Some(score) = score {
        let x = egui::lerp(
            bar.left() + 5. ..=bar.right() - 5.,
            f32::from(score.min(100)) / 100.,
        );
        painter.circle(
            egui::pos2(x, bar.center().y),
            5.5,
            BAND_COLORS[band(score)],
            Stroke::new(1.8_f32, ui.visuals().window_fill),
        );
    }
}

pub fn panel(a: &mut Atlas, ui: &mut egui::Ui) {
    let english = a.prefs.english;
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let summary = a.prefs.layout.market_outlook.updated_on.map_or_else(
            || a.t("시장 평가 미작성", "Outlook not recorded").to_owned(),
            |date| format!("{} {date}", a.t("기준일", "As of")),
        );
        egui::CollapsingHeader::new(theme::headline(
            a.t("나의 시장 평가", "My market outlook"),
            19.,
        ))
        .id_salt("desk-market-outlook")
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(1200.));
            ui.horizontal(|ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, assessment) in names(english)
                        .into_iter()
                        .zip(a.prefs.layout.market_outlook.entries())
                    {
                        let score = assessment
                            .score
                            .map_or_else(|| "—".into(), |score| score.to_string());
                        ui.weak(format!("{name} {score}"));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(a.t("평가 편집", "Edit outlook")).clicked() {
                        open_editor(a, ui.ctx());
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.small(a.t(
                    "0 위험  ·  50 중립  ·  100 안전",
                    "0 risk  ·  50 neutral  ·  100 safe",
                ));
                if let Some(date) = a.prefs.layout.market_outlook.updated_on {
                    ui.separator();
                    ui.small(format!("{} {date}", a.t("갱신", "Updated")));
                }
            });
            let width = ui.available_width();
            let count = if width >= 700. {
                4
            } else if width >= 355. {
                2
            } else {
                1
            };
            let before = a.prefs.layout.market_outlook.clone();
            let mut entries = a.prefs.layout.market_outlook.entries_mut();
            let mut changed = false;
            for (r, row) in entries.chunks_mut(count).enumerate() {
                ui.columns(row.len(), |columns| {
                    for (c, (column, assessment)) in
                        columns.iter_mut().zip(row.iter_mut()).enumerate()
                    {
                        changed |= score_card(
                            column,
                            r * count + c,
                            assessment,
                            english,
                            a.desk.ime_preedit,
                        );
                    }
                });
            }
            if changed {
                remember_baseline(a, before);
                a.prefs.layout.market_outlook.touch();
                a.persist();
            }
            if let Some(previous) = a.prefs.layout.market_history.last() {
                ui.collapsing(
                    a.t("이전 평가와 비교", "Compare with previous outlook"),
                    |ui| {
                        if let Some(date) = previous.updated_on {
                            ui.weak(date.to_string());
                        }
                        for ((name, old), new) in names(english)
                            .into_iter()
                            .zip(previous.entries())
                            .zip(a.prefs.layout.market_outlook.entries())
                        {
                            let score = |entry: &MarketAssessment| {
                                entry.score.map_or("—".to_owned(), |v| v.to_string())
                            };
                            ui.label(format!("{name}    {} → {}", score(old), score(new)));
                            if old.note != new.note && !old.note.is_empty() {
                                ui.weak(&old.note);
                            }
                        }
                    },
                );
            }
        })
        .header_response
        .on_hover_text(&summary);
        ui.weak(summary);
    });
    editor(a, ui.ctx());
}

fn remember_baseline(a: &mut Atlas, before: MarketOutlook) {
    let Some(date) = before.updated_on else {
        return;
    };
    let history = &mut a.prefs.layout.market_history;
    if history.last().and_then(|entry| entry.updated_on) != Some(date) {
        history.push(before);
        if history.len() > 366 {
            history.remove(0);
        }
    }
}

fn draft_id() -> egui::Id {
    egui::Id::new("market-outlook-draft")
}

pub fn is_editing(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<MarketOutlook>(draft_id()).is_some())
}

pub fn open_editor(a: &Atlas, ctx: &egui::Context) {
    ctx.data_mut(|data| {
        if data.get_temp::<MarketOutlook>(draft_id()).is_none() {
            data.insert_temp(draft_id(), a.prefs.layout.market_outlook.clone());
        }
    });
}

fn editor(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut draft) = ctx.data(|data| data.get_temp::<MarketOutlook>(draft_id())) else {
        return;
    };
    let english = a.prefs.english;
    let viewport = ctx.screen_rect();
    let dialog_width = (viewport.width() - 56.).min(590.);
    let modal = egui::Modal::new(egui::Id::new("edit-market-outlook")).show(ctx, |ui| {
        ui.set_width(dialog_width);
        ui.label(theme::headline(
            a.t("나의 시장 평가 편집", "Edit my market outlook"),
            23.,
        ));
        ui.label(a.t(
            "0 위험  ·  50 중립  ·  100 안전",
            "0 risk  ·  50 neutral  ·  100 safe",
        ));
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("market-outlook-editor")
            .max_height((viewport.height() - 146.).max(125.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let count = if ui.available_width() >= 460. { 2 } else { 1 };
                let mut entries = draft.entries_mut();
                let names = names(english);
                for (labels, row) in names.chunks(count).zip(entries.chunks_mut(count)) {
                    ui.columns(row.len(), |columns| {
                        for ((column, title), assessment) in
                            columns.iter_mut().zip(labels).zip(row.iter_mut())
                        {
                            edit_assessment(column, title, assessment, english);
                        }
                    });
                }
            });
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let save = theme::primary(ui, a.t("저장", "Save")).clicked();
            let cancel = ui.button(a.t("취소", "Cancel")).clicked();
            (save, cancel)
        })
        .inner
    });
    let (save, cancel) = modal.inner;
    let escape = modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if save || cancel || escape {
        ctx.data_mut(|data| data.remove::<MarketOutlook>(draft_id()));
        if save {
            for assessment in draft.entries_mut() {
                assessment.note = assessment.note.trim().to_owned();
                assessment.score = assessment.score.map(|value| value.min(100));
            }
            if draft != a.prefs.layout.market_outlook {
                remember_baseline(a, a.prefs.layout.market_outlook.clone());
                draft.touch();
                a.prefs.layout.market_outlook = draft;
                a.persist();
            }
        }
    } else {
        ctx.data_mut(|data| data.insert_temp(draft_id(), draft));
    }
}

fn edit_assessment(
    ui: &mut egui::Ui,
    title: &str,
    assessment: &mut MarketAssessment,
    english: bool,
) {
    egui::Frame::new()
        .stroke(ui.visuals().window_stroke)
        .corner_radius(8)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline(title, 16.));
                let label = if english {
                    "Clear assessment"
                } else {
                    "이 평가 삭제"
                };
                if (assessment.score.is_some() || !assessment.note.is_empty())
                    && crate::deletion::icon(ui, label).clicked()
                {
                    *assessment = MarketAssessment::default();
                }
            });
            let mut rated = assessment.score.is_some();
            if ui
                .checkbox(
                    &mut rated,
                    if english {
                        "Set a score"
                    } else {
                        "점수 입력"
                    },
                )
                .changed()
            {
                assessment.score = rated.then_some(50);
            }
            if let Some(score) = &mut assessment.score {
                ui.spacing_mut().slider_width = (ui.available_width() - 54.).clamp(40., 170.);
                ui.add(egui::Slider::new(score, 0..=100));
            }
            ui.add(
                egui::TextEdit::multiline(&mut assessment.note)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .char_limit(240)
                    .hint_text(if english {
                        "My assessment"
                    } else {
                        "내가 보는 현황"
                    }),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_scores_and_notes_round_trip_independently() {
        let mut outlook: MarketOutlook = serde_json::from_str("{}").unwrap();
        assert!(outlook.entries().iter().all(|field| field.score.is_none()));
        outlook.rates.score = Some(0);
        outlook.liquidity.score = Some(100);
        outlook.politics.note = "정책 발표 전까지 관망".to_owned();
        let encoded = serde_json::to_string(&outlook).unwrap();
        let decoded: MarketOutlook = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, outlook);
    }

    #[test]
    fn score_bands_cover_both_ends_and_neutral() {
        for (score, expected) in [
            (0, 0),
            (19, 0),
            (20, 1),
            (40, 2),
            (50, 2),
            (59, 2),
            (60, 3),
            (80, 4),
            (100, 4),
            (255, 4),
        ] {
            assert_eq!(band(score), expected);
        }
    }
}

use crate::{
    app::{Atlas, Command, Page},
    domain::{id, Template},
    theme::{self, Theme},
    workspace,
};
use eframe::egui;

struct SettingsGroup {
    title: (&'static str, &'static str),
    sections: &'static [(usize, &'static str, &'static str)],
}

// Keep section IDs compatible with saved settings and workspace shortcuts.
const GROUPS: [SettingsGroup; 3] = [
    SettingsGroup {
        title: ("작업 환경", "Workspace"),
        sections: &[
            (3, "일반", "General"),
            (0, "외관", "Appearance"),
            (9, "글꼴과 크기", "Fonts and size"),
            (4, "편집기", "Editor"),
            (5, "키보드 단축키", "Shortcuts"),
        ],
    },
    SettingsGroup {
        title: ("연구 도구", "Research"),
        sections: &[
            (6, "투자 분석", "Analysis"),
            (8, "AI 연결", "AI integration"),
        ],
    },
    SettingsGroup {
        title: ("데이터 관리", "Data management"),
        sections: &[
            (7, "데이터 및 저장", "Data and storage"),
            (1, "백업 및 복원", "Backup and restore"),
            (2, "고급", "Advanced"),
        ],
    },
];

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_sections() -> impl Iterator<Item = (usize, &'static str, &'static str)> {
    const IDS: [&str; 10] = [
        "appearance",
        "backup",
        "advanced",
        "general",
        "editor",
        "shortcuts",
        "analysis",
        "storage",
        "ai",
        "fonts",
    ];
    GROUPS
        .iter()
        .flat_map(|group| group.sections)
        .map(|&(index, ko, _)| (index, IDS[index], ko))
}

pub fn render(a: &mut Atlas, ui: &mut egui::Ui) {
    // A form keeps its width; on a wide screen it sits in the middle.
    theme::page(ui, 1240., |ui| body(a, ui));
}

fn body(a: &mut Atlas, ui: &mut egui::Ui) {
    let width = ui.available_width();
    crate::page_kit::header(
        ui,
        a.t("설정", "Settings"),
        a.t("작업 공간 설정", "Workspace settings"),
        "",
        |_| {},
    );
    ui.add_space(crate::page_kit::GAP - ui.spacing().item_spacing.y);
    if width >= 720. && ui.ctx().screen_rect().width() >= 1000. {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            let height = ui.available_height();
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(192., height), layout, |ui| {
                theme::panel(ui).inner_margin(10).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("settings-navigation")
                        .auto_shrink([false, true])
                        .show(ui, |ui| section_menu(a, ui));
                });
            });
            ui.allocate_ui_with_layout(ui.available_size(), layout, |ui| {
                section_panel(a, ui, true);
            });
        });
    } else {
        egui::ComboBox::from_id_salt("settings-navigation-compact")
            .width(ui.available_width().min(280.))
            .truncate()
            .selected_text(section_title(a))
            .show_ui(ui, |ui| section_menu(a, ui));
        section_panel(a, ui, false);
    }
}

pub(crate) fn section_title(a: &Atlas) -> &'static str {
    GROUPS
        .iter()
        .flat_map(|group| group.sections)
        .find(|(index, _, _)| *index == a.desk.settings_tab)
        .map(|(_, ko, en)| a.t(ko, en))
        .unwrap_or_else(|| a.t("설정", "Settings"))
}

fn section_menu(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.;
    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
    ui.visuals_mut().widgets.hovered.bg_stroke = egui::Stroke::NONE;
    for (position, group) in GROUPS.iter().enumerate() {
        if position > 0 {
            ui.add_space(8.);
            ui.separator();
        }
        ui.label(theme::overline(ui, a.t(group.title.0, group.title.1)));
        for &(index, ko, en) in group.sections {
            let label = a.t(ko, en);
            let selected = a.desk.settings_tab == index;
            let response = ui
                .add(
                    egui::Button::new(label)
                        .selected(selected)
                        .corner_radius(6)
                        .truncate()
                        .min_size(egui::vec2(ui.available_width(), 33.)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
            });
            if response.clicked() && !selected {
                a.desk.settings_tab = index;
                a.persist();
            }
        }
    }
}

fn section_panel(a: &mut Atlas, ui: &mut egui::Ui, show_title: bool) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width().min(1020.));
        if show_title {
            ui.label(theme::headline(section_title(a), 21.));
            ui.separator();
        }
        egui::ScrollArea::vertical()
            .id_salt(("settings-section", a.desk.settings_tab))
            .show(ui, |ui| {
                match a.desk.settings_tab {
                    0 => appearance(a, ui),
                    1 => backup(a, ui),
                    2 => advanced(a, ui),
                    3 => general(a, ui),
                    4 => editor(a, ui),
                    5 => {
                        workspace::shortcut_settings(a, ui);
                        ui.small("Ctrl+Shift+N  자료 수집   ·   Ctrl+Shift+T  닫은 탭 다시 열기");
                        ui.small("Ctrl+Shift+Enter  집중 작성");
                    }
                    6 => analysis(a, ui),
                    crate::font_settings::SECTION => crate::font_settings::section(a, ui),
                    7 => data(a, ui),
                    8 => {
                        row(
                            ui,
                            "AI 검토용 문서 내보내기",
                            "문서의 더보기 메뉴에서 AI 검토용 마크다운을 복사합니다.",
                            |ui| {
                                ui.label("클립보드 · 로컬");
                            },
                        );
                        crate::ui_audit::show(&mut a.ui_audit, ui);
                    }
                    _ => {}
                }
                ui.add_space(12.);
            });
    });
}

pub(crate) fn row(
    ui: &mut egui::Ui,
    label: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    let heading = |ui: &mut egui::Ui| {
        ui.label(egui::RichText::new(label).strong());
        ui.label(egui::RichText::new(description).small().weak());
    };
    // A line above every row but the first, so a section does not end on one.
    if ui.cursor().top() > ui.max_rect().top() + 1. {
        crate::page_kit::rule(ui);
    }
    ui.add_space(8.);
    let width = ui.available_width();
    if width >= 610. {
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            let gap = ui.spacing().item_spacing.x + 16.;
            let left = (width * 0.44).min(440.);
            ui.allocate_ui_with_layout(egui::vec2(left, 0.), layout, |ui| {
                ui.set_width(left);
                heading(ui);
            });
            ui.add_space(16.);
            // Controls keep their own width at the left of their column; a
            // justified column stretched every button across it.
            let right = width - left - gap;
            ui.allocate_ui_with_layout(egui::vec2(right, 0.), layout, |ui| {
                ui.set_width(right);
                control(ui);
            });
        });
    } else {
        heading(ui);
        ui.add_space(3.);
        control(ui);
    }
    ui.add_space(8.);
}

fn general(a: &mut Atlas, ui: &mut egui::Ui) {
    row(
        ui,
        "인터페이스 언어",
        "지원되는 메뉴와 레이블에 바로 적용합니다.",
        |ui| {
            if crate::theme::check(ui, &mut a.prefs.english, "English").changed() {
                a.persist();
            }
        },
    );
    row(
        ui,
        "홈 섹션",
        "홈에 표시할 정보와 순서를 조정합니다.",
        |ui| {
            workspace::navigation_settings(a, ui);
        },
    );
    row(
        ui,
        "탐색 메뉴",
        "사이드바는 홈 · 수집함 · 텔레 블로그 · 리서치 라이브러리 · 투자 서한 · 종목 · 테마 · 기록 · 의사결정 순서로 고정됩니다. 쓰지 않는 화면을 숨길 수 있습니다.",
        |ui| {
            ui.collapsing("화면 표시", |ui| {
                for hub in workspace::HUBS.iter().skip(1) {
                    ui.label(crate::theme::headline(hub.ko, 13.));
                    for &(ko, _, page) in hub.pages {
                        let mut visible = !a.prefs.hidden.contains(&page);
                        if crate::theme::check(ui, &mut visible, ko).changed() {
                            if visible {
                                a.prefs.hidden.retain(|item| item != &page);
                            } else {
                                a.prefs.hidden.push(page);
                            }
                            a.persist();
                        }
                    }
                    ui.add_space(4.);
                }
            });
        },
    );
}

fn appearance(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut changed = false;
    row(
        ui,
        "테마",
        "작업 공간의 배경과 텍스트 색상을 바꿉니다.",
        |ui| {
            let current = a.prefs.layout.theme;
            ui.horizontal_wrapped(|ui| {
                for theme in Theme::ALL {
                    if theme_swatch(ui, theme, theme == current).clicked() {
                        a.prefs.layout.theme = theme;
                    }
                }
            });
            if current != a.prefs.layout.theme {
                a.prefs.dark = a.prefs.layout.theme.is_dark();
                changed = true;
            }
        },
    );
    row(
        ui,
        "강조색",
        "현재 선택과 키보드 포커스에 적용합니다.",
        |ui| {
            ui.horizontal(|ui| {
                let color = crate::theme::palette(a.prefs.layout.theme).accent;
                let fallback = [color.r(), color.g(), color.b()];
                let mut accent = a.prefs.layout.accent.unwrap_or(fallback);
                if ui.color_edit_button_srgb(&mut accent).changed() {
                    a.prefs.layout.accent = Some(accent);
                    changed = true;
                }
                if a.prefs.layout.accent.is_some() && ui.small_button("기본 색상").clicked() {
                    a.prefs.layout.accent = None;
                    changed = true;
                }
            });
        },
    );
    let mut fonts = false;
    row(
        ui,
        "글꼴과 크기",
        "화면 글꼴 · 본문 글꼴 · 화면 크기 · 글자 크기는 한곳에서 바꿉니다. 보기 메뉴와 Ctrl+= · Ctrl+-로도 바꿀 수 있습니다.",
        |ui| {
            let summary = format!(
                "{} · {:.0}%",
                a.prefs
                    .layout
                    .fonts
                    .ui
                    .as_ref()
                    .map_or("Pretendard", |face| face.name.as_str()),
                crate::fonts::normalize_zoom(a.prefs.layout.zoom) * 100.
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(summary);
                fonts = ui.button("글꼴과 크기 설정 열기").clicked();
            });
        },
    );
    row(
        ui,
        "인스펙터",
        "문서 속성과 관련 자료를 오른쪽에 표시합니다.",
        |ui| {
            changed |= crate::theme::check(ui, &mut a.prefs.right_panel, "표시").changed();
        },
    );
    if changed {
        workspace::apply_layout(a, ui.ctx());
        a.persist();
    }
    if fonts {
        crate::font_settings::open_settings(a);
    }
}

fn theme_swatch(ui: &mut egui::Ui, theme: Theme, selected: bool) -> egui::Response {
    let response = ui.add_sized(
        [120., 63.],
        egui::Button::new("")
            .selected(selected)
            .corner_radius(crate::theme::RADIUS_CONTROL),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, theme.name())
    });
    let colors = crate::theme::palette(theme);
    let preview = egui::Rect::from_min_size(
        response.rect.left_top() + egui::vec2(8., 8.),
        egui::vec2(104., 27.),
    );
    let painter = ui.painter();
    painter.rect_filled(preview, 4., colors.rail);
    let page = preview.with_min_x(preview.left() + 23.);
    painter.rect_filled(page, 4., colors.canvas);
    for y in [8., 15.] {
        let line =
            egui::Rect::from_min_size(page.left_top() + egui::vec2(8., y), egui::vec2(32., 3.));
        painter.rect_filled(line, 1., if y == 8. { colors.accent } else { colors.line });
    }
    painter.text(
        response.rect.center_bottom() - egui::vec2(0., 8.),
        egui::Align2::CENTER_BOTTOM,
        theme.name(),
        crate::theme::title_font(12.),
        if selected {
            ui.visuals().hyperlink_color
        } else {
            ui.visuals().text_color()
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn editor(a: &mut Atlas, ui: &mut egui::Ui) {
    let layout = &mut a.prefs.layout;
    let mut changed = false;
    row(
        ui,
        "줄 간격",
        "본문 글자 크기에 대한 배율입니다. 문서와 리포트 요약 · 공시 본문 · 블로그 글에 함께 쓰입니다.",
        |ui| {
            changed |= crate::reading_tools::exact(
                ui,
                egui::Slider::new(&mut layout.line_spacing, 1.3..=2.2).fixed_decimals(2),
            )
            .changed();
        },
    );
    row(
        ui,
        "본문 너비",
        "글 한 줄이 차지하는 최대 너비입니다. 문서 · 리포트 요약 · 공시 본문 · 블로그 글이 함께 쓰고, 가득은 화면 폭을 모두 씁니다.",
        |ui| {
            let mut look = crate::reading_tools::Look::of(layout);
            if crate::reading_tools::width_row(ui, false, &mut look) {
                look.apply(layout);
                changed = true;
            }
        },
    );
    row(
        ui,
        "표시 밀도",
        "목록 및 탐색 요소의 여백을 조정합니다.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["조밀", "기본", "넓게"].iter().enumerate() {
                    changed |= ui
                        .selectable_value(&mut layout.density, i, *label)
                        .changed();
                }
            });
        },
    );
    row(
        ui,
        "화면 애니메이션",
        "패널과 메뉴에 짧은 전환을 사용합니다.",
        |ui| {
            changed |= crate::theme::check(ui, &mut layout.animations, "사용").changed();
        },
    );
    row(
        ui,
        "한국 시장 색상",
        "상승은 적색, 하락은 청색으로 표시합니다.",
        |ui| {
            changed |= crate::theme::check(ui, &mut layout.local_colors, "사용").changed();
        },
    );
    crate::page_kit::rule(ui);
    ui.add_space(8.);
    ui.label(theme::headline("리포트 시각화", 17.));
    ui.weak("그래프는 본문 너비에 맞추고 유형별 비율을 지킵니다. 이미지는 원본 비율입니다.");
    changed |= crate::document_viewer::visual_controls(ui, &mut a.prefs.layout.reader.visuals);
    let limit = &mut a.prefs.layout.reader.list_title_width;
    row(
        ui,
        "리포트 목록 제목 너비",
        "글로벌 인텔리전스, 텔레그램, 리서치 라이브러리 목록에 적용합니다. 자동은 창 너비에 맞춥니다.",
        |ui| {
            let mut auto = limit.is_none();
            if crate::theme::check(ui, &mut auto, "자동").changed() {
                *limit = (!auto).then_some(crate::writing::report_list::TITLE_WIDTH);
                changed = true;
            }
            if let Some(width) = limit {
                changed |= crate::reading_tools::exact(
                    ui,
                    egui::Slider::new(width, 280. ..=760.).step_by(20.).suffix(" px"),
                )
                .changed();
            }
        },
    );
    if changed {
        workspace::apply_layout(a, ui.ctx());
        a.persist();
    }
}

fn backup(a: &mut Atlas, ui: &mut egui::Ui) {
    row(
        ui,
        "백업 폴더",
        "SQLite 데이터와 첨부 파일을 백업합니다. 앱 실행 중 하루 한 번 자동 저장합니다.",
        |ui| {
            ui.label(audit_path(&a.prefs.backup_dir));
            if ui.button("폴더 선택").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    a.prefs.backup_dir = path;
                    a.persist();
                    a.send(Command::Backups);
                }
            }
        },
    );
    row(
        ui,
        "백업 보관 개수",
        "완료된 백업만 보관 개수에 포함합니다.",
        |ui| {
            if ui
                .add(egui::DragValue::new(&mut a.prefs.keep).range(1..=365))
                .changed()
            {
                a.persist();
            }
        },
    );
    row(
        ui,
        "백업 및 복원",
        "복원 직전에 현재 작업 공간을 별도로 백업합니다.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("전체 백업").clicked() {
                    crate::decision_workspace::backup(a);
                }
                if ui.button("다른 폴더에서 복원").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        a.restore_path = Some(path);
                    }
                }
                if ui.button("목록 갱신").clicked() {
                    a.send(Command::Backups);
                }
            });
        },
    );
    if !a.backups.is_empty() {
        ui.add_space(12.);
        ui.label(theme::headline("저장된 백업", 17.));
        for (index, item) in a.backups.clone().into_iter().enumerate() {
            if index > 0 {
                crate::page_kit::rule(ui);
            }
            crate::page_kit::row(ui, |ui| {
                ui.set_min_height(32.);
                ui.strong(crate::domain::local_time(&item.created));
                ui.weak(format!("{:.2} MB", item.bytes as f64 / 1_048_576.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::deletion::button(ui, a.prefs.english, false).clicked() {
                        crate::deletion::ask(
                            a,
                            crate::deletion::Target::Stored(crate::deletion::Stored::Backup(
                                item.path.clone(),
                            )),
                            crate::domain::local_time(&item.created),
                            false,
                        );
                    }
                    if ui.button("복원").clicked() {
                        a.restore_path = Some(item.path.clone());
                    }
                    if ui.button("검사").clicked() {
                        a.send(Command::Verify(item.path.clone()));
                    }
                });
            });
        }
    }
}

fn data(a: &mut Atlas, ui: &mut egui::Ui) {
    row(
        ui,
        "작업 공간 폴더",
        "SQLite 데이터베이스와 첨부를 보관합니다.",
        |ui| {
            let path = audit_path(&a.root);
            ui.label(&path);
            ui.horizontal_wrapped(|ui| {
                if ui.button("경로 복사").clicked() {
                    ui.ctx().copy_text(path);
                }
                if ui.button("SQLite 무결성 검사").clicked() {
                    a.send(Command::Integrity);
                }
            });
        },
    );
    row(
        ui,
        "내보내기",
        "JSON에 기록·이력·질문지·첨부 메타데이터를 포함합니다. 첨부 파일은 전체 백업에 포함됩니다.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for format in ["json", "md", "csv"] {
                    if ui
                        .button(format!("{} 내보내기", format.to_uppercase()))
                        .clicked()
                    {
                        a.flush("내보내기 전 저장");
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("investment-atlas.{format}"))
                            .save_file()
                        {
                            a.send(Command::Export(path, format.into()));
                        }
                    }
                }
            });
        },
    );
    row(
        ui,
        "개선 메모",
        "F12로 남긴 화면과 한 줄 메모를 데이터 폴더의 개선 메모 폴더에 모읍니다. 백업에는 들어가지 않습니다.",
        |ui| {
            let (open, done) = note_counts(a, ui.ctx());
            ui.label(format!("개선요청 {open}건 · 완료 {done}건"));
            ui.horizontal_wrapped(|ui| {
                if ui.button("목록 보기").clicked() {
                    crate::improvement_notes_view::show_list(a);
                }
                if ui.button("지금 화면 남기기").clicked() {
                    crate::improvement_notes_view::request(a);
                }
            });
        },
    );
    row(
        ui,
        "가져오기",
        "작업 공간에 없는 ID를 가진 항목을 병합합니다.",
        |ui| {
            if ui.button("JSON 가져오기").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                {
                    a.send(Command::Import(path));
                }
            }
        },
    );
}

/// The number of notes in each folder, read again every two seconds rather
/// than on every frame.
fn note_counts(a: &Atlas, ctx: &egui::Context) -> (usize, usize) {
    let id = egui::Id::new("settings-note-counts");
    let now = ctx.input(|i| i.time);
    let kept = ctx.data(|d| d.get_temp::<(f64, (usize, usize))>(id));
    if let Some((_, counts)) = kept.filter(|(read, _)| now - read < 2.) {
        return counts;
    }
    let counts = crate::improvement_notes::counts(&a.root);
    ctx.data_mut(|d| d.insert_temp(id, (now, counts)));
    counts
}

fn analysis(a: &mut Atlas, ui: &mut egui::Ui) {
    crate::decision_routes::investment_policy(a, ui);
    row(
        ui,
        "투자 분석 도구",
        "밸류에이션과 수익률 시나리오를 엽니다.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("PER 기업가치 평가").clicked() {
                    a.navigate(Page::Valuation);
                }
                if ui.button("시나리오 분석").clicked() {
                    a.navigate(Page::Scenarios);
                }
            });
        },
    );
    row(
        ui,
        "리뷰 질문지",
        "종목 리뷰에서 사용할 질문을 편집합니다.",
        |ui| {
            ui.collapsing("질문지 관리", |ui| {
                for template in a.templates.clone() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(&template.name).clicked() {
                            a.template_editor = Some(template.clone());
                        }
                        if crate::deletion::button(ui, a.prefs.english, false).clicked() {
                            crate::deletion::ask(
                                a,
                                crate::deletion::Target::Stored(crate::deletion::Stored::Template(
                                    template.id,
                                )),
                                template.name,
                                false,
                            );
                        }
                    });
                }
                if ui.button("사용자 질문지 추가").clicked() {
                    a.template_editor = Some(Template {
                        deleted: false,
                        id: id(),
                        name: "새 질문지".into(),
                        body: String::new(),
                    });
                }
            });
        },
    );
}

fn advanced(a: &mut Atlas, ui: &mut egui::Ui) {
    row(
        ui,
        "예시 자료",
        "가상 종목과 분석 문서를 추가하거나 삭제합니다.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("가상 예시 자료 추가").clicked() {
                    a.send(Command::Demo);
                }
                if ui.button("예시 자료 삭제").clicked() {
                    a.send(Command::RemoveDemo);
                }
            });
        },
    );
}

fn audit_path(path: &std::path::Path) -> String {
    if crate::ui_audit::worker_active() {
        "합성 검토 작업 폴더".into()
    } else {
        path.display().to_string()
    }
}

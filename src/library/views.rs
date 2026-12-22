use super::{
    browse, flush, job, mark, open, open_pdf, refresh, sort_rows, Atlas, BoardGroup, Filter, Layout,
};
use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MODES: [&str; 5] = ["테이블", "목록", "카드", "타임라인", "보드"];
pub(super) const BOARD_MODE: usize = MODES.len() - 1;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedView {
    #[serde(flatten)]
    filter: Filter,
    // Flattened filters also read search presets produced before presentation options existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presentation: Option<Presentation>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Presentation {
    mode: usize,
    group: BoardGroup,
    sort: String,
    secondary: String,
    desc: bool,
    columns: Vec<String>,
    widths: BTreeMap<String, f32>,
    frozen: usize,
}

impl SavedView {
    pub(super) fn is_trash(&self) -> bool {
        self.filter.shelf == "휴지통"
    }

    fn capture(layout: &Layout) -> Self {
        Self {
            filter: layout.filter.clone(),
            presentation: Some(Presentation {
                mode: layout.mode.min(BOARD_MODE),
                group: layout.board_group,
                sort: layout.sort.clone(),
                secondary: layout.secondary.clone(),
                desc: layout.desc,
                columns: layout.columns.clone(),
                widths: layout.widths.clone(),
                frozen: layout.frozen,
            }),
        }
    }

    fn apply(self, layout: &mut Layout) {
        layout.filter = self.filter;
        if let Some(view) = self.presentation {
            layout.mode = view.mode.min(BOARD_MODE);
            layout.board_group = view.group;
            layout.sort = view.sort;
            layout.secondary = view.secondary;
            layout.desc = view.desc;
            layout.columns = view.columns;
            layout.widths = view.widths;
            layout.frozen = view.frozen;
        }
    }
}

pub(super) fn reset_index(a: &mut Atlas) {
    a.library.checked.clear();
    a.library.anchor = 0;
    a.prefs.library.list_scroll = 0.;
    a.library.board_detail = false;
}

fn select_view(a: &mut Atlas, name: &str) {
    if let Some(view) = a.prefs.library.saved.get(name).cloned() {
        flush(a, "보기 전환");
        browse::leave_catalog(a);
        view.apply(&mut a.prefs.library);
        a.prefs.library.active_view = Some(name.to_owned());
        reset_index(a);
        refresh(a);
        sort_rows(a);
        a.persist();
    }
}

pub(super) fn toolbar(a: &mut Atlas, ui: &mut egui::Ui) {
    let mode = a.prefs.library.mode.min(BOARD_MODE);
    let active = a.prefs.library.active_view.clone();
    let changed = active
        .as_ref()
        .and_then(|name| a.prefs.library.saved.get(name))
        .is_some_and(|view| *view != SavedView::capture(&a.prefs.library));
    let label = match &active {
        Some(name) if changed => format!("{} · 수정됨", super::short(name, 20)),
        Some(name) => super::short(name, 24),
        None => format!("보기 · {}", MODES[mode]),
    };

    ui.menu_button(label, |ui| {
        super::surface::sort_menu(a, ui);
        ui.separator();
        ui.label(RichText::new("표시 방식").strong());
        for (i, title) in MODES.iter().enumerate() {
            if ui.selectable_label(i == mode, *title).clicked() && i != mode {
                a.prefs.library.mode = i;
                a.prefs.library.list_scroll = 0.;
                a.library.board_detail = false;
                refresh(a);
                sort_rows(a);
                a.persist();
                ui.close_menu();
            }
        }
        ui.separator();
        let names = a.prefs.library.saved.keys().cloned().collect::<Vec<_>>();
        if !names.is_empty() {
            ui.label(RichText::new("저장된 보기").strong());
            for name in names {
                if ui
                    .selectable_label(active.as_ref() == Some(&name), &name)
                    .clicked()
                {
                    select_view(a, &name);
                    ui.close_menu();
                }
            }
        }
        if let Some(name) = active.as_ref() {
            if ui
                .add_enabled(changed, egui::Button::new("현재 보기 업데이트"))
                .clicked()
            {
                save_view(a, name.clone());
                ui.close_menu();
            }
            if crate::deletion::icon(ui, "저장된 보기 삭제").clicked() {
                a.prefs.library.saved.remove(name);
                a.prefs.library.active_view = None;
                a.persist();
                ui.close_menu();
            }
        }
        ui.menu_button("새 보기 저장", |ui| {
            ui.label("검색 · 필터 · 정렬 · 표시 방식 저장");
            let edit = ui.add(
                crate::theme::field(&mut a.prefs.library.search_name)
                    .hint_text("보기 이름")
                    .char_limit(48),
            );
            let name = a.prefs.library.search_name.trim().to_owned();
            let duplicate = a.prefs.library.saved.contains_key(&name);
            let submitted = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = ui
                .add_enabled(
                    !name.is_empty() && !duplicate,
                    egui::Button::new("보기 저장"),
                )
                .clicked();
            if duplicate {
                ui.weak("이미 사용 중인 이름입니다.");
            }
            if !name.is_empty() && !duplicate && (clicked || submitted) {
                a.prefs.library.search_name.clear();
                save_view(a, name);
                ui.close_menu();
            }
        });
    });
}

fn save_view(a: &mut Atlas, name: String) {
    let saved = SavedView::capture(&a.prefs.library);
    a.prefs.library.saved.insert(name.clone(), saved);
    a.prefs.library.active_view = Some(name);
    a.persist();
}

#[derive(Clone)]
struct CardMove {
    id: String,
    group: BoardGroup,
    from: String,
}

enum Action {
    Open(String),
    OpenPdf(String),
    Delete(String, String),
    Move(CardMove, &'static str),
}

pub(super) fn board(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label("열 기준");
        for (group, label) in [
            (BoardGroup::Status, "분석 상태"),
            (BoardGroup::ReportType, "리포트 분류"),
        ] {
            if ui
                .selectable_value(&mut a.prefs.library.board_group, group, label)
                .changed()
            {
                a.persist();
            }
        }
    });
    ui.separator();
    if a.library.rows.is_empty() {
        ui.weak("조건에 맞는 리포트가 없습니다.");
        return;
    }
    let group = a.prefs.library.board_group;
    let columns = group.columns();
    let mut indices = vec![Vec::new(); columns.len() + 1];
    for (index, row) in a.library.rows.iter().enumerate() {
        let value = group.value(&row.meta, row.archived);
        let lane = columns
            .iter()
            .position(|column| *column == value)
            .unwrap_or(columns.len());
        indices[lane].push(index);
    }
    if indices.last().is_some_and(Vec::is_empty) {
        indices.pop();
    }
    let visible_lanes = indices.len().min(4) as f32;
    let gaps = ui.spacing().item_spacing.x * (visible_lanes - 1.);
    let lane_padding: i8 = 9;
    let width = ((ui.available_width() - gaps - 2.) / visible_lanes - 2. * f32::from(lane_padding))
        .clamp(184., 298.);
    let height = ui.available_height().max(170.);
    let mut action = None;
    egui::ScrollArea::horizontal()
        .id_salt("report-board")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for (lane, cards) in indices.iter().enumerate() {
                    let value = columns.get(lane).copied();
                    ui.push_id((group.field(), lane), |ui| {
                        let frame = egui::Frame::new()
                            .inner_margin(lane_padding)
                            .corner_radius(9);
                        let (_, dropped) = ui.dnd_drop_zone::<CardMove, _>(frame, |ui| {
                            // A drop zone inherits the board's horizontal layout. Set a
                            // vertical lane explicitly so the header and each card stack.
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(width);
                                ui.set_min_height((height - 28.).max(128.));
                                ui.horizontal(|ui| {
                                    let (dot, _) = ui.allocate_exact_size(
                                        egui::vec2(8., 8.),
                                        egui::Sense::hover(),
                                    );
                                    let accents = [
                                        Color32::from_rgb(119, 132, 151),
                                        Color32::from_rgb(83, 143, 223),
                                        Color32::from_rgb(195, 143, 76),
                                        Color32::from_rgb(67, 151, 154),
                                        Color32::from_rgb(193, 112, 90),
                                        Color32::from_rgb(88, 161, 116),
                                    ];
                                    ui.painter().circle_filled(
                                        dot.center(),
                                        3.5,
                                        accents[lane % accents.len()],
                                    );
                                    ui.strong(value.unwrap_or("기타 · 미지정"));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.weak(cards.len().to_string());
                                        },
                                    );
                                });
                                ui.add_space(3.);
                                let card_height =
                                    (ui.text_style_height(&egui::TextStyle::Body) * 3. + 56.)
                                        .max(100.);
                                egui::ScrollArea::vertical()
                                    .id_salt("lane-scroll")
                                    .max_height((height - 55.).max(100.))
                                    .show_rows(ui, card_height, cards.len(), |ui, range| {
                                        for i in range {
                                            if let Some(result) =
                                                card(a, ui, cards[i], group, card_height)
                                            {
                                                action = Some(result);
                                            }
                                        }
                                    });
                            });
                        });
                        if let (Some(card), Some(to)) = (dropped, value) {
                            if card.group == group {
                                action = Some(Action::Move(card.as_ref().clone(), to));
                            }
                        }
                    });
                }
            });
        });
    match action {
        Some(Action::Open(id)) => open(a, id, None),
        Some(Action::OpenPdf(id)) => open_pdf(a, id),
        Some(Action::Delete(id, title)) => super::delete_reports(a, vec![id], title),
        Some(Action::Move(card, to)) => move_card(a, card, to),
        None => {}
    }
}

fn card(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    index: usize,
    group: BoardGroup,
    height: f32,
) -> Option<Action> {
    let row = &a.library.rows[index];
    let source = CardMove {
        id: row.id.clone(),
        group,
        from: group.value(&row.meta, row.archived).into(),
    };
    let selected = a.prefs.library.selected == row.id;
    let moving = a.library.moving_cards.contains(&row.id);
    let mut result = None;
    ui.push_id(&row.id, |ui| {
        crate::theme::panel(ui)
            .inner_margin(8)
            .corner_radius(7)
            .show(ui, |ui| {
                ui.set_min_height(height - 16.);
                ui.set_width(ui.available_width());
                let title = row.get("title");
                ui.spacing_mut().item_spacing.y = 4.;
                let text_height = ui.text_style_height(&egui::TextStyle::Body);
                let text_width = ui.available_width();
                let mut title_layout = egui::text::LayoutJob::simple(
                    title.clone(),
                    crate::theme::title_font(egui::TextStyle::Body.resolve(ui.style()).size),
                    ui.visuals().strong_text_color(),
                    text_width,
                );
                title_layout.wrap.max_rows = 2;
                let galley = ui.fonts(|fonts| fonts.layout_job(title_layout));
                let response = ui
                    .add_sized(
                        [text_width, (text_height * 1.2).max(galley.size().y)],
                        egui::Button::new(galley)
                            .frame(false)
                            .selected(selected)
                            .corner_radius(crate::theme::RADIUS_CONTROL)
                            .sense(if moving {
                                egui::Sense::click()
                            } else {
                                egui::Sense::click_and_drag()
                            }),
                    )
                    .on_hover_text(&title);
                if !moving {
                    response.dnd_set_drag_payload(source.clone());
                }
                if response.clicked() {
                    result = Some(Action::Open(row.id.clone()));
                }
                let byline = [row.get("institution"), row.get("published_date")]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                if !byline.is_empty() {
                    ui.add(egui::Label::new(RichText::new(byline).small().weak()).truncate());
                }
                let context = if group == BoardGroup::Status {
                    row.get("report_type")
                } else {
                    row.get("status")
                };
                ui.horizontal(|ui| {
                    let mut checked = a.library.checked.contains(&row.id);
                    if crate::theme::check(ui, &mut checked, "")
                        .on_hover_text("일괄 작업에 포함")
                        .changed()
                    {
                        if checked {
                            a.library.checked.insert(row.id.clone());
                        } else {
                            a.library.checked.remove(&row.id);
                        }
                    }
                    if row.has_pdf && ui.small_button("PDF 열기").clicked() {
                        result = Some(Action::OpenPdf(row.id.clone()));
                    }
                    if crate::deletion::button(ui, a.prefs.english, false).clicked() {
                        result = Some(Action::Delete(row.id.clone(), title.clone()));
                    }
                    if !context.is_empty() {
                        let width = (ui.available_width() - 25.).max(0.);
                        ui.add_sized(
                            [width, 0.],
                            egui::Label::new(RichText::new(context).small()).truncate(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if moving {
                            ui.spinner();
                        } else {
                            let menu = egui::Button::new("⋯").small().frame(false);
                            egui::menu::menu_custom_button(ui, menu, |ui| {
                                ui.weak("다른 열로 이동");
                                for &to in group.columns() {
                                    if ui
                                        .add_enabled(source.from != to, egui::Button::new(to))
                                        .clicked()
                                    {
                                        result = Some(Action::Move(source.clone(), to));
                                        ui.close_menu();
                                    }
                                }
                            })
                            .response
                            .on_hover_text("리포트 이동");
                        }
                    });
                });
            });
    });
    result
}

fn move_card(a: &mut Atlas, card: CardMove, to: &'static str) {
    if card.from == to || a.library.moving_cards.contains(&card.id) {
        return;
    }
    let CardMove { id, group, from } = card;
    if let Some(report) = a.library.report.as_mut().filter(|report| report.id == id) {
        match group.move_report(report, &from, to) {
            Ok(true) => {
                mark(a);
                flush(a, "보드에서 리포트 이동");
            }
            Ok(false) => {}
            Err(error) => a.error = Some(error.to_string()),
        }
        return;
    }
    a.library.moving_cards.insert(id.clone());
    job(
        a,
        move |db| {
            let result =
                super::relocate(db, &id, group, &from, to).map_err(|error| error.to_string());
            Ok((id, result))
        },
        move |a, (id, result)| {
            a.library.moving_cards.remove(&id);
            match result {
                Ok(true) => a.library.message = format!("{to}(으)로 이동했습니다."),
                Ok(false) => {}
                Err(error) => a.error = Some(error),
            }
            refresh(a);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_trash_views_are_removed_without_changing_other_saved_views() {
        let mut layout: Layout = serde_json::from_str(
            r#"{"filter":{"shelf":"휴지통"},"active_view":"예전 보기","saved":{"예전 보기":{"shelf":"휴지통"},"즐겨찾기":{"shelf":"즐겨찾기","query":"배당"}}}"#,
        )
        .unwrap();
        layout.remove_legacy_trash_views();
        assert_eq!(layout.filter.shelf, super::super::SHELVES[0]);
        assert!(layout.active_view.is_none());
        assert_eq!(layout.saved.len(), 1);
        assert_eq!(layout.saved["즐겨찾기"].filter.query, "배당");
    }

    #[test]
    fn legacy_filter_and_full_view_round_trip() {
        let old: Layout = serde_json::from_str(
            r#"{"saved":{"검토":{"shelf":"즐겨찾기","search":"old","query":"배당"}}}"#,
        )
        .unwrap();
        let mut layout = Layout::default();
        old.saved["검토"].clone().apply(&mut layout);
        assert_eq!(layout.filter.shelf, "즐겨찾기");
        assert_eq!(layout.filter.query, "배당");
        assert_eq!(layout.mode, Layout::default().mode);

        layout.mode = BOARD_MODE;
        layout.board_group = BoardGroup::ReportType;
        layout.sort = "published_date".into();
        layout.widths.insert("title".into(), 240.);
        let saved = SavedView::capture(&layout);
        let json = serde_json::to_string(&saved).unwrap();
        assert_eq!(
            serde_json::from_str::<Filter>(&json).unwrap(),
            layout.filter
        );
        let restored: SavedView = serde_json::from_str(&json).unwrap();
        let mut target = Layout::default();
        restored.apply(&mut target);
        assert!(SavedView::capture(&target) == saved);
    }

    #[test]
    fn board_moves_update_metadata_and_archive_in_the_same_transaction() -> anyhow::Result<()> {
        use super::super::{listing, load, relocate, save, versions, Report};
        let folder = tempfile::tempdir()?;
        let mut db = super::super::Database::open(folder.path())?;
        let mut report = Report::new();
        report.personal = "기존 개인 노트".into();
        save(&mut db, &report, "검증")?;
        let id = &report.id;

        assert!(relocate(
            &mut db,
            id,
            BoardGroup::Status,
            "AI 분석 대기",
            "분석 진행 중"
        )?);
        assert!(relocate(&mut db, id, BoardGroup::Status, "AI 분석 대기", "분석 완료").is_err());
        assert!(relocate(
            &mut db,
            id,
            BoardGroup::ReportType,
            "미분류",
            "산업"
        )?);
        assert!(relocate(
            &mut db,
            id,
            BoardGroup::Status,
            "분석 진행 중",
            "보관됨"
        )?);
        assert!(listing(&db, &Filter::default())?.is_empty());
        let archived = listing(
            &db,
            &Filter {
                shelf: "보관함".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(archived[0].id, *id);
        assert!(archived[0].archived);
        let current = load(&db.conn, id)?;
        assert_eq!(current.get("status"), "보관됨");
        assert_eq!(current.get("report_type"), "산업");
        assert_eq!(current.personal, report.personal);
        assert_eq!(versions(&db.conn, id)?.len(), 4);
        assert!(relocate(
            &mut db,
            id,
            BoardGroup::Status,
            "보관됨",
            "분석 완료"
        )?);
        assert_eq!(listing(&db, &Filter::default())?[0].id, *id);
        Ok(())
    }
}

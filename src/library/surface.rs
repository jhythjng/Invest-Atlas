use super::{
    browse, catalog, detail, favorite_profiles, flush, job, load, mark, open, open_pdf, set_shelf,
    sort_rows, table, views, windows, Atlas, Filter, Row, TopicKind, SHELVES,
};
use crate::writing::report_list;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

pub fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    if a.library.analysis_editor.is_some() {
        super::analysis_note::show_editor(a, ui);
        return;
    }
    let detail_open = (a.library.report.is_some() || a.library.loading)
        && (a.prefs.library.mode != views::BOARD_MODE || a.library.board_detail);
    if detail_open && a.library.search_focus {
        return_to_index(a);
    }

    if detail_open && !a.library.search_focus {
        if a.library.loading {
            ui.horizontal(|ui| {
                if ui.button("‹ 리포트 목록").clicked() {
                    return_to_index(a);
                }
                ui.spinner();
                ui.weak("리포트를 여는 중");
            });
        } else {
            detail(a, ui);
        }
    } else {
        crate::theme::page(ui, report_list::MAX_WIDTH, |ui| {
            header(a, ui);
            notices(a, ui);
            browse::navigation(a, ui);
            ui.add_space(8.);
            if browse::browsing(a) {
                ui.horizontal(|ui| search(a, ui));
                ui.separator();
                browse::show(a, ui);
            } else {
                archive(a, ui);
            }
        });
    }
    windows(a, ui.ctx());
}

pub(crate) fn return_to_index(a: &mut Atlas) {
    if a.prefs.library.selected.is_empty() && a.library.report.is_none() && !a.library.loading {
        return;
    }
    if super::defer_navigation(a, super::ReportNavigation::List) {
        return;
    }
    super::receive_rich_edit(a);
    super::reset_rich_report(a);
    flush(a, "목록으로 돌아가기");
    if let Some(report) = &a.library.report {
        a.library.index_highlight = Some(report.id.clone());
        a.prefs
            .library
            .positions
            .insert(report.id.clone(), (a.library.tab, a.library.edit));
    }
    a.prefs.library.selected.clear();
    a.library.report = None;
    a.library.loading = false;
    a.library.board_detail = false;
    a.library.view_find = false;
    a.library.reader = Default::default();
    a.persist();
}

fn header(a: &mut Atlas, ui: &mut egui::Ui) {
    let english = a.prefs.english;
    crate::page_kit::header(
        ui,
        if english {
            "RESEARCH LIBRARY"
        } else {
            "리서치 라이브러리"
        },
        if english {
            "Report archive"
        } else {
            "리포트 보관함"
        },
        if english {
            "Every broker PDF, note and web report stored so far, with the brokers' reports saved here. New company reports go to each company's Reports tab."
        } else {
            "지금까지 올린 증권사 PDF · 노트 · 웹 리포트와 증권사 리포트에서 저장한 리포트를 모아 둔 서고입니다. 새 종목 리포트는 종목 화면의 리포트 탭에 저장됩니다."
        },
        |ui| {
            ui.menu_button("더보기", |ui| {
                if ui.button("분류·기관·태그 관리").clicked() {
                    catalog(a);
                    a.library.manage = true;
                    ui.close_menu();
                }
                if ui.button("분석 프롬프트").clicked() {
                    a.library.prompt = true;
                    ui.close_menu();
                }
                if ui.button("열·단축키·내보내기 설정").clicked() {
                    a.library.advanced = true;
                    ui.close_menu();
                }
            });
            let label = if english {
                "＋ Add report"
            } else {
                "＋ 리포트 올리기"
            };
            let add = crate::theme::new_record(ui, label, !a.removal_pending);
            crate::ui_audit::mark(ui, &add, label, "button");
            if add.clicked() {
                crate::import_material::open_upload(a);
            }
        },
    );
    ui.add_space(crate::page_kit::GAP - ui.spacing().item_spacing.y);
}

fn notices(a: &mut Atlas, ui: &mut egui::Ui) {
    if !a.library.drafts.is_empty() {
        ui.horizontal(|ui| {
            ui.colored_label(ui.visuals().warn_fg_color, "복구할 편집 초안");
            if ui.button("초안 열기").clicked() {
                if let Some(mut r) = a.library.drafts.pop() {
                    flush(a, "초안 복구 전");
                    let id = r.id.clone();
                    job(
                        a,
                        move |db| Ok(load(&db.conn, &id)?.revision),
                        move |a, rev| {
                            r.revision = rev;
                            browse::leave_catalog(a);
                            a.prefs.library.selected = r.id.clone();
                            a.library.report = Some(r);
                            a.library.board_detail = true;
                            a.library.edit = true;
                            mark(a);
                        },
                    );
                }
            }
        });
    }
    if a.library.busy || a.library.preparing.is_some() || !a.library.queue.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label(format!(
                "PDF {} · 대기 {}",
                if a.library.busy {
                    "저장 중"
                } else {
                    "텍스트 추출 중"
                },
                a.library.queue.len()
            ));
            if ui
                .add_enabled(
                    a.library.preparing.is_some() || !a.library.queue.is_empty(),
                    egui::Button::new("남은 가져오기 취소"),
                )
                .clicked()
            {
                a.library.queue.clear();
                a.library.preparing = None;
                a.library
                    .import_log
                    .push("대기 중인 PDF 등록을 취소했습니다.".into());
            }
        });
    }
    if !a.library.import_log.is_empty() {
        ui.collapsing(
            format!("가져오기 결과 · {}건", a.library.import_log.len()),
            |ui| {
                for l in a.library.import_log.iter().rev().take(12) {
                    ui.small(l);
                }
                if ui.small_button("결과 닫기").clicked() {
                    a.library.import_log.clear();
                }
            },
        );
    }
    if let Some((id, path)) = a.library.duplicates.last().cloned() {
        ui.horizontal_wrapped(|ui| {
            ui.label("이미 등록된 PDF");
            if ui.button("기존 리포트 열기·연결 편집").clicked() {
                a.library.duplicates.pop();
                open(a, id, None);
                a.library.tab = 0;
            }
            if ui.button("별도 리포트로 보관").clicked() {
                a.library.duplicates.pop();
                a.library.queue.push_back((path, None, true, None));
            }
            if ui.small_button("건너뛰기").clicked() {
                a.library.duplicates.pop();
            }
        });
    }
}

/// The list panel of the archive (every report, or one shelf): the search,
/// filter, view and sort on its first row, then the linked scope, the
/// selection actions and the rows.
fn archive(a: &mut Atlas, ui: &mut egui::Ui) {
    let shelf = a.prefs.library.filter.shelf.clone();
    let title = if shelf.is_empty() || shelf == SHELVES[0] {
        "리포트".to_owned()
    } else {
        shelf
    };
    let count = (!a.library.list_loading)
        .then(|| crate::page_kit::count(a.library.rows.len(), false, a.prefs.english));
    crate::page_kit::list(
        ui,
        &title,
        count.as_deref(),
        |_| {},
        |ui| {
            ui.horizontal(|ui| {
                search(a, ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    result_tools(a, ui);
                });
            });
            browse::active_scope(a, ui);
            selection_tools(a, ui);
            ui.add_space(6.);
            index(a, ui);
        },
    );
}

/// The search field (with 필터 beside it on the archive list). Browsing a
/// catalogue searches it instead of the reports.
fn search(a: &mut Atlas, ui: &mut egui::Ui) {
    let browsing = browse::browsing(a);
    let query = if let Some(query) = browse::catalog_search(a) {
        query
    } else {
        &mut a.prefs.library.filter.query
    };
    let hint = if browsing {
        "종목명·종목코드 또는 주제 검색"
    } else {
        "제목, 본문, 종목, 주제 검색"
    };
    let room = if browsing { 0. } else { 380. };
    let response = crate::page_kit::search(ui, query, hint, egui::Id::new("library-search"), room);
    crate::ui_audit::mark(ui, &response, "library-search", "text_input");
    if a.library.search_focus {
        response.request_focus();
        a.library.search_focus = false;
    }
    if !browsing {
        refine(a, ui);
        if response.changed() {
            views::reset_index(a);
        }
    }
}

fn refine(a: &mut Atlas, ui: &mut egui::Ui) {
    let before = a.prefs.library.filter.clone();
    let has_options = (!before.shelf.is_empty() && before.shelf != SHELVES[0])
        || before
            != (Filter {
                query: before.query.clone(),
                shelf: before.shelf.clone(),
                ..Filter::default()
            });
    ui.menu_button(
        if has_options {
            "필터 적용됨"
        } else {
            "필터"
        },
        |ui| {
            ui.set_min_width(224.);
            shelf_menu(a, ui);
            browse::scope_filters(a, ui);
            ui.separator();
            let f = &mut a.prefs.library.filter;
            ui.label("발행 기관");
            ui.add(crate::theme::field(&mut f.institution).hint_text("기관 이름"));
            egui::ComboBox::from_id_salt("report-published-recent")
                .selected_text(match f.recent_days {
                    0 => "전체 발행일".into(),
                    days => format!("최근 {days}일"),
                })
                .show_ui(ui, |ui| {
                    for (days, label) in [
                        (0, "전체 발행일"),
                        (7, "최근 7일"),
                        (30, "최근 30일"),
                        (90, "최근 90일"),
                        (365, "최근 1년"),
                    ] {
                        ui.selectable_value(&mut f.recent_days, days, label);
                    }
                });
            crate::theme::check(ui, &mut f.pending, "분석 대기 자료");
            crate::theme::check(ui, &mut f.favorite, "즐겨찾기한 자료");
            crate::theme::check(ui, &mut f.holding, "보유 종목 관련 자료");
            ui.separator();
            // The preview beside the list belongs to its rows, not its table.
            if !matches!(a.prefs.library.mode, 0 | views::BOARD_MODE)
                && crate::theme::check(ui, &mut a.prefs.library.show_preview, "목록 옆 미리보기")
                    .changed()
            {
                a.persist();
            }
            if ui.button("고급 필터 및 목록 설정").clicked() {
                a.library.advanced = true;
                ui.close_menu();
            }
            if ui
                .add_enabled(has_options, egui::Button::new("필터 지우기"))
                .clicked()
            {
                a.prefs.library.filter = Filter {
                    query: before.query.clone(),
                    shelf: SHELVES[0].into(),
                    ..Filter::default()
                };
                ui.close_menu();
            }
        },
    );
    if before != a.prefs.library.filter {
        views::reset_index(a);
        a.persist();
    }
}

/// View and sort menus and 전체 선택, right-aligned on the list's first row
/// (laid out right to left).
fn result_tools(a: &mut Atlas, ui: &mut egui::Ui) {
    if a.library.list_loading {
        ui.spinner();
    }
    if matches!(a.prefs.library.mode, 0 | views::BOARD_MODE)
        && a.library.checked.is_empty()
        && !a.library.list_loading
        && !a.library.rows.is_empty()
        && ui.button("전체 선택").clicked()
    {
        a.library.checked = a.library.rows.iter().map(|row| row.id.clone()).collect();
    }
    let sorts = [
        ("", "최근 수정"),
        ("published_date", "날짜"),
        ("title", "제목"),
        ("analysts", "작성자"),
        ("companies", "종목"),
        ("industry", "산업"),
        ("status", "분석 상태"),
    ];
    let active = sorts
        .iter()
        .find(|(key, _)| *key == a.prefs.library.sort)
        .map_or("사용자 정렬", |(_, name)| *name);
    ui.menu_button(format!("정렬 · {active}"), |ui| {
        for (key, name) in sorts {
            let selected = a.prefs.library.sort == key;
            let label = if selected {
                format!("{name} {}", if a.prefs.library.desc { "↓" } else { "↑" })
            } else {
                name.to_owned()
            };
            if ui.selectable_label(selected, label).clicked() {
                a.prefs.library.desc = if selected {
                    !a.prefs.library.desc
                } else {
                    matches!(key, "" | "published_date")
                };
                a.prefs.library.sort = key.to_owned();
                a.prefs.library.list_scroll = 0.;
                sort_rows(a);
                a.persist();
                ui.close_menu();
            }
        }
    });
    views::toolbar(a, ui);
}

/// What to do with the checked reports, and the last action's message.
fn selection_tools(a: &mut Atlas, ui: &mut egui::Ui) {
    let message = !a.library.message.is_empty() && a.library.message != "저장됨";
    if a.library.checked.is_empty() && !message {
        return;
    }
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        if !a.library.checked.is_empty() {
            if ui
                .button(egui::RichText::new("선택 삭제").color(ui.visuals().error_fg_color))
                .clicked()
            {
                let ids: Vec<_> = a.library.checked.iter().cloned().collect();
                let title = format!("선택한 리포트 {}건", ids.len());
                super::delete_reports(a, ids, title);
            }
            if ui
                .button(format!("{}건 작업", a.library.checked.len()))
                .clicked()
            {
                a.library.batch = Some("태그 추가".into());
            }
            if ui.small_button("선택 해제").clicked() {
                a.library.checked.clear();
            }
        }
        if message {
            ui.label(egui::RichText::new(&a.library.message).weak().small());
            if ui.small_button("×").on_hover_text("알림 닫기").clicked() {
                a.library.message.clear();
            }
        }
    });
}

fn shelf_menu(a: &mut Atlas, ui: &mut egui::Ui) {
    let active = a.prefs.library.filter.shelf.clone();
    let selected = if active.is_empty() {
        SHELVES[0]
    } else {
        &active
    };
    ui.menu_button(format!("자료 범위 · {selected}"), |ui| {
        for &shelf in SHELVES {
            if matches!(
                shelf,
                "애널리스트" | "증권사 및 연구기관" | "사용자 지정 컬렉션"
            ) {
                continue;
            }
            if matches!(shelf, "즐겨찾기" | "보관함") {
                ui.separator();
            }
            if ui.selectable_label(shelf == selected, shelf).clicked() {
                set_shelf(a, shelf);
                ui.close_menu();
            }
        }
        favorite_profiles(a, ui);
    });
}

pub(super) fn sort_menu(a: &mut Atlas, ui: &mut egui::Ui) {
    const OPTIONS: [(&str, &str, bool); 5] = [
        ("기본 순서", "", true),
        ("최근 등록순", "등록일", true),
        ("발행일 최신순", "published_date", true),
        ("제목 가나다순", "title", false),
        ("기관 가나다순", "institution", false),
    ];
    let key = a.prefs.library.sort.as_str();
    let desc = a.prefs.library.desc;
    let selected = OPTIONS
        .iter()
        .find(|(_, field, direction)| *field == key && (*direction == desc || field.is_empty()));
    let label = selected.map(|item| item.0).unwrap_or("사용자 정렬");
    ui.menu_button(label, |ui| {
        for (label, sort, descending) in OPTIONS {
            if ui
                .selectable_label(selected.is_some_and(|item| item.0 == label), label)
                .clicked()
            {
                a.prefs.library.sort = sort.into();
                a.prefs.library.secondary.clear();
                a.prefs.library.desc = descending;
                a.prefs.library.list_scroll = 0.;
                a.library.anchor = 0;
                if sort.is_empty() {
                    super::refresh(a);
                } else {
                    sort_rows(a);
                }
                a.persist();
                ui.close_menu();
            }
        }
    });
}

fn index(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.set_max_width(ui.available_width().min(if a.prefs.library.mode == 0 {
        1580.
    } else {
        1480.
    }));
    super::listing_update(a);
    if a.library.list_loading {
        crate::page_kit::list_empty(ui, "리포트를 찾는 중…", "");
        return;
    }
    if a.library.rows.is_empty() {
        crate::page_kit::list_empty(
            ui,
            "표시할 리포트가 없습니다.",
            "검색어나 필터를 바꾸거나 PDF를 이 창에 놓아 추가하세요.",
        );
        return;
    }
    let mode = a.prefs.library.mode.min(views::BOARD_MODE);
    if mode == views::BOARD_MODE {
        views::board(a, ui);
        return;
    }
    if mode == 0 {
        table(a, ui);
        return;
    }

    if a.prefs.library.show_preview && ui.available_width() >= 1050. {
        let side = (ui.available_width() * 0.24).clamp(270., 350.);
        let list = ui.available_width() - side - 16.;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.;
            ui.allocate_ui_with_layout(
                egui::vec2(list, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| report_index_rows(a, ui, mode),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(side, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| report_preview(a, ui),
            );
        });
    } else {
        report_index_rows(a, ui, mode);
    }
}

fn report_preview(a: &mut Atlas, ui: &mut egui::Ui) {
    let preview = ui.data(|data| data.get_temp::<String>(egui::Id::new("library-index-preview")));
    let Some(row) = a
        .library
        .rows
        .iter()
        .find(|row| Some(&row.id) == preview.as_ref())
        .or_else(|| a.library.rows.first())
        .cloned()
    else {
        return;
    };
    crate::theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(crate::theme::headline("리포트 미리보기", 18.));
        ui.label(crate::theme::headline(row.get("title"), 19.));
        let byline = [
            row.get("published_date"),
            row.get("analysts"),
            row.get("institution"),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        ui.weak(byline);
        let summary = row.get("executive_summary");
        if !summary.is_empty() {
            ui.label(
                crate::document_viewer::preview_line(&summary)
                    .chars()
                    .take(340)
                    .collect::<String>(),
            );
        } else if !row.snippet.is_empty() {
            ui.label(row.snippet.chars().take(340).collect::<String>());
        }
        let links = report_links(a, &row);
        if !links.is_empty() {
            ui.weak(links);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("리포트 열기").clicked() {
                open(a, row.id.clone(), None);
            }
            if row.has_pdf && ui.button("원본 PDF").clicked() {
                open_pdf(a, row.id.clone());
            }
        });
    });
}

fn report_index_rows(a: &mut Atlas, ui: &mut egui::Ui, mode: usize) {
    let row_height = if mode == 2 { 78. } else { 58. };
    list_header(a, ui);
    a.prefs.library.list_scroll = egui::ScrollArea::vertical()
        .id_salt("report-rows")
        .vertical_scroll_offset(a.prefs.library.list_scroll)
        .auto_shrink([false, false])
        .show_rows(ui, row_height, a.library.rows.len(), |ui, range| {
            for index in range {
                let report = a.library.rows[index].clone();
                report_row(a, ui, &report, index, mode, row_height);
            }
        })
        .state
        .offset
        .y;
}

fn list_header(a: &mut Atlas, ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 29.), Sense::hover());
    ui.painter().rect_filled(
        rect.shrink2(egui::vec2(0., 1.)),
        6.,
        ui.visuals().faint_bg_color,
    );
    let checkbox =
        Rect::from_center_size(rect.left_center() + egui::vec2(16., 0.), Vec2::splat(21.));
    let mut all_checked = a.library.checked.len() == a.library.rows.len();
    if ui
        .put(checkbox, crate::theme::Check::new(&mut all_checked, ""))
        .on_hover_text("표시된 리포트 전체 선택")
        .changed()
    {
        if all_checked {
            a.library.checked = a.library.rows.iter().map(|row| row.id.clone()).collect();
        } else {
            a.library.checked.clear();
        }
    }
    let color = ui.visuals().weak_text_color();
    for (label, (x, width)) in report_list::LABELS
        .into_iter()
        .zip(report_columns(rect, a.prefs.layout.reader.list_title_width))
    {
        paint_line(ui, egui::pos2(x, rect.center().y), width, label, 12., color);
    }
}

fn report_columns(rect: Rect, title_limit: Option<f32>) -> [(f32, f32); 4] {
    let mut x = rect.left() + 38.;
    report_list::widths(rect.width() - 122. - 10. * 3., title_limit).map(|width| {
        let column = (x, width);
        x += width + 10.;
        column
    })
}

/// Middle of a report row's first line, from its top edge.
const LINE: f32 = 19.;

fn report_row(a: &mut Atlas, ui: &mut egui::Ui, row: &Row, index: usize, mode: usize, height: f32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let actions_left = rect.right() - 72.;
    let click_rect = Rect::from_min_max(
        rect.min + egui::vec2(32., 0.),
        egui::pos2(actions_left, rect.bottom()),
    );
    let selected = a.prefs.library.selected == row.id
        || a.library.index_highlight.as_deref() == Some(row.id.as_str());
    let title = row.get("title");
    let response = ui.interact(
        click_rect,
        ui.id().with(("report-row", &row.id)),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            &title,
        )
    });
    crate::ui_audit::mark_scrolled(ui, &response, &title, "link");
    if response.hovered() || response.has_focus() {
        ui.data_mut(|data| {
            data.insert_temp(egui::Id::new("library-index-preview"), row.id.clone())
        });
    }
    if selected || response.hovered() || response.has_focus() {
        let visuals = ui.visuals();
        let fill = if selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.hovered.weak_bg_fill
        };
        ui.painter().rect_filled(rect, 7., fill);
        if selected {
            let marker =
                Rect::from_min_size(rect.min + egui::vec2(1., 8.), egui::vec2(3., height - 16.));
            ui.painter()
                .rect_filled(marker, 1.5, visuals.hyperlink_color);
        }
    }
    if index > 0 {
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            Stroke::new(1_f32, ui.visuals().window_stroke.color.gamma_multiply(0.7)),
        );
    }

    let checkbox =
        Rect::from_center_size(rect.left_center() + egui::vec2(16., 0.), Vec2::splat(21.));
    let mut checked = a.library.checked.contains(&row.id);
    if ui
        .put(checkbox, crate::theme::Check::new(&mut checked, ""))
        .changed()
    {
        if ui.input(|input| input.modifiers.shift) {
            let first = index.min(a.library.anchor);
            let last = index.max(a.library.anchor).min(a.library.rows.len() - 1);
            a.library.checked.extend(
                a.library.rows[first..=last]
                    .iter()
                    .map(|row| row.id.clone()),
            );
        } else if checked {
            a.library.checked.insert(row.id.clone());
        } else {
            a.library.checked.remove(&row.id);
        }
        a.library.anchor = index;
    }

    let [date_column, (left, title_width), author_column, source_column] =
        report_columns(rect, a.prefs.layout.reader.list_title_width);
    let pdf_width = 70.;
    let show_pdf_button = row.has_pdf && title_width >= 220.;
    let title_limit = title_width - if show_pdf_button { pdf_width + 8. } else { 0. };
    let kind = row.get("report_type");
    let kind = if kind.is_empty() { "미분류" } else { &kind };
    let status = if row.archived {
        "보관됨".into()
    } else {
        row.get("status")
    };
    let weak = ui.visuals().weak_text_color();
    let date = row.get("published_date");
    let author = row.get("analysts");
    let source = row.source();
    let status = if status.is_empty() {
        "미분류"
    } else {
        &status
    };
    let title = if title.is_empty() {
        "제목 없는 리포트"
    } else {
        &title
    };
    let title = if row.favorite {
        format!("★  {title}")
    } else {
        title.to_owned()
    };
    let sub_y = rect.top() + 40.;

    let painted_title_width = paint_line(
        ui,
        egui::pos2(left, rect.top() + LINE),
        title_limit,
        &title,
        15.,
        ui.visuals().strong_text_color(),
    );
    let type_width = type_chip(ui, egui::pos2(left, sub_y), kind);
    let sub_left = left + type_width + 8.;
    let snippet = if !row.hit.is_empty() && !row.snippet.is_empty() {
        format!("{} · {}", row.hit, row.snippet)
    } else {
        String::new()
    };
    let links;
    let description = if snippet.is_empty() {
        links = report_links(a, row);
        &links
    } else {
        &snippet
    };
    paint_line(
        ui,
        egui::pos2(sub_left, sub_y),
        (left + title_limit - sub_left).max(0.),
        description,
        12.,
        weak,
    );
    for ((x, width), value) in [
        (date_column, date.as_str()),
        (author_column, author.as_str()),
        (source_column, source.as_str()),
    ] {
        if x == source_column.0 && value.trim().is_empty() {
            // Without a source the status takes its line.
            continue;
        }
        paint_line(
            ui,
            egui::pos2(x, rect.top() + LINE),
            width,
            report_list::display(value),
            13.,
            ui.visuals().text_color(),
        );
    }
    if mode == 2 {
        paint_line(
            ui,
            egui::pos2(left, rect.top() + 62.),
            title_limit,
            &row.get("executive_summary"),
            12.,
            weak,
        );
    }
    let status_y = if source.trim().is_empty() {
        rect.top() + LINE
    } else {
        sub_y
    };
    status_text(
        ui,
        egui::pos2(source_column.0, status_y),
        source_column.1,
        status,
    );
    let source_url = row.get("source_url");
    let tooltip = [title.as_str(), author.as_str(), source.as_str()]
        .into_iter()
        .chain((source_url != source).then_some(source_url.as_str()))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let mut pdf_clicked = show_pdf_button
        && ui
            .push_id(("report-pdf", &row.id), |ui| {
                let pdf = ui.put(
                    Rect::from_min_size(
                        egui::pos2(left + painted_title_width + 8., rect.top() + LINE - 12.),
                        egui::vec2(pdf_width, 24.),
                    ),
                    egui::Button::new("PDF 열기")
                        .small()
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
                crate::ui_audit::mark_scrolled(ui, &pdf, "PDF 열기", "button");
                pdf.clicked()
            })
            .inner;
    if row.has_pdf && !show_pdf_button {
        let pdf = ui
            .put(
                Rect::from_min_size(
                    egui::pos2(actions_left, rect.center().y - 12.),
                    egui::vec2(31., 24.),
                ),
                egui::Button::new("PDF").small(),
            )
            .on_hover_text("원본 PDF 열기");
        crate::ui_audit::mark_scrolled(ui, &pdf, "PDF 열기", "button");
        pdf_clicked |= pdf.clicked();
    }
    let label = crate::deletion::post_label(a.prefs.english, Some(&title));
    let delete = ui
        .push_id(("delete", &row.id), |ui| {
            let response = crate::deletion::icon_at(
                ui,
                Rect::from_min_size(
                    egui::pos2(rect.right() - 33., rect.center().y - 12.),
                    egui::vec2(28., 24.),
                ),
                &label,
            );
            crate::ui_audit::mark_scrolled(ui, &response, &label, "button");
            response.clicked()
        })
        .inner;
    if delete {
        super::delete_reports(a, vec![row.id.clone()], row.get("title"));
    } else if pdf_clicked {
        open_pdf(a, row.id.clone());
    } else if response.clicked() {
        open(a, row.id.clone(), None);
    }
}

fn report_links(a: &Atlas, row: &Row) -> String {
    let company = row.stocks.iter().find_map(|id| {
        a.stocks
            .iter()
            .find(|stock| !stock.deleted && &stock.id == id)
            .map(|stock| stock.name.clone())
    });
    let industry = TopicKind::Industry
        .names(&row.meta)
        .into_iter()
        .next()
        .map(|name| name.replace('/', " › "));
    let macro_topic = TopicKind::Macro.names(&row.meta).into_iter().next();
    [company, industry, macro_topic]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn type_chip(ui: &egui::Ui, pos: Pos2, kind: &str) -> f32 {
    use crate::domain::Kind;
    let category = match kind {
        "종목" => Kind::Review,
        "산업" => Kind::Industry,
        "매크로" => Kind::Macro,
        _ => return paint_line(ui, pos, 48., kind, 12., ui.visuals().weak_text_color()),
    };
    let (fill, ink) = crate::theme::kind_colors(category, ui.visuals().dark_mode);
    let width = if category == Kind::Macro { 51. } else { 39. };
    let rect = Rect::from_min_size(pos - egui::vec2(0., 8.), egui::vec2(width, 16.));
    ui.painter().rect_filled(rect, 4., fill);
    paint_line(ui, pos + egui::vec2(6., 0.), width - 9., kind, 11., ink);
    width
}

fn status_text(ui: &egui::Ui, pos: Pos2, width: f32, status: &str) {
    let visuals = ui.visuals();
    let color = match status {
        "분석 완료" | "연구 반영 완료" => visuals.hyperlink_color,
        "추가 검토 필요" | "AI 분석 대기" => visuals.warn_fg_color,
        _ => visuals.weak_text_color(),
    };
    ui.painter()
        .circle_filled(pos + egui::vec2(4., 0.), 2.4, color);
    paint_line(
        ui,
        pos + egui::vec2(12., 0.),
        width - 12.,
        status,
        12.,
        color,
    );
}

fn paint_line(ui: &egui::Ui, pos: Pos2, width: f32, text: &str, size: f32, color: Color32) -> f32 {
    if text.is_empty() || width < 4. {
        return 0.;
    }
    let mut text = egui::text::LayoutJob::simple_singleline(
        text.into(),
        egui::FontId::proportional(size),
        color,
    );
    text.wrap.max_width = width;
    text.wrap.max_rows = 1;
    text.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(text);
    let width = galley.size().x;
    ui.painter()
        .galley(pos - egui::vec2(0., galley.size().y * 0.5), galley, color);
    width
}

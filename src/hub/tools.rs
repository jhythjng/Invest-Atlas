//! 허브 행 메뉴의 활용 도구: 연결 제안, 표를 추적 지표로 보내기.

use super::items::{self, Item, ItemKind, Target};
use super::suggest::{self, Suggestion};
use super::table::{self, Dates, Plan, Table};
use super::view::job;
use crate::{app::Atlas, page_kit};
use chrono::NaiveDate;
use eframe::egui::{self, RichText};

pub(crate) struct Suggesting {
    item: Item,
    list: Option<Vec<(Suggestion, bool)>>,
}

pub(crate) struct Tabling {
    item: Item,
    tables: Vec<Table>,
    pick: usize,
    value: usize,
    label: Option<usize>,
    date_column: Option<usize>,
    fixed: String,
    name: String,
    unit: String,
    checked: bool,
    target: Option<Target>,
    target_name: String,
    saving: bool,
}

/// 행 메뉴에 두 도구를 더한다. 하나를 고르면 참.
pub(crate) fn menu(a: &mut Atlas, ui: &mut egui::Ui, item: &Item) -> bool {
    let mut done = false;
    if ui.button("연결 제안…").clicked() {
        open_suggestions(a, item.clone());
        done = true;
    }
    if ui.button("표를 추적 지표로…").clicked() {
        open_table(a, item.clone());
        done = true;
    }
    done
}

fn open_suggestions(a: &mut Atlas, item: Item) {
    a.hub.suggesting = Some(Suggesting {
        item: item.clone(),
        list: None,
    });
    job(
        a,
        move |db| suggest::for_item(&db.conn, item.kind, &item.id),
        move |a, list| {
            if let Some(s) = a.hub.suggesting.as_mut() {
                s.list = Some(list.into_iter().map(|s| (s, false)).collect());
            }
        },
    );
}

fn open_table(a: &mut Atlas, item: Item) {
    let target = a.hub.target_now();
    let target_name = a.hub.name_now();
    job(
        a,
        move |db| {
            let body = items::body(&db.conn, &item)?;
            Ok((item, table::tables(&body)))
        },
        move |a, (item, tables)| {
            if tables.is_empty() {
                a.hub.info = format!("「{}」에는 Markdown 표가 없습니다.", item.title);
                return;
            }
            let mut dialog = Tabling {
                fixed: if NaiveDate::parse_from_str(&item.date, "%Y-%m-%d").is_ok() {
                    item.date.clone()
                } else {
                    chrono::Local::now().format("%Y-%m-%d").to_string()
                },
                item,
                tables,
                pick: 0,
                value: 1,
                label: None,
                date_column: None,
                name: String::new(),
                unit: String::new(),
                checked: false,
                target: target.filter(|t| !matches!(t, Target::Topic(_))),
                target_name,
                saving: false,
            };
            defaults(&mut dialog);
            a.hub.tabling = Some(dialog);
        },
    );
}

/// 표를 바꿀 때 열 기본값: 숫자가 든 마지막 열과 날짜가 든 첫 열.
fn defaults(d: &mut Tabling) {
    let t = &d.tables[d.pick];
    let width = t.headers.len();
    let filled = |column: usize, test: &dyn Fn(&str) -> bool| {
        t.rows
            .iter()
            .filter(|row| row.get(column).is_some_and(|c| test(c)))
            .count()
    };
    d.date_column = (0..width).find(|&c| filled(c, &|cell| table::date(cell).is_some()) > 0);
    d.value = (0..width)
        .rev()
        .filter(|c| Some(*c) != d.date_column)
        .max_by_key(|&c| (filled(c, &|cell| table::number(cell).is_some()), c))
        .unwrap_or(width.saturating_sub(1));
    d.label = None;
    d.name = t.headers.get(d.value).cloned().unwrap_or_default();
    d.checked = false;
}

fn plan(d: &Tabling) -> Option<Plan> {
    let dates = match d.date_column {
        Some(column) => Dates::Column(column),
        None => Dates::Fixed(NaiveDate::parse_from_str(d.fixed.trim(), "%Y-%m-%d").ok()?),
    };
    Some(Plan {
        name: d.name.clone(),
        value: d.value,
        label: d.label,
        dates,
    })
}

fn column_combo(ui: &mut egui::Ui, id: &str, headers: &[String], value: &mut usize) -> bool {
    let name = |c: usize| {
        let h = headers.get(c).map(String::as_str).unwrap_or_default();
        if h.is_empty() {
            format!("{}열", c + 1)
        } else {
            h.to_owned()
        }
    };
    let before = *value;
    egui::ComboBox::from_id_salt(id)
        .selected_text(name(*value))
        .show_ui(ui, |ui| {
            for c in 0..headers.len() {
                ui.selectable_value(value, c, name(c));
            }
        });
    before != *value
}

/// 제안 목록: 체크한 것만 연결한다. 기본 선택은 비어 있다. "연결" 버튼을 누르면 참.
pub(crate) fn suggestion_rows(
    ui: &mut egui::Ui,
    list: &mut [(Suggestion, bool)],
    busy: bool,
) -> bool {
    let weak = ui.visuals().weak_text_color();
    for (suggestion, checked) in list.iter_mut() {
        ui.horizontal(|ui| {
            crate::theme::check(ui, checked, RichText::new(&suggestion.name).strong());
            page_kit::chip(ui, suggestion.reason);
        });
        ui.indent(("hub-suggestion", &suggestion.name), |ui| {
            ui.label(RichText::new(format!("“{}”", suggestion.evidence)).color(weak));
        });
    }
    let count = list.iter().filter(|(_, c)| *c).count();
    ui.add_space(4.);
    ui.add_enabled(
        count > 0 && !busy,
        egui::Button::new(format!("선택한 {count}건 연결")),
    )
    .clicked()
}

pub(crate) fn link_chosen(
    a: &Atlas,
    kind: ItemKind,
    id: String,
    chosen: Vec<Target>,
    done: impl FnOnce(&mut Atlas, usize) + Send + 'static,
) {
    job(
        a,
        move |db| {
            let tx = db.conn.transaction()?;
            let mut count = 0;
            for target in &chosen {
                if items::link(&tx, kind, &id, target)? {
                    count += 1;
                }
            }
            tx.commit()?;
            Ok(count)
        },
        done,
    );
}

/// 두 도구 창을 그린다.
pub(crate) fn windows(a: &mut Atlas, ctx: &egui::Context) {
    suggestions_window(a, ctx);
    table_window(a, ctx);
}

fn suggestions_window(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut s) = a.hub.suggesting.take() else {
        return;
    };
    let mut open = true;
    let mut connect = false;
    egui::Window::new("연결 제안")
        .id(egui::Id::new("hub-suggestions"))
        .collapsible(false)
        .default_width(560.)
        .max_height(ctx.screen_rect().height() * 0.8)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(RichText::new(&s.item.title).strong());
            ui.weak(
                "글에서 찾은 종목 · 기업입니다. 자동으로 연결하지 않고, 체크한 것만 연결합니다.",
            );
            ui.separator();
            match s.list.as_mut() {
                None => {
                    ui.spinner();
                }
                Some(list) if list.is_empty() => {
                    ui.strong("제안할 종목 · 기업이 없습니다");
                    ui.weak("이미 연결된 대상은 빼고 찾습니다.");
                }
                Some(list) => {
                    let room = (ctx.screen_rect().height() * 0.8 - 170.).clamp(120., 420.);
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .show(ui, |ui| {
                            connect = suggestion_rows(ui, list, false);
                        });
                }
            }
        });
    if connect {
        let chosen = s
            .list
            .iter()
            .flatten()
            .filter(|(_, c)| *c)
            .map(|(x, _)| x.target.clone())
            .collect::<Vec<_>>();
        link_chosen(a, s.item.kind, s.item.id.clone(), chosen, |a, count| {
            a.hub.invalidate();
            a.hub.info = format!("{count}건을 연결했습니다.");
        });
        return;
    }
    if open {
        a.hub.suggesting = Some(s);
    }
}

fn table_window(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut d) = a.hub.tabling.take() else {
        return;
    };
    let mut open = true;
    let mut save = None;
    egui::Window::new("표를 추적 지표로")
        .id(egui::Id::new("hub-table-indicator"))
        .collapsible(false)
        .default_width(620.)
        // 낮은 창에서도 확인 체크와 저장 버튼까지 스크롤로 닿는다.
        .vscroll(true)
        .max_height(ctx.screen_rect().height() * 0.85)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(RichText::new(&d.item.title).strong());
            ui.weak("숫자 열을 골라 추적 지표 측정 기록으로 저장합니다. 단위는 짐작하지 않으니 직접 적으세요.");
            ui.separator();
            if d.tables.len() > 1 {
                let before = d.pick;
                egui::ComboBox::from_id_salt("hub-table-pick")
                    .selected_text(format!("표 {}", d.pick + 1))
                    .show_ui(ui, |ui| {
                        for (i, t) in d.tables.iter().enumerate() {
                            ui.selectable_value(
                                &mut d.pick,
                                i,
                                format!("표 {} · {}열 · {}행", i + 1, t.headers.len(), t.rows.len()),
                            );
                        }
                    });
                if before != d.pick {
                    defaults(&mut d);
                }
            }
            let headers = d.tables[d.pick].headers.clone();
            egui::Grid::new("hub-table-form")
                .num_columns(2)
                .spacing([12., 8.])
                .show(ui, |ui| {
                    ui.label("값 열");
                    if column_combo(ui, "hub-table-value", &headers, &mut d.value) {
                        d.name = headers.get(d.value).cloned().unwrap_or_default();
                        d.checked = false;
                    }
                    ui.end_row();
                    ui.label("이름 나누는 열");
                    ui.horizontal(|ui| {
                        let mut split = d.label.is_some();
                        if crate::theme::check(ui, &mut split, "행마다 다른 지표").changed() {
                            d.label = split.then_some(0);
                            d.checked = false;
                        }
                        if let Some(label) = d.label.as_mut() {
                            if column_combo(ui, "hub-table-label", &headers, label) {
                                d.checked = false;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("날짜");
                    ui.horizontal(|ui| {
                        let mut by_column = d.date_column.is_some();
                        if crate::theme::check(ui, &mut by_column, "날짜 열 사용").changed() {
                            d.date_column = by_column.then_some(0);
                            d.checked = false;
                        }
                        match d.date_column.as_mut() {
                            Some(column) => {
                                if column_combo(ui, "hub-table-date", &headers, column) {
                                    d.checked = false;
                                }
                            }
                            None => {
                                ui.label("모든 행");
                                if ui
                                    .add(
                                        crate::theme::field(&mut d.fixed)
                                            .desired_width(110.)
                                            .hint_text("YYYY-MM-DD"),
                                    )
                                    .changed()
                                {
                                    d.checked = false;
                                }
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("지표 이름");
                    if ui
                        .add(
                            crate::theme::field(&mut d.name)
                                .desired_width(260.)
                                .hint_text("비우면 이름 열의 값만 씁니다"),
                        )
                        .changed()
                    {
                        d.checked = false;
                    }
                    ui.end_row();
                    ui.label("단위");
                    if ui
                        .add(
                            crate::theme::field(&mut d.unit)
                                .desired_width(120.)
                                .hint_text("예: 달러, %, 억원"),
                        )
                        .changed()
                    {
                        d.checked = false;
                    }
                    ui.end_row();
                    ui.label("연결 종목");
                    match &d.target {
                        Some(_) => ui.label(&d.target_name),
                        None => ui.weak("없음 · 전체 추적 지표에만 보입니다"),
                    };
                    ui.end_row();
                });
            ui.separator();
            let Some(plan) = plan(&d) else {
                ui.colored_label(ui.visuals().warn_fg_color, "날짜를 YYYY-MM-DD로 적으세요.");
                return;
            };
            let preview = table::preview(&d.tables[d.pick], &plan);
            ui.strong(format!(
                "저장할 측정값 {}건 · 건너뛸 행 {}건",
                preview.points.len(),
                preview.skipped.len()
            ));
            egui::ScrollArea::vertical()
                .id_salt("hub-table-preview")
                .max_height((ctx.screen_rect().height() * 0.3).clamp(90., 220.))
                .show(ui, |ui| {
                    egui::Grid::new("hub-table-points")
                        .striped(true)
                        .num_columns(4)
                        .show(ui, |ui| {
                            for head in ["행", "날짜", "지표", "값"] {
                                ui.weak(head);
                            }
                            ui.end_row();
                            for p in preview.points.iter().take(60) {
                                ui.weak(p.row.to_string());
                                ui.label(p.date.to_string());
                                ui.label(&p.name);
                                ui.label(if d.unit.trim().is_empty() {
                                    p.value.to_string()
                                } else {
                                    format!("{} {}", p.value, d.unit.trim())
                                });
                                ui.end_row();
                            }
                        });
                    if preview.points.len() > 60 {
                        ui.weak(format!("외 {}건", preview.points.len() - 60));
                    }
                    for (row, reason) in preview.skipped.iter().take(12) {
                        ui.weak(format!("{row}행 건너뜀 · {reason}"));
                    }
                });
            ui.separator();
            if preview.points.len() > table::MAX_SAVE {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("한 번에 {}건까지 저장합니다. 열이나 표를 나눠 고르세요.", table::MAX_SAVE),
                );
            }
            let confirm = crate::theme::check(ui, &mut d.checked, "열 · 단위 · 날짜를 확인했습니다");
            crate::ui_audit::mark_scrolled(ui, &confirm, "열 · 단위 · 날짜를 확인했습니다", "checkbox");
            let ready = d.checked
                && !d.saving
                && !preview.points.is_empty()
                && preview.points.len() <= table::MAX_SAVE;
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(format!("{}건 저장", preview.points.len())),
                )
                .clicked()
            {
                save = Some(preview.points);
            }
        });
    if let Some(points) = save {
        d.saving = true;
        let unit = d.unit.clone();
        let title = d.item.title.clone();
        let target = d.target.clone();
        job(
            a,
            move |db| {
                let stock = match &target {
                    Some(Target::Stock(id)) => Some(id.clone()),
                    Some(Target::Company(id)) => db
                        .conn
                        .query_row("SELECT stock FROM intel_company WHERE id=?1", [id], |r| {
                            r.get::<_, Option<String>>(0)
                        })
                        .unwrap_or(None),
                    _ => None,
                };
                table::save(db, &points, &unit, stock.as_deref(), &title)
            },
            |a, saved| {
                a.hub.tabling = None;
                a.hub.info = if saved.existing > 0 {
                    format!(
                        "측정값 {}건을 추적 지표에 저장했습니다. 같은 값 {}건은 이미 있어 건너뛰었습니다.",
                        saved.saved, saved.existing
                    )
                } else {
                    format!("측정값 {}건을 추적 지표에 저장했습니다.", saved.saved)
                };
                a.refresh();
            },
        );
    }
    if open {
        a.hub.tabling = Some(d);
    }
}

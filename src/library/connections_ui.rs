use super::{
    job, mark, open, related_reports, resolve, stock_terms, RelatedReport, Report, TopicKind,
};
use crate::{
    app::Atlas,
    domain::{Kind, Stock},
    theme, workspace,
};
use eframe::egui::{self, RichText};
use serde_json::json;

#[derive(Default)]
pub(super) struct State {
    pub editing: Option<String>,
    pub related: Option<RelatedResults>,
}

#[derive(Clone, PartialEq)]
struct RelatedKey {
    id: String,
    generation: u64,
    companies: Vec<String>,
    industries: Vec<String>,
    macro_topics: Vec<String>,
}

pub(super) struct RelatedResults {
    key: RelatedKey,
    rows: Option<Result<Vec<RelatedReport>, String>>,
}

enum Action {
    OpenCompany(String),
    UpdateCompany(String, bool),
    RemoveUnlinkedCompany(String),
    CreateCompany(String),
    OpenTopic(TopicKind, String),
    UpdateTopic(TopicKind, String, bool),
}

pub(super) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(report) = a.library.report.as_ref() else {
        return;
    };
    let id = report.id.clone();
    let mut editing = a.library.connections.editing.as_ref() == Some(&id);
    let mut action = None;
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline("연결된 연구", 15.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(if editing { "완료" } else { "연결 편집" })
                        .clicked()
                    {
                        editing = !editing;
                    }
                });
            });
            ui.add_space(6.);
            ui.push_id(&report.id, |ui| {
                connection_row(ui, "종목", |ui| {
                    company_links(ui, &a.stocks, report, editing, &mut action);
                });
                for kind in [TopicKind::Industry, TopicKind::Macro] {
                    ui.push_id(kind.field(), |ui| {
                        connection_row(ui, kind.label(), |ui| {
                            topic_links(a, ui, report, kind, editing, &mut action);
                        });
                    });
                }
            });
        });
    a.library.connections.editing = editing.then_some(id);
    if let Some(action) = action {
        apply(a, action);
    }
}

fn connection_row(ui: &mut egui::Ui, label: &str, draw: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.add_sized([70., 25.], egui::Label::new(RichText::new(label).strong()));
        ui.horizontal_wrapped(draw);
    });
}

fn pill(ui: &mut egui::Ui, kind: Kind, label: &str) -> egui::Response {
    let (background, ink) = theme::kind_colors(kind, ui.visuals().dark_mode);
    ui.add(
        egui::Button::new(theme::headline(label, 12.).color(ink))
            .fill(background)
            .corner_radius(5)
            .min_size(egui::vec2(0., 25.)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn remove(ui: &mut egui::Ui, name: &str) -> bool {
    ui.small_button("×")
        .on_hover_text(format!("{name} 연결 해제"))
        .clicked()
}

fn unlinked_companies(report: &Report, stocks: &[Stock]) -> Vec<String> {
    super::list(&report.meta, "companies")
        .into_iter()
        .filter(|name| {
            !report.stocks.iter().any(|id| id == name)
                && !stocks.iter().any(|stock| {
                    report.stocks.contains(&stock.id) && stock.name.eq_ignore_ascii_case(name)
                })
                && !resolve(stocks, name).is_some_and(|stock| report.stocks.contains(&stock.id))
        })
        .collect()
}

fn company_links(
    ui: &mut egui::Ui,
    stocks: &[Stock],
    report: &Report,
    editing: bool,
    action: &mut Option<Action>,
) {
    for id in &report.stocks {
        let Some(stock) = stocks.iter().find(|stock| stock.id == *id) else {
            continue;
        };
        ui.push_id(id, |ui| {
            ui.horizontal(|ui| {
                if stock.deleted {
                    ui.weak(format!("{} · 삭제됨", stock.name));
                } else if pill(ui, Kind::Review, &stock.name)
                    .on_hover_text(format!("{} 종목 개요 열기", stock.name))
                    .clicked()
                {
                    *action = Some(Action::OpenCompany(id.clone()));
                }
                if editing && remove(ui, &stock.name) {
                    *action = Some(Action::UpdateCompany(id.clone(), false));
                }
            });
        });
    }
    let names = unlinked_companies(report, stocks);
    for name in &names {
        ui.horizontal(|ui| {
            ui.weak(format!("{name} (미연결)"))
                .on_hover_text("리포트에서 불러온 기업명입니다. 종목을 추가하면 연결됩니다.");
            if editing && remove(ui, name) {
                *action = Some(Action::RemoveUnlinkedCompany(name.clone()));
            }
        });
    }
    if !editing {
        if report.stocks.is_empty() && names.is_empty() {
            ui.weak("연결된 종목 없음");
        }
        return;
    }
    ui.menu_button("종목 추가", |ui| {
        let key = ui.id().with("company-search");
        let mut query = ui
            .data_mut(|data| data.get_temp::<String>(key))
            .unwrap_or_default();
        ui.add(
            egui::TextEdit::singleline(&mut query)
                .desired_width(228.)
                .hint_text("기업명 · 종목 코드"),
        );
        let normalized_query = query.trim().to_lowercase();
        let matches = stocks.iter().filter(|stock| {
            !stock.deleted
                && !report.stocks.contains(&stock.id)
                && (normalized_query.is_empty()
                    || stock_terms(stock)
                        .to_lowercase()
                        .contains(&normalized_query))
        });
        egui::ScrollArea::vertical()
            .max_height(220.)
            .show(ui, |ui| {
                for stock in matches.take(12) {
                    let label = if stock.ticker.is_empty() {
                        stock.name.clone()
                    } else {
                        format!("{} · {}", stock.name, stock.ticker)
                    };
                    if ui.selectable_label(false, label).clicked() {
                        *action = Some(Action::UpdateCompany(stock.id.clone(), true));
                        query.clear();
                        ui.close_menu();
                    }
                }
            });
        if !query.trim().is_empty() && ui.button("＋ 종목 추가").clicked() {
            *action = Some(Action::CreateCompany(query.trim().to_owned()));
            query.clear();
            ui.close_menu();
        }
        ui.data_mut(|data| data.insert_temp(key, query));
    });
}

fn topic_links(
    a: &Atlas,
    ui: &mut egui::Ui,
    report: &Report,
    kind: TopicKind,
    editing: bool,
    action: &mut Option<Action>,
) {
    let names = kind.names(&report.meta);
    let color = match kind {
        TopicKind::Industry => Kind::Industry,
        TopicKind::Macro => Kind::Macro,
    };
    for name in &names {
        ui.horizontal(|ui| {
            if pill(ui, color, name)
                .on_hover_text(format!("{name}의 리포트와 종목 보기"))
                .clicked()
            {
                *action = Some(Action::OpenTopic(kind, name.clone()));
            }
            if editing && remove(ui, name) {
                *action = Some(Action::UpdateTopic(kind, name.clone(), false));
            }
        });
    }
    if !editing {
        if names.is_empty() {
            ui.weak(format!("연결된 {} 없음", kind.label()));
        }
        return;
    }
    ui.menu_button(format!("{} 추가", kind.label()), |ui| {
        let key = ui.id().with("topic-search");
        let mut query = ui
            .data_mut(|data| data.get_temp::<String>(key))
            .unwrap_or_default();
        let input = ui.add(
            egui::TextEdit::singleline(&mut query)
                .desired_width(228.)
                .hint_text("주제 검색 또는 새 이름"),
        );
        let mut candidates = Vec::new();
        if kind == TopicKind::Industry {
            for industry in a
                .stocks
                .iter()
                .filter(|stock| report.stocks.contains(&stock.id))
                .map(|stock| stock.industry.trim())
                .filter(|name| !name.is_empty())
            {
                if !candidates.contains(&industry) {
                    candidates.push(industry);
                }
            }
        }
        for (_, name, _, _) in a.library.entities.get(kind.field()).into_iter().flatten() {
            if !candidates.contains(&name.as_str()) {
                candidates.push(name);
            }
        }
        let q = query.trim().to_lowercase();
        let can_create = !q.is_empty()
            && !names.iter().any(|name| name.to_lowercase() == q)
            && !candidates.iter().any(|name| name.to_lowercase() == q);
        let mut added = None;
        egui::ScrollArea::vertical()
            .max_height(220.)
            .show(ui, |ui| {
                for name in candidates
                    .iter()
                    .filter(|name| {
                        name.to_lowercase().contains(&q)
                            && !names
                                .iter()
                                .any(|selected| selected.eq_ignore_ascii_case(name))
                    })
                    .take(12)
                {
                    if ui.selectable_label(false, *name).clicked() {
                        added = Some((*name).to_owned());
                    }
                }
            });
        let enter = !a.desk.ime_preedit
            && (input.has_focus() || input.lost_focus())
            && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if can_create && (ui.button(format!("‘{}’ 추가", query.trim())).clicked() || enter) {
            added = Some(query.trim().to_owned());
        } else if enter && !names.iter().any(|name| name.to_lowercase() == q) {
            if let Some(name) = candidates.iter().find(|name| name.to_lowercase() == q) {
                added = Some((*name).to_owned());
            }
        }
        if let Some(name) = added {
            *action = Some(Action::UpdateTopic(kind, name, true));
            query.clear();
            ui.close_menu();
        }
        ui.data_mut(|data| data.insert_temp(key, query));
    });
}

fn apply(a: &mut Atlas, action: Action) {
    match action {
        Action::OpenCompany(id) => workspace::open_stock(a, &id),
        Action::OpenTopic(kind, name) => super::browse::open_topic(a, kind, &name),
        Action::CreateCompany(name) => crate::stock_form::add_named(a, &name),
        Action::UpdateCompany(id, add) => {
            let report = a.library.report.as_mut().unwrap();
            set_company_link(report, &a.stocks, &id, add);
            mark(a);
        }
        Action::RemoveUnlinkedCompany(name) => {
            let report = a.library.report.as_mut().unwrap();
            let mut current = super::list(&report.meta, "companies");
            current.retain(|item| *item != name);
            report.meta.insert("companies".into(), json!(current));
            mark(a);
        }
        Action::UpdateTopic(kind, name, add) => {
            let report = a.library.report.as_mut().unwrap();
            let mut names = kind.names(&report.meta);
            if add {
                names.push(name);
            } else {
                names.retain(|item| *item != name);
            }
            kind.set_names(&mut report.meta, &names);
            mark(a);
        }
    }
}

fn set_company_link(report: &mut Report, stocks: &[Stock], id: &str, add: bool) {
    let mut names = unlinked_companies(report, stocks);
    report.stocks.retain(|linked| linked != id);
    if add {
        report.stocks.push(id.to_owned());
    }
    names.retain(|name| {
        !resolve(stocks, name).is_some_and(|stock| report.stocks.contains(&stock.id))
            && !stocks.iter().any(|stock| {
                report.stocks.contains(&stock.id) && stock.name.eq_ignore_ascii_case(name)
            })
    });
    for stock in stocks
        .iter()
        .filter(|stock| report.stocks.contains(&stock.id))
    {
        names.push(stock.name.clone());
    }
    report.meta.insert("companies".into(), json!(names));
}

pub(super) fn related(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(report) = a.library.report.as_ref() else {
        return;
    };
    let key = RelatedKey {
        id: report.id.clone(),
        generation: a.library.topic_generation,
        companies: report.stocks.clone(),
        industries: TopicKind::Industry.names(&report.meta),
        macro_topics: TopicKind::Macro.names(&report.meta),
    };
    if a.library
        .connections
        .related
        .as_ref()
        .is_none_or(|results| results.key != key)
    {
        let report = report.clone();
        let requested = key.clone();
        a.library.connections.related = Some(RelatedResults { key, rows: None });
        job(
            a,
            move |db| Ok(related_reports(db, &report, 12).map_err(|err| err.to_string())),
            move |a, rows| {
                if let Some(results) = a
                    .library
                    .connections
                    .related
                    .as_mut()
                    .filter(|results| results.key == requested)
                {
                    results.rows = Some(rows);
                }
            },
        );
    }
    ui.label(theme::headline("관련 리포트", 15.));
    let mut selected = None;
    match a
        .library
        .connections
        .related
        .as_ref()
        .and_then(|result| result.rows.as_ref())
    {
        None => {
            ui.weak("연결된 자료를 찾는 중입니다.");
        }
        Some(Err(_)) => {
            ui.weak("관련 리포트를 불러오지 못했습니다.");
        }
        Some(Ok(rows)) if rows.is_empty() => {
            ui.weak("같은 종목, 산업 또는 매크로 주제를 공유하는 리포트가 없습니다.");
        }
        Some(Ok(rows)) => {
            for related in rows {
                let row = &related.row;
                ui.horizontal_wrapped(|ui| {
                    if ui.link(row.get("title")).clicked() {
                        selected = Some(row.id.clone());
                    }
                    ui.weak(
                        [row.get("institution"), row.get("published_date")]
                            .into_iter()
                            .filter(|value| !value.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · "),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    for id in &related.stocks {
                        if let Some(stock) = a.stocks.iter().find(|stock| stock.id == *id) {
                            theme::kind_label(ui, Kind::Review, &stock.name);
                        }
                    }
                    for name in &related.industries {
                        theme::kind_label(ui, Kind::Industry, name);
                    }
                    for name in &related.macro_topics {
                        theme::kind_label(ui, Kind::Macro, name);
                    }
                });
                ui.add_space(5.);
            }
        }
    }
    if let Some(id) = selected {
        open(a, id, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn company_link_changes_keep_unresolved_imported_names() {
        let stock = Stock {
            id: "company".into(),
            name: "삼성전자".into(),
            english_name: "Samsung Electronics".into(),
            ..Default::default()
        };
        let mut report = Report::new();
        report.meta.insert(
            "companies".into(),
            json!(["Samsung Electronics", "새 회사"]),
        );
        let stocks = [stock];

        set_company_link(&mut report, &stocks, "company", true);
        assert_eq!(report.stocks, ["company"]);
        assert_eq!(
            super::super::list(&report.meta, "companies"),
            ["새 회사", "삼성전자"]
        );

        set_company_link(&mut report, &stocks, "company", false);
        assert!(report.stocks.is_empty());
        assert_eq!(super::super::list(&report.meta, "companies"), ["새 회사"]);
    }
}

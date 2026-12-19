use crate::{
    app::{Atlas, Page},
    database::Database,
    deletion::{self, Target},
    domain::{self, Kind},
    library::view::job,
    page_kit, theme,
    workspace::{self, Folder, Layout},
};
use anyhow::Result;
use eframe::egui;
use rusqlite::params;
use std::collections::HashSet;

#[derive(Default)]
pub struct CollectionDesk {
    loaded: Option<(String, u64, Vec<String>)>,
    items: Vec<Item>,
    loading: bool,
    filter: String,
    kind: Filter,
    sort: Order,
    edit: Option<Edit>,
    adding: bool,
    search: String,
    search_kind: Filter,
    search_requested: Option<(String, Filter)>,
    found: Vec<Item>,
    searching: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Documents,
    Stocks,
    Reports,
}

impl Filter {
    const ALL: [Self; 4] = [Self::All, Self::Documents, Self::Stocks, Self::Reports];

    fn label(self) -> &'static str {
        match self {
            Self::All => "전체",
            Self::Documents => "기록",
            Self::Stocks => "종목",
            Self::Reports => "리포트",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Order {
    #[default]
    Updated,
    Title,
    Type,
}

#[derive(Default)]
struct Edit {
    id: Option<String>,
    name: String,
    purpose: String,
}

#[derive(Clone, Copy)]
enum ItemKind {
    Document(Kind),
    Stock,
    Report,
}

impl ItemKind {
    fn category(self) -> Filter {
        match self {
            Self::Document(_) => Filter::Documents,
            Self::Stock => Filter::Stocks,
            Self::Report => Filter::Reports,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Document(kind) => kind.label(false),
            Self::Stock => "종목",
            Self::Report => "리포트",
        }
    }
}

#[derive(Clone)]
struct Item {
    id: String,
    kind: ItemKind,
    title: String,
    property: String,
    date: String,
    updated: String,
}

pub(crate) fn normalize(layout: &mut Layout) {
    let mut ids = HashSet::new();
    for folder in &mut layout.folders {
        if folder.id.is_empty() || !ids.insert(folder.id.clone()) {
            folder.id = domain::id();
            ids.insert(folder.id.clone());
        }
    }
    if !ids.contains(&layout.active_folder) {
        layout.active_folder = layout
            .folders
            .first()
            .map(|f| f.id.clone())
            .unwrap_or_default();
    }
}

pub fn open(a: &mut Atlas, id: &str) {
    if a.prefs.layout.active_folder != id {
        a.desk.collections.filter.clear();
        a.desk.collections.kind = Filter::All;
    }
    a.prefs.layout.active_folder = id.to_owned();
    if a.prefs.page == Page::Collections {
        a.persist();
    } else {
        a.navigate(Page::Collections);
    }
}

pub fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    if !a
        .prefs
        .layout
        .folders
        .iter()
        .any(|f| f.id == a.prefs.layout.active_folder)
    {
        normalize(&mut a.prefs.layout);
    }
    // A short page keeps its width; on a wide screen it sits in the middle.
    theme::page(ui, 1250., |ui| {
        let collection = a
            .prefs
            .layout
            .folders
            .iter()
            .find(|f| f.id == a.prefs.layout.active_folder)
            .cloned();
        page_toolbar(a, ui, collection.as_ref());
        let Some(collection) = collection else {
            crate::page_kit::empty(
                ui,
                "첫 연구 컬렉션 만들기",
                "위쪽 ＋ 새 컬렉션으로 반도체 업황, 금리 인하기처럼 한 주제의 이름과 연구 목적을 정하면 기록, 종목, 리포트를 그 안에 모아 볼 수 있습니다.",
            );
            return;
        };
        theme::panel(ui)
            .inner_margin(egui::Margin::symmetric(19, 15))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::headline(&collection.name, 29.));
                    if collection.pinned {
                        ui.weak("사이드바에 고정됨");
                    }
                });
                if !collection.purpose.trim().is_empty() {
                    ui.add(egui::Label::new(&collection.purpose).wrap());
                }
            });
        sync_items(a, &collection);
        collection_items(a, ui, &collection);
    });
    edit_window(a, ui.ctx());
    add_window(a, ui.ctx());
}

/// Page header like the other pages: where the page sits, its name, what it
/// is for, and the collection switch and ＋ 새 컬렉션 on the right.
fn page_toolbar(a: &mut Atlas, ui: &mut egui::Ui, collection: Option<&Folder>) {
    let mut create = false;
    crate::page_kit::header(
        ui,
        "내 라이브러리",
        "연구 컬렉션",
        "한 투자 주제에 필요한 기록, 종목, 리포트를 한곳에 모아 봅니다.",
        |ui| {
            create = theme::new_record(ui, "＋ 새 컬렉션", true).clicked();
            collection_switch(a, ui, collection);
        },
    );
    if create {
        a.desk.collections.edit = Some(Edit::default());
    }
    ui.add_space(crate::page_kit::GAP - ui.spacing().item_spacing.y);
}

/// Switch between collections; shown once there is at least one.
fn collection_switch(a: &mut Atlas, ui: &mut egui::Ui, collection: Option<&Folder>) {
    if a.prefs.layout.folders.is_empty() {
        return;
    }
    egui::ComboBox::from_id_salt("select-mixed-collection")
        .selected_text(collection.map(|f| f.name.as_str()).unwrap_or("컬렉션 선택"))
        .show_ui(ui, |ui| {
            let mut next = None;
            for folder in &a.prefs.layout.folders {
                if ui
                    .selectable_label(folder.id == a.prefs.layout.active_folder, &folder.name)
                    .clicked()
                {
                    next = Some(folder.id.clone());
                }
            }
            if let Some(id) = next {
                open(a, &id);
            }
        });
}

fn collection_items(a: &mut Atlas, ui: &mut egui::Ui, collection: &Folder) {
    ui.add_space(8.);
    ui.horizontal_wrapped(|ui| {
        for filter in Filter::ALL {
            let count = a
                .desk
                .collections
                .items
                .iter()
                .filter(|item| filter == Filter::All || item.kind.category() == filter)
                .count();
            let on = a.desk.collections.kind == filter;
            if page_kit::tab_pill(ui, filter.label(), count, on).clicked() {
                a.desk.collections.kind = filter;
            }
        }
    });
    ui.add_space(10.);
    let query = a.desk.collections.filter.trim().to_lowercase();
    let mut rows = a
        .desk
        .collections
        .items
        .iter()
        .filter(|i| {
            (a.desk.collections.kind == Filter::All || i.kind.category() == a.desk.collections.kind)
                && (query.is_empty()
                    || i.title.to_lowercase().contains(&query)
                    || i.property.to_lowercase().contains(&query))
        })
        .cloned()
        .collect::<Vec<_>>();
    rows.sort_by(|a_row, b_row| match a.desk.collections.sort {
        Order::Updated => b_row.updated.cmp(&a_row.updated),
        Order::Title => a_row.title.cmp(&b_row.title),
        Order::Type => a_row
            .kind
            .label()
            .cmp(b_row.kind.label())
            .then_with(|| a_row.title.cmp(&b_row.title)),
    });
    let count = page_kit::count(rows.len(), false, false);
    let pinned = collection.pinned;
    let mut manage: Option<Manage> = None;
    page_kit::list(
        ui,
        "항목",
        Some(&count),
        |ui| {
            if theme::primary(ui, "항목 추가").clicked() {
                manage = Some(Manage::Add);
            }
            ui.menu_button("컬렉션 관리", |ui| {
                if ui.button("이름 및 연구 목적 편집").clicked() {
                    manage = Some(Manage::Edit);
                    ui.close_menu();
                }
                let pin = if pinned {
                    "사이드바 고정 해제"
                } else {
                    "사이드바에 고정"
                };
                if ui.button(pin).clicked() {
                    manage = Some(Manage::Pin);
                    ui.close_menu();
                }
                if deletion::icon(ui, "컬렉션 삭제").clicked() {
                    manage = Some(Manage::Delete);
                    ui.close_menu();
                }
            });
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                page_kit::search(
                    ui,
                    &mut a.desk.collections.filter,
                    "제목 · 분류 · 출처 검색",
                    egui::Id::new("collection-search"),
                    200.,
                );
                egui::ComboBox::from_id_salt("collection-order")
                    .selected_text(order_label(a.desk.collections.sort))
                    .show_ui(ui, |ui| {
                        for order in [Order::Updated, Order::Title, Order::Type] {
                            ui.selectable_value(
                                &mut a.desk.collections.sort,
                                order,
                                order_label(order),
                            );
                        }
                    });
            });
            ui.add_space(6.);
            if rows.is_empty() {
                if a.desk.collections.loading {
                    ui.spinner();
                } else if a.desk.collections.items.is_empty() {
                    page_kit::list_empty(
                        ui,
                        "아직 담은 항목이 없습니다.",
                        "오른쪽 위 항목 추가로 기록, 종목 또는 리포트를 담으세요.",
                    );
                } else {
                    page_kit::list_empty(
                        ui,
                        "현재 보기와 일치하는 항목이 없습니다.",
                        "검색어나 유형 탭을 바꿔 보세요.",
                    );
                }
                return;
            }
            let compact = ui.available_width() < 680.;
            let kind_width = if compact { 107. } else { 128. };
            let property_width = 178.;
            let date_width = 112.;
            let metadata_width = if compact {
                0.
            } else {
                property_width + date_width
            };
            let title_width =
                (ui.available_width() - kind_width - metadata_width - 42.).clamp(90., 545.);
            ui.horizontal(|ui| {
                table_label(ui, kind_width, "유형");
                table_label(ui, title_width, "이름");
                if !compact {
                    table_label(ui, property_width, "분류 · 출처");
                    table_label(ui, date_width, "일자");
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt((&collection.id, "mixed-collection-rows"))
                .auto_shrink([false, false])
                .show_rows(ui, 31., rows.len(), |ui, visible| {
                    for index in visible {
                        let item = &rows[index];
                        ui.push_id(&item.id, |ui| {
                            ui.horizontal(|ui| {
                                let kind = match item.kind {
                                    ItemKind::Document(kind) => kind,
                                    ItemKind::Stock => Kind::Review,
                                    ItemKind::Report => Kind::Note,
                                };
                                ui.allocate_ui(egui::vec2(kind_width, 26.), |ui| {
                                    ui.set_width(kind_width);
                                    theme::kind_label(ui, kind, item.kind.label());
                                });
                                let title = if item.title.is_empty() {
                                    "제목 없는 기록"
                                } else {
                                    &item.title
                                };
                                let button = ui
                                    .allocate_ui_with_layout(
                                        egui::vec2(title_width, 26.),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_width(title_width);
                                            ui.add(egui::Button::new(title).frame(false).truncate())
                                                .on_hover_text(title)
                                        },
                                    )
                                    .inner;
                                if button.clicked() {
                                    activate(a, item);
                                }
                                if !compact {
                                    table_label(ui, property_width, &item.property);
                                    table_label(ui, date_width, &item.date);
                                }
                                button.context_menu(|ui| {
                                    if !item.property.is_empty() {
                                        ui.label(&item.property);
                                    }
                                    if !item.date.is_empty() {
                                        ui.weak(&item.date);
                                    }
                                    if ui.button("컬렉션에서만 제거").clicked() {
                                        remove(a, &collection.id, item);
                                        ui.close_menu();
                                    }
                                });
                            });
                        });
                    }
                });
        },
    );
    match manage {
        Some(Manage::Add) => {
            a.desk.collections.adding = true;
            a.desk.collections.search_requested = None;
        }
        Some(Manage::Edit) => {
            a.desk.collections.edit = Some(Edit {
                id: Some(collection.id.clone()),
                name: collection.name.clone(),
                purpose: collection.purpose.clone(),
            });
        }
        Some(Manage::Pin) => {
            if let Some(folder) = a
                .prefs
                .layout
                .folders
                .iter_mut()
                .find(|f| f.id == collection.id)
            {
                folder.pinned = !folder.pinned;
                a.persist();
            }
        }
        Some(Manage::Delete) => deletion::ask(
            a,
            Target::Collection(collection.name.clone()),
            &collection.name,
            false,
        ),
        None => {}
    }
}

/// What the collection's 항목 추가 button and 컬렉션 관리 menu asked for, applied
/// after the list is drawn.
enum Manage {
    Add,
    Edit,
    Pin,
    Delete,
}

fn table_label(ui: &mut egui::Ui, width: f32, text: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 24.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(egui::RichText::new(text).weak()).truncate())
                .on_hover_text(text);
        },
    );
}

fn order_label(order: Order) -> &'static str {
    match order {
        Order::Updated => "최근 수정순",
        Order::Title => "이름순",
        Order::Type => "유형순",
    }
}

fn edit_window(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut edit) = a.desk.collections.edit.take() else {
        return;
    };
    let mut open = true;
    let mut saved = false;
    egui::Window::new(if edit.id.is_some() {
        "컬렉션 편집"
    } else {
        "새 컬렉션"
    })
    .id(egui::Id::new("edit-mixed-collection"))
    .open(&mut open)
    .default_width(390.)
    .show(ctx, |ui| {
        ui.label("컬렉션 이름");
        ui.add(
            egui::TextEdit::singleline(&mut edit.name)
                .char_limit(100)
                .desired_width(f32::INFINITY),
        );
        ui.label("연구 목적");
        ui.add(
            egui::TextEdit::multiline(&mut edit.purpose)
                .char_limit(2000)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        let name = edit.name.trim();
        let available = !name.is_empty()
            && !a
                .prefs
                .layout
                .folders
                .iter()
                .any(|f| f.name == name && Some(&f.id) != edit.id.as_ref());
        if !available && !name.is_empty() {
            ui.weak("같은 이름의 컬렉션이 있습니다.");
        }
        if ui
            .add_enabled(available, theme::primary_button(ui, "저장"))
            .clicked()
        {
            if let Some(id) = edit.id.as_ref() {
                if let Some(folder) = a.prefs.layout.folders.iter_mut().find(|f| &f.id == id) {
                    folder.name = name.to_owned();
                    folder.purpose = edit.purpose.trim().to_owned();
                }
                a.persist();
            } else {
                let id = domain::id();
                a.prefs.layout.folders.push(Folder {
                    id: id.clone(),
                    name: name.to_owned(),
                    purpose: edit.purpose.trim().to_owned(),
                    ..Default::default()
                });
                self::open(a, &id);
            }
            saved = true;
        }
    });
    if open && !saved {
        a.desk.collections.edit = Some(edit);
    }
}

fn add_window(a: &mut Atlas, ctx: &egui::Context) {
    if !a.desk.collections.adding {
        return;
    }
    let mut visible = true;
    let id = a.prefs.layout.active_folder.clone();
    egui::Window::new("컬렉션에 항목 추가")
        .open(&mut visible)
        .default_width(520.)
        .show(ctx, |ui| {
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                for filter in Filter::ALL {
                    changed |= ui
                        .selectable_value(
                            &mut a.desk.collections.search_kind,
                            filter,
                            filter.label(),
                        )
                        .changed();
                }
            });
            let query = ui.add(
                egui::TextEdit::singleline(&mut a.desk.collections.search)
                    .hint_text("제목, 종목코드, 증권사 또는 태그")
                    .desired_width(280.),
            );
            if ui.button("검색").clicked()
                || changed
                || query.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                || a.desk.collections.search_requested.is_none()
            {
                search(a);
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(360.)
                .show(ui, |ui| {
                    if a.desk.collections.searching {
                        ui.spinner();
                    } else if a.desk.collections.found.is_empty() {
                        ui.weak("검색 조건과 일치하는 항목이 없습니다.");
                    }
                    for item in a.desk.collections.found.clone() {
                        let Some(folder) = a.prefs.layout.folders.iter().find(|f| f.id == id)
                        else {
                            break;
                        };
                        let previous = contains(folder, &item);
                        let mut checked = previous;
                        ui.horizontal(|ui| {
                            ui.weak(item.kind.label());
                            let title = if item.title.is_empty() {
                                "제목 없는 기록"
                            } else {
                                &item.title
                            };
                            ui.checkbox(&mut checked, title)
                                .on_hover_text(&item.property);
                        });
                        if previous != checked {
                            if checked {
                                add(a, &id, &item);
                            } else {
                                remove(a, &id, &item);
                            }
                        }
                    }
                });
        });
    a.desk.collections.adding = visible;
}

fn search(a: &mut Atlas) {
    let request = (
        a.desk.collections.search.trim().to_lowercase(),
        a.desk.collections.search_kind,
    );
    a.desk.collections.found.clear();
    a.desk.collections.searching = true;
    a.desk.collections.search_requested = Some(request.clone());
    let expected = request.clone();
    job(
        a,
        move |db| Ok(items(db, None, &request.0, request.1).map_err(|error| error.to_string())),
        move |a, result| {
            if a.desk.collections.search_requested.as_ref() == Some(&expected) {
                a.desk.collections.searching = false;
                match result {
                    Ok(rows) => a.desk.collections.found = rows,
                    Err(error) => a.error = Some(error),
                }
            }
        },
    );
}

fn sync_items(a: &mut Atlas, folder: &Folder) {
    let ids = folder
        .docs
        .iter()
        .map(|x| x.0.clone())
        .chain(folder.stocks.iter().cloned())
        .chain(folder.reports.iter().cloned())
        .collect::<Vec<_>>();
    let key = (folder.id.clone(), a.filter.generation, ids);
    if a.desk.collections.loaded.as_ref() == Some(&key) {
        return;
    }
    if a.desk
        .collections
        .loaded
        .as_ref()
        .is_none_or(|(id, _, _)| *id != folder.id)
    {
        a.desk.collections.items.clear();
    }
    a.desk.collections.loaded = Some(key.clone());
    a.desk.collections.loading = true;
    let expected = key.clone();
    job(
        a,
        move |db| {
            let ids = serde_json::to_string(&key.2)?;
            Ok(items(db, Some(&ids), "", Filter::All).map_err(|error| error.to_string()))
        },
        move |a, result| {
            if a.desk.collections.loaded.as_ref() == Some(&expected) {
                a.desk.collections.loading = false;
                match result {
                    Ok(rows) => a.desk.collections.items = rows,
                    Err(error) => a.error = Some(error),
                }
            }
        },
    );
}

fn items(
    db: &Database,
    selected: Option<&str>,
    query: &str,
    category: Filter,
) -> Result<Vec<Item>> {
    let mut result = Vec::new();
    // By-ID loads use json_each as a primary-key lookup, including when the collection is empty.
    for (kind, table, fields) in [
        (Filter::Documents, "documents", "id,kind,title,tags,date,updated"),
        (Filter::Stocks, "stocks", "id,'stock',name,trim(ticker||'  '||coalesce(json_extract(json,'$.industry'),'')), '',coalesce(json_extract(json,'$.created'),'')"),
        (Filter::Reports,"research_reports","id,'report',coalesce(json_extract(meta,'$.title'),''),coalesce(json_extract(meta,'$.institution'),''),coalesce(json_extract(meta,'$.published_date'),''),updated"),
    ]{
        if category!=Filter::All&&category!=kind{continue;}
        let collection_filter = if selected.is_some() { "AND id IN (SELECT value FROM json_each(?1))" } else { "" };
        let field_query=format!(
            "WITH item(id,kind,title,property,date,updated) AS
                (SELECT {fields} FROM {table} WHERE deleted=0 {collection_filter})
             SELECT id,kind,title,property,date,updated FROM item
             WHERE ?2='' OR instr(lower(title),?2)>0 OR instr(lower(property),?2)>0
             ORDER BY updated DESC LIMIT ?3"
        );
        let mut statement=db.conn.prepare(&field_query)?;
        let rows=statement.query_map(params![selected,query,if selected.is_some(){-1}else{24}],|row|{
            let category:String=row.get(1)?;
            let kind=match category.as_str(){
                "stock"=>ItemKind::Stock,
                "report"=>ItemKind::Report,
                key=>ItemKind::Document(Kind::ALL.into_iter().find(|kind|kind.key()==key).unwrap_or(Kind::Note)),
            };
            Ok(Item{id:row.get(0)?,kind,title:row.get(2)?,property:row.get(3)?,date:row.get(4)?,updated:row.get(5)?})
        })?;
        result.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    Ok(result)
}

fn activate(a: &mut Atlas, item: &Item) {
    match item.kind {
        ItemKind::Document(kind) => workspace::open_doc(a, item.id.clone(), kind),
        ItemKind::Stock => workspace::open_stock(a, &item.id),
        ItemKind::Report => {
            a.navigate(Page::Library);
            crate::library::view::open(a, item.id.clone(), None);
        }
    }
}

fn contains(folder: &Folder, item: &Item) -> bool {
    match item.kind {
        ItemKind::Document(_) => folder.docs.iter().any(|(id, _, _)| *id == item.id),
        ItemKind::Stock => folder.stocks.contains(&item.id),
        ItemKind::Report => folder.reports.contains(&item.id),
    }
}

fn toggle(ids: &mut Vec<String>, id: &str, add: bool) {
    ids.retain(|value| value != id);
    if add {
        ids.push(id.to_owned());
    }
}

fn add(a: &mut Atlas, id: &str, item: &Item) {
    if let Some(folder) = a.prefs.layout.folders.iter_mut().find(|f| f.id == id) {
        if contains(folder, item) {
            return;
        }
        match item.kind {
            ItemKind::Document(kind) => {
                folder
                    .docs
                    .push((item.id.clone(), kind, item.title.clone()))
            }
            ItemKind::Stock => folder.stocks.push(item.id.clone()),
            ItemKind::Report => folder.reports.push(item.id.clone()),
        }
        a.persist();
    }
}

fn remove(a: &mut Atlas, id: &str, item: &Item) {
    if let Some(folder) = a.prefs.layout.folders.iter_mut().find(|f| f.id == id) {
        match item.kind {
            ItemKind::Document(_) => folder.docs.retain(|(key, _, _)| key != &item.id),
            ItemKind::Stock => toggle(&mut folder.stocks, &item.id, false),
            ItemKind::Report => toggle(&mut folder.reports, &item.id, false),
        }
        a.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Preferences,
        backup,
        domain::{Document, Stock},
        library::store,
    };
    use eframe::App;

    #[test]
    fn old_folders_and_mixed_items_keep_identity_and_resolve_current_titles() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Database::open(dir.path())?;
        let mut doc = Document::new(Kind::Thesis);
        doc.title = "이름이 달라진 가설".into();
        db.save_document(&doc, "검증")?;
        let stock = Stock {
            name: "테스트 기업".into(),
            ticker: "000001".into(),
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let mut report = store::Report::new();
        report
            .meta
            .insert("title".into(), serde_json::json!("공급 전망"));
        report
            .meta
            .insert("institution".into(), serde_json::json!("연구기관"));
        store::save(&mut db, &report, "검증")?;

        let mut layout: Layout = serde_json::from_value(serde_json::json!({
            "folders":[{"name":"종전 컬렉션","docs":[[doc.id,"Thesis","종전 이름"]],"stocks":[stock.id]}]
        }))?;
        normalize(&mut layout);
        let id = layout.folders[0].id.clone();
        layout.folders[0].name = "갱신된 컬렉션".into();
        layout.folders[0].reports.push(report.id.clone());
        normalize(&mut layout);
        assert_eq!(layout.active_folder, id);
        assert_eq!(layout.folders[0].docs[0].0, doc.id);

        let ids = serde_json::to_string(&[&doc.id, &stock.id, &report.id])?;
        let visible = items(&db, Some(&ids), "", Filter::All)?;
        assert_eq!(visible.len(), 3);
        assert!(visible
            .iter()
            .any(|i| i.id == doc.id && i.title == doc.title));
        assert_eq!(items(&db, None, "000001", Filter::Stocks)?[0].id, stock.id);
        assert_eq!(
            items(&db, None, "연구기관", Filter::Reports)?[0].id,
            report.id
        );
        doc.deleted = true;
        db.save_document(&doc, "휴지통")?;
        assert_eq!(items(&db, Some(&ids), "", Filter::All)?.len(), 2);
        Ok(())
    }

    #[test]
    fn live_backup_restore_reloads_collection_preferences() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path())?;
        let mut initial = Preferences::default();
        initial.layout.folders.push(Folder {
            id: domain::id(),
            name: "백업 시점 컬렉션".into(),
            ..Default::default()
        });
        db.set_setting("preferences", &serde_json::to_string(&initial)?)?;
        let snapshot = backup::create(&db, &dir.path().join("fixtures"), 2)?;
        initial.layout.folders[0].name = "복원 전 이름".into();
        db.set_setting("preferences", &serde_json::to_string(&initial)?)?;

        let ctx = egui::Context::default();
        let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx), db);
        app.restoring = true;
        app.send(crate::app::Command::Restore(snapshot.path));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.restoring && std::time::Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!app.restoring);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(app.prefs.layout.folders[0].name, "백업 시점 컬렉션");
        app.on_exit(None);
        let reopened = Database::open(dir.path())?;
        let settings: Preferences =
            serde_json::from_str(&reopened.setting("preferences")?.unwrap())?;
        assert_eq!(settings.layout.folders[0].name, "백업 시점 컬렉션");
        Ok(())
    }
}

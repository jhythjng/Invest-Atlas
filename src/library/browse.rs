use super::{
    company_report_counts, job, return_to_index, stock_terms, topic_catalog, views, Atlas, Filter,
    Page, TopicFacet, TopicKind,
};
use crate::theme;
use eframe::egui::{self, Color32, RichText};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Library,
    Companies,
    Industries,
    Macro,
    Company(String),
    Industry(String),
    IndustryMacro(String),
    MacroTopic(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Companies,
    Industries,
    Macro,
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::Companies => "종목",
            Self::Industries => "산업",
            Self::Macro => "매크로",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Companies => "등록한 종목을 선택하여 직접 연결된 자료를 봅니다.",
            Self::Industries => "상위 산업을 선택하면 하위 산업에 연결된 자료도 표시됩니다.",
            Self::Macro => "금리, 유동성, 정책 등 리포트에 연결된 매크로 주제로 찾습니다.",
        }
    }

    fn index(self) -> Scope {
        match self {
            Self::Companies => Scope::Companies,
            Self::Industries => Scope::Industries,
            Self::Macro => Scope::Macro,
        }
    }

    fn select(self, name: String) -> Scope {
        match self {
            Self::Companies => Scope::Company(name),
            Self::Industries => Scope::Industry(name),
            Self::Macro => Scope::MacroTopic(name),
        }
    }
}

#[derive(Default)]
pub(super) struct Browse {
    section: Option<Section>,
    query: String,
    wanted: Option<u64>,
    facets: Option<Facets>,
    neighbors: Neighbors,
}

#[derive(Default)]
struct Facets {
    companies: BTreeMap<String, usize>,
    industries: Vec<TopicFacet>,
    macro_topics: Vec<TopicFacet>,
}

#[derive(Default)]
struct Neighbors {
    companies: Vec<(String, usize)>,
    industries: Vec<(String, usize)>,
    macro_topics: Vec<(String, usize)>,
}

fn report_filter(scope: Scope) -> Filter {
    let mut filter = Filter {
        shelf: "전체 리포트".into(),
        ..Default::default()
    };
    match scope {
        Scope::Company(id) => filter.stock = id,
        Scope::Industry(name) => filter.industry_scope = name,
        Scope::MacroTopic(name) => filter.macro_topic = name,
        Scope::IndustryMacro(name) => {
            filter.shelf = "매크로 리서치".into();
            filter.industry_scope = name;
        }
        _ => {}
    }
    filter
}

pub fn open_scope(a: &mut Atlas, scope: Scope) {
    if a.prefs.page != Page::Library {
        a.navigate(Page::Library);
    }
    return_to_index(a);
    views::reset_index(a);
    a.prefs.library.active_view = None;
    a.library.browse.section = match &scope {
        Scope::Companies => Some(Section::Companies),
        Scope::Industries => Some(Section::Industries),
        Scope::Macro => Some(Section::Macro),
        _ => None,
    };
    a.library.browse.query.clear();
    a.prefs.library.filter = report_filter(scope);
    a.persist();
}

pub fn open_topic(a: &mut Atlas, kind: TopicKind, name: &str) {
    open_scope(
        a,
        match kind {
            TopicKind::Industry => Scope::Industry(name.into()),
            TopicKind::Macro => Scope::MacroTopic(name.into()),
        },
    );
}

pub(super) fn leave_catalog(a: &mut Atlas) {
    a.library.browse.section = None;
    a.library.browse.query.clear();
}

pub(super) fn browsing(a: &Atlas) -> bool {
    a.library.browse.section.is_some()
}

pub(super) fn catalog_search(a: &mut Atlas) -> Option<&mut String> {
    a.library
        .browse
        .section
        .map(|_| &mut a.library.browse.query)
}

fn filter_section(filter: &Filter) -> Option<Section> {
    if !filter.macro_topic.is_empty() {
        Some(Section::Macro)
    } else if !filter.industry_scope.is_empty() {
        Some(Section::Industries)
    } else if !filter.stock.is_empty() {
        Some(Section::Companies)
    } else {
        None
    }
}

pub(super) fn navigation(a: &mut Atlas, ui: &mut egui::Ui) {
    let catalog = a.library.browse.section;
    let selected = catalog.or_else(|| filter_section(&a.prefs.library.filter));
    let mut next = None;
    let sections = [Section::Companies, Section::Industries, Section::Macro];
    let labels = [
        "전체 리포트",
        sections[0].label(),
        sections[1].label(),
        sections[2].label(),
    ];
    let current = selected
        .and_then(|s| sections.iter().position(|x| *x == s))
        .map_or(0, |i| i + 1);
    if let Some(pick) = crate::page_kit::segmented(ui, &labels, current) {
        next = Some(match pick {
            0 => Scope::Library,
            i => sections[i - 1].index(),
        });
    }
    if let Some(next) = next {
        open_scope(a, next);
    }
}

fn load_facets(a: &mut Atlas) {
    let generation = a.library.topic_generation;
    if a.library.browse.wanted == Some(generation) {
        return;
    }
    a.library.browse.wanted = Some(generation);
    job(
        a,
        |db| {
            let result = (|| -> anyhow::Result<Facets> {
                Ok(Facets {
                    companies: company_report_counts(&db.conn)?,
                    industries: topic_catalog(&db.conn, TopicKind::Industry)?,
                    macro_topics: topic_catalog(&db.conn, TopicKind::Macro)?,
                })
            })();
            Ok(result.map_err(|e| e.to_string()))
        },
        move |a, result| {
            if a.library.topic_generation != generation {
                return;
            }
            match result {
                Ok(facets) => a.library.browse.facets = Some(facets),
                Err(e) => {
                    a.library.browse.facets = Some(Facets::default());
                    a.error = Some(e);
                }
            }
        },
    );
}

pub(super) fn scope_filters(a: &mut Atlas, ui: &mut egui::Ui) {
    load_facets(a);
    let facets = a.library.browse.facets.as_ref();
    let filter = &mut a.prefs.library.filter;
    for (kind, value, entries) in [
        (
            TopicKind::Industry,
            &mut filter.industry_scope,
            facets.map(|f| f.industries.as_slice()),
        ),
        (
            TopicKind::Macro,
            &mut filter.macro_topic,
            facets.map(|f| f.macro_topics.as_slice()),
        ),
    ] {
        let label = match kind {
            TopicKind::Industry => "산업",
            TopicKind::Macro => "매크로 주제",
        };
        ui.horizontal(|ui| {
            ui.label(label);
            egui::ComboBox::from_id_salt(kind.field())
                .width(140.)
                .selected_text(if value.is_empty() {
                    "전체".into()
                } else {
                    display_topic(value, kind)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(value, String::new(), "전체");
                    for topic in entries.into_iter().flatten().filter(|t| t.report_count > 0) {
                        ui.selectable_value(
                            value,
                            topic.name.clone(),
                            display_topic(&topic.name, kind),
                        );
                    }
                });
        });
    }
}

fn display_topic(name: &str, kind: TopicKind) -> String {
    if kind == TopicKind::Industry {
        name.replace('/', " › ")
    } else {
        name.to_owned()
    }
}

struct Entry {
    key: String,
    title: String,
    detail: String,
    count: usize,
}

fn catalog_entries(a: &Atlas, facets: &Facets, section: Section) -> Vec<Entry> {
    let query = a.library.browse.query.trim().to_lowercase();
    let words = query.split_whitespace().collect::<Vec<_>>();
    let matches = |value: &str| {
        let normalized = value.to_lowercase();
        words.iter().all(|word| normalized.contains(word))
    };
    let mut entries = match section {
        Section::Companies => a
            .stocks
            .iter()
            .filter(|stock| !stock.deleted && matches(&stock_terms(stock)))
            .map(|stock| Entry {
                key: stock.id.clone(),
                title: stock.name.clone(),
                detail: [
                    stock.ticker.as_str(),
                    stock.industry.as_str(),
                    if stock.holding { "보유" } else { "" },
                ]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  "),
                count: facets.companies.get(&stock.id).copied().unwrap_or(0),
            })
            .collect::<Vec<_>>(),
        Section::Industries => facets
            .industries
            .iter()
            .filter(|t| t.report_count > 0 && matches(&t.name))
            .map(|t| {
                let (parent, title) = t.name.rsplit_once('/').unwrap_or(("", &t.name));
                Entry {
                    key: t.name.clone(),
                    title: title.to_owned(),
                    detail: if parent.is_empty() {
                        "상위 산업".into()
                    } else {
                        display_topic(parent, TopicKind::Industry)
                    },
                    count: t.report_count,
                }
            })
            .collect(),
        Section::Macro => facets
            .macro_topics
            .iter()
            .filter(|t| t.report_count > 0 && matches(&t.name))
            .map(|t| Entry {
                key: t.name.clone(),
                title: t.name.clone(),
                detail: String::new(),
                count: t.report_count,
            })
            .collect(),
    };
    if section != Section::Industries {
        entries.sort_unstable_by(|x, y| y.count.cmp(&x.count).then(x.title.cmp(&y.title)));
    }
    entries
}

pub(super) fn show(a: &mut Atlas, ui: &mut egui::Ui) -> bool {
    let Some(section) = a.library.browse.section else {
        return false;
    };
    load_facets(a);
    if let Some(facets) = a.library.browse.facets.as_ref() {
        let entries = catalog_entries(a, facets, section);
        let mut chosen = None;
        render_catalog(a, ui, section, &entries, &mut chosen);
        if let Some(scope) = chosen {
            open_scope(a, scope);
        }
    } else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("연결 목록을 불러오는 중");
        });
    }
    true
}

fn section_color(ui: &egui::Ui, section: Section) -> Color32 {
    let dark = ui.visuals().dark_mode;
    match (section, dark) {
        (Section::Companies, true) => Color32::from_rgb(138, 181, 248),
        (Section::Companies, false) => Color32::from_rgb(43, 91, 153),
        (Section::Industries, true) => Color32::from_rgb(112, 209, 190),
        (Section::Industries, false) => Color32::from_rgb(20, 111, 95),
        (Section::Macro, true) => Color32::from_rgb(224, 189, 123),
        (Section::Macro, false) => Color32::from_rgb(134, 93, 24),
    }
}

fn render_catalog(
    a: &Atlas,
    ui: &mut egui::Ui,
    section: Section,
    entries: &[Entry],
    chosen: &mut Option<Scope>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::headline(
            format!("{} 찾아보기", section.label()),
            19.,
        ));
        ui.weak(format!("{}개", entries.len()));
    });
    ui.weak(section.description());
    if entries.is_empty() {
        ui.add_space(12.);
        let text = if !a.library.browse.query.trim().is_empty() {
            "검색어와 일치하는 항목이 없습니다."
        } else if section == Section::Companies {
            "종목 연구에서 종목을 등록하면 여기에 표시됩니다."
        } else {
            "리포트의 연결 메뉴에서 주제를 추가하면 여기에 표시됩니다."
        };
        ui.label(text);
        return;
    }

    const ROW_HEIGHT: f32 = 45.;
    let palette = theme::palette(a.prefs.layout.theme);
    let columns = if ui.available_width() >= 790. { 2 } else { 1 };
    let color = section_color(ui, section);
    egui::ScrollArea::vertical()
        .id_salt((
            "library-topic-index",
            section.label(),
            &a.library.browse.query,
        ))
        .auto_shrink([false, false])
        .show_rows(
            ui,
            ROW_HEIGHT,
            entries.len().div_ceil(columns),
            |ui, rows| {
                for row in rows {
                    let first = row * columns;
                    let last = (first + columns).min(entries.len());
                    let width = (ui.available_width()
                        - (columns - 1) as f32 * ui.spacing().item_spacing.x)
                        / columns as f32;
                    ui.horizontal(|ui| {
                        for entry in &entries[first..last] {
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(width, ROW_HEIGHT),
                                egui::Sense::click(),
                            );
                            let stroke = egui::Stroke::new(1_f32, palette.line);
                            let fill = if response.hovered() || response.has_focus() {
                                palette.hover
                            } else {
                                palette.surface
                            };
                            ui.painter()
                                .rect(rect, 6., fill, stroke, egui::StrokeKind::Inside);
                            let response = response
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!(
                                    "{} · 리포트 {}건",
                                    entry.title, entry.count
                                ));
                            if response.clicked() {
                                *chosen = Some(section.select(entry.key.clone()));
                            }
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    format!("{} · 리포트 {}건", entry.title, entry.count),
                                )
                            });
                            let mut contents = ui.new_child(
                                egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(12., 0.))),
                            );
                            contents.set_clip_rect(rect.intersect(ui.clip_rect()));
                            contents.horizontal_centered(|ui| {
                                ui.set_min_width(rect.width() - 24.);
                                ui.set_min_height(ROW_HEIGHT);
                                ui.label(RichText::new("●").size(9.).color(color));
                                let text_width = (ui.available_width() - 88.).max(30.);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(text_width, ROW_HEIGHT),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 0.;
                                            ui.set_width(text_width);
                                            ui.add(
                                                egui::Label::new(theme::headline(
                                                    &entry.title,
                                                    15.,
                                                ))
                                                .truncate(),
                                            );
                                            if !entry.detail.is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&entry.detail).small().weak(),
                                                    )
                                                    .truncate(),
                                                );
                                            }
                                        });
                                    },
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(RichText::new("›").color(color));
                                        ui.weak(format!("{}건", entry.count));
                                    },
                                );
                            });
                        }
                    });
                }
            },
        );
}

fn ranked(counts: BTreeMap<String, usize>) -> Vec<(String, usize)> {
    let mut ranked = counts.into_iter().collect::<Vec<_>>();
    ranked.sort_unstable_by(|(xn, xc), (yn, yc)| yc.cmp(xc).then(xn.cmp(yn)));
    ranked
}

pub(super) fn results_changed(a: &mut Atlas) {
    if filter_section(&a.prefs.library.filter).is_none() {
        a.library.browse.neighbors = Neighbors::default();
        return;
    }
    let mut companies = BTreeMap::new();
    let mut industries = BTreeMap::new();
    let mut macro_topics = BTreeMap::new();
    for row in &a.library.rows {
        for id in row.stocks.iter().collect::<BTreeSet<_>>() {
            *companies.entry(id.clone()).or_default() += 1;
        }
        for name in TopicKind::Industry.names(&row.meta) {
            *industries.entry(name).or_default() += 1;
        }
        for name in TopicKind::Macro.names(&row.meta) {
            *macro_topics.entry(name).or_default() += 1;
        }
    }
    a.library.browse.neighbors = Neighbors {
        companies: ranked(companies),
        industries: ranked(industries),
        macro_topics: ranked(macro_topics),
    };
}

pub(super) fn active_scope(a: &mut Atlas, ui: &mut egui::Ui) {
    if !a.prefs.library.filter.stock.is_empty() {
        load_facets(a);
    }
    let f = &a.prefs.library.filter;
    if browsing(a) || filter_section(f).is_none() {
        return;
    }
    let company = a.stocks.iter().find(|s| s.id == f.stock && !s.deleted);
    let mut next = None;
    let mut clear = None;
    ui.horizontal_wrapped(|ui| {
        for (section, name) in [
            (
                Section::Companies,
                company.map(|s| s.name.clone()).unwrap_or_else(|| {
                    if f.stock.is_empty() {
                        String::new()
                    } else {
                        "사용할 수 없는 종목".into()
                    }
                }),
            ),
            (
                Section::Industries,
                display_topic(&f.industry_scope, TopicKind::Industry),
            ),
            (Section::Macro, f.macro_topic.clone()),
        ] {
            if !name.is_empty()
                && ui
                    .button(
                        RichText::new(format!("{} · {name}  ×", section.label()))
                            .color(section_color(ui, section)),
                    )
                    .on_hover_text("이 연결 조건만 지우기")
                    .clicked()
            {
                clear = Some(section);
            }
        }
        if let Some(company) = company {
            let topics = a
                .library
                .browse
                .facets
                .as_ref()
                .map_or(&[][..], |f| f.industries.as_slice());
            let industry = crate::research_context::best_industry_scope(&company.industry, topics);
            if !industry.is_empty()
                && f.industry_scope.is_empty()
                && ui.link(format!("산업 보기  ›  {industry}")).clicked()
            {
                next = Some(Scope::Industry(industry));
            }
        } else if !f.industry_scope.is_empty()
            && f.macro_topic.is_empty()
            && f.shelf != "매크로 리서치"
            && ui.link("이 산업의 매크로 리포트  ›").clicked()
        {
            next = Some(Scope::IndustryMacro(f.industry_scope.clone()));
        }
    });
    let neighbors = &a.library.browse.neighbors;
    if !a.library.list_loading {
        let mut groups = [Vec::new(), Vec::new(), Vec::new()];
        groups[0].extend(
            neighbors
                .companies
                .iter()
                .filter(|(id, _)| id != &f.stock)
                .filter_map(|(id, count)| {
                    let stock = a.stocks.iter().find(|s| s.id == *id && !s.deleted)?;
                    Some((stock.name.clone(), id.clone(), *count))
                })
                .take(4),
        );
        for (group, selected, values, kind) in [
            (
                1,
                &f.industry_scope,
                &neighbors.industries,
                TopicKind::Industry,
            ),
            (2, &f.macro_topic, &neighbors.macro_topics, TopicKind::Macro),
        ] {
            groups[group].extend(
                values
                    .iter()
                    .filter(|(name, _)| !name.eq_ignore_ascii_case(selected))
                    .take(4)
                    .map(|(name, count)| (display_topic(name, kind), name.clone(), *count)),
            );
        }
        if groups.iter().any(|g| !g.is_empty()) {
            egui::CollapsingHeader::new("함께 연결된 종목·주제")
                .id_salt("neighbors-in-filtered-library")
                .default_open(ui.available_width() >= 760.)
                .show(ui, |ui| {
                    for (section, items) in [
                        (Section::Companies, &groups[0]),
                        (Section::Industries, &groups[1]),
                        (Section::Macro, &groups[2]),
                    ] {
                        if !items.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(section.label())
                                        .color(section_color(ui, section)),
                                );
                                for (name, id, count) in items {
                                    if ui.link(format!("{name}  {count}건")).clicked() {
                                        next = Some(section.select(id.clone()));
                                    }
                                }
                            });
                        }
                    }
                });
        }
    }
    if let Some(section) = clear {
        let f = &mut a.prefs.library.filter;
        match section {
            Section::Companies => f.stock.clear(),
            Section::Industries => f.industry_scope.clear(),
            Section::Macro => f.macro_topic.clear(),
        }
        views::reset_index(a);
        a.persist();
    }
    if let Some(scope) = next {
        open_scope(a, scope);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;

    #[test]
    fn scope_navigation_preserves_open_report_tabs_and_separates_catalog_search(
    ) -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let db = Database::open(dir.path())?;
        let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx), db);
        app.prefs.page = Page::Library;
        app.prefs.library.selected = "opened".into();
        app.prefs.library.tabs = vec![("opened".into(), "다시 열 수 있는 리포트".into())];
        app.prefs.library.filter.query = "기존 검색".into();
        app.prefs.library.filter.stock = "old-stock".into();

        open_scope(&mut app, Scope::Industries);
        assert!(browsing(&app));
        assert!(app.prefs.library.selected.is_empty());
        assert_eq!(app.prefs.library.tabs[0].0, "opened");
        *catalog_search(&mut app).unwrap() = "반도체".into();
        assert!(app.prefs.library.filter.query.is_empty());

        open_scope(&mut app, Scope::IndustryMacro("반도체".into()));
        assert!(!browsing(&app));
        assert_eq!(app.prefs.library.filter.shelf, "매크로 리서치");
        assert_eq!(app.prefs.library.filter.industry_scope, "반도체");
        assert!(app.prefs.library.filter.stock.is_empty());

        open_topic(&mut app, TopicKind::Macro, "유동성");
        assert_eq!(app.prefs.library.filter.macro_topic, "유동성");
        assert!(app.prefs.library.filter.industry_scope.is_empty());
        assert_eq!(app.prefs.library.filter.shelf, "전체 리포트");

        open_scope(&mut app, Scope::Industries);
        app.navigate(Page::Dashboard);
        super::super::open_shelf(&mut app, "AI 분석 대기");
        assert_eq!(app.prefs.page, Page::Library);
        assert!(!browsing(&app));
        assert_eq!(app.prefs.library.filter.shelf, "AI 분석 대기");
        assert_eq!(app.prefs.library.tabs[0].0, "opened");
        Ok(())
    }
}

use crate::deletion::{self, Stored, Target};
use crate::{
    analytics,
    app::{Atlas, Command, Page},
    domain::*,
    page_kit, theme,
};
use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValuationForm {
    profit: f64,
    pub(crate) multiple: f64,
    shares: f64,
    pub(crate) current: f64,
    pub(crate) years: f64,
    dividend: f64,
    dilution: f64,
    pub(crate) unit: usize,
}
impl ValuationForm {
    pub(crate) fn calculate(&self) -> Result<analytics::Valuation, analytics::CalculationError> {
        let unit = [1., 1e8, 1e12, 1e6, 1e9]
            .get(self.unit)
            .ok_or(analytics::CalculationError::Range)?;
        analytics::per(
            self.profit * unit,
            self.multiple,
            self.shares,
            self.current,
            self.years,
            self.dividend,
            self.dilution / 100.,
        )
    }
}

impl Default for ValuationForm {
    fn default() -> Self {
        Self {
            profit: 0.,
            multiple: 0.,
            shares: 0.,
            current: 0.,
            years: 1.,
            dividend: 0.,
            dilution: 0.,
            unit: 0,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenarioForm {
    pub(crate) current: f64,
    pub(crate) years: f64,
    pub(crate) rows: Vec<analytics::Scenario>,
}
impl ScenarioForm {
    pub(crate) fn calculate(&self) -> Result<(f64, f64), analytics::CalculationError> {
        if !self.years.is_finite() {
            return Err(analytics::CalculationError::NonFinite);
        }
        if self.years <= 0. {
            return Err(analytics::CalculationError::NonPositive);
        }
        analytics::scenarios(&self.rows, self.current)
    }

    pub(crate) fn remove_row(&mut self, index: usize) {
        if index < self.rows.len() {
            self.rows.remove(index);
        }
    }
}
impl Default for ScenarioForm {
    fn default() -> Self {
        Self {
            current: 0.,
            years: 1.,
            rows: vec![
                analytics::Scenario {
                    name: "낙관".into(),
                    probability: 0.,
                    target: 0.,
                    dividend: 0.,
                },
                analytics::Scenario {
                    name: "기준".into(),
                    probability: 0.,
                    target: 0.,
                    dividend: 0.,
                },
                analytics::Scenario {
                    name: "비관".into(),
                    probability: 0.,
                    target: 0.,
                    dividend: 0.,
                },
            ],
        }
    }
}
fn subtitle(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().weak());
}
fn field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
}
fn area(ui: &mut egui::Ui, label: &str, value: &mut String, rows: usize) {
    ui.label(RichText::new(label).strong());
    ui.add(
        egui::TextEdit::multiline(value)
            .desired_width(f32::INFINITY)
            .desired_rows(rows),
    );
}
fn optional_number(ui: &mut egui::Ui, label: &str, v: &mut Option<f64>) {
    ui.horizontal(|ui| {
        let mut has = v.is_some();
        if ui.checkbox(&mut has, label).changed() {
            *v = if has { Some(0.) } else { None };
        }
        if let Some(v) = v {
            ui.add(egui::DragValue::new(v).speed(1.));
        } else {
            subtitle(ui, "미입력 / Missing");
        }
    });
}
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    theme::panel(ui).show(ui, |ui| {
        ui.vertical(add);
    });
}

pub(crate) fn decision_workspace(a: &Atlas) -> bool {
    a.prefs.page == Page::Documents(Kind::Decision)
        || a.editor
            .as_ref()
            .is_some_and(|document| document.kind == Kind::Decision)
        || (matches!(a.prefs.page, Page::Stocks(_)) && a.active_stock.is_some() && a.desk.tab == 8)
}

pub fn render(a: &mut Atlas, ctx: &egui::Context) {
    crate::reading_tools::publish(a, ctx);
    render_screens(a, ctx);
    crate::reading_tools::settle(a, ctx);
}

fn render_screens(a: &mut Atlas, ctx: &egui::Context) {
    use crate::{report_fullscreen as full, workspace as ws};
    crate::improvement_notes_view::keys(a, ctx);
    let notes_open = crate::improvement_notes_view::open(a);
    full::update(a, ctx);
    let report_fullscreen = full::active(a);
    let diagram_fullscreen = crate::decision_workspace::diagram_fullscreen(a);
    let fullscreen = report_fullscreen || diagram_fullscreen;
    let reader = crate::document_viewer::focused(a);
    let editor = crate::library::view::analysis_editor_open(a)
        || crate::intelligence::editing(a)
        || crate::telegram::editing(a);
    // A post being read keeps the app's header, menu and status line, as
    // every other post screen does; only an editor (and full screen) takes
    // the whole window.
    // 전체 화면으로 읽기 (`md_reader`) stays the whole window by choice.
    let document_workspace = editor || a.md_reader.is_some();
    let reader_card = reader && !fullscreen && !document_workspace;
    if reader && !notes_open && !crate::knowledge_links::picker_active(ctx) {
        crate::document_viewer::reader_keys(a, ctx);
    }
    if !reader
        && !notes_open
        && !diagram_fullscreen
        && !crate::knowledge_links::picker_active(ctx)
        && !crate::questionnaire_editor::is_open(ctx)
        && !editor
    {
        // The feed page's reading keys come first, so its Esc closes the open post.
        crate::feeds_view::keys(a, ctx);
        crate::themes_view::keys(a, ctx);
        crate::stock_news_view::keys(a, ctx);
        crate::broker_reports_view::keys(a, ctx);
        ws::keyboard(a, ctx);
    }
    let decision_workspace = decision_workspace(a);
    let decision_focus = crate::decision_workspace::focused(a);
    let pdf_reader = crate::library::view::reading_pdf(a);
    let theme_colors = theme::palette(a.prefs.layout.theme);
    // 읽기 설정 stays open on any screen whose post bar drew it.
    if a.desk.reading_settings
        && !document_workspace
        && !reader
        && !pdf_reader
        && !crate::reading_tools::on_screen(ctx)
    {
        a.desk.reading_settings = match a.prefs.page {
            Page::Library => crate::library::view::reading_body(a),
            Page::Intelligence | Page::ResearchInbox => crate::intelligence::reading(a),
            _ => false,
        };
    }
    if !a.focus && !fullscreen && !document_workspace && !decision_focus {
        egui::TopBottomPanel::bottom("save-strip")
            .frame(
                egui::Frame::new()
                    .fill(theme_colors.canvas)
                    .inner_margin(egui::Margin::symmetric(16, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&a.status).small().color(theme_colors.muted));
                    deletion::undo_button(a, ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(a.t("이 기기에 저장", "Stored on this device"))
                                .small()
                                .color(theme_colors.muted),
                        );
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(6., 6.), egui::Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 3., theme_colors.positive);
                    });
                });
            });
        ws::header(a, ctx);
        if !pdf_reader && ws::sidebar_expanded(a, ctx) {
            let panel = egui::SidePanel::left("studio-nav")
                .frame(egui::Frame::new().fill(theme_colors.rail).inner_margin(12))
                .default_width(a.prefs.layout.sidebar_width.clamp(200., 272.))
                .width_range(200.0..=272.)
                .show(ctx, |ui| {
                    theme::rail_style(ui, a.prefs.layout.theme);
                    ws::sidebar(a, ui);
                });
            let width = panel.response.rect.width();
            if !ctx.input(|input| input.pointer.primary_down())
                && (width - a.prefs.layout.sidebar_width).abs() >= 1.
                && (200. ..=272.).contains(&width)
            {
                a.prefs.layout.sidebar_width = width;
                a.persist();
            }
        } else if !pdf_reader {
            egui::SidePanel::left("studio-compact-nav")
                .resizable(false)
                .exact_width(56.)
                .frame(egui::Frame::new().fill(theme_colors.rail).inner_margin(8))
                .show(ctx, |ui| {
                    theme::rail_style(ui, a.prefs.layout.theme);
                    ws::compact_sidebar(a, ui);
                });
        }
        if !pdf_reader && !reader && !decision_workspace && ws::docked_inspector(a, ctx) {
            let panel = egui::SidePanel::right("studio-inspector")
                .frame(
                    egui::Frame::new()
                        .fill(theme_colors.surface)
                        .inner_margin(16),
                )
                .default_width(a.prefs.layout.inspector_width.clamp(248., 356.))
                .width_range(248.0..=356.)
                .show(ctx, |ui| ws::context(a, ui));
            let width = panel.response.rect.width();
            if !ctx.input(|i| i.pointer.primary_down())
                && (248.0..=356.).contains(&width)
                && (width - a.prefs.layout.inspector_width).abs() >= 1.
            {
                a.prefs.layout.inspector_width = width;
                a.persist();
            }
        }
    }
    crate::document_viewer::show_reading_settings(a, ctx);
    let visuals = if reader {
        crate::document_viewer::theme_visuals(
            crate::document_viewer::Options::from_atlas(a).reader_theme,
            &ctx.style().visuals,
        )
    } else {
        ctx.style().visuals.clone()
    };
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(visuals.panel_fill).inner_margin(
            if document_workspace
                || decision_focus
                || fullscreen
                || pdf_reader
                || ctx.screen_rect().height() < 500.
            {
                10
            } else if (a.prefs.page == Page::Dashboard && ctx.screen_rect().width() < 1440.)
                || (reader_card && ctx.screen_rect().height() < 760.)
            {
                // A post on a low window keeps its height for the text.
                16
            } else {
                24
            },
        ))
        .show(ctx, |ui| {
            ui.visuals_mut().clone_from(&visuals);
            if reader_card {
                // The same card a post opens in on the other screens, as wide
                // as a page runs: on a 4K screen at 100 % its frame stops
                // where its contents do.
                theme::page(ui, theme::WORKSPACE_WIDTH, |ui| {
                    theme::panel(ui)
                        .inner_margin(egui::Margin::ZERO)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(ui.available_height());
                            central(a, ui, report_fullscreen, fullscreen, reader);
                        });
                });
                return;
            }
            central(a, ui, report_fullscreen, fullscreen, reader);
        });
    dialogs(a, ctx);
    crate::decision_workspace::show_report_link(a, ctx);
    if a.desk.compact_inspector
        && !document_workspace
        && !reader
        && !fullscreen
        && !a.focus
        && ws::inspector_key(a).is_some()
        && !ws::docked_inspector(a, ctx)
    {
        let mut open = true;
        egui::Window::new(a.t("정보 패널", "Inspector"))
            .id(egui::Id::new("compact-inspector"))
            .default_width(300.)
            .default_height((ctx.screen_rect().height() - 100.).max(180.))
            .open(&mut open)
            .show(ctx, |ui| ws::context(a, ui));
        a.desk.compact_inspector = open;
    }
    crate::import_material::show(a, ctx);
    crate::questionnaire_editor::show(a, ctx);
    crate::stock_suggest::finish_frame(ctx);
    crate::knowledge_links::finish_frame(a, ctx);
    crate::improvement_notes_view::finish(a, ctx);
}

/// What the central panel holds: the page, or the post being read.
fn central(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    report_fullscreen: bool,
    fullscreen: bool,
    reader: bool,
) {
    use crate::{report_fullscreen as full, workspace as ws};
    let editor = crate::library::view::analysis_editor_open(a)
        || crate::intelligence::editing(a)
        || crate::telegram::editing(a);
    let document_workspace = editor || a.md_reader.is_some();
    let pdf_reader = crate::library::view::reading_pdf(a);
    let decision_workspace = decision_workspace(a);
    if !fullscreen && crate::decision_workspace::return_available(a) {
        crate::decision_workspace::return_button(a, ui);
    }
    if a.md_reader.is_some() {
        crate::md_reader::show(a, ui);
        return;
    }
    if a.desk.reader.is_some() {
        ws::read_record(a, ui);
        return;
    }
    if report_fullscreen && !reader {
        full::toolbar(a, ui);
    }
    if !reader && !fullscreen && !a.failed_documents.is_empty() {
        card(ui, |ui| {
            ui.label("저장되지 않은 복구 초안 / Unsaved recovery drafts");
            for d in a.failed_documents.clone() {
                if ui
                    .button(format!("복구 편집 / Recover: {}", d.display_title()))
                    .clicked()
                {
                    a.flush("복구 전 저장");
                    a.selected = Some(d.id.clone());
                    a.prefs.page = Page::Documents(d.kind);
                    a.editor = Some(d);
                    a.dirty = true;
                    a.save_failed = false;
                    a.edited_at = std::time::Instant::now();
                }
            }
        });
    }
    let desk_page = a.prefs.page == Page::Dashboard;
    let company =
        matches!(a.prefs.page, Page::Stocks(_)) && a.active_stock.is_some() && a.editor.is_none();
    let width = if company {
        theme::COMPANY_WIDTH
    } else {
        theme::WORKSPACE_WIDTH
    };
    let mut render_page = |ui: &mut egui::Ui| match a.prefs.page {
        Page::Intelligence | Page::ResearchInbox | Page::Telegram => {
            crate::intelligence::show(a, ui)
        }
        Page::Library => crate::library::view::show(a, ui),
        Page::Research => crate::research_library::show(a, ui),
        Page::Documents(Kind::Macro | Kind::Industry) if a.editor.is_none() => {
            crate::research_library::show(a, ui)
        }
        Page::Feeds => crate::feeds_view::show(a, ui),
        Page::Themes => crate::themes_view::show(a, ui),
        Page::Letters => crate::letters_view::show(a, ui),
        Page::LetterNotes => crate::letters_view::show_notes(a, ui),
        Page::Collections => crate::collections::show(a, ui),
        Page::Dashboard => ws::home(a, ui),
        Page::Stocks(held) => stocks(a, ui, held),
        Page::Settings => crate::settings::render(a, ui),
        Page::Valuation => valuation(a, ui),
        Page::Scenarios => scenarios(a, ui),
        Page::Compare => compare(a, ui),
        Page::Search if a.editor.is_none() => crate::workspace::actions::show_search(a, ui),
        Page::Documents(Kind::Decision) if a.editor.is_none() => {
            if crate::decision_workspace::legacy(a) {
                crate::decision_workspace::legacy_toggle(a, ui);
                if crate::decision_workspace::legacy(a) {
                    documents(a, ui);
                }
            } else {
                crate::decision_workspace::show(a, ui);
            }
        }
        Page::Documents(_) | Page::Search => documents(a, ui),
    };
    if !fullscreen && !document_workspace && !pdf_reader && !decision_workspace && !desk_page {
        theme::page(ui, width, render_page);
    } else {
        render_page(ui);
    }
}

fn stocks(a: &mut Atlas, ui: &mut egui::Ui, held: bool) {
    if let Some(id) = a.active_stock.clone() {
        if let Some(s) = a.stocks.iter().find(|s| !s.deleted && s.id == id).cloned() {
            crate::research_view::company(a, ui, &s);
            return;
        }
    }
    crate::market_watchlist::show(a, ui, held);
}

pub(crate) fn documents(a: &mut Atlas, ui: &mut egui::Ui) {
    if let Some(doc) = a.editor.as_ref() {
        let id = doc.id.clone();
        let topics = (!a.focus && matches!(doc.kind, Kind::Macro | Kind::Industry)).then(|| {
            (
                doc.kind,
                doc.tags.clone(),
                doc.capture.as_ref().map(|capture| capture.industry.clone()),
            )
        });
        crate::library::view::sources(a, ui, &id);
        if let Some((kind, tags, industry)) = topics.filter(|_| a.editor.is_some()) {
            crate::research_context::document_topics(a, ui, kind, &tags, industry.as_deref());
        }
    }
    if a.editor.is_some() {
        if !a.focus && a.desk.split_document.is_some() && ui.available_width() >= 700. {
            ui.columns(2, |columns| {
                editor(a, &mut columns[0]);
                if let Some(document) = &a.desk.split_document {
                    columns[1].heading(document.display_title());
                    if columns[1].small_button("분할 닫기").clicked() {
                        a.desk.split_document = None;
                    } else {
                        egui::ScrollArea::vertical().id_salt("split-view").show(
                            &mut columns[1],
                            |ui| {
                                if let Some(target) = crate::knowledge_links::render(
                                    ui,
                                    &mut a.markdown_cache,
                                    &document.body,
                                    None,
                                ) {
                                    crate::knowledge_links::queue_open(ui.ctx(), target);
                                }
                            },
                        );
                    }
                }
            });
            return;
        }
        if a.prefs.page == Page::Documents(Kind::Journal) && !a.focus && ui.available_width() > 760.
        {
            ui.horizontal_top(|ui| {
                // Wide enough for the date tile and a readable title.
                let side = if ui.available_width() > 1100. {
                    300.
                } else {
                    260.
                };
                ui.allocate_ui_with_layout(
                    egui::vec2(side, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        theme::panel(ui).inner_margin(12).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(theme::overline(ui, a.t("기록", "Records")));
                            ui.horizontal(|ui| {
                                ui.label(theme::headline(a.t("투자 일기", "Journal"), 20.));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if theme::new_record(
                                            ui,
                                            Kind::Journal.new_label(a.prefs.english),
                                            true,
                                        )
                                        .clicked()
                                        {
                                            a.new_document(Kind::Journal);
                                        }
                                    },
                                );
                            });
                            page_kit::rule(ui);
                            journal_search(a, ui);
                            egui::ScrollArea::vertical()
                                .id_salt("journal-index")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if a.documents.is_empty() {
                                        ui.weak(empty_hint(a));
                                    }
                                    let mut month = None;
                                    for doc in a.documents.clone() {
                                        month_heading(ui, a.prefs.english, &mut month, &doc.date);
                                        crate::workspace::docrow(a, ui, &doc);
                                    }
                                });
                        });
                    },
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    ui.available_size(),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| editor(a, ui),
                );
            });
            return;
        }
        editor(a, ui);
        return;
    }
    let decisions = a.filter.kind == Some(Kind::Decision);
    if !decisions && a.active_stock.is_none() && matches!(a.prefs.page, Page::Documents(_)) {
        record_page(a, ui);
        return;
    }
    if !decisions {
        ui.set_max_width(ui.available_width().min(1460.));
    }
    ui.horizontal(|ui| {
        if a.active_stock.is_none() {
            if a.prefs.page == Page::Documents(Kind::Note) {
                ui.heading(a.t("연구 노트", "Research notes"));
                let mut unclassified = a.filter.unclassified_only;
                ui.selectable_value(&mut unclassified, true, a.t("미분류", "Unclassified"));
                ui.selectable_value(&mut unclassified, false, a.t("모든 자료", "All research"));
                if unclassified != a.filter.unclassified_only {
                    a.filter.unclassified_only = unclassified;
                    a.filter.offset = 0;
                    a.refresh();
                }
            } else {
                ui.heading(a.prefs.page.label(a.prefs.english));
            }
        }
        if decisions {
            if a.active_stock.is_some() {
                ui.label(egui::RichText::new(a.t("판단 기록", "Decision records")).strong());
            }
            crate::decision_list::create_buttons(a, ui);
            return;
        }
        // Page actions sit on the right edge, as on the library and Telegram pages.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let kind = a.filter.kind.unwrap_or(Kind::Note);
            if theme::new_record(ui, kind.new_label(a.prefs.english), true).clicked() {
                a.new_document(kind);
            }
            // Only research notes take outside material; the other records
            // are written here.
            if a.active_stock.is_none()
                && a.prefs.page == Page::Documents(Kind::Note)
                && ui.button(a.t("자료 가져오기", "Import research")).clicked()
            {
                crate::import_material::open(a);
            }
        });
    });
    if let Page::Documents(kind @ (Kind::Macro | Kind::Industry)) = a.prefs.page {
        if a.active_stock.is_none() && a.editor.is_none() && !a.filter.archived {
            crate::research_context::document_list(a, ui, kind);
            if a.prefs.page == Page::Library {
                return;
            }
        }
    }
    let english = a.prefs.english;
    let t = |ko: &'static str, en: &'static str| if english { en } else { ko };
    let count = (a.filter.offset == 0 && !a.documents.is_empty())
        .then(|| page_kit::count(a.documents.len(), a.documents.len() >= 60, english));
    let title = match (decisions, a.filter.archived) {
        (_, true) => t("보관한 기록", "Archived entries"),
        (true, false) => t("판단 기록", "Decision records"),
        (false, false) => t("저장된 기록", "Saved entries"),
    };
    let (archived, multi) = (a.filter.archived, a.desk.multi);
    let (mut archive, mut select) = (false, false);
    page_kit::list(
        ui,
        title,
        count.as_deref(),
        |ui| {
            if !decisions {
                archive = ui
                    .add(egui::Button::new(t("보관함", "Archive")).selected(archived))
                    .clicked();
                select = ui
                    .add(egui::Button::new(t("선택", "Select")).selected(multi))
                    .clicked();
            }
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let hint = if decisions {
                    t("판단 기록 검색", "Search decisions")
                } else {
                    t(
                        "제목 · 본문 · 태그 · 날짜 검색",
                        "Search title, body, tag or date",
                    )
                };
                let room = if decisions { 320. } else { 0. };
                let r = page_kit::search(
                    ui,
                    &mut a.filter.query,
                    hint,
                    egui::Id::new("record-search"),
                    room,
                );
                crate::ui_audit::mark(ui, &r, "기록 검색", "searchbox");
                if r.changed() {
                    a.filter.offset = 0;
                    a.refresh();
                    a.persist();
                }
                if decisions {
                    crate::decision_list::filters(a, ui);
                    decision_list_view(a, ui);
                }
            });
            selection_bar(a, ui);
            if a.prefs.page == Page::Documents(Kind::Event) && a.active_stock.is_none() {
                crate::decision_routes::agenda(a, ui);
            }
            ui.add_space(4.);
            if a.documents.is_empty() {
                page_kit::list_empty(
                    ui,
                    t("표시할 기록이 없습니다.", "No entries found."),
                    empty_hint(a),
                );
                if a.filter.offset > 0 && ui.button(t("이전 페이지", "Previous page")).clicked()
                {
                    a.filter.offset = a.filter.offset.saturating_sub(60);
                    a.refresh();
                }
            } else {
                record_rows(a, ui, decisions);
            }
        },
    );
    if archive {
        a.filter.archived = !a.filter.archived;
        a.desk.chosen.clear();
        a.filter.offset = 0;
        a.refresh();
    }
    if select {
        a.desk.multi = !a.desk.multi;
        a.desk.chosen.clear();
    }
}

/// A record page (journal, market and industry notes, theses, calendar,
/// research notes): heading, sub-page switch, library link or agenda, then
/// the list panel with search, archive and selection.
fn record_page(a: &mut Atlas, ui: &mut egui::Ui) {
    let Page::Documents(kind) = a.prefs.page else {
        return;
    };
    ui.set_max_width(ui.available_width().min(1460.));
    let english = a.prefs.english;
    let t = |ko: &'static str, en: &'static str| if english { en } else { ko };
    let label = kind.label(english);
    let overline = match crate::workspace::group(a.prefs.page) {
        Some(group) => {
            let hub = &crate::workspace::HUBS[group];
            let hub = if english { hub.en } else { hub.ko };
            if hub == label {
                // A one-page hub named after its page needs no repeat.
                t("기록", "Records").to_owned()
            } else {
                format!("{hub} · {label}")
            }
        }
        None => t("자료", "Research").to_owned(),
    };
    let (mut create, mut import) = (false, false);
    page_kit::header(ui, &overline, label, record_note(kind, english), |ui| {
        let kind = a.filter.kind.unwrap_or(kind);
        create = theme::new_record(ui, kind.new_label(english), true).clicked();
        // Only research notes take outside material; the other records are
        // written here.
        import = kind == Kind::Note && ui.button(t("자료 가져오기", "Import research")).clicked();
    });
    if create {
        a.new_document(a.filter.kind.unwrap_or(kind));
    }
    if import {
        crate::import_material::open(a);
    }
    match kind {
        Kind::Macro | Kind::Industry => {
            ui.add_space(6.);
            let chosen = page_kit::segmented(
                ui,
                &[t("거시경제", "Macro"), t("산업 연구", "Industry")],
                usize::from(kind == Kind::Industry),
            );
            if let Some(index) = chosen {
                a.navigate(Page::Documents(if index == 0 {
                    Kind::Macro
                } else {
                    Kind::Industry
                }));
                return;
            }
        }
        Kind::Note => {
            ui.add_space(6.);
            let chosen = page_kit::segmented(
                ui,
                &[t("미분류", "Unclassified"), t("모든 자료", "All research")],
                usize::from(!a.filter.unclassified_only),
            );
            if let Some(index) = chosen {
                a.filter.unclassified_only = index == 0;
                a.filter.offset = 0;
                a.refresh();
            }
        }
        _ => {}
    }
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    if matches!(kind, Kind::Macro | Kind::Industry) && !a.filter.archived {
        crate::research_context::document_list(a, ui, kind);
        if a.prefs.page == Page::Library {
            return;
        }
        // The library card already leaves 4 points under itself.
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y - 4.);
    }
    if kind == Kind::Event {
        crate::decision_routes::agenda(a, ui);
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    }
    let (archived, multi) = (a.filter.archived, a.desk.multi);
    let count = (a.filter.offset == 0 && !a.documents.is_empty())
        .then(|| page_kit::count(a.documents.len(), a.documents.len() >= 60, a.prefs.english));
    let (mut archive, mut select) = (false, false);
    page_kit::list(
        ui,
        if archived {
            t("보관한 기록", "Archived entries")
        } else {
            t("저장된 기록", "Saved entries")
        },
        count.as_deref(),
        |ui| {
            archive = ui
                .add(egui::Button::new(t("보관함", "Archive")).selected(archived))
                .clicked();
            select = ui
                .add(egui::Button::new(t("선택", "Select")).selected(multi))
                .clicked();
        },
        |ui| {
            let r = ui
                .horizontal(|ui| {
                    page_kit::search(
                        ui,
                        &mut a.filter.query,
                        t(
                            "제목 · 본문 · 태그 · 날짜 검색",
                            "Search title, body, tag or date",
                        ),
                        egui::Id::new("record-search"),
                        0.,
                    )
                })
                .inner;
            crate::ui_audit::mark(ui, &r, "기록 검색", "searchbox");
            if r.changed() {
                a.filter.offset = 0;
                a.refresh();
                a.persist();
            }
            selection_bar(a, ui);
            ui.add_space(4.);
            if a.documents.is_empty() {
                let hint = empty_hint(a);
                page_kit::list_empty(ui, t("표시할 기록이 없습니다.", "No entries found."), hint);
                if a.filter.offset > 0 && ui.button(t("이전 페이지", "Previous page")).clicked()
                {
                    a.filter.offset = a.filter.offset.saturating_sub(60);
                    a.refresh();
                }
            } else {
                record_rows(a, ui, false);
            }
        },
    );
    if archive {
        a.filter.archived = !a.filter.archived;
        a.desk.chosen.clear();
        a.filter.offset = 0;
        a.refresh();
    }
    if select {
        a.desk.multi = !a.desk.multi;
        a.desk.chosen.clear();
    }
}

/// One line under a record page's title saying what the page is for.
fn record_note(kind: Kind, english: bool) -> &'static str {
    let (ko, en) = match kind {
        Kind::Journal => (
            "매일의 판단 근거와 감정, 다음 할 일을 남깁니다. 제목을 누르면 바로 이어서 씁니다.",
            "Write down each day's reasoning, mood and next steps. Click a title to keep writing.",
        ),
        Kind::Macro => (
            "금리·물가·경기 흐름에 대한 생각을 기록하고 라이브러리의 매크로 자료와 이어 봅니다.",
            "Notes on rates, inflation and the cycle, linked to macro reports in the library.",
        ),
        Kind::Industry => (
            "산업의 수요·공급과 핵심 지표를 정리하고 라이브러리의 산업 리포트와 이어 봅니다.",
            "Industry demand, supply and key indicators, linked to industry reports in the library.",
        ),
        Kind::Thesis => (
            "종목별 투자 가설과 확인할 지표, 가설이 틀렸다고 볼 조건을 관리합니다.",
            "Investment theses with the indicators to watch and what would prove them wrong.",
        ),
        Kind::Event => (
            "실적 발표, 재검토일 같은 일정과 할 일을 모아 봅니다.",
            "Earnings dates, review dates and other tasks in one place.",
        ),
        Kind::Review => (
            "종목별 분기 리뷰를 모아 봅니다.",
            "Quarterly reviews by company.",
        ),
        Kind::Note => (
            "아직 분류하지 않은 연구 메모와 가져온 자료를 모아 두고 종목·주제로 정리합니다.",
            "Research notes and imports waiting to be filed by company or topic.",
        ),
        Kind::Decision => ("", ""),
    };
    if english {
        en
    } else {
        ko
    }
}

/// Bar shown while several records are being selected: count, delete and
/// add to a folder.
fn selection_bar(a: &mut Atlas, ui: &mut egui::Ui) {
    if a.desk.multi {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{}개 선택", a.desk.chosen.len()));
            if !a.desk.chosen.is_empty() && ui.button(a.t("선택 삭제", "Delete selected")).clicked()
            {
                let ids = a.desk.chosen.iter().map(|x| x.0.clone()).collect();
                let title = if a.prefs.english {
                    format!("{} selected entries", a.desk.chosen.len())
                } else {
                    format!("선택한 기록 {}개", a.desk.chosen.len())
                };
                let titles = a
                    .desk
                    .chosen
                    .iter()
                    .take(4)
                    .map(|item| item.2.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let title = format!(
                    "{title}\n{titles}{}",
                    if a.desk.chosen.len() > 4 { " …" } else { "" }
                );
                deletion::ask(a, Target::Stored(Stored::Documents(ids)), title, false);
            }
            ui.menu_button("폴더에 추가", |ui| {
                if a.prefs.layout.folders.is_empty() {
                    ui.label("왼쪽 문서 폴더에서 폴더를 만드세요.");
                }
                let mut added = false;
                for folder in &mut a.prefs.layout.folders {
                    if ui.button(&folder.name).clicked() {
                        for doc in &a.desk.chosen {
                            if !folder.docs.iter().any(|x| x.0 == doc.0) {
                                folder.docs.push(doc.clone());
                            }
                        }
                        added = true;
                        ui.close_menu();
                    }
                }
                if added {
                    a.persist();
                    a.desk.multi = false;
                    a.desk.chosen.clear();
                }
            });
        });
    }
}

/// Search box over the journal entries beside the open entry. It shares the
/// journal list's search, so the list shows the same entries on return.
fn journal_search(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let clear = !a.filter.query.is_empty();
        let width = ui.available_width() - if clear { 56. } else { 0. };
        let (hint, clear_label) = (
            a.t("일기 검색", "Search the journal"),
            a.t("지우기", "Clear"),
        );
        let r = ui.add(
            theme::field(&mut a.filter.query)
                .hint_text(hint)
                .desired_width(width.max(60.)),
        );
        crate::ui_audit::mark(ui, &r, "일기 검색", "searchbox");
        let cleared = clear && ui.button(clear_label).clicked();
        if cleared {
            a.filter.query.clear();
        }
        if r.changed() || cleared {
            a.filter.offset = 0;
            a.refresh();
            a.persist();
        }
    });
    ui.add_space(4.);
}

/// Why the record list is empty and what to do next.
fn empty_hint(a: &Atlas) -> &'static str {
    if !a.filter.query.trim().is_empty() {
        a.t(
            "검색어와 일치하는 기록이 없습니다. 검색어를 지우거나 다른 단어로 찾아보세요.",
            "Nothing matches the search. Clear it or try other words.",
        )
    } else if a.filter.archived {
        a.t(
            "보관한 기록이 없습니다. 보관함을 다시 누르면 일반 목록으로 돌아갑니다.",
            "The archive is empty. Press Archive again to return to the list.",
        )
    } else if a.prefs.page == Page::Documents(Kind::Note) && a.filter.unclassified_only {
        a.t(
            "분류가 필요한 자료가 없습니다. 모든 자료에서 전체 노트를 볼 수 있습니다.",
            "Everything is classified. Open All research to see every note.",
        )
    } else if a.filter.offset == 0 {
        a.t(
            "위쪽 ＋ 버튼으로 첫 기록을 만들거나 자료 가져오기로 파일을 불러오세요.",
            "Create the first entry with the ＋ button above, or bring in files with Import research.",
        )
    } else {
        ""
    }
}

/// Rows of a record list with the page buttons under them.
fn record_rows(a: &mut Atlas, ui: &mut egui::Ui, decisions: bool) {
    egui::ScrollArea::vertical()
        .id_salt((
            "record-list",
            a.prefs.page,
            &a.filter.query,
            a.filter.archived,
            a.filter.offset,
        ))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let months = !decisions && a.prefs.page == Page::Documents(Kind::Journal);
            let mut month = None;
            for d in a.documents.clone() {
                if months {
                    month_heading(ui, a.prefs.english, &mut month, &d.date);
                }
                if decisions && d.kind == Kind::Decision {
                    crate::decision_list::row(a, ui, &d);
                } else {
                    crate::workspace::docrow(a, ui, &d);
                }
            }
            if a.filter.offset == 0 && a.documents.len() < 60 {
                return;
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        a.filter.offset > 0,
                        egui::Button::new(a.t("‹ 이전", "‹ Previous")),
                    )
                    .clicked()
                {
                    a.filter.offset = a.filter.offset.saturating_sub(60);
                    a.refresh();
                }
                ui.label(format!("{}", a.filter.offset / 60 + 1));
                if ui
                    .add_enabled(
                        a.documents.len() == 60,
                        egui::Button::new(a.t("다음 ›", "Next ›")),
                    )
                    .clicked()
                {
                    a.filter.offset += 60;
                    a.refresh();
                }
            });
        });
}

/// Month overline over the first journal entry of each month, as diary apps
/// group their entries. The journal list is in entry-date order.
fn month_heading(ui: &mut egui::Ui, english: bool, last: &mut Option<String>, date: &str) {
    let Some(month) = date.get(..7) else { return };
    if last.as_deref() == Some(month) {
        return;
    }
    let first = last.is_none();
    *last = Some(month.to_owned());
    let Ok(day) = chrono::NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d") else {
        return;
    };
    ui.add_space(if first { 2. } else { 10. });
    let text = if english {
        day.format("%B %Y").to_string()
    } else {
        day.format("%Y년 %-m월").to_string()
    };
    ui.label(theme::overline(ui, text));
}

fn decision_list_view(a: &mut Atlas, ui: &mut egui::Ui) {
    let current = a.filter.archived;
    let label = if current {
        a.t("보관함", "Archive")
    } else {
        a.t("보기", "View")
    };
    ui.menu_button(label, |ui| {
        for (state, ko, en) in [
            (false, "작성한 판단", "Current decisions"),
            (true, "보관함", "Archive"),
        ] {
            if ui.selectable_label(current == state, a.t(ko, en)).clicked() {
                if current != state {
                    a.filter.archived = state;
                    a.desk.chosen.clear();
                    a.filter.offset = 0;
                    a.refresh();
                }
                ui.close_menu();
            }
        }
        ui.separator();
        if ui.button(a.t("여러 기록 선택", "Select records")).clicked() {
            a.desk.multi = !a.desk.multi;
            a.desk.chosen.clear();
            ui.close_menu();
        }
    });
}

fn editor(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(mut d) = a.editor.take() else { return };
    let decision = d.kind == Kind::Decision;
    let key = (
        d.id.clone(),
        d.stock_ids.clone(),
        d.date.clone(),
        d.created.clone(),
    );
    if a.desk.related_key.as_ref() != Some(&key) {
        a.desk.related.clear();
        a.send(Command::Related(
            key.0.clone(),
            key.1.clone(),
            key.2.clone(),
            key.3.clone(),
        ));
        a.desk.related_key = Some(key);
    }
    let before = d.clone();
    let mut finalize = false;
    let (close, manual, history, attach, duplicate) = if a.focus {
        (false, false, false, false, false)
    } else {
        crate::writing::toolbar(a, ui, &mut d)
    };
    crate::writing::find(a, ui, &d);
    if d.deleted {
        ui.colored_label(ui.visuals().warn_fg_color, "삭제된 기록 / Deleted entry");
    }
    let width = ui
        .available_width()
        .min(if d.kind == Kind::Decision && !a.focus {
            a.prefs.layout.document_width.max(1040.)
        } else if a.preview && !a.focus && !a.desk.read && !a.desk.block_edit {
            1440.
        } else if a.focus {
            a.prefs.layout.document_width.min(840.)
        } else {
            a.prefs.layout.document_width
        });
    let mut rect = ui.available_rect_before_wrap();
    rect.set_width((width + 56.).min(rect.width()));
    rect.set_center(ui.available_rect_before_wrap().center());
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
    let compact = ui.ctx().screen_rect().height() < 500.;
    theme::panel(ui).inner_margin(if compact { 8 } else if ui.available_width() >= 640. { 30 } else { 16 }).show(ui, |ui| {
    ui.set_min_width(ui.available_width());
    egui::ScrollArea::vertical().id_salt(("editor-scroll", &d.id)).auto_shrink([false, false]).show(ui, |ui| {
        if !decision || a.desk.read {
            ui.horizontal_wrapped(|ui| {
                theme::kind_label(ui, d.kind, d.kind.label(a.prefs.english));
                ui.weak(&d.date);
            });
            ui.add_space(if compact { 2. } else { 9. });
        }
        if matches!(d.kind, Kind::Thesis | Kind::Review | Kind::Decision) {
            crate::hub::view::refuted_notice(a, ui, &d.id);
        }
        if a.desk.read && !a.focus {
            ui.label(theme::headline(d.display_title(), 34.));
            ui.add_space(10.);
            if d.kind == Kind::Decision {
                crate::decision_wizard::readout(ui, &d);
                read_decision_references(ui, &d);
            }
            crate::writing::markdown_preview(a, ui, &d);
            return;
        }
        let title_input = ui.add(
            egui::TextEdit::singleline(&mut d.title)
                .id_salt(("title", &d.id))
                .frame(false)
                .font(theme::title_font(if compact { 24. } else { 34. }))
                .hint_text("제목 없는 기록")
                .desired_width(f32::INFINITY),
        );
        crate::ui_audit::mark(ui, &title_input, "기록 제목 입력", "textbox");
        ui.add_space(if compact { 4. } else { 15. });
        if !a.focus {
            crate::tracking::editor(ui,&mut d);
            if !crate::workspace::docked_inspector(a, ui.ctx()) && d.capture.is_some() {
                ui.collapsing("수집 자료 분류", |ui| {
                    crate::workspace::capture_properties(a, ui, &mut d);
                });
            }
        }
        if d.kind == Kind::Decision && !a.focus {
            decision_editor(a, ui, &mut d, &mut finalize);
        } else {
            editor_body(a, ui, &mut d);
        }
        if a.focus{return}
        let detail_id = ui.make_persistent_id(("decision-extras", &d.id));
        let reveal_notes = a.desk.block_edit || a.preview || a.desk.find
            || crate::knowledge_links::picker_active(ui.ctx());
        let details = a.t("메모와 첨부", "Notes and attachments");
        let mut show_details = |ui: &mut egui::Ui| {
        if decision {
            decision_notes(a, ui, &mut d, &mut finalize);
        }
        if d.kind==Kind::Review{area(ui,"이전 리뷰 이후 달라진 사실",&mut d.facts,2);field(ui,"현재 투자 판단",&mut d.decision_at_review);if a.desk.review_mode>0{area(ui,"현재 투자 논거",&mut d.thesis_at_review,2);area(ui,"반대 증거",&mut d.counter,2);area(ui,"주요 위험",&mut d.interpretation,2);field(ui,"다음 확인 사항",&mut d.next);}}
        if d.kind != Kind::Decision
            && (d.kind != Kind::Review || !a.prefs.right_panel || ui.ctx().screen_rect().width() <= 1240.)
        {
            crate::writing::questions(a, ui, &mut d);
        }
        if decision {
            field(ui, "태그 / Tags", &mut d.tags);
        } else {
        ui.collapsing("문서 속성 · 날짜, 종목, 태그", |ui| {
            ui.horizontal(|ui| {
                ui.label("날짜 / Date");
                ui.add(egui::TextEdit::singleline(&mut d.date).desired_width(125.));
                ui.label("태그 / Tags");
                ui.add(egui::TextEdit::singleline(&mut d.tags).desired_width(ui.available_width()));
            });
            if chrono::NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").is_err() {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "날짜는 YYYY-MM-DD 형식이어야 저장됩니다 / Date must be YYYY-MM-DD",
                );
            }
            if d.kind != Kind::Decision {
                ui.small(a.t("관련 종목", "Related companies"));
                let stock_picker = ui.make_persistent_id(("related-stocks-editor", &d.id));
                crate::stock_suggest::links(
                    ui,
                    stock_picker,
                    &mut d.stock_ids,
                    &a.stocks,
                    a.desk.ime_preedit,
                    a.prefs.english,
                );
            }
        });
        }
        ui.collapsing("사실 · 해석 · 반증 · 출처 / Evidence & next steps",|ui|{area(ui,"객관적인 사실 / Facts",&mut d.facts,3);area(ui,"개인적인 해석 / Interpretation",&mut d.interpretation,3);area(ui,"반대 증거 · 반증 조건 / Counter evidence & invalidation",&mut d.counter,3);area(ui,"향후 확인할 사항 / Next review questions",&mut d.next,3);area(ui,"출처 · 신뢰도 · 자료 날짜 / Sources, reliability & dates",&mut d.sources,3);});
        if matches!(d.kind, Kind::Journal | Kind::Decision) {
            ui.collapsing("감정과 실행 기록 / Emotion & execution", |ui| {
                field(ui, "현재 심리 / Mood", &mut d.mood);
                for (label, value) in [
                    ("공포 / Fear", &mut d.fear),
                    ("탐욕 / Greed", &mut d.greed),
                    ("매수 충동 / Buy impulse", &mut d.buy_impulse),
                    ("매도 충동 / Sell impulse", &mut d.sell_impulse),
                    ("확신도 / Conviction", &mut d.confidence),
                ] {
                    ui.add(egui::Slider::new(value, 0.0..=100.).text(label));
                }
                ui.checkbox(&mut d.traded, "실제 매매함 / Traded");
                if d.kind == Kind::Journal {
                    field(ui, "오늘의 판단 / Decision", &mut d.status);
                }
            });
        }
        if d.kind==Kind::Thesis{
        ui.collapsing("가설 검증 계획", |ui| {
            field(ui,"검증 조건",&mut d.verification); field(ui,"무효화 조건",&mut d.invalidation);
            field(ui,"검토 예정일 (YYYY-MM-DD)",&mut d.review_due);
            if !d.review_due.is_empty() && chrono::NaiveDate::parse_from_str(&d.review_due,"%Y-%m-%d").is_err(){ui.weak("일정에 표시하려면 YYYY-MM-DD 형식으로 입력하세요.");}
            area(ui,"판단 변경 이유",&mut d.change_reason,2);
        });
        egui::ComboBox::from_label("가설 상태 / Thesis status").selected_text(&d.status).show_ui(ui,|ui|{for state in ["검증 중","강화됨","유지됨","약화됨","반증됨","실현됨","폐기됨"]{ui.selectable_value(&mut d.status,state.into(),state);}});ui.add(egui::Slider::new(&mut d.confidence,0.0..=100.).text("확신도 / Conviction"));}
        if d.kind==Kind::Event{subtitle(ui,"날짜는 위 날짜 필드에 입력합니다. 이 버전은 목록형 일정 기록이며 종료 중 알림이나 반복 알림은 없습니다. / List-only events; no background notifications.");ui.checkbox(&mut d.traded,"완료 / Done");}
        if d.kind==Kind::Review{
            ui.collapsing("판단 시점의 수치 / Snapshot values",|ui|{subtitle(ui,"당시의 수치를 직접 입력하세요. 이후 자동 변경되지 않습니다. 동일 통화와 단위로 비교하세요.");optional_number(ui,"당시 주가 / Price",&mut d.price);
                review_quote(a,ui,&mut d);
                optional_number(ui,"주당 적정가치 / Fair value per share",&mut d.fair_value);optional_number(ui,"예상 순이익 / Expected net income",&mut d.expected_profit);
                field(ui,"추정 대상 기간 (예: 2027 FY, 2027 Q1)",&mut d.forecast_period);field(ui,"순이익 단위 (예: 억원)",&mut d.forecast_unit);field(ui,"회계 기준 (예: IFRS 연결)",&mut d.forecast_basis);
                optional_number(ui,"공시 순이익 / Reported net income",&mut d.reported_profit);
                field(ui,"공시 실적 기간 / Period",&mut d.earnings_period);
                field(ui,"공시 출처 / Source",&mut d.earnings_source);
                optional_number(ui,"시가총액 / Market cap",&mut d.market_cap);optional_number(ui,"적정 시가총액 (종목 기준 통화)",&mut d.fair_cap);
                optional_number(ui,"기대수익률 (%) / Expected return",&mut d.expected_return_pct);
                optional_number(ui,"포트폴리오 비중 (%) / Portfolio weight",&mut d.portfolio_weight_pct);
                area(ui,"투자 가설 / Thesis",&mut d.thesis_at_review,2);
                field(ui,"투자 판단 / Decision",&mut d.decision_at_review);
                field(ui,"감정 상태 / Emotion",&mut d.emotion_at_review);ui.add(egui::Slider::new(&mut d.confidence,0.0..=100.).text("확신도 / Conviction"));});
            if a.desk.review_mode==2{ui.add_space(12.);ui.heading("구조화된 리뷰 / Structured review");subtitle(ui,"필요한 영역만 평가하세요. 미평가 항목은 중립 점수로 계산하지 않습니다.");
            let mut remove=None;
            for(i,s)in d.sections.iter_mut().enumerate(){egui::CollapsingHeader::new(crate::writing::section_summary(s,&a.desk.related,&d.updated)).id_salt(i).show(ui,|ui|{
                field(ui,"영역 / Section",&mut s.name);ui.horizontal(|ui|{let mut rated=s.score.is_some();if ui.checkbox(&mut rated,"평가함 / Rated").changed(){s.score=if rated{Some(5.)}else{None};}
if let Some(score)=&mut s.score{ui.add(egui::Slider::new(score,0.0..=10.).text("점수 / Score"));}ui.label("가중치 / Weight");ui.add(egui::DragValue::new(&mut s.weight).range(0.0..=100.));});ui.add(egui::Slider::new(&mut s.confidence,0.0..=100.).text("판단 확신도 / Confidence"));
                for(label,value)in[("사실 / Facts",&mut s.facts),("해석 / Interpretation",&mut s.interpretation),("예상 / Forecast",&mut s.forecast),("반대 증거 / Counter evidence",&mut s.counter),("불확실성 / Uncertainty",&mut s.uncertainty),("이전 대비 변화 / Changes",&mut s.changes),("판단 변경 조건 / Invalidation",&mut s.condition),("출처 / Sources",&mut s.sources)]{area(ui,label,value,2);}field(ui,"다음 검토일 / Next review",&mut s.next_review);if ui.button("영역 제거 / Remove section").clicked(){remove=Some(i);}
            });}
            if let Some(i)=remove{d.sections.remove(i);}
if ui.button("+ 분석 영역 / Add section").clicked(){let mut s=sections().remove(0);s.name="사용자 정의 / Custom".into();s.weight=0.;d.sections.push(s);}
        }
        }
        if a.attachments.iter().any(|f| !f.deleted) {
            ui.separator();
            ui.label("첨부 파일 / Attachments");
            for file in a.attachments.clone().into_iter().filter(|f| !f.deleted) {
                ui.horizontal(|ui| {
                    ui.label(format!("{} · {:.1} KB", file.name, file.bytes as f64 / 1024.));
                    if file.name.to_ascii_lowercase().ends_with(".pdf") && ui.button("리포트로 등록").clicked(){crate::library::view::from_attachment(a,&file);}
                    if let Some(uri) = crate::writing::attachment_image_uri(&file) {
                        if ui.button("본문에 이미지 삽입").clicked() {
                            d.body.push_str(&format!("\n\n![첨부 이미지](<{uri}>)\n"));
                        }
                    }
                    if deletion::button(ui,a.prefs.english,false).clicked() {
                        deletion::ask(a,Target::Stored(Stored::Attachment {document: d.id.clone(),id: file.id.clone()}), &file.name,false);
                    }
                    if ui.button("사본 저장 / Save copy").clicked() {
                        if let Some(path) = rfd::FileDialog::new().set_file_name(&file.name).save_file() {
                            if let Err(error) = std::fs::copy(a.root.join("attachments").join(&file.stored_name),path) {
                                a.error = Some(error.to_string());
                            }
                        }
                    }
                });
            }
        }
        };
        if decision {
            ui.add_space(6.);
            egui::CollapsingHeader::new(details)
                .id_salt(detail_id)
                .open(reveal_notes.then_some(true))
                .show(ui, show_details);
        } else {
            show_details(ui);
        }
        ui.add_space(30.);
    });
    });
    });
    for (idx, section) in d.sections.iter_mut().enumerate() {
        if before.sections.get(idx) != Some(section) {
            section.modified = now();
        }
    }
    if d != before {
        a.mark_edited();
    }
    a.editor = Some(d);
    if finalize && !a.desk.ime_preedit {
        a.dirty = true;
        a.save_failed = false;
        a.flush("투자 판단 확정 / Final decision");
    }
    crate::writing::attach_inputs(a, ui.ctx());
    if duplicate && !a.desk.ime_preedit {
        let copy = crate::writing::cloned_review(a.editor.as_ref().unwrap());
        a.flush("복제 전 저장");
        a.selected = Some(copy.id.clone());
        a.editor = Some(copy);
        a.attachments.clear();
        a.dirty = true;
        a.flush("리뷰 복제");
    }
    if manual {
        a.dirty = true;
        a.save_failed = false;
        a.flush("수동 저장 / Snapshot");
    }
    if history {
        a.flush("비교 전 저장");
        a.versions.clear();
        if let Some(id) = &a.selected {
            a.send(Command::Versions(id.clone()));
        }
        a.prefs.page = Page::Compare;
    }
    if attach {
        if let Some(p) = rfd::FileDialog::new().pick_file() {
            a.attach_file(p);
        }
    }
    if close {
        a.finish_interrupted_composition();
        a.flush("목록 이동");
        a.editor = None;
        a.selected = None;
        if decision && a.prefs.page != Page::Documents(Kind::Decision) {
            if matches!(a.prefs.page, Page::Stocks(_)) && a.active_stock.is_some() {
                crate::research_view::select_company_tab(a, 8);
            } else {
                a.navigate(Page::Documents(Kind::Decision));
                return;
            }
        }
        a.refresh();
        a.persist();
    }
}

fn editor_body(a: &mut Atlas, ui: &mut egui::Ui, document: &mut Document) {
    if a.preview && !a.focus && !a.desk.block_edit {
        ui.columns(2, |columns| {
            crate::writing::body(a, &mut columns[0], document);
            crate::writing::markdown_preview(a, &mut columns[1], document);
        });
    } else {
        crate::writing::body(a, ui, document);
    }
}

fn decision_editor(a: &mut Atlas, ui: &mut egui::Ui, document: &mut Document, finalize: &mut bool) {
    if crate::decision_wizard::show(a, ui, document) && !a.desk.ime_preedit {
        if let Some(process) = &mut document.decision_process {
            if let Some(action) = process.action {
                let assessment = process.assessment_mut(action);
                assessment.last_snapshot = now();
                assessment.snapshot_conclusion = Some(assessment.conclusion.clone());
                assessment.snapshot_market = document
                    .stock_ids
                    .first()
                    .and_then(|id| a.stocks.iter().find(|stock| &stock.id == id))
                    .and_then(|stock| {
                        let quote = a.quotes.snapshot(stock);
                        Some(format!(
                            "{} · {}원 · 거래일 {} · NAVER 증권 · 조회 {}",
                            stock.name,
                            quote.price?,
                            quote.day?,
                            quote.fetched?.to_rfc3339()
                        ))
                    })
                    .unwrap_or_default();
                *finalize = true;
            }
        }
    }
}

fn read_decision_references(ui: &mut egui::Ui, document: &Document) {
    if document.decision_references.is_empty() {
        return;
    }
    ui.collapsing("판단 당시 연결 자료", |ui| {
        for reference in &document.decision_references {
            ui.strong(&reference.title);
            ui.weak(format!(
                "자료일 {} · 기록한 시각 {}",
                reference.source_date, reference.captured_at
            ));
            ui.label(&reference.excerpt);
            if ui.link("현재 자료 열기").clicked() {
                crate::knowledge_links::queue_open(
                    ui.ctx(),
                    crate::knowledge_links::Target::Document(reference.id.clone()),
                );
            }
            ui.separator();
        }
    });
}

fn link_decision_reference(a: &Atlas, ui: &mut egui::Ui, document: &mut Document) {
    read_decision_references(ui, document);
    ui.menu_button("현재 가설·연구 노트 연결", |ui| {
        let sources = a
            .desk
            .related
            .iter()
            .filter(|doc| matches!(doc.kind, Kind::Thesis | Kind::Note));
        let mut total = 0;
        for source in sources {
            total += 1;
            let enabled = !document
                .decision_references
                .iter()
                .any(|item| item.id == source.id)
                && document.decision_references.len() < 24;
            if ui
                .add_enabled(enabled, egui::Button::new(source.display_title()))
                .clicked()
            {
                document.decision_references.push(DecisionReference {
                    id: source.id.clone(),
                    kind: source.kind,
                    title: source.display_title().into(),
                    source_date: source.date.clone(),
                    source_updated: source.updated.clone(),
                    captured_at: now(),
                    excerpt: source.body.chars().take(1200).collect(),
                });
                ui.close_menu();
            }
        }
        if total == 0 {
            ui.weak("종목에 연결된 가설이나 연구 노트가 있을 때 표시됩니다.");
        }
    });
}

fn decision_notes(a: &mut Atlas, ui: &mut egui::Ui, document: &mut Document, finalize: &mut bool) {
    ui.add_space(10.);
    link_decision_reference(a, ui, document);
    crate::writing::questions(a, ui, document);
    editor_body(a, ui, document);
    let has_legacy_fields = !document.thesis_at_review.is_empty()
        || !document.decision_at_review.is_empty()
        || (!document.status.is_empty() && document.status != "작성 중");
    if document.decision_process.is_none() || has_legacy_fields {
        ui.collapsing(
            a.t("이전 방식의 판단 기록", "Legacy decision fields"),
            |ui| {
                if document.decision_process.is_none() {
                    *finalize |= crate::writing::decision(ui, document);
                } else {
                    area(
                        ui,
                        "이전 투자 가설 / Earlier thesis",
                        &mut document.thesis_at_review,
                        2,
                    );
                    area(
                        ui,
                        "당시 기업가치 판단 / Earlier valuation view",
                        &mut document.decision_at_review,
                        2,
                    );
                    field(ui, "당시 최종 판단 / Earlier action", &mut document.status);
                }
            },
        );
    }
}

fn review_quote(a: &mut Atlas, ui: &mut egui::Ui, d: &mut Document) {
    let [id] = d.stock_ids.as_slice() else {
        return;
    };
    let Some(stock) = a.stocks.iter().find(|s| &s.id == id && !s.deleted) else {
        return;
    };
    a.quotes.refresh_button(ui, a.prefs.english);
    if let Some((day, price)) =
        a.quotes
            .show(ui, stock, a.prefs.english, a.prefs.layout.local_colors)
    {
        let enabled = day.to_string() == d.date;
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(a.t("이 시세를 당시 주가에 입력", "Use this price in review")),
            )
            .on_disabled_hover_text(a.t(
                "리뷰 날짜와 시세 거래일이 같을 때 입력할 수 있습니다.",
                "The review date must match the trading day.",
            ))
            .clicked()
        {
            d.price = Some(price as f64);
        }
    }
}

fn compare(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.heading(a.t("과거와 현재의 판단", "Then and now"));
    if a.editor.is_none() {
        crate::review_compare::picker_ui(a, ui);
        return;
    }
    subtitle(
        ui,
        a.t(
            "현재 기록의 최근 100개 수정 버전입니다.",
            "The latest 100 saved versions of this entry.",
        ),
    );
    if let Some(stock) = a
        .editor
        .as_ref()
        .filter(|d| d.kind != Kind::Decision)
        .and_then(|d| d.stock_ids.first())
        .cloned()
    {
        if ui
            .button("종목의 다른 리뷰와 비교 / Compare company reviews")
            .clicked()
        {
            a.navigate(Page::Compare);
            a.switch_comparison_company(stock);
            return;
        }
    }
    ui.horizontal(|ui| {
        if ui.button("← 편집 / Edit").clicked() {
            if let Some(d) = &a.editor {
                a.prefs.page = Page::Documents(d.kind);
            }
        }
        egui::ComboBox::from_id_salt("version_picker")
            .width(380.)
            .selected_text("비교할 과거 버전 선택 / Select an earlier version")
            .show_ui(ui, |ui| {
                for v in &a.versions {
                    if ui
                        .selectable_label(
                            false,
                            format!("#{} · {} · {}", v.id, v.created, v.reason),
                        )
                        .clicked()
                    {
                        a.comparison = Some(v.document.clone());
                    }
                }
            });
    });
    ui.checkbox(&mut a.desk.differences, "변경 사항만");
    let Some(old) = &a.comparison else {
        ui.add_space(30.);
        ui.label("위 목록에서 이전 버전을 선택하세요 / Select a version above");
        return;
    };
    let current = a.editor.as_ref().expect("editor checked");
    comparison_result(
        ui,
        old,
        current,
        a.prefs.dark,
        a.desk.differences,
        a.prefs.layout.local_colors,
    );
}
pub(crate) fn comparison_result(
    ui: &mut egui::Ui,
    old: &Document,
    current: &Document,
    dark: bool,
    only_changes: bool,
    local_colors: bool,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        let decision = current.kind == Kind::Decision && old.kind == Kind::Decision;
        if decision {
            if !only_changes || old.decision_process != current.decision_process {
                decision_version_summary(ui, old, current);
            }
        } else if !only_changes
            || analytics::score(&old.sections).ok() != analytics::score(&current.sections).ok()
        {
            crate::review_compare::score_history(ui, old, current);
        }
        if !decision {
            ui.group(|ui| {
                for (label, x, y) in [
                    ("주가 / Price", old.price, current.price),
                    ("적정가치 / Fair value", old.fair_value, current.fair_value),
                    ("시가총액 / Market cap", old.market_cap, current.market_cap),
                    ("적정 시가총액", old.fair_cap, current.fair_cap),
                    (
                        "기대수익률 (%) / Expected return",
                        old.expected_return_pct,
                        current.expected_return_pct,
                    ),
                    (
                        "포트폴리오 비중 (%) / Portfolio weight",
                        old.portfolio_weight_pct,
                        current.portfolio_weight_pct,
                    ),
                    (
                        "예상 순이익 / Profit",
                        old.expected_profit,
                        current.expected_profit,
                    ),
                    (
                        "공시 순이익 / Reported net income",
                        old.reported_profit,
                        current.reported_profit,
                    ),
                    (
                        "확신도 / Confidence",
                        Some(old.confidence),
                        Some(current.confidence),
                    ),
                ] {
                    if only_changes && x == y {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.label(label);
                        ui.label(
                            x.map(|v| format!("{v:.2}"))
                                .unwrap_or_else(|| "미입력".into()),
                        );
                        ui.label("→");
                        ui.label(
                            y.map(|v| format!("{v:.2}"))
                                .unwrap_or_else(|| "미입력".into()),
                        );
                        if let (Some(x), Some(y)) = (x, y) {
                            let up = y > x;
                            let color = if local_colors {
                                if up {
                                    Color32::from_rgb(201, 115, 120)
                                } else {
                                    Color32::from_rgb(105, 139, 201)
                                }
                            } else if up {
                                Color32::from_rgb(102, 158, 129)
                            } else {
                                Color32::from_rgb(184, 113, 113)
                            };
                            ui.colored_label(color, format!("Δ {:+.2}", y - x));
                            if x != 0. {
                                ui.label(format!("({:+.1}%)", (y - x) / x.abs() * 100.));
                            }
                        }
                    });
                }
            });
            if !only_changes || old.decision_at_review != current.decision_at_review {
                let previous = old.decision_at_review.trim();
                let next = current.decision_at_review.trim();
                ui.label(format!(
                    "투자 판단   {} → {}",
                    if previous.is_empty() { "—" } else { previous },
                    if next.is_empty() { "—" } else { next },
                ));
            }
        }
        ui.add_space(16.);
        ui.columns(2, |cols| {
            cols[0].heading("이전 / Previous");
            cols[0].label(&old.updated);
            cols[1].heading("현재 / Current");
            cols[1].label(&current.updated);
        });
        let left = old.markdown();
        let right = current.markdown();
        let diff = similar::TextDiff::from_lines(&left, &right);
        let left_lines = diff.old_slices();
        let right_lines = diff.new_slices();
        let mut jump = None;
        ui.menu_button("구간 이동", |ui| {
            for (index, operation) in diff.ops().iter().enumerate() {
                if only_changes && operation.tag() == similar::DiffTag::Equal {
                    continue;
                }
                let heading = right_lines[operation.new_range()]
                    .iter()
                    .chain(left_lines[operation.old_range()].iter())
                    .find_map(|line| line.trim_end().strip_prefix("## "));
                if let Some(heading) = heading {
                    if ui.button(heading).clicked() {
                        jump = Some(index);
                        ui.close_menu();
                    }
                } else if operation.tag() != similar::DiffTag::Equal
                    && ui.button(format!("변경 구간 {}", index + 1)).clicked()
                {
                    jump = Some(index);
                    ui.close_menu();
                }
            }
        });
        for (index, operation) in diff.ops().iter().enumerate() {
            if only_changes && operation.tag() == similar::DiffTag::Equal {
                continue;
            }
            let before = &left_lines[operation.old_range()];
            let after = &right_lines[operation.new_range()];
            let modified = operation.tag() == similar::DiffTag::Replace;
            if jump == Some(index) {
                ui.scroll_to_cursor(Some(egui::Align::TOP));
            }
            for row in 0..before.len().max(after.len()) {
                ui.columns(2, |columns| {
                    for (side, line) in [before.get(row), after.get(row)].into_iter().enumerate() {
                        if let Some(text) = line {
                            let text = text.trim_end_matches(['\r', '\n']);
                            if operation.tag() == similar::DiffTag::Equal {
                                columns[side].label(text);
                            } else {
                                let marker = if modified {
                                    "~"
                                } else if side == 0 {
                                    "−"
                                } else {
                                    "+"
                                };
                                let tint = match (side, dark) {
                                    (0, true) => Color32::from_rgb(45, 34, 38),
                                    (0, false) => Color32::from_rgb(248, 232, 232),
                                    (_, true) => Color32::from_rgb(30, 43, 39),
                                    (_, false) => Color32::from_rgb(229, 241, 234),
                                };
                                egui::Frame::new()
                                    .fill(tint)
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(&mut columns[side], |ui| {
                                        ui.label(format!("{marker} {text}"));
                                    });
                            }
                        }
                    }
                });
            }
        }
    });
}

fn decision_version_summary(ui: &mut egui::Ui, old: &Document, current: &Document) {
    ui.columns(2, |columns| {
        for (panel, (label, document)) in columns
            .iter_mut()
            .zip([("이전 버전의 총점", old), ("현재 버전의 총점", current)])
        {
            theme::panel(panel).inner_margin(12).show(panel, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(theme::headline(label, 14.));
                if let Some((process, action)) = document
                    .decision_process
                    .as_ref()
                    .and_then(|process| process.action.map(|action| (process, action)))
                {
                    let score = process.assessment(action).summary(action);
                    ui.label(theme::headline(
                        format!(
                            "{}   {} / {}점",
                            action.label(),
                            score.earned,
                            score.possible
                        ),
                        19.,
                    ));
                    ui.weak(format!("{} / {}개 평가", score.answered, score.total));
                } else {
                    ui.weak("점수 기록 없음");
                }
            });
        }
    });
}

pub(crate) fn valuation(a: &mut Atlas, ui: &mut egui::Ui) {
    let stock = a.active_stock.clone();
    let mut form = stock.as_ref().map_or_else(
        || a.valuation.clone(),
        |id| {
            a.prefs
                .layout
                .company_valuations
                .get(id)
                .cloned()
                .unwrap_or_default()
        },
    );
    let before = form.clone();
    let en = a.prefs.english;
    let money = tool_currency(a, stock.as_deref());
    ui.label(theme::headline(a.t("PER 가치 평가", "P/E valuation"), 28.));
    let mut save = false;
    let mut thesis = None;
    egui::ScrollArea::vertical()
        .id_salt(("valuation-tool", &stock))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.weak(a.t(
                    "동일 통화와 목표 시점을 기준으로 계산합니다.",
                    "Use the same currency and target date.",
                ));
                if ui.button(a.t("입력값 초기화", "Reset inputs")).clicked() {
                    deletion::ask(
                        a,
                        Target::Valuation(stock.clone()),
                        a.t("가치 평가 입력값", "Valuation inputs"),
                        false,
                    );
                }
            });
            ui.add_space(8.);
            if ui.available_width() >= 700. {
                ui.set_max_width(ui.available_width().min(1220.));
                ui.columns(2, |columns| {
                    valuation_inputs(&mut columns[0], &mut form, en, &money);
                    valuation_result(&mut columns[1], &form, en, &money);
                });
            } else {
                valuation_inputs(ui, &mut form, en, &money);
                ui.add_space(12.);
                valuation_result(ui, &form, en, &money);
            }
            if let Ok(result) = form.calculate() {
                ui.add_space(14.);
                ui.label(theme::headline(
                    local(en, "민감도 · 목표 주가", "Target price sensitivity"),
                    19.,
                ));
                valuation_sensitivity(ui, &form, &result, en);
                ui.weak(local(
                    en,
                    "계산 결과는 입력한 가정에 따른 추정치입니다.",
                    "Results are estimates based on your inputs.",
                ));
                thesis = choose_model_thesis(a, ui, stock.as_deref());
                save = ui
                    .button(local(
                        en,
                        "평가 결과를 연구 노트로 저장",
                        "Save valuation to a note",
                    ))
                    .clicked();
            }
        });
    if form != before {
        if let Some(id) = &stock {
            a.prefs
                .layout
                .company_valuations
                .insert(id.clone(), form.clone());
            a.persist();
            crate::decision_workspace::models_changed(a, id);
        } else {
            a.valuation = form.clone();
            a.send(Command::Setting(
                "valuation".into(),
                serde_json::to_string(&form).unwrap(),
            ));
        }
    }
    if save {
        if let Ok(value) = form.calculate() {
            let body = format!("## 계산 결과\n- 목표 주가 {} {money}\n- 총 기대수익률 {:+.2}%\n- 연환산 수익률 {:+.2}%\n", decimal(value.target_price, 2), value.upside * 100., value.annual_return * 100.);
            model_note(a, "PER 가치 평가", &form, body, thesis);
        }
    }
}

pub(crate) fn valuation_sensitivity(
    ui: &mut egui::Ui,
    form: &ValuationForm,
    result: &analytics::Valuation,
    en: bool,
) {
    egui::Grid::new("valuation-sensitivity")
        .striped(true)
        .spacing([18., 8.])
        .show(ui, |ui| {
            ui.strong(local(en, "순이익 가정", "Income assumption"));
            for factor in [0.8, 1.0, 1.2] {
                ui.strong(format!("{:.1}배", form.multiple * factor));
            }
            ui.end_row();
            for earnings in [0.8, 1.0, 1.2] {
                ui.label(format!("{:.0}%", earnings * 100.));
                for multiple in [0.8, 1.0, 1.2] {
                    ui.label(decimal(result.target_price * earnings * multiple, 2));
                }
                ui.end_row();
            }
        });
}

fn local(english: bool, korean: &'static str, en: &'static str) -> &'static str {
    if english {
        en
    } else {
        korean
    }
}

fn tool_currency(a: &Atlas, id: Option<&str>) -> String {
    a.stocks
        .iter()
        .find(|stock| Some(stock.id.as_str()) == id && !stock.deleted)
        .map(|s| s.currency.trim())
        .filter(|s| !s.is_empty())
        // Without a linked company the currency is unknown; show bare numbers
        // rather than a placeholder word after every amount.
        .unwrap_or_default()
        .to_owned()
}

fn decimal(value: f64, places: usize) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let plain = format!("{:.*}", places, value.abs());
    let (whole, fraction) = plain.split_once('.').unwrap_or((plain.as_str(), ""));
    let mut grouped = String::new();
    if value < 0. {
        grouped.push('-');
    }
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if !fraction.is_empty() {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    grouped
}

pub(crate) fn number(ui: &mut egui::Ui, title: &str, value: &mut f64, unit: &str, decimals: usize) {
    ui.label(title);
    let input = ui.add_sized(
        [
            if ui.available_width() >= 350. {
                148.
            } else {
                94.
            },
            32.,
        ],
        egui::DragValue::new(value)
            .speed(0.1)
            .max_decimals(decimals)
            .custom_formatter(move |value, _| decimal(value, decimals))
            .custom_parser(|input| {
                input
                    .trim()
                    .replace(',', "")
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
            }),
    );
    crate::ui_audit::mark_scrolled(ui, &input, title, "spinbutton");
    ui.weak(unit);
    ui.end_row();
}

pub(crate) fn valuation_inputs(ui: &mut egui::Ui, f: &mut ValuationForm, en: bool, money: &str) {
    theme::panel(ui).inner_margin(12).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(theme::headline(local(en, "계산 가정", "Assumptions"), 19.));
        egui::Grid::new("valuation-inputs")
            .num_columns(3)
            .spacing([12., 8.])
            .show(ui, |ui| {
                number(
                    ui,
                    local(en, "예상 순이익", "Expected net income"),
                    &mut f.profit,
                    "",
                    2,
                );
                let units = if en {
                    [
                        "Base currency",
                        "KRW 100M",
                        "KRW trillion",
                        "USD million",
                        "USD billion",
                    ]
                } else {
                    ["기준 통화", "억원", "조원", "백만 달러", "십억 달러"]
                };
                ui.label(local(en, "순이익 단위", "Net income unit"));
                egui::ComboBox::from_id_salt("profit-unit")
                    .selected_text(units.get(f.unit).copied().unwrap_or(units[0]))
                    .show_ui(ui, |ui| {
                        for (i, label) in units.into_iter().enumerate() {
                            ui.selectable_value(&mut f.unit, i, label);
                        }
                    });
                ui.label("");
                ui.end_row();
                number(
                    ui,
                    local(en, "목표 PER", "Target P/E"),
                    &mut f.multiple,
                    local(en, "배", "×"),
                    2,
                );
                number(
                    ui,
                    local(en, "발행주식 수", "Shares outstanding"),
                    &mut f.shares,
                    local(en, "주", "shares"),
                    0,
                );
                number(
                    ui,
                    local(en, "현재 주가", "Current price"),
                    &mut f.current,
                    money,
                    2,
                );
                number(
                    ui,
                    local(en, "목표 기간", "Target horizon"),
                    &mut f.years,
                    local(en, "년", "years"),
                    2,
                );
                number(
                    ui,
                    local(en, "누적 주당 배당", "Cumulative dividend"),
                    &mut f.dividend,
                    money,
                    2,
                );
                number(
                    ui,
                    local(en, "주식 수 희석률", "Share dilution"),
                    &mut f.dilution,
                    "%",
                    2,
                );
            });
    });
}

pub(crate) fn valuation_result(ui: &mut egui::Ui, f: &ValuationForm, en: bool, money: &str) {
    theme::panel(ui).inner_margin(12).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(theme::headline(
            local(en, "계산 결과", "Valuation results"),
            19.,
        ));
        match f.calculate() {
            Ok(v) => {
                ui.weak(local(en, "추정 목표 주가", "Estimated target"));
                ui.label(theme::headline(
                    format!("{} {money}", decimal(v.target_price, 2)),
                    30.,
                ));
                egui::Grid::new("valuation-results")
                    .num_columns(2)
                    .spacing([20., 8.])
                    .show(ui, |ui| {
                        for (label, value) in [
                            (
                                local(en, "총 기대수익률", "Total return"),
                                format!("{:+.2}%", v.upside * 100.),
                            ),
                            (
                                local(en, "연환산 수익률", "Annualised return"),
                                format!("{:+.2}%", v.annual_return * 100.),
                            ),
                            (
                                local(en, "안전마진", "Margin of safety"),
                                format!("{:.2}%", v.margin * 100.),
                            ),
                            (
                                local(en, "목표 시가총액", "Target market cap"),
                                format!("{} {money}", decimal(v.market_cap, 0)),
                            ),
                            (
                                local(en, "현재 가격 내재 순이익", "Implied net income"),
                                format!("{} {money}", decimal(v.implied_profit, 0)),
                            ),
                        ] {
                            ui.label(label);
                            ui.strong(value);
                            ui.end_row();
                        }
                    });
            }
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error_text(&error, en));
            }
        }
    });
}

pub(crate) fn error_text(error: &analytics::CalculationError, en: bool) -> String {
    let text = error.to_string();
    text.split_once(" / ").map_or_else(
        || text.clone(),
        |(ko, translated)| local_error(en, ko, translated).to_owned(),
    )
}

fn local_error<'a>(en: bool, ko: &'a str, translated: &'a str) -> &'a str {
    if en {
        translated
    } else {
        ko
    }
}

pub(crate) fn scenarios(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.set_max_width(ui.available_width().min(1210.));
    let stock = a.active_stock.clone();
    let mut form = stock.as_ref().map_or_else(
        || a.scenario_form.clone(),
        |id| {
            a.prefs
                .layout
                .company_scenarios
                .get(id)
                .cloned()
                .unwrap_or_default()
        },
    );
    let before = form.clone();
    let en = a.prefs.english;
    let currency = tool_currency(a, stock.as_deref());
    ui.label(theme::headline(
        a.t("투자 시나리오", "Investment scenarios"),
        28.,
    ));
    ui.weak(local(
        en,
        "모든 가격의 목표 시점과 통화를 맞추세요. 확률은 사용자가 입력한 가정입니다.",
        "Use the same target date and currency. Probabilities are your assumptions.",
    ));
    let mut save = false;
    let mut thesis = None;
    let mut remove = None;
    egui::ScrollArea::vertical()
        .id_salt(("scenario-tool", &stock))
        .show(ui, |ui| {
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    egui::Grid::new("scenario-base").show(ui, |ui| {
                        number(
                            ui,
                            local(en, "현재 주가", "Current price"),
                            &mut form.current,
                            &currency,
                            2,
                        );
                        number(
                            ui,
                            local(en, "목표 기간", "Target horizon"),
                            &mut form.years,
                            local(en, "년", "years"),
                            2,
                        );
                    });
                });
                ui.separator();
                let sum: f64 = form.rows.iter().map(|row| row.probability).sum();
                ui.vertical(|ui| {
                    ui.weak(local(en, "확률 합계", "Total probability"));
                    let total = theme::headline(format!("{sum:.2}% / 100%"), 22.);
                    if (sum - 100.).abs() > 0.01 {
                        ui.label(total.color(ui.visuals().warn_fg_color));
                    } else {
                        ui.label(total);
                    }
                });
            });
            ui.add_space(12.);
            let current = form.current;
            let mut table = |ui: &mut egui::Ui| {
                egui::Grid::new("scenario-comparison")
                    .striped(true)
                    .spacing([10., 9.])
                    .show(ui, |ui| {
                        for title in [
                            local(en, "시나리오", "Scenario"),
                            local(en, "확률 %", "Probability %"),
                            local(en, "목표 주가", "Target price"),
                            local(en, "누적 주당 배당", "Dividend"),
                            local(en, "기간 수익률", "Total return"),
                        ] {
                            ui.strong(title);
                        }
                        ui.end_row();
                        for (index, row) in form.rows.iter_mut().enumerate() {
                            ui.add(
                                egui::TextEdit::singleline(&mut row.name)
                                    .id_salt(("scenario-name", index))
                                    .desired_width(116.),
                            );
                            for (caption, value, unit) in [
                                (
                                    local(en, "발생 확률", "Probability"),
                                    &mut row.probability,
                                    "%",
                                ),
                                (
                                    local(en, "목표 주가", "Target price"),
                                    &mut row.target,
                                    currency.as_str(),
                                ),
                                (
                                    local(en, "누적 주당 배당", "Dividend"),
                                    &mut row.dividend,
                                    currency.as_str(),
                                ),
                            ] {
                                let input = ui.add(
                                    egui::DragValue::new(value)
                                        .fixed_decimals(2)
                                        .suffix(format!(" {unit}")),
                                );
                                crate::ui_audit::mark_scrolled(ui, &input, caption, "spinbutton");
                            }
                            ui.horizontal(|ui| {
                                let result = ((row.target + row.dividend) / current - 1.) * 100.;
                                if current > 0. && result.is_finite() {
                                    ui.label(format!("{result:+.1}%"));
                                } else {
                                    ui.weak("—");
                                }
                                ui.menu_button("⋯", |ui| {
                                    if deletion::text_button(ui, en, false).clicked() {
                                        remove = Some((index, row.name.clone()));
                                        ui.close_menu();
                                    }
                                });
                            });
                            ui.end_row();
                        }
                    });
            };
            if ui.available_width() < 620. {
                egui::ScrollArea::horizontal()
                    .id_salt("scenario-table-width")
                    .show(ui, table);
            } else {
                table(ui);
            }
            if ui.button(local(en, "＋ 시나리오", "＋ Scenario")).clicked() {
                form.rows.push(analytics::Scenario {
                    name: local(en, "사용자 정의", "Custom").into(),
                    probability: 0.,
                    target: 0.,
                    dividend: 0.,
                });
            }
            ui.add_space(12.);
            match form.calculate() {
                Ok((expected, loss)) => {
                    scenario_return_chart(ui, &form, en);
                    theme::panel(ui).show(ui, |ui| {
                        ui.label(theme::headline(
                            format!(
                                "{} {:+.2}%",
                                local(en, "확률 가중 기대수익률", "Weighted expected return"),
                                expected * 100.
                            ),
                            25.,
                        ));
                        ui.label(format!(
                            "{} {:.1}%",
                            local(en, "가정상 손실 확률", "Modelled loss probability"),
                            loss * 100.
                        ));
                    });
                    thesis = choose_model_thesis(a, ui, stock.as_deref());
                    save = ui
                        .button(local(
                            en,
                            "시나리오를 연구 노트로 저장",
                            "Save scenarios to a note",
                        ))
                        .clicked();
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().warn_fg_color, error_text(&error, en));
                }
            }
        });
    if form != before {
        if let Some(id) = &stock {
            a.prefs
                .layout
                .company_scenarios
                .insert(id.clone(), form.clone());
            a.persist();
            crate::decision_workspace::models_changed(a, id);
        } else {
            a.scenario_form = form.clone();
            a.send(Command::Setting(
                "scenario_form".into(),
                serde_json::to_string(&form).unwrap(),
            ));
        }
    }
    if let Some((index, name)) = remove {
        deletion::ask(a, Target::Scenario(stock.clone(), index), name, false);
    }
    if save {
        if let Ok((expected, loss)) = form.calculate() {
            let body = format!("## 가정에 따른 결과\n- 확률 가중 기대수익률 {:+.2}%\n- 손실 확률 {:.1}%\n\n## 발생 조건과 주요 위험\n", expected * 100., loss * 100.);
            model_note(a, "투자 시나리오", &form, body, thesis);
        }
    }
}

pub(crate) fn scenario_return_chart(ui: &mut egui::Ui, form: &ScenarioForm, en: bool) {
    let rows = form
        .rows
        .iter()
        .map(|row| {
            (
                &row.name,
                ((row.target + row.dividend) / form.current - 1.) * 100.,
            )
        })
        .collect::<Vec<_>>();
    let bound = rows
        .iter()
        .map(|(_, value)| value.abs())
        .fold(1_f64, f64::max);
    ui.label(theme::headline(
        local(en, "시나리오별 수익률", "Return by scenario"),
        17.,
    ));
    egui::Grid::new("scenario-return-bars")
        .spacing([12., 6.])
        .show(ui, |ui| {
            for (name, value) in rows {
                ui.label(egui::RichText::new(name).strong());
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2((ui.available_width() * 0.55).clamp(145., 480.), 15.),
                    egui::Sense::hover(),
                );
                let zero = rect.center().x;
                let end = zero + (value / bound) as f32 * rect.width() * 0.49;
                let ink = if value < 0. {
                    ui.visuals().warn_fg_color
                } else {
                    ui.visuals().hyperlink_color
                };
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(zero.min(end), rect.top() + 2.),
                        egui::pos2(zero.max(end), rect.bottom() - 2.),
                    ),
                    3.,
                    ink,
                );
                ui.painter()
                    .vline(zero, rect.y_range(), ui.visuals().window_stroke);
                ui.monospace(format!("{value:+.1}%"));
                ui.end_row();
            }
        });
}

fn choose_model_thesis(a: &Atlas, ui: &mut egui::Ui, stock: Option<&str>) -> Option<String> {
    let stock = stock?;
    let id = ui.make_persistent_id(("model-note-thesis", stock));
    let mut selected = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let theses: Vec<_> = a
        .documents
        .iter()
        .filter(|d| d.kind == Kind::Thesis && !d.deleted)
        .collect();
    let label = theses
        .iter()
        .find(|d| d.id == selected)
        .map_or(a.t("가설 연결 없음", "No thesis linked"), |d| {
            d.title.as_str()
        });
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut selected,
                String::new(),
                a.t("가설 연결 없음", "No thesis linked"),
            );
            for thesis in &theses {
                ui.selectable_value(&mut selected, thesis.id.clone(), &thesis.title);
            }
        });
    ui.data_mut(|data| data.insert_temp(id, selected.clone()));
    theses.iter().any(|d| d.id == selected).then_some(selected)
}

fn model_note(
    a: &mut Atlas,
    title: &str,
    form: &impl Serialize,
    mut body: String,
    thesis: Option<String>,
) {
    let stock = a.active_stock.clone();
    body.push_str(&format!(
        "\n## 입력 가정\n\n```json\n{}\n```\n",
        serde_json::to_string_pretty(form).unwrap_or_default()
    ));
    a.navigate(Page::Documents(Kind::Note));
    a.new_document(Kind::Note);
    if let Some(doc) = &mut a.editor {
        doc.title = title.into();
        doc.stock_ids.extend(stock);
        if let Some(id) = thesis {
            body.push_str(&format!(
                "\n[가정과 연결된 투자 가설](atlas://record/{id})\n"
            ));
            doc.capture = Some(Capture {
                thesis_id: Some(id),
                ..Default::default()
            });
        }
        doc.body = body;
    }
    a.flush("계산 가정 저장");
}

fn dialogs(a: &mut Atlas, ctx: &egui::Context) {
    crate::workspace::overlays(a, ctx);
    crate::stock_form::show(a, ctx);
    if let Some(mut t) = a.template_editor.take() {
        let mut open = true;
        let mut save = false;
        let mut delete = false;
        egui::Window::new("질문지 편집 / Edit template")
            .open(&mut open)
            .default_width(680.)
            .show(ctx, |ui| {
                field(ui, "이름 / Name", &mut t.name);
                area(ui, "질문 (Markdown) / Questions", &mut t.body, 20);
                save = ui.button("저장 / Save").clicked();
                delete = a.templates.iter().any(|item| item.id == t.id)
                    && deletion::button(ui, a.prefs.english, false).clicked();
            });
        if save {
            a.send(Command::Template(t));
        } else if delete {
            deletion::ask(
                a,
                Target::Stored(Stored::Template(t.id.clone())),
                &t.name,
                false,
            );
            a.template_editor = Some(t);
        } else if open {
            a.template_editor = Some(t);
        }
    }
    deletion::modal(a, ctx);
    if let Some(p) = a.restore_path.clone() {
        egui::Window::new("백업 복원 확인 / Confirm restore")
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("{}\n\n현재 데이터는 복원 직전 별도 백업합니다. 선택한 백업 시점으로 작업 공간 전체를 되돌립니다.", p.display()));
                let waiting = crate::decision_workspace::has_unsaved(a) || crate::decision_workspace::failed(a);
                if waiting {
                    ui.label("열린 투자 검토의 저장이 끝난 뒤 복원할 수 있습니다.");
                }
                if ui.add_enabled(!waiting, egui::Button::new("백업 검증 후 복원 / Verify and restore")).clicked() {
                    a.finish_interrupted_composition();
                    a.flush("복원 전 저장");
                    crate::library::view::flush(a, "복원 전 저장");
                    a.restoring = true;
                    a.send(Command::Restore(p));
                    a.restore_path = None;
                }
                if ui.button("취소 / Cancel").clicked() {
                    a.restore_path = None;
                }
            });
    }
    if let Some(error) = a.error.clone() {
        egui::Window::new("확인이 필요합니다 / Attention")
            .collapsible(false)
            .default_width(560.)
            .show(ctx, |ui| {
                ui.label(error);
                if ui.button("확인 / OK").clicked() {
                    a.error = None;
                }
            });
    }
}

#[cfg(test)]
mod review_quote_tests {
    use super::*;
    use crate::database::Database;
    use eframe::App;

    #[test]
    fn price_copy_requires_matching_day_and_user_click() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache/naver-daily-v1");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("005930.json"),r#"{"code":"005930","day":"2025-03-14","price":58400,"change":-1100,"percent":-1.85,"fetched":"2025-03-14T10:00:00Z"}"#).unwrap();
        let db = Database::open(dir.path()).unwrap();
        let ctx = egui::Context::default();
        let mut a = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let s = Stock {
            ticker: "005930".into(),
            ..Default::default()
        };
        let mut review = Document::new(Kind::Review);
        review.stock_ids.push(s.id.clone());
        review.price = Some(50000.0);
        a.stocks = vec![s];
        let mut render = |d: &mut Document, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| review_quote(&mut a, ui, d));
                },
            )
        };
        let button = |frame: egui::FullOutput| {
            frame
                .shapes
                .into_iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.job.text == "이 시세를 당시 주가에 입력" {
                            return Some(t.visual_bounding_rect().center());
                        }
                    }
                    None
                })
                .expect("quote copy action")
        };
        let click = |pos| {
            let mouse = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            vec![egui::Event::PointerMoved(pos), mouse(true), mouse(false)]
        };
        review.date = "2025-03-13".into();
        let pos = button(render(&mut review, vec![]));
        render(&mut review, click(pos));
        assert_eq!(review.price, Some(50000.));
        review.date = "2025-03-14".into();
        let pos = button(render(&mut review, vec![]));
        assert_eq!(review.price, Some(50000.));
        render(&mut review, click(pos));
        assert_eq!(review.price, Some(58400.));
        a.on_exit(None);
    }
}

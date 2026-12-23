use crate::{
    app::{Atlas, Command, Page},
    domain::{Document, Kind, Summary},
    theme,
};
use chrono::{Datelike, Local, NaiveDate};
use eframe::egui::{self, Color32, RichText, Stroke};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Folder {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub pinned: bool,
    pub docs: Vec<(String, Kind, String)>,
    #[serde(default)]
    pub stocks: Vec<String>,
    #[serde(default)]
    pub reports: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct DocumentTab {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub pinned: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub(crate) search_criteria: actions::facets::Criteria,
    pub(crate) decision_case: Option<String>,
    /// Whether the restored review reopens on the detailed workbench instead of the compass.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) decision_detail: bool,
    /// The research library opens on industry articles instead of macro ones.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) research_industry: bool,
    /// The research library opens on the brokers' reports chapter.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) research_reports: bool,
    pub(crate) investment_evaluations: Vec<crate::decision_engine::Evaluation>,
    pub tab_order: Vec<crate::workspace_tabs::Tab>,
    pub home_columns: usize,
    pub stock_tab: usize,
    pub settings_tab: usize,
    pub doc_favorites: Vec<(String, Kind, String)>,
    pub show_tracking: bool,
    pub market_outlook: crate::market_outlook::MarketOutlook,
    pub market_history: Vec<crate::market_outlook::MarketOutlook>,
    pub decision_templates: crate::decision_process::QuestionnaireTemplates,
    pub size: f32,
    pub theme: crate::theme::Theme,
    pub accent: Option<[u8; 3]>,
    pub line_spacing: f32,
    pub document_width: f32,
    /// Whether 문서 너비 is on the 4K steps (880 · 1120 · 1400). Files written
    /// before them lack it and move their old step across once.
    #[serde(default)]
    pub reading_width_4k: bool,
    pub financial_table: crate::research_view::FinancialPresentation,
    pub zoom: f32,
    /// Whether 화면 크기 100 % is raised on a 4K screen that Windows shows at
    /// a low scale. Files written before it lack it: on unless the zoom had
    /// been changed by hand.
    #[serde(default)]
    pub screen_fit: Option<bool>,
    /// The interface and reading typefaces; empty is the bundled Pretendard.
    #[serde(skip_serializing_if = "crate::fonts::Choice::is_default")]
    pub fonts: crate::fonts::Choice,
    pub sidebar_expanded: Option<bool>,
    pub sidebar_width: f32,
    pub inspector_width: f32,
    pub inspector_by_page: std::collections::BTreeMap<String, bool>,
    pub(crate) company_lists: [crate::market_watchlist::View; 2],
    /// Order of the stock categories shown as tabs on the company lists,
    /// including categories that have no company yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) stock_categories: Vec<String>,
    /// Company ids in the order the user dragged them to on the company
    /// lists. Companies not in it follow in the order they were added.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stock_order: Vec<String>,
    pub(crate) company_valuations: std::collections::BTreeMap<String, crate::ui::ValuationForm>,
    pub(crate) company_scenarios: std::collections::BTreeMap<String, crate::ui::ScenarioForm>,
    pub(crate) record_lists: std::collections::BTreeMap<String, crate::app::ListState>,
    pub reader: crate::document_viewer::Preferences,
    pub density: usize,
    pub animations: bool,
    pub local_colors: bool,
    pub recent: Vec<(String, Kind, String)>,
    pub folders: Vec<Folder>,
    pub active_folder: String,
    pub document_tabs: Vec<DocumentTab>,
    pub home_order: Vec<usize>,
    pub shortcuts: Vec<String>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            search_criteria: Default::default(),
            decision_case: None,
            decision_detail: false,
            research_industry: false,
            research_reports: false,
            investment_evaluations: Vec::new(),
            tab_order: vec![],
            home_columns: 2,
            stock_tab: 0,
            settings_tab: 0,
            doc_favorites: vec![],
            show_tracking: true,
            market_outlook: Default::default(),
            market_history: Vec::new(),
            decision_templates: Default::default(),
            size: crate::writing::reading_size::DEFAULT,
            theme: Default::default(),
            accent: None,
            line_spacing: 1.8,
            document_width: 1120.,
            reading_width_4k: true,
            financial_table: Default::default(),
            zoom: 1.,
            screen_fit: Some(true),
            fonts: Default::default(),
            sidebar_expanded: None,
            sidebar_width: 208.,
            inspector_width: 284.,
            inspector_by_page: Default::default(),
            company_lists: Default::default(),
            stock_categories: Vec::new(),
            stock_order: Vec::new(),
            record_lists: Default::default(),
            company_valuations: Default::default(),
            company_scenarios: Default::default(),
            reader: Default::default(),
            density: 1,
            animations: true,
            local_colors: false,
            recent: vec![],
            folders: vec![],
            active_folder: String::new(),
            document_tabs: vec![],
            home_order: (0..4).collect(),
            shortcuts: default_keys(),
        }
    }
}
#[derive(Default)]
pub struct ThesisLookup {
    document: String,
    linked: Option<String>,
    title: Option<String>,
    query: String,
    offset: usize,
    hits: Vec<Summary>,
    pub generation: u64,
    loading: bool,
    error: Option<String>,
}

impl ThesisLookup {
    fn request(&mut self, tx: &std::sync::mpsc::Sender<Command>) {
        self.generation += 1;
        self.loading = true;
        self.hits.clear();
        self.error = None;
        if tx
            .send(Command::CaptureTheses(
                self.generation,
                self.query.trim().into(),
                self.offset,
                self.linked.clone(),
            ))
            .is_err()
        {
            self.loading = false;
            self.error = Some("가설 검색을 시작할 수 없습니다.".into());
        }
    }

    fn sync(
        &mut self,
        tx: &std::sync::mpsc::Sender<Command>,
        document: &str,
        linked: Option<&str>,
    ) {
        if self.document == document && self.linked.as_deref() == linked {
            return;
        }
        if self.document != document {
            self.query.clear();
            self.offset = 0;
        }
        self.document = document.to_owned();
        self.linked = linked.map(str::to_owned);
        self.title = None;
        self.request(tx);
    }

    fn display_title(&self) -> &str {
        self.title.as_deref().unwrap_or(if self.linked.is_some() {
            "연결된 가설"
        } else {
            "없음"
        })
    }

    pub(crate) fn accept(
        &mut self,
        generation: u64,
        result: Result<(Vec<Summary>, Option<String>), String>,
    ) {
        if self.generation != generation {
            return;
        }
        self.loading = false;
        match result {
            Ok((hits, title)) => {
                self.hits = hits;
                self.title = title;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

#[derive(Default)]
pub struct Desk {
    pub(crate) decision: crate::decision_workspace::State,
    pub(crate) investment_policy: crate::decision_routes::PolicyEditor,
    pub(crate) company_decisions: crate::decision_routes::CompanyCases,
    pub(crate) facets: actions::facets::Facets,
    pub(crate) reader: Option<RecordReader>,
    pub(crate) reading_settings: bool,
    pub collections: crate::collections::CollectionDesk,
    pub research: crate::research_desk::ResearchDesk,
    pub(crate) research_day_requested: Option<NaiveDate>,
    pub(crate) review_drawer: bool,
    pub(crate) review_drawer_focus: bool,
    pub(crate) review_restore_focus: u8,
    pub(crate) audit_desk_top: bool,
    pub deleted_documents: std::collections::HashSet<String>,
    pub related_key: Option<(String, Vec<String>, String, String)>,
    pub related: Vec<Document>,
    pub ime_preedit: bool,
    pub multi: bool,
    pub chosen: Vec<(String, Kind, String)>,
    pub samples: Vec<crate::tracking::Sample>,
    pub weights: Vec<crate::tracking::Weight>,
    pub points: Vec<crate::research_view::Point>,
    pub metrics: [bool; 9],
    pub show_finance_table: bool,
    pub compare_finance_trends: bool,
    pub finance_sort: (usize, bool),
    pub finance_edit: Option<crate::research_view::FinancialEdit>,
    pub days: i64,
    pub(crate) company_origin: Option<Page>,
    pub paste_image: bool,
    pub hits: Vec<Summary>,
    pub(crate) report_hits: Vec<ReportHit>,
    pub generation: u64,
    pub hit_index: usize,
    pub search_focus: bool,
    pub(crate) search_origin: Option<Page>,
    pub(crate) previous_pages: Vec<(Page, Option<String>, usize)>,
    pub compact_inspector: bool,
    pub find: bool,
    pub quick: bool,
    pub capture_title: String,
    pub capture_text: String,
    pub thesis_lookup: ThesisLookup,
    pub capture_files: Vec<std::path::PathBuf>,
    pub capture_image: Option<Vec<u8>>,
    pub closed_tabs: Vec<DocumentTab>,
    pub undo_delete: Option<(crate::deletion::Stored, std::time::Instant)>,
    pub split_document: Option<Document>,
    pub kind: usize,
    pub read: bool,
    pub block_edit: bool,
    pub review_mode: usize,
    pub focus_body: bool,
    pub differences: bool,
    pub tab: usize,
    pub month: i32,
    pub context: Vec<Document>,
    pub decisions: Vec<Summary>,
    pub upcoming: Vec<Summary>,
    pub event_days: std::collections::HashSet<String>,
    pub risks: Vec<Summary>,
    pub settings_tab: usize,
    pub key_edit: Option<usize>,
}
pub fn default_keys() -> Vec<String> {
    [
        "Ctrl+K",
        "Ctrl+N",
        "Ctrl+S",
        "Ctrl+F",
        "Ctrl+Shift+F",
        "Ctrl+Tab",
        "Ctrl+Shift+Tab",
        "Ctrl+W",
        "Ctrl+B",
        "Ctrl+Shift+B",
        "F11",
        "F12",
    ]
    .map(str::to_owned)
    .to_vec()
}
const ACTIONS: [&str; 12] = [
    "명령 팔레트",
    "빠른 기록",
    "문서 저장",
    "문서 찾기",
    "전체 검색",
    "다음 탭",
    "이전 탭",
    "탭 닫기",
    "탐색 패널",
    "정보 패널",
    "전체 화면",
    "개선 메모",
];
pub(crate) fn parse_key(s: &str) -> Option<(egui::Modifiers, egui::Key)> {
    let mut m = egui::Modifiers::NONE;
    let mut key = None;
    for part in s.split('+') {
        match part {
            "Ctrl" => m.ctrl = true,
            "Shift" => m.shift = true,
            "Alt" => m.alt = true,
            k => key = egui::Key::from_name(k),
        }
    }
    Some((m, key?))
}
pub fn shortcut_settings(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        for (i, label) in ACTIONS.iter().enumerate() {
            if i > 0 {
                crate::page_kit::rule(ui);
            }
            crate::page_kit::row(ui, |ui| {
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                let name = (ui.available_width() * 0.5).min(340.);
                ui.allocate_ui_with_layout(egui::vec2(name, 32.), layout, |ui| {
                    ui.set_min_size(egui::vec2(name, 32.));
                    ui.add(egui::Label::new(*label).truncate());
                });
                let waiting = a.desk.key_edit == Some(i);
                let key = a.prefs.layout.shortcuts[i].as_str();
                let shown = if waiting {
                    "새 조합을 누르세요"
                } else if key.is_empty() {
                    "없음"
                } else {
                    key
                };
                if ui
                    .add(
                        egui::Button::new(shown)
                            .selected(waiting)
                            .corner_radius(theme::RADIUS_CONTROL)
                            .min_size(egui::vec2(150., 28.)),
                    )
                    .on_hover_text("누른 뒤 새 단축키를 입력합니다")
                    .clicked()
                {
                    a.desk.key_edit = Some(i);
                }
            });
        }
        ui.add_space(6.);
        if ui.button("기본 단축키 복원").clicked() {
            a.prefs.layout.shortcuts = default_keys();
            a.persist();
        }
    });
}

pub fn navigation_settings(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.collapsing("홈 섹션 및 순서", |ui| {
        if crate::theme::check(ui, &mut a.prefs.layout.show_tracking, "최근 추적 지표").changed()
        {
            a.persist();
        }
        for (pos, i) in a.prefs.layout.home_order.clone().into_iter().enumerate() {
            ui.horizontal(|ui| {
                if crate::theme::check(ui, &mut a.prefs.cards[i], HOME[i]).changed() {
                    a.persist();
                }
                if pos > 0 && ui.small_button("↑").clicked() {
                    a.prefs.layout.home_order.swap(pos, pos - 1);
                    a.persist();
                }
            });
        }
    });
}
pub fn apply_layout(a: &Atlas, ctx: &egui::Context) {
    theme::install_choice(ctx, &a.prefs.layout.fonts, &a.root);
    // Ctrl+= · Ctrl+- · Ctrl+0 are handled by `crate::font_settings::keys`,
    // which saves the size; egui's own zoom keys would not.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    theme::apply(
        ctx,
        a.prefs.font,
        a.prefs.layout.theme,
        a.prefs.layout.accent,
    );
    ctx.set_zoom_factor(crate::font_settings::factor(a, ctx));
    ctx.style_mut(|s| {
        s.spacing.item_spacing.y = [4., 8., 12.][a.prefs.layout.density.min(2)];
        s.animation_time = if a.prefs.layout.animations { 0.10 } else { 0. };
    });
}

pub fn open_stock(a: &mut Atlas, id: &str) {
    if let Some(s) = a.stocks.iter().find(|s| s.id == id && !s.deleted) {
        // A company on both lists opens under the list it was opened from.
        let held = match a.prefs.page {
            Page::Stocks(list) if crate::stock_category::on_list(s, list) => list,
            _ => s.holding,
        };
        // The list or the theme screen it was opened from, for the way back.
        let origin =
            if a.active_stock.is_none() && matches!(a.prefs.page, Page::Stocks(_) | Page::Themes) {
                Some(a.prefs.page)
            } else {
                a.desk.company_origin
            };
        if a.active_stock.as_deref() == Some(id) && a.editor.is_none() {
            return;
        }
        a.navigate(Page::Stocks(held));
        a.desk.company_origin = origin;
        a.active_stock = Some(id.into());
        crate::md_board::enter(a, crate::md_board::Slot::Stock);
        crate::stock_reports::enter(a);
        a.filter.stock = Some(id.into());
        if !a.prefs.tabs.iter().any(|x| x == id) {
            a.prefs.tabs.push(id.into());
        }
        a.desk.tab = 0;
        a.refresh();
        a.persist();
    }
}
pub fn open_doc(a: &mut Atlas, id: String, k: Kind) {
    open_record(a, id, k);
}

pub(crate) struct RecordReader {
    extensions: Option<bool>,
    version: String,
    id: String,
    outline: Option<crate::writing::outline::Outline>,
    host: crate::library::embedded_report::Host,
    session: Option<crate::library::rich_report::Session>,
}

fn open_record(a: &mut Atlas, id: String, kind: Kind) {
    if kind == Kind::Journal {
        let page = Page::Documents(Kind::Journal);
        let edit_in_place = matches!(a.prefs.page, Page::Search | Page::Documents(_))
            || (matches!(a.prefs.page, Page::Stocks(_)) && a.active_stock.is_some());
        if !edit_in_place {
            a.navigate(page);
        } else if a.editor.as_ref().is_some_and(|d| d.id == id) {
            a.desk.read = false;
            return;
        }
        a.open(id);
        a.desk.block_edit = false;
        a.desk.focus_body = false;
        return;
    }
    if matches!(kind, Kind::Decision | Kind::Event) {
        a.navigate(Page::Documents(kind));
        a.open(id);
        return;
    }
    if matches!(kind, Kind::Macro | Kind::Industry) {
        crate::research_library::open(a, id, kind);
        return;
    }
    a.open(id.clone());
    a.desk.reader = Some(RecordReader {
        extensions: None,
        version: String::new(),
        id,
        outline: None,
        host: Default::default(),
        session: None,
    });
}

pub(crate) fn read_record(a: &mut Atlas, ui: &mut egui::Ui) {
    use crate::{
        document_viewer as viewer,
        library::{embedded_report, rich_report},
    };
    let Some(mut reader) = a.desk.reader.take() else {
        return;
    };
    let key = format!("record:{}", reader.id);
    let options = viewer::Options::from_atlas(a);
    let Some(document) = a.editor.as_ref().filter(|doc| doc.id == reader.id) else {
        if viewer::premium_toolbar(a, ui, viewer::PostActions::default(), |_, _| {}).close {
            a.selected = None;
        } else {
            ui.spinner();
            a.desk.reader = Some(reader);
        }
        return;
    };
    let title = document.display_title().to_owned();
    let kind = document.kind;
    let date = document.date.clone();
    let enabled = !document.deleted && !a.removal_pending;
    let mut copy = false;
    let mut source = false;
    let mut history = false;
    let actions = viewer::PostActions {
        edit: Some(enabled),
        delete: Some(enabled),
        review: None,
        full_window: false,
    };
    let result = viewer::premium_toolbar(a, ui, actions, |_, ui| {
        if ui.button("본문 텍스트 복사").clicked() {
            copy = true;
            viewer::close_reader_menu(ui);
        }
        if ui.button("Markdown 복사").clicked() {
            source = true;
            viewer::close_reader_menu(ui);
        }
        if ui.button("버전 기록").clicked() {
            history = true;
            viewer::close_reader_menu(ui);
        }
    });
    if result.delete {
        crate::deletion::doc(a, &reader.id, &title, false);
    }
    if history {
        crate::report_fullscreen::exit(a, ui.ctx());
        a.versions.clear();
        a.send(crate::app::Command::Versions(reader.id.clone()));
        a.prefs.page = Page::Compare;
        return;
    }
    let document = a.editor.as_ref().unwrap();
    if copy {
        viewer::copy_rendered(ui.ctx(), &document.body);
    }
    if source {
        ui.ctx().copy_text(document.body.clone());
    }
    if result.close || result.edit {
        a.versions.clear();
        if let Some(outline) = &reader.outline {
            a.prefs.layout.reader.remember(&key, outline.position());
        }
        a.persist();
        if result.edit {
            crate::report_fullscreen::exit(a, ui.ctx());
            if a.prefs.page != Page::Documents(kind) && !matches!(a.prefs.page, Page::Stocks(_)) {
                a.navigate(Page::Documents(kind));
                a.open(reader.id);
            }
        } else {
            a.editor = None;
        }
        return;
    }

    if reader.version != document.updated {
        reader.version.clone_from(&document.updated);
        reader.extensions = None;
        reader.outline = None;
        reader.session = None;
        reader.host.reset();
    }
    let mut embedded = false;
    if (embedded_report::available()
        || *reader
            .extensions
            .get_or_insert_with(|| rich_report::contains_extensions(&document.body)))
        && reader.host.error.is_none()
    {
        if reader.session.is_none() {
            let report = rich_report::ReportSource {
                title: title.clone(),
                byline: [date.clone(), String::new(), String::new()],
                text: document.body.clone(),
                dark: ui.visuals().dark_mode,
                summary: String::new(),
                scroll: a.prefs.layout.reader.position(&key),
            };
            let ctx = ui.ctx().clone();
            let images = crate::writing::preview_images(a, document);
            match rich_report::read_only(report, images, move || ctx.request_repaint()) {
                Ok(session) => reader.session = Some(session.with_document(&a.root, &key)),
                Err(error) => reader.host.error = Some(error.to_string()),
            }
        }
        if let Some(session) = &reader.session {
            if embedded_report::available() {
                reader.host.reserve(ui);
                embedded = true;
            } else if viewer::browser_view(ui) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(
                    session.url_with_options("view", options),
                ));
            }
        }
    }
    if !embedded {
        let outline = reader.outline.get_or_insert_with(|| {
            for (uri, bytes) in crate::writing::preview_images(a, document) {
                ui.ctx().include_bytes(uri, bytes);
            }
            let md = viewer::without_duplicate_title(&document.body, &title);
            let mut outline = crate::writing::outline::Outline::new(viewer::presentation(md, true));
            outline.restore(a.prefs.layout.reader.position(&key));
            outline
        });
        outline.set_overline(document.kind.label(a.prefs.english));
        if let Some(y) = outline.show(
            ui,
            &mut a.markdown_cache,
            egui::Id::new(&key),
            options,
            (&title, &date),
        ) {
            if a.prefs.layout.reader.remember(&key, y) {
                a.persist();
            }
        }
    }
    a.desk.reader = Some(reader);
}

pub(crate) fn sync_read_record(a: &mut Atlas, ctx: &egui::Context, frame: &eframe::Frame) {
    use crate::{document_viewer as viewer, library::embedded_report::Message};
    let options = viewer::Options::from_atlas(a);
    let Some(reader) = &mut a.desk.reader else {
        return;
    };
    let url = reader
        .session
        .as_ref()
        .map(crate::library::rich_report::Session::embedded_url);
    let obstructed = a.removal.is_some() || a.error.is_some();
    reader
        .host
        .sync(ctx, frame, url.as_deref(), obstructed, options);
    let mut changed = false;
    let mut exit_fullscreen = false;
    for msg in reader.host.poll(ctx) {
        match msg {
            Message::Scroll { y } => {
                changed |= a
                    .prefs
                    .layout
                    .reader
                    .remember(&format!("record:{}", reader.id), y)
            }
            Message::Outline { visible } => changed |= a.prefs.layout.reader.set_outline(visible),
            Message::Error { message } => reader.host.error = Some(message),
            Message::Follow { url } => crate::library::view::follow_report_link(ctx, &url),
            Message::ExitFullscreen => exit_fullscreen = true,
            Message::Zoom { step } => {
                changed |= viewer::adjust_size(&mut a.prefs.layout.size, f32::from(step))
            }
            _ => {}
        }
    }
    let export = reader
        .session
        .as_ref()
        .and_then(|session| session.exports.try_recv().ok());
    if let Some(export) = export {
        crate::library::view::save_report_export(a, export);
    }
    if exit_fullscreen {
        if options.fullscreen {
            crate::report_fullscreen::exit(a, ctx);
        } else {
            viewer::request_close(ctx);
        }
    }
    if changed {
        a.persist();
    }
}

pub fn compose(a: &mut Atlas, k: Kind) {
    let stock = a.active_stock.clone();
    if k == Kind::Decision && !crate::decision_workspace::legacy(a) {
        crate::decision_workspace::start(a, stock);
        return;
    }
    a.navigate(Page::Documents(k));
    a.new_document_for(k, stock);
    a.desk.focus_body = k != Kind::Decision;
    a.desk.read = false;
    a.desk.review_mode = 0;
}
pub fn remember_document(a: &mut Atlas, document: &Document) {
    let tabs = &mut a.prefs.layout.document_tabs;
    let title = document.display_title().to_owned();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == document.id) {
        tab.title = title;
    } else {
        tabs.push(DocumentTab {
            id: document.id.clone(),
            kind: document.kind,
            title,
            pinned: false,
        });
    }
}

pub fn close_document_tab(a: &mut Atlas, id: &str) {
    if a.selected.as_deref() == Some(id) && a.is_journal_draft(id) {
        a.navigate(a.prefs.page);
        return;
    }
    let tabs = &mut a.prefs.layout.document_tabs;
    if let Some(index) = tabs.iter().position(|tab| tab.id == id && !tab.pinned) {
        a.desk.closed_tabs.push(tabs.remove(index));
        if a.selected.as_deref() == Some(id) {
            if let Some(neighbor) = tabs.get(index.min(tabs.len().saturating_sub(1))).cloned() {
                open_doc(a, neighbor.id, neighbor.kind);
            } else {
                a.navigate(a.prefs.page);
            }
        }
        a.persist();
    }
}

pub fn reopen_document_tab(a: &mut Atlas) {
    if let Some(tab) = a.desk.closed_tabs.pop() {
        open_doc(a, tab.id, tab.kind);
    }
}

pub struct ReportHit {
    pub page: Page,
    pub id: String,
    pub title: String,
    pub detail: String,
}

pub(crate) fn report_hits(
    db: &crate::database::Database,
    query: &str,
) -> anyhow::Result<Vec<ReportHit>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let filter = crate::intelligence::store::Filter {
        query: query.into(),
        ..Default::default()
    };
    let telegram = crate::telegram::store::ListKey {
        query: query.into(),
        ..Default::default()
    };
    let mut rows: Vec<_> = crate::intelligence::store::saved_sources(&db.conn, &filter)?
        .into_iter()
        .take(12)
        .map(|r| ReportHit {
            page: Page::Intelligence,
            id: r.batch,
            title: r.title,
            detail: ["글로벌 리서치".to_owned(), r.date, r.author]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        })
        .collect();
    rows.extend(
        crate::telegram::store::listing(&db.conn, &telegram)?
            .rows
            .into_iter()
            .take(12)
            .map(|r| ReportHit {
                page: Page::Telegram,
                id: r.id,
                title: r.title,
                detail: ["텔레그램".to_owned(), r.date, r.channel]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
            }),
    );
    Ok(rows)
}

pub fn open_palette(a: &mut Atlas) {
    a.palette = true;
    a.palette_query.clear();
    a.desk.search_focus = true;
    a.desk.hit_index = 0;
    search(a);
}
pub(crate) fn search(a: &mut Atlas) {
    a.desk.generation += 1;
    a.desk.hits.clear();
    a.desk.report_hits.clear();
    if a.prefs.page == Page::Search && !a.palette && actions::facets::active(a) {
        actions::facets::run(a);
        return;
    }
    crate::library::view::palette_search(a);
    a.send(Command::Palette(a.desk.generation, a.palette_query.clone()));
}
fn go_back(a: &mut Atlas) {
    let Some((page, stock, tab)) = a.desk.previous_pages.pop() else {
        return;
    };
    let previous = std::mem::take(&mut a.desk.previous_pages);
    if let Some(stock) = stock.filter(|id| {
        matches!(page, Page::Stocks(_))
            && a.stocks
                .iter()
                .any(|stock| stock.id == *id && !stock.deleted)
    }) {
        open_stock(a, &stock);
        a.desk.tab = tab;
        a.persist();
    } else {
        a.navigate(page);
    }
    a.desk.previous_pages = previous;
}

/// A menu, popup or dialog from the last frame is still showing. Each of them
/// closes itself on Esc, so the page-level Esc must leave the key to it.
fn overlay_open(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| {
        memory.any_popup_open()
            || memory
                .areas()
                .visible_layer_ids()
                .iter()
                .any(|layer| layer.order == egui::Order::Foreground)
    })
}

pub fn keyboard(a: &mut Atlas, ctx: &egui::Context) {
    if a.removal.is_some()
        || a.desk.reading_settings
        || crate::document_viewer::reader_actions_open(ctx)
        || crate::decision_workspace::report_link_open(a)
        || (a.prefs.page == Page::Dashboard
            && (a.desk.review_drawer || crate::market_outlook::is_editing(ctx)))
    {
        return;
    }
    if let Some(ix) = a.desk.key_edit {
        let event = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } = e
                {
                    Some((*modifiers, *key))
                } else {
                    None
                }
            })
        });
        if let Some((m, k)) = event {
            a.desk.key_edit = None;
            let function_key = k
                .name()
                .strip_prefix('F')
                .is_some_and(|number| number.parse::<u8>().is_ok());
            if k != egui::Key::Escape && (m.ctrl || m.alt || function_key) {
                let key = format!(
                    "{}{}{}{}",
                    if m.ctrl { "Ctrl+" } else { "" },
                    if m.shift { "Shift+" } else { "" },
                    if m.alt { "Alt+" } else { "" },
                    k.name()
                );
                if !a.prefs.layout.shortcuts.contains(&key)
                    && ![
                        "Ctrl+Z",
                        "Ctrl+Shift+Z",
                        "Ctrl+V",
                        "Ctrl+C",
                        "Ctrl+X",
                        "Ctrl+A",
                    ]
                    .contains(&key.as_str())
                {
                    a.prefs.layout.shortcuts[ix] = key;
                    a.persist();
                }
            }
        }
        return;
    }
    if !a.desk.previous_pages.is_empty()
        && !ctx.wants_keyboard_input()
        && !ctx.memory(|memory| memory.any_popup_open())
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft))
    {
        go_back(a);
        return;
    }
    if (a.prefs.page != Page::Search || a.palette)
        && !overlay_open(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        a.palette = false;
        a.error = None;
        a.versions.clear();
        a.comparison = None;
        a.desk.quick = false;
        a.focus = false;
        a.desk.find = false;
        a.stock_editor = None;
        a.template_editor = None;
        a.restore_path = None;
    }
    if a.palette || a.desk.quick || a.desk.ime_preedit {
        return;
    }
    if ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::N)
    }) {
        a.desk.quick = true;
        return;
    }
    if ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::T)
    }) {
        reopen_document_tab(a);
        return;
    }
    if ctx.input_mut(|input| {
        input.consume_key(
            egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
            egui::Key::Enter,
        )
    }) {
        a.focus = a.editor.is_some() && !a.focus;
        return;
    }
    for (idx, chord) in a.prefs.layout.shortcuts.clone().iter().enumerate().rev() {
        // 개선 메모 runs from `improvement_notes_view::keys` on every page.
        if idx == crate::improvement_notes_view::SHORTCUT {
            continue;
        }
        // Without a record open there is nothing for this to save; the page
        // whose own editor is open takes Ctrl+S itself.
        if idx == 2 && a.editor.is_none() {
            continue;
        }
        let Some((m, k)) = parse_key(chord) else {
            continue;
        };
        if !ctx.input_mut(|i| i.consume_key(m, k)) {
            continue;
        }
        match idx {
            0 => open_palette(a),
            1 => {
                a.desk.quick = true;
                a.desk.kind = 0;
            }
            2 => {
                a.dirty = a.editor.is_some();
                a.save_failed = false;
                a.flush("수동 저장");
            }
            3 => {
                let reading = match a.prefs.page {
                    Page::Telegram => crate::telegram::reading(a),
                    Page::Intelligence | Page::ResearchInbox => crate::intelligence::reading(a),
                    Page::Library => crate::library::view::reading_markdown(a),
                    _ => false,
                };
                if reading {
                    crate::document_viewer::request_find(ctx);
                } else if crate::feeds_view::find(a) {
                    // The feed page searches its own posts.
                } else if a.editor.is_some() {
                    a.desk.find = true;
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("find-text")));
                } else {
                    a.navigate(Page::Search);
                }
            }
            4 => a.navigate(Page::Search),
            5 | 6 => crate::workspace_tabs::cycle(a, idx == 6),
            7 => {
                if let Some(id) = a.selected.clone() {
                    close_document_tab(a, &id);
                } else if let Some(id) = a.active_stock.clone() {
                    if !a.prefs.pinned.contains(&id) {
                        a.prefs.tabs.retain(|x| x != &id);
                        a.navigate(Page::Stocks(false));
                    }
                } else if a.editor.is_some() {
                    a.navigate(a.prefs.page);
                }
            }
            8 => {
                toggle_sidebar(a, ctx);
            }
            9 => {
                toggle_inspector(a, ctx);
            }
            10 => toggle_fullscreen(ctx),
            _ => {}
        }
        break;
    }
}
/// 전체 화면 (F11): on a screen that shows a post it goes to that screen's
/// own 전체 화면 (본문만 가득), as its button does; elsewhere the window.
pub(crate) fn toggle_fullscreen(ctx: &egui::Context) {
    if crate::reading_tools::on_screen(ctx) {
        crate::reading_tools::request_fullscreen(ctx);
    } else {
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
    }
}

fn tone(ui: &egui::Ui) -> Color32 {
    ui.visuals().hyperlink_color
}
fn label(ui: &mut egui::Ui, s: &str) {
    ui.label(
        RichText::new(s)
            .small()
            .color(ui.visuals().weak_text_color()),
    );
}
fn rule(ui: &mut egui::Ui) {
    ui.add_space(4.);
    ui.separator();
    ui.add_space(4.);
}
fn section(ui: &mut egui::Ui, s: &str) {
    ui.add_space(16.);
    ui.label(theme::headline(s, 18.));
    ui.add_space(4.);
}
fn navrow(
    ui: &mut egui::Ui,
    name: &str,
    icon: usize,
    active: bool,
    scrollable: bool,
) -> egui::Response {
    let res = ui.add_sized(
        [ui.available_width(), 32.],
        egui::Button::new("").frame(false),
    );
    res.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, name));
    let r = res.rect;
    let hovered = res.hovered() || res.has_focus();
    if active || hovered {
        ui.painter().rect_filled(
            r,
            8.,
            if active {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.weak_bg_fill
            },
        );
    }
    if res.has_focus() {
        ui.painter().rect_stroke(
            r,
            8.,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    if active {
        let edge =
            egui::Rect::from_center_size(r.left_center() + egui::vec2(1., 0.), egui::vec2(2., 16.));
        ui.painter()
            .rect_filled(edge, 1., ui.visuals().selection.stroke.color);
    }
    let ink = if active || hovered {
        ui.visuals().widgets.noninteractive.fg_stroke.color
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    let color = if active { tone(ui) } else { ink };
    let p = if r.width() < 88. {
        r.center()
    } else {
        r.left_center() + egui::vec2(16., 0.)
    };
    let line = Stroke::new(1.4_f32, color);
    let shape: &[(f32, f32)] = match icon {
        0 => &[
            (-7., 0.),
            (0., -7.),
            (7., 0.),
            (6., 0.),
            (6., 6.),
            (-6., 6.),
            (-6., 0.),
        ],
        1 => &[
            (-6., -6.),
            (5., -6.),
            (5., 6.),
            (-6., 6.),
            (-6., -6.),
            (-3., -6.),
            (-3., 6.),
        ],
        2 => &[
            (-7., 6.),
            (-7., -6.),
            (-7., 6.),
            (7., 6.),
            (7., 2.),
            (2., 0.),
            (-1., 2.),
            (-4., -2.),
        ],
        3 => &[(-7., 4.), (-3., -2.), (0., 1.), (7., -6.)],
        4 => &[
            (-7., -4.),
            (7., -4.),
            (7., 6.),
            (-7., 6.),
            (-7., -4.),
            (-3., -4.),
            (-3., -7.),
            (3., -7.),
            (3., -4.),
        ],
        6 => &[
            (-7., -4.),
            (7., -4.),
            (7., 6.),
            (-7., 6.),
            (-7., -4.),
            (-5., 0.),
            (-2., 0.),
            (0., 3.),
            (2., 0.),
            (5., 0.),
        ],
        15 => &[
            (-7., -1.),
            (7., -7.),
            (4., 7.),
            (0., 3.),
            (-2., 5.),
            (-2., 0.),
            (7., -7.),
            (-2., 0.),
            (-7., -1.),
        ],
        14 => &[
            (-7., 6.),
            (-7., -6.),
            (-3., -6.),
            (-3., 6.),
            (0., 6.),
            (0., -6.),
            (4., -6.),
            (7., 5.),
            (4., 6.),
            (1., -5.),
        ],
        7 => &[
            (-2., -7.),
            (2., -7.),
            (3., -5.),
            (6., -4.),
            (7., -1.),
            (5., 1.),
            (6., 4.),
            (3., 6.),
            (1., 5.),
            (-1., 7.),
            (-4., 6.),
            (-4., 3.),
            (-7., 1.),
            (-7., -2.),
            (-4., -3.),
            (-3., -6.),
            (-2., -7.),
        ],
        // Paper plane: 텔레 블로그.
        16 => &[
            (0., 2.),
            (-7., -1.),
            (7., -6.),
            (3., 7.),
            (0., 2.),
            (7., -6.),
        ],
        // Tiles of unequal size: 테마.
        18 => &[
            (-7., -6.),
            (7., -6.),
            (7., 6.),
            (-7., 6.),
            (-7., -6.),
            (1., -6.),
            (1., 6.),
            (1., 0.),
            (7., 0.),
        ],
        // Envelope: 투자 서한.
        19 => &[
            (-7., -5.),
            (7., -5.),
            (7., 5.),
            (-7., 5.),
            (-7., -5.),
            (0., 1.),
            (7., -5.),
        ],
        // Open book: 리서치 라이브러리.
        17 => &[
            (0., -4.),
            (-7., -6.),
            (-7., 5.),
            (0., 7.),
            (7., 5.),
            (7., -6.),
            (0., -4.),
            (0., 7.),
        ],
        9 => &[
            (-7., -4.),
            (7., -4.),
            (5., -4.),
            (4., 7.),
            (-4., 7.),
            (-5., -4.),
            (-3., -4.),
            (-2., -7.),
            (2., -7.),
            (3., -4.),
        ],
        8 => &[(-7., 0.), (-7., 6.), (7., 6.), (7., 0.)],
        _ => &[
            (-6., -5.),
            (6., -5.),
            (6., 6.),
            (-6., 6.),
            (-6., -5.),
            (-6., -1.),
            (6., -1.),
        ],
    };
    for w in shape.windows(2) {
        ui.painter().line_segment(
            [
                p + egui::vec2(w[0].0, w[0].1),
                p + egui::vec2(w[1].0, w[1].1),
            ],
            line,
        );
    }
    if icon == 7 {
        ui.painter().circle_stroke(p, 2.2, line);
    } else if icon == 8 {
        for (from, to) in [
            ((0., -7.), (0., 2.)),
            ((-3., -1.), (0., 2.)),
            ((0., 2.), (3., -1.)),
        ] {
            ui.painter().line_segment(
                [p + egui::vec2(from.0, from.1), p + egui::vec2(to.0, to.1)],
                line,
            );
        }
    }
    if r.width() >= 88. {
        let area = egui::Rect::from_min_max(
            r.left_top() + egui::vec2(34., 8.),
            r.right_bottom() - egui::vec2(7., 3.),
        );
        let font = if active {
            theme::title_font(14.)
        } else {
            egui::FontId::proportional(14.)
        };
        theme::single_line(ui, area, name, font, ink);
    }
    if scrollable {
        crate::ui_audit::mark_scrolled(ui, &res, name, "navigation_button");
    } else {
        crate::ui_audit::mark(ui, &res, name, "navigation_button");
    }
    res.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name)
}
/// 사이드바의 아홉 영역. 투자 흐름(수집 → 리서치 → 투자 서한 → 종목·테마 → 기록 → 의사결정) 순서로 고정한다.
pub(crate) struct Hub {
    pub ko: &'static str,
    pub en: &'static str,
    icon: usize,
    pub pages: &'static [(&'static str, &'static str, Page)],
}
pub(crate) const HUBS: [Hub; 9] = [
    Hub {
        ko: "홈",
        en: "Home",
        icon: 0,
        pages: &[("연구 데스크", "Research desk", Page::Dashboard)],
    },
    Hub {
        ko: "수집함",
        en: "Inbox",
        icon: 14,
        pages: &[
            (
                "글로벌 인텔리전스",
                "Global intelligence",
                Page::Intelligence,
            ),
            ("텔레그램 분석", "Telegram analysis", Page::Telegram),
        ],
    },
    Hub {
        ko: "텔레 블로그",
        en: "Telegram & blogs",
        icon: 16,
        pages: &[("텔레 블로그", "Telegram & blogs", Page::Feeds)],
    },
    // The top bar shows the library's own tabs (`research_library::Section`):
    // 매크로 · 산업 · 증권사 리포트 share `Page::Research`.
    Hub {
        ko: "리서치 라이브러리",
        en: "Research library",
        icon: 17,
        pages: &[
            ("리서치 라이브러리", "Research library", Page::Research),
            ("리포트 보관함", "Report archive", Page::Library),
        ],
    },
    Hub {
        ko: "투자 서한",
        en: "Investment letters",
        icon: 19,
        pages: &[
            ("서한 읽기", "Read letters", Page::Letters),
            ("내 메모", "My notes", Page::LetterNotes),
        ],
    },
    Hub {
        ko: "종목",
        en: "Companies",
        icon: 2,
        pages: &[
            ("관심 종목", "Watchlist", Page::Stocks(false)),
            ("보유 종목", "Holdings", Page::Stocks(true)),
        ],
    },
    Hub {
        ko: "테마",
        en: "Themes",
        icon: 18,
        pages: &[("테마", "Themes", Page::Themes)],
    },
    Hub {
        ko: "투자 일기",
        en: "Journal",
        icon: 1,
        pages: &[("투자 일기", "Journal", Page::Documents(Kind::Journal))],
    },
    Hub {
        ko: "의사결정",
        en: "Decisions",
        icon: 3,
        pages: &[
            ("의사결정", "Decisions", Page::Documents(Kind::Decision)),
            (
                "투자 가설",
                "Investment theses",
                Page::Documents(Kind::Thesis),
            ),
            ("일정", "Calendar", Page::Documents(Kind::Event)),
        ],
    },
];
/// 사이드바 영역 번호. 영역에 속하지 않는 화면(검색, 설정 등)은 `None`.
pub(crate) fn group(p: Page) -> Option<usize> {
    match p {
        Page::Dashboard => Some(0),
        Page::Intelligence | Page::ResearchInbox | Page::Telegram => Some(1),
        Page::Feeds => Some(2),
        Page::Research | Page::Library | Page::Documents(Kind::Macro | Kind::Industry) => Some(3),
        Page::Letters | Page::LetterNotes => Some(4),
        Page::Themes => Some(6),
        Page::Documents(Kind::Journal) => Some(7),
        Page::Documents(Kind::Decision | Kind::Thesis | Kind::Event) => Some(8),
        Page::Documents(Kind::Note) | Page::Collections | Page::Search | Page::Settings => None,
        _ => Some(5),
    }
}
/// 영역 안에서 현재 화면에 해당하는 하위 탭.
fn hub_tab(p: Page) -> Page {
    match p {
        Page::ResearchInbox => Page::Intelligence,
        Page::Documents(Kind::Macro | Kind::Industry) => Page::Research,
        other => other,
    }
}
fn visible_pages(a: &Atlas, hub: &Hub) -> Vec<(&'static str, &'static str, Page)> {
    hub.pages
        .iter()
        .copied()
        .filter(|(_, _, page)| !a.prefs.hidden.contains(page))
        .collect()
}
/// 영역을 열 때 그 영역에서 마지막으로 본 탭으로 돌아간다.
fn hub_target(a: &Atlas, index: usize) -> Option<Page> {
    let pages = visible_pages(a, &HUBS[index]);
    let current = a.prefs.page;
    if group(current) == Some(index) {
        return Some(hub_tab(current));
    }
    a.desk
        .previous_pages
        .iter()
        .rev()
        .map(|(page, _, _)| hub_tab(*page))
        .find(|page| pages.iter().any(|(_, _, p)| p == page))
        .or_else(|| pages.first().map(|(_, _, page)| *page))
}
/// 이미 열린 영역이나 탭을 다시 누르면 그 탭의 처음으로 돌아간다. 승인 대기나 연구
/// 도구에서는 일간 리서치로, 열어 둔 증권사 리포트나 보관함 리포트에서는 목록으로.
pub(crate) fn reopen(a: &mut Atlas) {
    match a.prefs.page {
        Page::Intelligence | Page::ResearchInbox => crate::intelligence::leave_tools(a),
        Page::Research => {
            a.broker_view.reading = None;
            crate::md_board::close_post(a, crate::md_board::Slot::Research);
        }
        Page::Library => crate::library::view::return_to_index(a),
        Page::Letters => crate::letters_view::to_shelf(a),
        _ => {}
    }
    a.navigate(hub_tab(a.prefs.page));
}
fn primary_navigation(a: &mut Atlas, ui: &mut egui::Ui) {
    let active = current_group(a);
    for (index, hub) in HUBS.iter().enumerate() {
        let Some(target) = hub_target(a, index) else {
            continue;
        };
        let row = navrow(
            ui,
            a.t(hub.ko, hub.en),
            hub.icon,
            active == Some(index),
            true,
        );
        if hub.pages.iter().any(|(_, _, page)| *page == Page::Feeds) {
            crate::feeds_view::hub_badge(a, ui, row.rect);
        }
        if row.clicked() {
            if group(a.prefs.page) == Some(index) {
                reopen(a);
            } else {
                a.navigate(target);
            }
        }
    }
}
/// The sidebar area lit for the current screen. A company page opened
/// from the theme screen stays under 테마.
fn current_group(a: &Atlas) -> Option<usize> {
    if a.active_stock.is_some() && a.desk.company_origin == Some(Page::Themes) {
        return group(Page::Themes);
    }
    group(a.prefs.page)
}

/// Where a tab of the top bar leads.
#[derive(Clone, Copy)]
enum Tab {
    Page(Page),
    Library(crate::research_library::Section),
}

/// The tabs of an area: its pages, or the research library's own four.
/// Each with its label and whether it is the one open.
fn area_tabs(a: &Atlas, index: usize) -> Vec<(&'static str, bool, Tab)> {
    use crate::research_library::Section;
    let hub = &HUBS[index];
    let en = a.prefs.english;
    if hub.pages.iter().any(|(_, _, page)| *page == Page::Research) {
        let current = Section::current(a);
        return Section::ALL
            .into_iter()
            .filter(|section| {
                let page = if *section == Section::Archive {
                    Page::Library
                } else {
                    Page::Research
                };
                !a.prefs.hidden.contains(&page)
            })
            .map(|section| {
                (
                    section.label(en),
                    current == Some(section),
                    Tab::Library(section),
                )
            })
            .collect();
    }
    let current = hub_tab(a.prefs.page);
    visible_pages(a, hub)
        .into_iter()
        .map(|(ko, english, page)| {
            (
                if en { english } else { ko },
                current == page,
                Tab::Page(page),
            )
        })
        .collect()
}

/// 상단 도구 막대의 영역 내 탭. 영역에 탭이 둘 이상일 때만 표시한다.
pub(crate) fn hub_tabs(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.add_space(8.);
    // A page outside the areas (검색, 설정, …) is named itself.
    let Some(index) = current_group(a) else {
        ui.label(theme::headline(a.prefs.page.label(a.prefs.english), 15.));
        return;
    };
    ui.label(theme::headline(a.t(HUBS[index].ko, HUBS[index].en), 15.));
    let tabs = area_tabs(a, index);
    if tabs.len() < 2 {
        return;
    }
    ui.add_space(2.);
    let (divider, _) = ui.allocate_exact_size(egui::vec2(9., 16.), egui::Sense::hover());
    ui.painter().vline(
        divider.center().x,
        divider.y_range(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 14.);
    for (label, open, tab) in tabs {
        let response = theme::tab(ui, label, open);
        crate::ui_audit::mark(ui, &response, label, "tab");
        if !response.clicked() {
            continue;
        }
        // The tab open, clicked again, goes back to where it starts.
        if open && a.active_stock.is_none() {
            reopen(a);
            continue;
        }
        match tab {
            Tab::Page(page) => a.navigate(page),
            Tab::Library(section) => crate::research_library::open_section(a, section),
        }
    }
    ui.spacing_mut().item_spacing.x = spacing;
}

fn sidebar_utilities(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.separator();
    ui.spacing_mut().item_spacing.y = 3.;
    for (index, title, icon) in [
        (0, a.t("설정", "Settings"), 7),
        (1, a.t("백업 및 복원", "Backup and restore"), 8),
    ] {
        let active = a.prefs.page == Page::Settings && (a.desk.settings_tab == 1) == (index == 1);
        if navrow(ui, title, icon, active, false).clicked() {
            a.desk.settings_tab = index;
            a.navigate(Page::Settings);
        }
    }
}

pub fn sidebar(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.add_space(12.);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(30., 30.), egui::Sense::hover());
        let gold = tone(ui);
        ui.painter()
            .rect_stroke(r, 8., Stroke::new(1.2_f32, gold), egui::StrokeKind::Inside);
        let p = r.center();
        for (x, y, xx, yy) in [(-7., 6., 0., -7.), (0., -7., 7., 6.), (-3.5, 1.5, 3.5, 1.5)] {
            ui.painter().line_segment(
                [p + egui::vec2(x, y), p + egui::vec2(xx, yy)],
                Stroke::new(1.5_f32, gold),
            );
        }
        ui.add_space(2.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.label(theme::headline("Investment Atlas", 16.));
            ui.label(
                RichText::new("STUDIO")
                    .font(theme::title_font(10.))
                    .extra_letter_spacing(2.2)
                    .color(gold),
            );
        });
    });
    ui.add_space(13.);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), (ui.available_height() - 88.).max(40.)),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            let height = ui.available_height();
            egui::ScrollArea::vertical()
                .id_salt("nav-body")
                .max_height((height * 0.80).max(80.))
                .auto_shrink([false, true])
                .show(ui, |ui| primary_navigation(a, ui));
            rule(ui);
            egui::ScrollArea::vertical()
                .id_salt("nav-library")
                .max_height(ui.available_height().max(20.))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(2.);
                    ui.label(theme::overline(ui, a.t("내 라이브러리", "LIBRARY")));
                    egui::CollapsingHeader::new(a.t("즐겨찾는 종목", "Favorite companies"))
                        .default_open(true)
                        .show(ui, |ui| {
                            if a.prefs.pinned.is_empty() {
                                label(ui, a.t("종목 이름 옆 ☆로 고정", "Star a company to pin it"));
                            }
                            for (id, name) in a
                                .prefs
                                .pinned
                                .iter()
                                .filter_map(|id| {
                                    a.stocks
                                        .iter()
                                        .find(|s| s.id == *id && !s.deleted)
                                        .map(|s| (id.clone(), s.name.clone()))
                                })
                                .collect::<Vec<_>>()
                            {
                                let res = ui.add(
                                    egui::Button::new(&name)
                                        .frame(false)
                                        .sense(egui::Sense::click_and_drag()),
                                );
                                res.dnd_set_drag_payload(id.clone());
                                if let Some(src) = res.dnd_release_payload::<String>() {
                                    let v = &mut a.prefs.pinned;
                                    if let (Some(from), Some(to)) = (
                                        v.iter().position(|x| x == src.as_ref()),
                                        v.iter().position(|x| x == &id),
                                    ) {
                                        v.swap(from, to);
                                        a.persist();
                                    }
                                }
                                if res.clicked() {
                                    open_stock(a, &id);
                                }
                            }
                        });
                    if !a.prefs.layout.doc_favorites.is_empty() {
                        ui.collapsing(a.t("즐겨찾는 문서", "Favorite documents"), |ui| {
                            for (id, k, title) in a.prefs.layout.doc_favorites.clone() {
                                if a.desk.deleted_documents.contains(&id) {
                                    continue;
                                }
                                if ui.link(title).clicked() {
                                    open_doc(a, id, k);
                                }
                            }
                        });
                    }
                    ui.collapsing(a.t("최근 본 문서", "Recently opened"), |ui| {
                        for (id, k, t) in a.prefs.layout.recent.clone() {
                            if ui.link(t).clicked() {
                                open_doc(a, id, k);
                            }
                        }
                    });
                    if !a.prefs.layout.reader.recent.is_empty() {
                        ui.collapsing(a.t("최근 본 리포트", "Recent reports"), |ui| {
                            for report in a.prefs.layout.reader.recent.clone() {
                                if ui
                                    .add(egui::Button::new(&report.title).frame(false).truncate())
                                    .on_hover_text(&report.title)
                                    .clicked()
                                {
                                    match report.page {
                                        Page::Telegram => {
                                            crate::telegram::open_report(a, report.id)
                                        }
                                        Page::Intelligence => {
                                            crate::intelligence::open_recent(a, report.id)
                                        }
                                        Page::Library => {
                                            a.navigate(Page::Library);
                                            crate::library::view::open(a, report.id, None)
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        });
                    }
                });
        },
    );
    sidebar_utilities(a, ui);
}
pub fn compact_sidebar(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.;
    let nav_height = (ui.available_height() - 88.).max(35.);
    egui::ScrollArea::vertical()
        .id_salt("compact-nav-body")
        .max_height(nav_height)
        .auto_shrink([false, false])
        .show(ui, |ui| primary_navigation(a, ui));
    sidebar_utilities(a, ui);
}

pub(crate) fn sidebar_expanded(a: &Atlas, ctx: &egui::Context) -> bool {
    let width = ctx.screen_rect().width();
    match a.prefs.layout.sidebar_expanded {
        Some(expanded) => expanded && width >= 800.,
        None => {
            a.prefs.sidebar
                && width
                    >= if a.prefs.page == Page::Dashboard {
                        1440.
                    } else {
                        1200.
                    }
        }
    }
}

fn toggle_sidebar(a: &mut Atlas, ctx: &egui::Context) {
    let expanded = !a
        .prefs
        .layout
        .sidebar_expanded
        .unwrap_or_else(|| sidebar_expanded(a, ctx));
    a.prefs.layout.sidebar_expanded = Some(expanded);
    a.prefs.sidebar = expanded;
    a.persist();
}

pub fn header(a: &mut Atlas, ctx: &egui::Context) {
    let colors = theme::palette(a.prefs.layout.theme);
    egui::TopBottomPanel::top("toolbar")
        .exact_height(48.)
        .frame(
            egui::Frame::new()
                .fill(colors.canvas)
                .inner_margin(egui::Margin::symmetric(15, 0)),
        )
        .show(ctx, |ui| {
            let rail_width = if sidebar_expanded(a, ctx) {
                a.prefs.layout.sidebar_width.clamp(200., 272.)
            } else {
                56.
            };
            let toolbar_width = if a.prefs.page == Page::Dashboard {
                let available = (ctx.screen_rect().width() - rail_width - 48.).max(0.);
                rail_width
                    + 33.
                    + available.min(crate::research_desk::MAX_WIDTH)
                    + (available - crate::research_desk::MAX_WIDTH).max(0.) / 2.
            } else if let Some(edge) = theme::page_edge(ctx) {
                // Ends where the centred page column ends.
                (edge - ui.max_rect().left()).max(rail_width)
            } else {
                theme::WORKSPACE_WIDTH + rail_width
            };
            theme::workspace(ui, toolbar_width, |ui| {
                ui.horizontal_centered(|ui| {
                    let toggle = if sidebar_expanded(a, ctx) {
                        a.t("사이드바 접기", "Collapse sidebar")
                    } else {
                        a.t("사이드바 펼치기", "Expand sidebar")
                    };
                    let sidebar = ui
                        .add_sized([34., 32.], egui::Button::new(""))
                        .on_hover_text(format!("{toggle}  {}", a.prefs.layout.shortcuts[8]));
                    sidebar.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, toggle)
                    });
                    crate::ui_audit::mark(ui, &sidebar, toggle, "button");
                    let icon =
                        egui::Rect::from_center_size(sidebar.rect.center(), egui::vec2(17., 13.));
                    let stroke = Stroke::new(1.4_f32, ui.visuals().text_color());
                    ui.painter()
                        .rect_stroke(icon, 2., stroke, egui::StrokeKind::Inside);
                    let x = icon.left() + 6.;
                    ui.painter().line_segment(
                        [egui::pos2(x, icon.top()), egui::pos2(x, icon.bottom())],
                        stroke,
                    );
                    if sidebar.clicked() {
                        toggle_sidebar(a, ctx);
                    }
                    if !a.desk.previous_pages.is_empty() {
                        let label = a.t("이전 화면", "Previous page");
                        let response = ui.button("‹").on_hover_text(format!("{label} · Alt+←"));
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                        });
                        crate::ui_audit::mark(ui, &response, label, "button");
                        if response.clicked() {
                            go_back(a);
                        }
                    }
                    if ctx.screen_rect().width() >= 760. {
                        hub_tabs(a, ui);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        actions::section_navigation(a, ui);
                        view_menu(a, ui, ctx);
                        new_menu(a, ui);
                        let shortcut = &a.prefs.layout.shortcuts[0];
                        let search = if ctx.screen_rect().width() >= 730. {
                            format!("{}  ·  {shortcut}", a.t("검색", "Search"))
                        } else {
                            a.t("검색", "Search").to_owned()
                        };
                        let response = ui
                            .add(egui::Button::new(search).min_size(egui::vec2(0., 32.)))
                            .on_hover_text(format!(
                                "{}  {shortcut}",
                                a.t("검색 및 명령", "Search and commands")
                            ));
                        crate::ui_audit::mark(ui, &response, a.t("검색", "Search"), "button");
                        if response.clicked() {
                            open_palette(a);
                        }
                        if ctx.screen_rect().width() >= 850. {
                            let jobs = crate::library::view::unfinished_imports(a);
                            if jobs > 0 {
                                ui.spinner().on_hover_text(format!("PDF 가져오기 {jobs}건"));
                            }
                            if a.pending > 0 {
                                ui.spinner()
                                    .on_hover_text(format!("저장 대기 {}건", a.pending));
                            }
                        }
                    });
                });
            });
        });
}

fn new_menu(a: &mut Atlas, ui: &mut egui::Ui) {
    let trigger = theme::primary_button(ui, a.t("＋ 새 기록 ▼", "＋ New ▼"));
    egui::menu::menu_custom_button(ui, trigger, |ui| {
        ui.set_min_width(198.);
        ui.label(theme::headline(a.t("문서", "Documents"), 12.).weak());
        for (kind, ko, en) in [
            (Kind::Journal, "투자 일기", "Investment journal"),
            (Kind::Review, "종목 리뷰", "Company review"),
            (Kind::Thesis, "투자 가설", "Investment thesis"),
            (Kind::Decision, "투자 판단", "Investment decision"),
            (Kind::Event, "일정", "Event"),
        ] {
            if ui.button(a.t(ko, en)).clicked() {
                compose(a, kind);
                ui.close_menu();
            }
        }
        ui.separator();
        ui.label(theme::headline(a.t("수집 및 등록", "Capture and register"), 12.).weak());
        if ui
            .add(
                egui::Button::new(a.t("자료 수집", "Capture research"))
                    .shortcut_text("Ctrl+Shift+N"),
            )
            .clicked()
        {
            a.desk.quick = true;
            ui.close_menu();
        }
        if ui.button(a.t("종목 추가", "Add company")).clicked() {
            crate::stock_form::add(a, a.prefs.page == Page::Stocks(true));
            ui.close_menu();
        }
    });
}

fn view_menu(a: &mut Atlas, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.menu_button(a.t("보기 ▼", "View ▼"), |ui| {
        ui.set_min_width(200.);
        ui.label(theme::headline(a.t("패널", "Panels"), 12.).weak());
        let sidebar = format!(
            "{}   {}",
            a.t("사이드바", "Sidebar"),
            a.prefs.layout.shortcuts[8]
        );
        let inspector = format!(
            "{}   {}",
            a.t("정보 패널", "Inspector"),
            a.prefs.layout.shortcuts[9]
        );
        let mut expanded = sidebar_expanded(a, ctx);
        if crate::theme::check(ui, &mut expanded, sidebar).changed() {
            toggle_sidebar(a, ctx);
        }
        if a.prefs.layout.sidebar_expanded.is_some()
            && ui.button(a.t("창 너비에 맞춤", "Fit window")).clicked()
        {
            a.prefs.sidebar = true;
            a.prefs.layout.sidebar_expanded = None;
            a.persist();
            ui.close_menu();
        }
        if a.prefs.page == Page::Dashboard {
            if ui.button(a.t("검토 패널", "Review panel")).clicked() {
                crate::research_desk::toggle(a, ctx);
                ui.close_menu();
            }
        } else if inspector_key(a).is_some() {
            let mut visible = docked_inspector(a, ctx) || a.desk.compact_inspector;
            if crate::theme::check(ui, &mut visible, inspector).changed() {
                toggle_inspector(a, ctx);
                ui.close_menu();
            }
        }

        ui.separator();
        crate::font_settings::view_menu(a, ui);
        ui.separator();
        ui.label(theme::headline(a.t("작업 화면", "Workspace view"), 12.).weak());
        if ui
            .add_enabled(
                a.editor.is_some(),
                egui::Button::new(a.t("집중 작성", "Focus mode")),
            )
            .on_hover_text("Ctrl+Shift+Enter")
            .clicked()
        {
            a.focus = true;
            ui.close_menu();
        }
        if ui
            .button(format!(
                "{}   {}",
                a.t("전체 화면 전환", "Toggle fullscreen"),
                a.prefs.layout.shortcuts[10]
            ))
            .clicked()
        {
            toggle_fullscreen(ctx);
            ui.close_menu();
        }
        if ui
            .add_enabled(
                !a.desk.closed_tabs.is_empty(),
                egui::Button::new(format!(
                    "{}   Ctrl+Shift+T",
                    a.t("최근 닫은 탭 열기", "Reopen closed tab")
                )),
            )
            .clicked()
        {
            reopen_document_tab(a);
            ui.close_menu();
        }
    });
}

const HOME: [&str; 4] = ["최근 기록", "관심 종목", "투자 판단", "검토 일정"];
/// The rows of a record list, a hairline between each two.
pub fn docrow(a: &mut Atlas, ui: &mut egui::Ui, d: &Summary, first: bool) {
    if !first {
        crate::page_kit::rule(ui);
    }
    ui.push_id(&d.id, |ui| {
        ui.horizontal(|ui| {
            // The row fills its column so the delete button sits at the
            // panel's edge.
            let width = (ui.available_width() - if a.desk.multi { 0. } else { 40. }).max(30.);
            if a.desk.multi {
                // Shows which rows are picked; the row itself is the button.
                let mut on = a.desk.chosen.iter().any(|entry| entry.0 == d.id);
                if ui.add(theme::Check::new(&mut on, "")).changed() {
                    choose(a, d);
                }
            }
            let width = width.min(ui.available_width());
            document_row_body(a, ui, d, width);
            if !a.desk.multi {
                let clicked = if d.deleted {
                    crate::deletion::text_button(ui, a.prefs.english, true).clicked()
                } else {
                    crate::deletion::post_button(ui, a.prefs.english, Some(&d.title)).clicked()
                };
                if clicked {
                    crate::deletion::doc(a, &d.id, &d.title, d.deleted);
                }
            }
        });
    });
}
/// Picks or drops a record while several are being selected.
fn choose(a: &mut Atlas, d: &Summary) {
    if let Some(index) = a.desk.chosen.iter().position(|entry| entry.0 == d.id) {
        a.desk.chosen.remove(index);
    } else {
        let title = if d.title.trim().is_empty() {
            a.t("제목 없는 기록", "Untitled")
        } else {
            &d.title
        };
        a.desk.chosen.push((d.id.clone(), d.kind, title.to_owned()));
    }
}

fn document_row_body(a: &mut Atlas, ui: &mut egui::Ui, d: &Summary, width: f32) {
    let title = if d.title.trim().is_empty() {
        a.t("제목 없는 기록", "Untitled")
    } else {
        &d.title
    };
    let selected = a.selected.as_ref() == Some(&d.id)
        || (a.desk.multi && a.desk.chosen.iter().any(|entry| entry.0 == d.id));
    // The date tile carries the date; the line under the title gives the
    // state, tags and linked companies, and the kind only in a list that
    // holds more than one.
    let mut details = Vec::new();
    if a.prefs.page != Page::Dashboard && !d.tags.is_empty() {
        details.push(d.tags.as_str());
    }
    if !d.stock_names.is_empty() {
        details.push(d.stock_names.as_str());
    }
    let excerpt = crate::document_viewer::preview_line(&d.excerpt);
    let height = if excerpt.is_empty() { 54. } else { 70. };
    let res = ui.add_sized([width, height], egui::Button::new("").frame(false));
    res.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, title));
    crate::ui_audit::mark_scrolled(ui, &res, title, "link");
    let rect = res.rect;
    let visuals = ui.visuals();
    let painter = ui.painter();
    if selected || res.hovered() || res.has_focus() {
        painter.rect_filled(
            rect,
            8.,
            if selected {
                visuals.selection.bg_fill
            } else {
                theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.05)
            },
        );
        if res.has_focus() {
            painter.rect_stroke(rect, 8., visuals.selection.stroke, egui::StrokeKind::Inside);
        }
    }
    let (tile, ink) = theme::kind_colors(d.kind, visuals.dark_mode);
    let leaf =
        egui::Rect::from_min_size(rect.left_top() + egui::vec2(8., 8.), egui::vec2(46., 40.));
    painter.rect_filled(leaf, 8., tile);
    painter.rect_stroke(
        leaf,
        8.,
        Stroke::new(1_f32, theme::tint(tile, ink, 0.18)),
        egui::StrokeKind::Inside,
    );
    match NaiveDate::parse_from_str(d.date.get(..10).unwrap_or_default(), "%Y-%m-%d") {
        Ok(day) => {
            painter.text(
                leaf.center_top() + egui::vec2(0., 5.),
                egui::Align2::CENTER_TOP,
                day.format("%Y.%m").to_string(),
                egui::FontId::proportional(11.),
                ink.gamma_multiply(0.8),
            );
            painter.text(
                leaf.center_bottom() - egui::vec2(0., 4.),
                egui::Align2::CENTER_BOTTOM,
                day.format("%d").to_string(),
                theme::title_font(17.),
                ink,
            );
        }
        Err(_) => {
            let p = leaf.center();
            let document = egui::Rect::from_center_size(p, egui::vec2(12., 15.));
            painter.rect_stroke(
                document,
                2.,
                Stroke::new(1.2_f32, ink),
                egui::StrokeKind::Inside,
            );
            for y in [-2., 2.] {
                painter.line_segment(
                    [p + egui::vec2(-3., y), p + egui::vec2(3., y)],
                    Stroke::new(1_f32, ink),
                );
            }
        }
    }
    let line_area = |top: f32| {
        egui::Rect::from_min_max(
            rect.left_top() + egui::vec2(66., top),
            rect.right_bottom() - egui::vec2(8., 3.),
        )
    };
    theme::single_line(
        ui,
        line_area(8.),
        title,
        theme::title_font(15.),
        visuals.strong_text_color(),
    );
    let area = line_area(30.);
    // A thesis says where it stands and an event whether it is done, as a
    // tracker's status column does.
    let state = if d.done {
        Some((a.t("완료", "Done"), visuals.weak_text_color()))
    } else {
        let state = d.state.trim();
        (!state.is_empty()).then(|| {
            let color = match state {
                "약화됨" | "반증됨" => visuals.warn_fg_color,
                "폐기됨" => visuals.weak_text_color(),
                _ => visuals.strong_text_color(),
            };
            (state, color)
        })
    };
    let mut parts = Vec::new();
    // On a page of one kind its name on every row says nothing.
    let one_kind = a.filter.kind == Some(d.kind) && a.prefs.page != Page::Dashboard;
    if !one_kind || state.is_none() && details.is_empty() {
        parts.push((d.kind.label(a.prefs.english), ink));
    }
    parts.extend(state);
    parts.extend(
        details
            .iter()
            .map(|detail| (*detail, visuals.weak_text_color())),
    );
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat {
        font_id: egui::FontId::proportional(12.),
        color,
        ..Default::default()
    };
    for (index, (text, color)) in parts.into_iter().enumerate() {
        if index > 0 {
            job.append("  ·  ", 0., format(visuals.weak_text_color()));
        }
        job.append(text, 0., format(color));
    }
    job.wrap.max_width = area.width().max(0.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let clipped = painter.with_clip_rect(area.intersect(ui.clip_rect()));
    let galley = clipped.layout_job(job);
    clipped.galley(area.min, galley, ink);
    if !excerpt.is_empty() {
        theme::single_line(
            ui,
            line_area(48.),
            &excerpt,
            egui::FontId::proportional(13.),
            visuals.weak_text_color(),
        );
    }
    if res
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(excerpt)
        .clicked()
    {
        if a.desk.multi {
            choose(a, d);
        } else if !matches!(d.kind, Kind::Decision | Kind::Event) || a.prefs.page == Page::Dashboard
        {
            open_doc(a, d.id.clone(), d.kind);
        } else {
            a.open(d.id.clone());
        }
    }
}
pub fn home(a: &mut Atlas, ui: &mut egui::Ui) {
    crate::research_desk::show(a, ui);
}

pub(crate) fn home_records(a: &mut Atlas, ui: &mut egui::Ui) {
    let sections = a
        .prefs
        .layout
        .home_order
        .iter()
        .copied()
        .filter(|&index| index < 3 && a.prefs.cards[index])
        .collect::<Vec<_>>();
    // Section title with the column choice tucked on the right.
    ui.horizontal(|ui| {
        ui.label(theme::headline(a.t("내 기록", "My records"), 19.));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(4.);
            let two = a.t("두 열", "Two columns");
            let one = a.t("한 열", "One column");
            if ui
                .selectable_value(&mut a.prefs.layout.home_columns, 2, two)
                .changed()
                | ui.selectable_value(&mut a.prefs.layout.home_columns, 1, one)
                    .changed()
            {
                a.persist();
            }
        });
    });
    if a.prefs.layout.home_columns == 2 && ui.available_width() >= 780. && sections.len() >= 2 {
        let cell = (ui.available_width() - 16.) / 2.;
        crate::research_desk::split(
            ui,
            cell,
            cell,
            a,
            |a, ui| home_section(a, ui, sections[0]),
            |a, ui| home_section(a, ui, sections[1]),
        );
        // A third section takes one column, so it stays on the grid.
        for &index in &sections[2..] {
            ui.add_space(8.);
            home_record_width(a, ui, index, cell);
        }
    } else {
        for index in sections {
            let width = ui.available_width().min(1320.);
            home_record_width(a, ui, index, width);
        }
    }
    if let Some(last) = a
        .desk
        .samples
        .first()
        .filter(|_| a.prefs.layout.show_tracking)
        .cloned()
    {
        theme::panel(ui).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                theme::kind_label(ui, Kind::Thesis, a.t("최근 추적 지표", "Latest indicator"));
                let value = last
                    .indicator
                    .value
                    .map_or_else(|| "—".into(), |v| v.to_string());
                if ui
                    .link(format!(
                        "{} · {value} {} · {}",
                        last.indicator.name, last.indicator.unit, last.company
                    ))
                    .clicked()
                {
                    open_doc(a, last.doc, Kind::Note);
                }
                ui.small(last.date.to_string());
            });
        });
    }
}

fn home_record_width(a: &mut Atlas, ui: &mut egui::Ui, index: usize, width: f32) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            home_section(a, ui, index);
        },
    );
}

pub(crate) fn today_journal(a: &mut Atlas, day: NaiveDate) {
    if let Some(id) = a.desk.research.journal_today.clone() {
        open_doc(a, id, Kind::Journal);
        return;
    }
    let day = day.to_string();
    if let Some(journal) = a
        .documents
        .iter()
        .find(|row| row.kind == Kind::Journal && !row.deleted && row.date == day)
    {
        open_doc(a, journal.id.clone(), journal.kind);
    } else {
        compose(a, Kind::Journal);
    }
}

fn home_section(a: &mut Atlas, ui: &mut egui::Ui, index: usize) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let en = [
            "Recent entries",
            "Watchlist",
            "Investment decisions",
            "Review schedule",
        ][index];
        let title = if index == 2 {
            a.t("최근 투자 판단", "Recent decisions")
        } else {
            a.t(HOME[index], en)
        };
        let handle = ui
            .add(egui::Label::new(theme::headline(title, 19.)).sense(egui::Sense::drag()))
            .on_hover_text("드래그하여 모듈 순서 변경");
        handle.dnd_set_drag_payload(index);
        if let Some(origin) = handle.dnd_release_payload::<usize>() {
            let order = &mut a.prefs.layout.home_order;
            if let (Some(from), Some(to)) = (
                order.iter().position(|n| n == origin.as_ref()),
                order.iter().position(|n| *n == index),
            ) {
                let item = order.remove(from);
                order.insert(to, item);
                a.persist();
            }
        }
        ui.separator();
        if index == 2 {
            let decisions = a
                .desk
                .research
                .decision_cases
                .iter()
                .filter_map(|case| {
                    case.final_action.map(|action| {
                        (
                            case.id.clone(),
                            case.title.clone(),
                            case.status,
                            action,
                            case.approved_at
                                .as_deref()
                                .and_then(|date| date.get(..10))
                                .unwrap_or(&case.date)
                                .to_owned(),
                        )
                    })
                })
                .take(3)
                .collect::<Vec<_>>();
            for (id, title, status, action, date) in decisions {
                let response = ui
                    .add(egui::Button::new(&title).frame(false).truncate())
                    .on_hover_text(&title);
                crate::ui_audit::mark_scrolled(ui, &response, &title, "button");
                if response.clicked() {
                    crate::decision_workspace::focus_at(
                        a,
                        id,
                        Some(crate::decision_engine::Stage::Decision),
                    );
                }
                ui.weak(format!("{date} · {} · {}", action.label(), status.label()));
            }
        }
        if index == 1 {
            crate::market_dashboard::watchlist(a, ui);
        } else {
            let rows = if index == 0 {
                &a.documents
            } else {
                &a.desk.decisions
            };
            let rows = rows
                .iter()
                .filter(|d| {
                    index != 0
                        || !matches!(d.kind, Kind::Event)
                            && (d.kind != Kind::Decision || !a.prefs.cards[2])
                })
                .take(if index == 0 { 4 } else { 3 })
                .cloned()
                .collect::<Vec<_>>();
            if rows.is_empty()
                && (index != 2
                    || !a
                        .desk
                        .research
                        .decision_cases
                        .iter()
                        .any(|case| case.final_action.is_some()))
            {
                label(
                    ui,
                    match index {
                        0 => a.t(
                            "첫 기록을 작성하면 여기에 표시됩니다.",
                            "Your first entry will appear here.",
                        ),
                        2 => a.t(
                            "기록한 투자 판단이 없습니다.",
                            "No investment decisions yet.",
                        ),
                        _ => a.t("예정된 검토가 없습니다.", "No reviews scheduled."),
                    },
                );
            }
            for d in &rows {
                docrow(a, ui, d, d.id == rows[0].id);
            }
        }
    });
}

pub fn capture_properties(a: &mut Atlas, ui: &mut egui::Ui, document: &mut Document) {
    let Some(capture) = &mut document.capture else {
        return;
    };
    crate::theme::check(ui, &mut capture.classified, "분류 완료");
    for (label, value) in [
        ("관련 산업", &mut capture.industry),
        ("출처", &mut capture.source),
        ("신뢰도", &mut capture.confidence),
        ("검토 예정일", &mut capture.review_date),
    ] {
        ui.small(label);
        ui.add(
            egui::TextEdit::singleline(value)
                .id_salt(label)
                .frame(false),
        );
    }
    ui.small("관련 투자 가설");
    let lookup = &mut a.desk.thesis_lookup;
    lookup.sync(&a.tx, &document.id, capture.thesis_id.as_deref());
    let label = lookup.display_title();
    egui::ComboBox::from_id_salt(("capture-thesis", &document.id))
        .width(ui.available_width().clamp(120., 260.))
        .selected_text(label)
        .show_ui(ui, |ui| {
            if ui
                .add(
                    crate::theme::field(&mut lookup.query)
                        .desired_width(f32::INFINITY)
                        .hint_text("제목, 태그 또는 본문 검색"),
                )
                .changed()
            {
                lookup.offset = 0;
                lookup.request(&a.tx);
            }
            if ui
                .selectable_label(capture.thesis_id.is_none(), "없음")
                .clicked()
            {
                capture.thesis_id = None;
                ui.close_menu();
            }
            if lookup.loading {
                ui.small("검색 중…");
            } else if let Some(error) = &lookup.error {
                ui.small(error);
            } else if lookup.hits.is_empty() {
                ui.small("검색 결과 없음");
            }
            egui::ScrollArea::vertical()
                .max_height(220.)
                .show(ui, |ui| {
                    for thesis in &lookup.hits {
                        let title = if thesis.title.is_empty() {
                            "제목 없는 가설"
                        } else {
                            &thesis.title
                        };
                        if ui
                            .selectable_label(capture.thesis_id.as_ref() == Some(&thesis.id), title)
                            .clicked()
                        {
                            capture.thesis_id = Some(thesis.id.clone());
                            ui.close_menu();
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !lookup.loading && lookup.offset > 0,
                        egui::Button::new("이전"),
                    )
                    .clicked()
                {
                    lookup.offset = lookup.offset.saturating_sub(60);
                    lookup.request(&a.tx);
                }
                if ui
                    .add_enabled(
                        !lookup.loading && lookup.hits.len() == 60,
                        egui::Button::new("다음"),
                    )
                    .clicked()
                {
                    lookup.offset += 60;
                    lookup.request(&a.tx);
                }
            });
        });
}

/// One property of the inspector: its name in a fixed column, so the values
/// line up below each other.
fn property_line(ui: &mut egui::Ui, label: &str, value: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let height = theme::FIELD_HEIGHT;
        ui.allocate_ui_with_layout(
            egui::vec2(72., height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(72.);
                ui.add(egui::Label::new(egui::RichText::new(label).small().weak()).truncate());
            },
        );
        value(ui);
    });
}

fn property_edit(ui: &mut egui::Ui, id: egui::Id, label: &str, value: &mut String) {
    property_line(ui, label, |ui| {
        ui.add(
            theme::field(value)
                .id(id.with(label))
                .desired_width(f32::INFINITY),
        );
    });
}

fn property_value(ui: &mut egui::Ui, label: &str, value: &str) {
    property_line(ui, label, |ui| {
        ui.add(
            egui::Label::new(if value.trim().is_empty() {
                "—"
            } else {
                value
            })
            .wrap(),
        );
    });
}

fn read_document_properties(a: &mut Atlas, ui: &mut egui::Ui, document: &Document) {
    property_value(ui, "작성일", &document.date);
    property_value(ui, "태그", &document.tags);
    match document.kind {
        Kind::Journal => property_value(ui, "감정 상태", &document.mood),
        Kind::Decision => {
            if let Some(action) = document.decision_process.as_ref().and_then(|p| p.action) {
                property_value(ui, "검토 유형", a.t(action.label(), action.label_en()));
            } else {
                property_value(ui, "당시 판단", &document.status);
            }
        }
        Kind::Review => property_value(ui, "투자 판단", &document.decision_at_review),
        Kind::Thesis => property_value(ui, "가설 상태", &document.status),
        _ => {}
    }
    if matches!(document.kind, Kind::Review | Kind::Journal | Kind::Thesis) {
        property_value(ui, "확신도", &format!("{:.0}%", document.confidence));
    }
    let stocks = a
        .stocks
        .iter()
        .filter(|stock| document.stock_ids.contains(&stock.id))
        .map(|stock| stock.name.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    property_value(ui, "관련 종목", &stocks);
    if let Some(capture) = &document.capture {
        section(ui, "수집 자료 분류");
        ui.label(if capture.classified {
            "분류 완료"
        } else {
            "미분류"
        });
        for (label, value) in [
            ("관련 산업", &capture.industry),
            ("출처", &capture.source),
            ("신뢰도", &capture.confidence),
            ("검토 예정일", &capture.review_date),
        ] {
            property_value(ui, label, value);
        }
        let lookup = &mut a.desk.thesis_lookup;
        lookup.sync(&a.tx, &document.id, capture.thesis_id.as_deref());
        property_value(ui, "관련 투자 가설", lookup.display_title());
    }
}

fn review_change(
    ui: &mut egui::Ui,
    label: &str,
    previous: Option<f64>,
    current: Option<f64>,
    unit: &str,
) {
    if previous.is_none() && current.is_none() {
        return;
    }
    let display =
        |value: Option<f64>| value.map_or_else(|| "—".into(), |value| format!("{value:.2}{unit}"));
    ui.label(format!(
        "{label}  {} → {}",
        display(previous),
        display(current)
    ));
}

fn review_context(ui: &mut egui::Ui, previous: &Document, current: &Document) {
    if !previous.decision_at_review.trim().is_empty() {
        ui.label(&previous.decision_at_review);
    }
    if !previous.thesis_at_review.trim().is_empty() {
        ui.weak(&previous.thesis_at_review);
    }
    section(ui, "이전 평가 → 현재");
    let score = |document: &Document| {
        crate::analytics::score(&document.sections)
            .ok()
            .and_then(|result| result.0)
    };
    review_change(ui, "투자 매력도", score(previous), score(current), "점");
    review_change(
        ui,
        "기대수익률",
        previous.expected_return_pct,
        current.expected_return_pct,
        "%",
    );
    review_change(
        ui,
        "예상 순이익",
        previous.expected_profit,
        current.expected_profit,
        "",
    );
}

pub(crate) fn inspector_key(a: &Atlas) -> Option<&'static str> {
    match a.prefs.page {
        Page::Documents(Kind::Event) => Some("calendar"),
        Page::Documents(kind) if a.editor.is_some() => Some(kind.key()),
        // A company page shows its records in the overview; the panel is
        // kept only for a record opened on it.
        Page::Stocks(_) if a.active_stock.is_some() && a.editor.is_some() => Some("company"),
        Page::Search => Some("search"),
        _ => None,
    }
}

pub(crate) fn inspector_requested(a: &Atlas) -> bool {
    inspector_key(a).is_some_and(|key| {
        a.prefs
            .layout
            .inspector_by_page
            .get(key)
            .copied()
            .unwrap_or(
                a.prefs.right_panel
                    && (a.editor.is_some() || matches!(key, "company" | "calendar")),
            )
    })
}

pub(crate) fn docked_inspector(a: &Atlas, ctx: &egui::Context) -> bool {
    inspector_requested(a) && ctx.screen_rect().width() > 1240. && !crate::ui::decision_workspace(a)
}

fn toggle_inspector(a: &mut Atlas, ctx: &egui::Context) {
    if a.prefs.page == Page::Dashboard {
        crate::research_desk::toggle(a, ctx);
        return;
    }
    if let Some(key) = inspector_key(a) {
        if ctx.screen_rect().width() > 1240. && !crate::ui::decision_workspace(a) {
            a.prefs
                .layout
                .inspector_by_page
                .insert(key.into(), !inspector_requested(a));
            a.persist();
        } else {
            a.desk.compact_inspector = !a.desk.compact_inspector;
        }
    }
}

pub fn context(a: &mut Atlas, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("inspector")
        .show(ui, |ui| {
            ui.add_space(12.);
            if let Some(d) = a.editor.clone() {
                section(ui, a.t("문서 정보", "Document details"));
                theme::kind_label(ui, d.kind, d.kind.label(a.prefs.english));
                ui.label(theme::headline(d.display_title(), 16.));
                rule(ui);
                crate::library::view::sources(a, ui, &d.id);
                crate::knowledge_links::backlinks(
                    a,
                    ui,
                    &crate::knowledge_links::Target::Document(d.id.clone()),
                );
                if a.desk.read || d.kind == Kind::Decision {
                    read_document_properties(a, ui, &d);
                } else {
                    if let Some(editor) = &mut a.editor {
                        let id = ui.make_persistent_id("inspector-properties");
                        property_edit(ui, id, "작성일", &mut editor.date);
                        property_edit(ui, id, "태그", &mut editor.tags);
                        if editor.kind == Kind::Journal {
                            property_edit(ui, id, "감정 상태", &mut editor.mood);
                        } else if editor.kind == Kind::Review {
                            property_edit(ui, id, "투자 판단", &mut editor.decision_at_review);
                        }
                        if matches!(editor.kind, Kind::Review | Kind::Journal | Kind::Thesis) {
                            property_line(ui, "확신도", |ui| {
                                ui.add(
                                    egui::DragValue::new(&mut editor.confidence)
                                        .range(0.0..=100.0)
                                        .suffix("%"),
                                );
                            });
                        }
                        ui.add_space(4.);
                        let heading = if a.prefs.english {
                            "Related companies"
                        } else {
                            "관련 종목"
                        };
                        egui::CollapsingHeader::new(heading)
                            .id_salt(("related-stocks-inspector", &editor.id))
                            .default_open(true)
                            .show(ui, |ui| {
                                let stock_picker = ui.make_persistent_id("stock-picker");
                                crate::stock_suggest::links(
                                    ui,
                                    stock_picker,
                                    &mut editor.stock_ids,
                                    &a.stocks,
                                    a.desk.ime_preedit,
                                    a.prefs.english,
                                );
                            });
                        if *editor != d {
                            a.mark_edited();
                        }
                    }
                    if d.capture.is_some() {
                        if let Some(mut editor) = a.editor.take() {
                            section(ui, "수집 자료 분류");
                            capture_properties(a, ui, &mut editor);
                            let changed = editor.capture != d.capture;
                            a.editor = Some(editor);
                            if changed {
                                a.mark_edited();
                            }
                        }
                    }
                    if d.kind == Kind::Review {
                        if let Some(mut editor) = a.editor.take() {
                            let size = editor.body.len();
                            crate::writing::questions(a, ui, &mut editor);
                            let changed = editor.body.len() != size;
                            a.editor = Some(editor);
                            if changed {
                                a.mark_edited();
                            }
                        }
                    }
                }
                if matches!(d.kind, Kind::Macro | Kind::Industry | Kind::Note) {
                    let industries: std::collections::BTreeSet<_> = a
                        .stocks
                        .iter()
                        .filter(|stock| d.stock_ids.contains(&stock.id))
                        .map(|stock| stock.industry.trim())
                        .filter(|industry| !industry.is_empty())
                        .collect();
                    if !industries.is_empty() {
                        section(ui, "연결 종목의 산업");
                        ui.label(industries.into_iter().collect::<Vec<_>>().join(" · "));
                    }
                }
                let related = a.desk.related.clone();
                for linked in related.iter().filter(|item| item.indicator.is_none()) {
                    section(
                        ui,
                        match linked.kind {
                            Kind::Review => "이전 리뷰",
                            Kind::Thesis => "관련 투자 가설",
                            Kind::Event => "주요 이벤트",
                            _ => "참고 자료",
                        },
                    );
                    if ui.link(linked.display_title()).clicked() {
                        open_doc(a, linked.id.clone(), linked.kind);
                    }
                    label(ui, &linked.date);
                    if d.kind == Kind::Review && linked.kind == Kind::Review {
                        review_context(ui, linked, &d);
                    } else {
                        let excerpt = crate::document_viewer::preview_line(&linked.body);
                        label(ui, &excerpt.chars().take(110).collect::<String>());
                    }
                }
                if related.iter().any(|item| item.indicator.is_some()) {
                    section(ui, "추적 지표");
                    for linked in &related {
                        if let Some(indicator) = &linked.indicator {
                            if ui.link(&indicator.name).clicked() {
                                open_doc(a, linked.id.clone(), linked.kind);
                            }
                            let value = indicator.value.map_or_else(
                                || "—".into(),
                                |value| format!("{value:.2} {}", indicator.unit),
                            );
                            label(ui, &format!("{}  ·  {value}", linked.date));
                        }
                    }
                }
                let today = Local::now().date_naive();
                let next_review = d
                    .sections
                    .iter()
                    .filter_map(|section| section.next_review.parse::<NaiveDate>().ok())
                    .filter(|date| *date >= today)
                    .min();
                if let Some(date) = next_review {
                    section(ui, "다음 검토일");
                    ui.label(date.to_string());
                }
                if !d.next.is_empty() {
                    section(ui, "다음 확인 사항");
                    ui.label(&d.next);
                }
                return;
            }
            match a.prefs.page {
                Page::Search => {
                    section(ui, a.t("검색 결과 미리보기", "Search preview"));
                    if let Some(doc) = a.documents.first().cloned() {
                        ui.strong(&doc.title);
                        ui.weak(format!(
                            "{} · {}",
                            doc.kind.label(a.prefs.english),
                            doc.date
                        ));
                        ui.label(&doc.excerpt);
                        if ui.button(a.t("기록 열기", "Open record")).clicked() {
                            open_doc(a, doc.id, doc.kind);
                        }
                    } else {
                        ui.weak(a.t("검색어를 입력하세요.", "Enter a search term."));
                    }
                    return;
                }
                Page::Documents(Kind::Event) => {}
                _ => return,
            }
            section(ui, a.t("캘린더", "Calendar"));
            let today = Local::now().date_naive();
            let index = today.year() * 12 + today.month0() as i32 + a.desk.month;
            let first =
                NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1)
                    .unwrap_or(today);
            ui.horizontal(|ui| {
                if ui.small_button("‹").clicked() {
                    a.desk.month -= 1;
                }
                ui.label(first.format("%Y. %m").to_string());
                if ui.small_button("›").clicked() {
                    a.desk.month += 1;
                }
            });
            ui.spacing_mut().button_padding.x = 3.;
            egui::Grid::new("month-grid")
                .spacing([6., 6.])
                .show(ui, |ui| {
                    for s in ["월", "화", "수", "목", "금", "토", "일"] {
                        label(ui, s);
                    }
                    ui.end_row();
                    let start = first.weekday().num_days_from_monday();
                    for i in 0..42 {
                        let day = i - start as i32 + 1;
                        if day > 0 {
                            if let Some(d) = first.with_day(day as u32) {
                                let key = d.to_string();
                                let mut response =
                                    ui.selectable_label(d == today, format!("{day:02}"));
                                // A dot under a day with an event, as calendar
                                // apps mark busy days.
                                if a.desk.event_days.contains(&key) {
                                    let rect = response.rect;
                                    ui.painter().circle_filled(
                                        egui::pos2(rect.center().x, rect.bottom() + 1.),
                                        2.,
                                        ui.visuals().hyperlink_color,
                                    );
                                    response = response.on_hover_text(a.t(
                                        "일정이 있는 날 · 눌러서 보기",
                                        "Has events · click to show them",
                                    ));
                                }
                                if response.clicked() {
                                    a.navigate(Page::Documents(Kind::Event));
                                    a.filter.query = key;
                                    a.refresh();
                                }
                            } else {
                                ui.label("");
                            }
                        } else {
                            ui.label("");
                        }
                        if i % 7 == 6 {
                            ui.end_row();
                        }
                    }
                });
            rule(ui);
            section(ui, a.t("예정된 일정", "Upcoming"));
            if a.desk.upcoming.is_empty() {
                label(ui, a.t("예정된 일정이 없습니다.", "No upcoming events."));
            }
            for d in a.desk.upcoming.clone() {
                label(ui, &d.date);
                if ui.link(&d.title).clicked() {
                    open_doc(a, d.id, d.kind);
                }
            }
            if !a.desk.risks.is_empty() {
                section(ui, "재검토할 가설");
                for d in a.desk.risks.clone() {
                    if ui.link(&d.title).clicked() {
                        open_doc(a, d.id, d.kind);
                    }
                }
            }
        });
}

#[path = "workspace_actions.rs"]
pub(crate) mod actions;
pub use actions::{is_main, overlays, Feed};

#[cfg(test)]
pub(crate) mod tests {
    use eframe::egui;

    #[test]
    fn a_company_page_has_no_side_panel_even_when_it_was_turned_on() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = crate::app::Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        a.prefs.right_panel = true;
        a.prefs
            .layout
            .inspector_by_page
            .insert("company".into(), true);
        a.prefs.page = crate::app::Page::Stocks(false);
        a.active_stock = Some("검토용-종목".into());
        a.editor = None;
        assert_eq!(super::inspector_key(&a), None);
        assert!(!super::inspector_requested(&a));
        // The calendar keeps its panel.
        a.prefs.page = crate::app::Page::Documents(crate::domain::Kind::Event);
        assert_eq!(super::inspector_key(&a), Some("calendar"));
        assert!(super::inspector_requested(&a));
        eframe::App::on_exit(&mut a, None);
    }

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>) -> egui::Rect {
        let mut button = egui::Rect::NOTHING;
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800., 600.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                button = ui
                    .menu_button("menu", |ui| {
                        ui.label("item");
                    })
                    .response
                    .rect;
            });
        });
        button
    }

    fn click(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Draws `draw` once with `events` and gives each text drawn with where.
    pub(crate) fn texts(
        ctx: &egui::Context,
        a: &mut crate::app::Atlas,
        events: Vec<egui::Event>,
        draw: fn(&mut crate::app::Atlas, &mut egui::Ui),
    ) -> Vec<(String, egui::Rect)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(text) => out.push((
                    text.galley.text().to_owned(),
                    egui::Rect::from_min_size(text.pos, text.galley.size()),
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440., 900.),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(a, ui));
        });
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    /// Clicks the first text reading `label` the way a pointer does.
    pub(crate) fn press(
        ctx: &egui::Context,
        a: &mut crate::app::Atlas,
        label: &str,
        draw: fn(&mut crate::app::Atlas, &mut egui::Ui),
    ) {
        let shown = texts(ctx, a, Vec::new(), draw);
        let Some((_, rect)) = shown.iter().find(|(text, _)| text == label) else {
            panic!("no {label} in {shown:?}");
        };
        let pos = rect.center();
        texts(ctx, a, vec![egui::Event::PointerMoved(pos)], draw);
        texts(ctx, a, vec![click(pos, true)], draw);
        texts(ctx, a, vec![click(pos, false)], draw);
    }

    fn bar(a: &mut crate::app::Atlas, ui: &mut egui::Ui) {
        ui.horizontal(|ui| super::hub_tabs(a, ui));
    }

    fn sidebar(a: &mut crate::app::Atlas, ui: &mut egui::Ui) {
        super::primary_navigation(a, ui);
    }

    #[test]
    fn the_research_library_switches_its_four_parts_from_the_top_bar() {
        use crate::{app::Page, research_library::Section};
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = crate::app::Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        a.navigate(Page::Research);
        a.prefs.layout.research_reports = false;
        a.prefs.layout.research_industry = false;
        let shown: Vec<String> = texts(&ctx, &mut a, Vec::new(), bar)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        for label in [
            "리서치 라이브러리",
            "매크로",
            "산업 테마",
            "증권사 리포트",
            "리포트 보관함",
        ] {
            assert!(shown.iter().any(|t| t == label), "{label} {shown:?}");
        }
        press(&ctx, &mut a, "증권사 리포트", bar);
        assert_eq!(a.prefs.page, Page::Research);
        assert_eq!(Section::current(&a), Some(Section::Reports));
        // The tab open, clicked again, closes the report read on it.
        let report = crate::broker_reports::sample("900010", "가온소재", chrono::Utc::now())
            .split_off(1)
            .remove(0)
            .items
            .remove(0);
        a.broker_view.reading = Some(report);
        press(&ctx, &mut a, "증권사 리포트", bar);
        assert!(a.broker_view.reading.is_none());
        assert_eq!(Section::current(&a), Some(Section::Reports));
        press(&ctx, &mut a, "리포트 보관함", bar);
        assert_eq!(a.prefs.page, Page::Library);
        assert_eq!(Section::current(&a), Some(Section::Archive));
        // The archive keeps the library's tabs in the top bar.
        press(&ctx, &mut a, "산업 테마", bar);
        assert_eq!(a.prefs.page, Page::Research);
        assert_eq!(Section::current(&a), Some(Section::Industry));
        // The sidebar brings back the tab seen last.
        a.navigate(Page::Telegram);
        press(&ctx, &mut a, "리서치 라이브러리", sidebar);
        assert_eq!(Section::current(&a), Some(Section::Industry));
        press(&ctx, &mut a, "리포트 보관함", bar);
        a.navigate(Page::Telegram);
        press(&ctx, &mut a, "리서치 라이브러리", sidebar);
        assert_eq!(a.prefs.page, Page::Library);
        // A screen hidden in the settings drops its tabs.
        a.prefs.hidden.push(Page::Library);
        a.navigate(Page::Research);
        let shown: Vec<String> = texts(&ctx, &mut a, Vec::new(), bar)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(!shown.iter().any(|t| t == "리포트 보관함"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "증권사 리포트"), "{shown:?}");
        eframe::App::on_exit(&mut a, None);
    }

    #[test]
    fn ctrl_s_reaches_the_page_when_no_record_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let db = crate::database::Database::open(dir.path()).unwrap();
        let mut a = crate::app::Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        let left = |a: &mut crate::app::Atlas| {
            let mut left = false;
            let key = egui::Event::Key {
                key: egui::Key::S,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            };
            let raw = egui::RawInput {
                events: vec![key],
                modifiers: egui::Modifiers::CTRL,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                super::keyboard(a, ctx);
                left = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
            });
            left
        };
        assert!(left(&mut a));
        a.editor = Some(crate::domain::Document::new(crate::domain::Kind::Note));
        assert!(!left(&mut a));
        a.editor = None;
        eframe::App::on_exit(&mut a, None);
    }

    #[test]
    fn open_menu_keeps_escape_for_itself() {
        let ctx = egui::Context::default();
        let pos = frame(&ctx, Vec::new()).center();
        frame(&ctx, Vec::new());
        assert!(!super::overlay_open(&ctx));
        frame(&ctx, vec![egui::Event::PointerMoved(pos)]);
        frame(&ctx, vec![click(pos, true)]);
        frame(&ctx, vec![click(pos, false)]);
        frame(&ctx, Vec::new());
        assert!(
            super::overlay_open(&ctx),
            "an open menu counts as an overlay"
        );
        frame(
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        frame(&ctx, Vec::new());
        frame(&ctx, Vec::new());
        assert!(!super::overlay_open(&ctx), "Esc closes the menu");
    }
}

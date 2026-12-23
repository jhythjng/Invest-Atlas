//! Reading chrome and preferences shared by the report stores.
use crate::{app::Atlas, report_fullscreen, theme, writing::reading_size};
use eframe::egui;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub(crate) outline: Option<bool>,
    pub(crate) wide: bool,
    pub(crate) width: Width,
    pub(crate) reader_theme: ReaderTheme,
    pub(crate) font: Option<f32>,
    pub(crate) line_height: Option<f32>,
    pub(crate) paragraph_gap: Option<f32>,
    pub(crate) outline_width: Option<f32>,
    pub(crate) visuals: Visualization,
    pub(crate) list_title_width: Option<f32>,
    pub(crate) last_telegram: Option<String>,
    pub(crate) last_daily: Option<String>,
    pub(crate) daily_filter: crate::intelligence::store::Filter,
    pub(crate) daily_order: crate::telegram::store::Order,
    pub(crate) favorites: Vec<String>,
    pub(crate) recent: Vec<Recent>,
    pub(crate) open_reports: Vec<Recent>,
    tab_appearance: std::collections::BTreeMap<String, TabAppearance>,
    positions: Vec<(String, u32)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct TabAppearance {
    font: Option<f32>,
    width: Width,
    wide: bool,
    outline: Option<bool>,
    outline_width: Option<f32>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Recent {
    pub page: crate::app::Page,
    pub id: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Width {
    Focus,
    #[default]
    Wide,
    Maximum,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReaderTheme {
    #[default]
    Studio,
    Light,
    Dark,
    Sepia,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Visualization {
    pub chart_scale: u16,
    pub chart_maximum: u16,
    pub table_maximum: u16,
    pub table_size: TableSize,
}

impl Default for Visualization {
    fn default() -> Self {
        let policy: serde_json::Value =
            serde_json::from_str(include_str!("../assets/rich-report/visual-policy.json"))
                .expect("valid bundled visualization policy");
        Self {
            chart_scale: 100,
            chart_maximum: policy["maximum"]["chart"].as_u64().expect("chart width") as u16,
            table_maximum: policy["maximum"]["table"].as_u64().expect("table width") as u16,
            table_size: TableSize::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TableSize {
    Compact,
    #[default]
    Normal,
    Spacious,
}

impl TableSize {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Normal => "normal",
            Self::Spacious => "spacious",
        }
    }
}

impl Visualization {
    fn normalized(mut self) -> Self {
        if ![75, 100, 125, 150].contains(&self.chart_scale) {
            self.chart_scale = 100;
        }
        self.chart_maximum = self.chart_maximum.clamp(560, 1920);
        self.table_maximum = self.table_maximum.clamp(600, 1800);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Options {
    pub size: f32,
    /// The longest a line of text runs at 넓게 보기: the 문서 너비 every
    /// other post screen uses (`page_kit::Reading::width`).
    pub measure: f32,
    pub outline: Option<bool>,
    pub width: Width,
    pub reader_theme: ReaderTheme,
    pub line_height: f32,
    pub paragraph_gap: f32,
    pub outline_width: f32,
    pub visuals: Visualization,
    /// 한국 시장 색상: rising red, for candles in a web chart.
    pub local_colors: bool,
    pub fullscreen: bool,
    pub premium: bool,
    pub settings_open: bool,
}

impl Options {
    pub(crate) fn from_atlas(a: &Atlas) -> Self {
        let reader = &a.prefs.layout.reader;
        Self {
            // Every reader follows the one 본문 글자 크기 (설정 → 글꼴과 크기).
            size: crate::writing::reading_size::normalize(a.prefs.layout.size),
            measure: crate::reading_tools::Look::of(&a.prefs.layout).width,
            outline: reader.outline,
            width: if reader.wide && reader.width == Width::Wide {
                Width::Maximum
            } else {
                reader.width
            },
            reader_theme: reader.reader_theme,
            // One 줄 간격 for every reader (읽기 설정).
            line_height: crate::reading_tools::premium_line(&a.prefs.layout),
            paragraph_gap: reader.paragraph_gap.unwrap_or(14.).clamp(8., 24.),
            outline_width: reader.outline_width.unwrap_or(260.).clamp(180., 420.),
            fullscreen: report_fullscreen::active(a),
            visuals: reader.visuals.normalized(),
            local_colors: a.prefs.layout.local_colors,
            premium: focused(a),
            settings_open: a.desk.reading_settings,
        }
    }
}

impl Preferences {
    pub(crate) fn set_outline(&mut self, visible: bool) -> bool {
        let changed = self.outline != Some(visible);
        self.outline = Some(visible);
        changed
    }

    pub(crate) fn visit(&mut self, page: crate::app::Page, id: &str, title: &str) {
        let key = |page: crate::app::Page, id: &str| format!("{page:?}/{id}");
        if let Some(old) = self
            .recent
            .first()
            .filter(|old| old.page != page || old.id != id)
        {
            if self
                .open_reports
                .iter()
                .any(|tab| tab.page == old.page && tab.id == old.id)
            {
                self.tab_appearance.insert(
                    key(old.page, &old.id),
                    TabAppearance {
                        font: self.font,
                        width: self.width,
                        wide: self.wide,
                        outline: self.outline,
                        outline_width: self.outline_width,
                    },
                );
            }
            if let Some(saved) = self.tab_appearance.get(&key(page, id)) {
                self.font = saved.font;
                self.width = saved.width;
                self.wide = saved.wide;
                self.outline = saved.outline;
                self.outline_width = saved.outline_width;
            }
        }
        self.tab_appearance.retain(|k, _| {
            self.open_reports
                .iter()
                .any(|tab| key(tab.page, &tab.id) == *k)
        });
        self.recent.retain(|doc| doc.page != page || doc.id != id);
        self.recent.insert(
            0,
            Recent {
                page,
                id: id.to_owned(),
                title: title.to_owned(),
            },
        );
        self.recent.truncate(16);
        if let Some(tab) = self
            .open_reports
            .iter_mut()
            .find(|tab| tab.page == page && tab.id == id)
        {
            tab.title = title.into();
        } else {
            self.open_reports.push(self.recent[0].clone());
            if self.open_reports.len() > 24 {
                self.open_reports.remove(0);
            }
        }
    }

    pub(crate) fn position(&self, key: &str) -> u32 {
        self.positions
            .iter()
            .find_map(|(id, y)| (id == key).then_some(*y))
            .unwrap_or_default()
    }

    pub(crate) fn remember(&mut self, key: &str, y: u32) -> bool {
        if self.position(key) == y {
            return false;
        }
        self.positions.retain(|(id, _)| id != key);
        self.positions.push((key.to_owned(), y));
        if self.positions.len() > 120 {
            self.positions.remove(0);
        }
        true
    }
}

pub(crate) fn favorite(a: &mut Atlas, ui: &mut egui::Ui, key: &str) -> bool {
    let pref = &mut a.prefs.layout.reader.favorites;
    let pinned = pref.iter().any(|id| id == key);
    let action = if pinned {
        "즐겨찾기 해제"
    } else {
        "즐겨찾기 추가"
    };
    let response = quiet(ui, if pinned { "★" } else { "☆" }).on_hover_text(action);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, pinned, action));
    if response.clicked() {
        if pinned {
            pref.retain(|id| id != key);
        } else {
            pref.push(key.to_owned());
        }
        a.persist();
        true
    } else {
        false
    }
}

/// Where the built-in web view is missing, a line under the reader's bar
/// to open the report with its charts in the browser, inside the card's
/// padding. Returns true when the button was pressed.
pub(crate) fn browser_view(ui: &mut egui::Ui) -> bool {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            top: 8,
            bottom: 0,
        })
        .show(ui, |ui| {
            notice(
                ui,
                "차트와 계산기는 브라우저에서 그대로 보입니다.",
                "차트 포함 브라우저 보기",
            )
        })
        .inner
}

/// One quiet band above a post's text that points to a better way to read
/// it, the same wherever it appears: a line of text and its button at the
/// right. Returns true when the button was pressed.
pub(crate) fn notice(ui: &mut egui::Ui, text: &str, button: &str) -> bool {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(egui::Stroke::new(1_f32, visuals.window_stroke.color))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("◆")
                        .size(9.)
                        .color(visuals.hyperlink_color),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .size(13.)
                            .color(visuals.weak_text_color()),
                    )
                    .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    tool(ui, button).clicked()
                })
                .inner
            })
            .inner
        })
        .inner
}

/// A post's text as an inline (native) view draws it: when the text holds
/// charts, diagrams or formulas, their sources become a short hint instead
/// of raw JSON, and the second value is true so the screen can offer the
/// reader that draws them. Worked out once per text.
pub(crate) fn inline_body(ctx: &egui::Context, body: &str) -> (std::sync::Arc<str>, bool) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    body.hash(&mut hasher);
    let id = egui::Id::new(("inline-body", hasher.finish()));
    if let Some(found) = ctx.data(|d| d.get_temp::<(std::sync::Arc<str>, bool)>(id)) {
        return found;
    }
    let found = if crate::library::rich_report::contains_extensions(body) {
        (std::sync::Arc::from(presentation(body, true)), true)
    } else {
        (std::sync::Arc::from(body), false)
    };
    ctx.data_mut(|d| d.insert_temp(id, found.clone()));
    found
}

/// A line above an inline post body with charts: they are drawn in the
/// reader. Returns true when its button was pressed.
pub(crate) fn chart_notice(ui: &mut egui::Ui, en: bool) -> bool {
    let pressed = if en {
        notice(
            ui,
            "This post has charts, diagrams or formulas.",
            "Read with charts",
        )
    } else {
        notice(
            ui,
            "이 글에는 차트·도표·수식이 있습니다.",
            "차트와 함께 읽기",
        )
    };
    ui.add_space(18.);
    pressed
}

/// A button of the reader's bar, framed as buttons are on every other
/// post screen.
fn tool(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let response = ui.button(label);
    crate::ui_audit::mark(ui, &response, label, "button");
    response
}

pub(crate) fn quiet(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let response = ui.add(egui::Button::new(label).frame(false));
    crate::ui_audit::mark(ui, &response, label, "button");
    response
}

pub(crate) fn focused(a: &Atlas) -> bool {
    use crate::app::Page;
    a.desk.reader.is_some()
        || a.md_reader.is_some()
        || match a.prefs.page {
            Page::Telegram => crate::telegram::reading(a),
            Page::Intelligence | Page::ResearchInbox => crate::intelligence::premium_reading(a),
            Page::Library => crate::library::view::premium_reading(a),
            _ => false,
        }
}

pub(crate) fn theme_visuals(choice: ReaderTheme, current: &egui::Visuals) -> egui::Visuals {
    match choice {
        ReaderTheme::Studio => current.clone(),
        ReaderTheme::Dark => {
            let mut v = egui::Visuals::dark();
            v.panel_fill = egui::Color32::from_rgb(18, 19, 22);
            v.window_fill = v.panel_fill;
            v.faint_bg_color = egui::Color32::from_rgb(30, 32, 37);
            v.hyperlink_color = egui::Color32::from_rgb(212, 181, 124);
            v.selection.bg_fill = egui::Color32::from_rgb(55, 50, 42);
            v
        }
        ReaderTheme::Light => {
            let mut v = egui::Visuals::light();
            v.panel_fill = egui::Color32::from_rgb(252, 251, 248);
            v.window_fill = v.panel_fill;
            v.faint_bg_color = egui::Color32::from_rgb(241, 238, 231);
            v.hyperlink_color = egui::Color32::from_rgb(122, 90, 32);
            v.selection.bg_fill = egui::Color32::from_rgb(239, 228, 207);
            v
        }
        ReaderTheme::Sepia => {
            let mut v = egui::Visuals::light();
            v.panel_fill = egui::Color32::from_rgb(249, 241, 223);
            v.window_fill = v.panel_fill;
            v.faint_bg_color = egui::Color32::from_rgb(238, 226, 200);
            v.override_text_color = Some(egui::Color32::from_rgb(56, 43, 30));
            v
        }
    }
}

pub(crate) fn adjust(a: &mut Atlas, step: f32) {
    if adjust_size(&mut a.prefs.layout.size, step) {
        a.persist();
    }
}

/// Readers used to keep a size of their own (`reader.font`); they now share
/// 본문 글자 크기. A size chosen there carries over while the shared one is
/// still the default, then the old value is cleared.
pub(crate) fn migrate_reader_size(layout: &mut crate::workspace::Layout) {
    use crate::writing::reading_size;
    if let Some(font) = layout.reader.font.take() {
        if layout.size == reading_size::DEFAULT {
            layout.size = reading_size::normalize(font);
        }
    }
    // The readers' own 줄 간격 likewise joins the one every post screen
    // uses; theirs ran 0.2 tighter for the same look.
    if let Some(line) = layout.reader.line_height.take() {
        if (layout.line_spacing - 1.8).abs() < 0.01 && line.is_finite() {
            layout.line_spacing = ((line + 0.2) * 20.).round() / 20.;
            layout.line_spacing = layout.line_spacing.clamp(1.3, 2.2);
        }
    }
    // 문서 너비 steps grew for 4K screens; an old step moves to the new one
    // of the same name, a width set by hand stays.
    if !layout.reading_width_4k {
        let width = layout.document_width;
        for (old, new) in [(680., 880.), (820., 1120.), (1000., 1400.)] {
            if (width - old).abs() < 0.5 {
                layout.document_width = new;
            }
        }
        layout.reading_width_4k = true;
    }
}

/// One step up or down of the reading text size every post and document
/// shares (설정 → 글꼴과 크기 → 본문 글자 크기). Returns true when it changed.
pub(crate) fn adjust_size(size: &mut f32, step: f32) -> bool {
    use crate::writing::reading_size::normalize;
    if step == 0. || !step.is_finite() {
        return false;
    }
    let next = normalize(normalize(*size).round() + step.signum());
    let changed = *size != next;
    *size = next;
    changed
}

pub(crate) fn request_close(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("premium-reader-close"), true));
    ctx.request_repaint();
}

fn overlay_pass_id(ctx: &egui::Context) -> egui::Id {
    egui::Id::new(("report-overlay-pass", ctx.viewport_id()))
}

pub(crate) fn mark_overlay(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    let id = overlay_pass_id(ctx);
    ctx.data_mut(|data| data.insert_temp(id, pass));
}

fn recorded_overlay(ctx: &egui::Context) -> Option<u64> {
    let id = overlay_pass_id(ctx);
    ctx.data(|data| data.get_temp(id))
}

pub(crate) fn overlay_visible(ctx: &egui::Context) -> bool {
    recorded_overlay(ctx) == Some(ctx.cumulative_pass_nr())
        || ctx.memory(|memory| memory.any_popup_open() || memory.top_modal_layer().is_some())
}

pub(crate) fn overlay_has_keyboard(ctx: &egui::Context) -> bool {
    overlay_visible(ctx)
        || reader_actions_open(ctx)
        || recorded_overlay(ctx)
            .is_some_and(|pass| Some(pass) == ctx.cumulative_pass_nr().checked_sub(1))
}

#[derive(Clone, Copy)]
struct OpenActions {
    id: egui::Id,
    pass: u64,
}

fn reader_actions_key(ctx: &egui::Context) -> egui::Id {
    egui::Id::new(("reader-inline-actions", ctx.viewport_id()))
}

fn open_reader_actions(ctx: &egui::Context) -> Option<OpenActions> {
    let key = reader_actions_key(ctx);
    let state = ctx.data(|data| data.get_temp::<OpenActions>(key))?;
    (ctx.cumulative_pass_nr().saturating_sub(state.pass) <= 1).then_some(state)
}

pub(crate) fn reader_actions_open(ctx: &egui::Context) -> bool {
    open_reader_actions(ctx).is_some()
}

pub(crate) fn close_reader_actions(ctx: &egui::Context) {
    let key = reader_actions_key(ctx);
    ctx.data_mut(|data| data.remove::<OpenActions>(key));
    ctx.request_repaint();
}

pub(crate) fn close_reader_menu(ui: &mut egui::Ui) {
    if reader_actions_open(ui.ctx()) {
        close_reader_actions(ui.ctx());
    }
    ui.close_menu();
}

fn keep_actions_open(ctx: &egui::Context, id: egui::Id) {
    let key = reader_actions_key(ctx);
    let state = OpenActions {
        id,
        pass: ctx.cumulative_pass_nr(),
    };
    ctx.data_mut(|data| data.insert_temp(key, state));
}

pub(crate) fn reader_actions_button(
    ui: &mut egui::Ui,
    label: &str,
) -> egui::InnerResponse<Option<egui::Id>> {
    let id = ui.make_persistent_id(("reader-actions-button", label));
    let open = open_reader_actions(ui.ctx()).is_some_and(|state| state.id == id);
    let button = ui.add(
        egui::Button::new(label)
            .selected(open)
            .corner_radius(crate::theme::RADIUS_CONTROL),
    );
    crate::ui_audit::mark(ui, &button, label, "button");
    let inner = if button.clicked() {
        if open {
            close_reader_actions(ui.ctx());
        } else {
            keep_actions_open(ui.ctx(), id);
        }
        (!open).then_some(id)
    } else {
        open.then_some(id)
    };
    egui::InnerResponse::new(inner, button)
}

pub(crate) fn reader_actions_panel(
    ui: &mut egui::Ui,
    id: egui::Id,
    contents: impl FnOnce(&mut egui::Ui),
) -> Option<egui::Rect> {
    reader_sheet(ui, id, "리포트 도구 패널", |ui| {
        ui.horizontal_wrapped(contents);
    })
}

/// A band under a reader's bar for its open 더보기: it pushes the text
/// down instead of covering it, so a web body stays in view. Esc closes it.
pub(crate) fn reader_sheet(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    contents: impl FnOnce(&mut egui::Ui),
) -> Option<egui::Rect> {
    if !overlay_visible(ui.ctx())
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        close_reader_actions(ui.ctx());
        return None;
    }
    keep_actions_open(ui.ctx(), id);
    let height = (ui.available_height() * 0.35).clamp(64., 220.);
    let spacing = ui.spacing().item_spacing;
    let panel = egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = spacing.max(egui::vec2(8., 6.));
            egui::ScrollArea::vertical()
                .id_salt(id)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, contents);
        });
    crate::ui_audit::mark(ui, &panel.response, label, "group");
    Some(panel.response.rect)
}

pub(crate) fn reader_menu<R>(
    ui: &mut egui::Ui,
    label: &str,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let menu = ui.menu_button(label, |ui| {
        // egui 0.31 menus use a separate state from Memory::any_popup_open.
        mark_overlay(ui.ctx());
        let height = (ui.ctx().screen_rect().height() - 120.).clamp(120., 520.);
        egui::ScrollArea::vertical()
            .id_salt("report-menu-scroll")
            .max_height(height)
            .auto_shrink([true, true])
            .show(ui, contents)
            .inner
    });
    crate::ui_audit::mark(ui, &menu.response, label, "button");
    menu
}

pub(crate) fn reader_keys(a: &mut Atlas, ctx: &egui::Context) {
    if a.removal.is_some()
        || a.error.is_some()
        || a.palette
        || a.desk.reading_settings
        || overlay_has_keyboard(ctx)
    {
        return;
    }
    for (key, step) in [
        (egui::Key::Minus, -2.),
        (egui::Key::Equals, 2.),
        (egui::Key::Plus, 2.),
    ] {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, key)) {
            adjust(a, step);
        }
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
        request_find(ctx);
    }
    // 전체 화면 (F11 unless changed in 설정 → 단축키) goes to the reader's own.
    if let Some((modifiers, key)) = a
        .prefs
        .layout
        .shortcuts
        .get(10)
        .and_then(|chord| crate::workspace::parse_key(chord))
    {
        if ctx.input_mut(|i| i.consume_key(modifiers, key)) {
            crate::reading_tools::request_fullscreen(ctx);
        }
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        request_close(ctx);
    }
}

#[derive(Default)]
pub(crate) struct PostActions<'a> {
    pub edit: Option<bool>,
    pub delete: Option<bool>,
    pub review: Option<crate::decision_workspace::Origin<'a>>,
    /// The reader already takes the whole window (전체 화면으로 읽기): its
    /// full screen button leaves it.
    pub full_window: bool,
}

pub(crate) struct PostActionResult {
    pub close: bool,
    pub edit: bool,
    pub delete: bool,
}

fn toggle_outline(a: &mut Atlas, ctx: &egui::Context, options: &Options) {
    let visible = options.outline.unwrap_or(ctx.screen_rect().width() >= 780.);
    a.prefs.layout.reader.set_outline(!visible);
    a.persist();
}

pub(crate) fn premium_toolbar(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    actions: PostActions<'_>,
    more: impl FnOnce(&mut Atlas, &mut egui::Ui),
) -> PostActionResult {
    use crate::reading_tools::{Action, Bar};
    #[derive(Clone, Copy)]
    enum Kind {
        Edit,
        Review,
        Find,
        Outline,
    }
    let options = Options::from_atlas(a);
    let mut close = ui.ctx().data_mut(|data| {
        data.remove_temp::<bool>(egui::Id::new("premium-reader-close"))
            .unwrap_or(false)
    });
    let full_window = actions.full_window;
    let mut kinds = Vec::new();
    let mut bar = Bar::new("premium-reader");
    bar.back = Some((
        a.t("‹ 목록", "‹ List"),
        a.t("목록으로 돌아가기 · Esc", "Back to the list · Esc"),
    ));
    bar.delete = actions.delete;
    bar.fullscreen = options.fullscreen || full_window;
    bar.more = true;
    if let Some(enabled) = actions.edit {
        bar.actions
            .push(Action::new(a.t("편집", "Edit")).enabled(enabled));
        kinds.push(Kind::Edit);
    }
    if actions.review.is_some() {
        bar.actions
            .push(Action::new(a.t("검토에 연결", "Link to review")).hint(a.t(
                "이 리포트를 투자 판단의 근거로 연결",
                "Use this report as evidence",
            )));
        kinds.push(Kind::Review);
    }
    bar.actions
        .push(Action::new(a.t("본문 찾기", "Find")).hint("Ctrl+F"));
    kinds.push(Kind::Find);
    bar.actions.push(
        Action::new(a.t("목차 표시", "Outline"))
            .hint(a.t("목차 표시 또는 숨기기", "Show or hide the outline")),
    );
    kinds.push(Kind::Outline);
    let picked = crate::reading_tools::bar(
        ui,
        a,
        bar,
        |_, _| {},
        |a, ui| {
            if ui.button("문서 처음  Ctrl+Home").clicked() {
                request_edge(ui.ctx(), false);
                close_reader_menu(ui);
            }
            if ui.button("문서 끝  Ctrl+End").clicked() {
                request_edge(ui.ctx(), true);
                close_reader_menu(ui);
            }
            more(a, ui);
        },
    );
    let mut edit = false;
    match picked.action.map(|index| kinds[index]) {
        Some(Kind::Edit) => edit = true,
        Some(Kind::Review) => {
            if let Some(origin) = actions.review {
                crate::decision_workspace::start_report_link(a, origin);
            }
        }
        Some(Kind::Find) => request_find(ui.ctx()),
        Some(Kind::Outline) => toggle_outline(a, ui.ctx(), &options),
        None => {}
    }
    close |= picked.back;
    if picked.fullscreen {
        if full_window {
            close = true;
        } else if options.fullscreen {
            report_fullscreen::exit(a, ui.ctx());
        } else {
            report_fullscreen::enter(a, ui.ctx());
        }
    }
    if close {
        report_fullscreen::exit(a, ui.ctx());
    }
    PostActionResult {
        close,
        edit,
        delete: picked.delete,
    }
}

/// The old 읽기 설정 sliders' visual half, kept for 설정 → 문서 보기.
pub(crate) fn visual_controls(ui: &mut egui::Ui, values: &mut Visualization) -> bool {
    let before = *values;
    ui.horizontal_wrapped(|ui| {
        ui.label("그래프 기본 크기");
        for (value, label) in [
            (75, "작게"),
            (100, "기본"),
            (125, "크게"),
            (150, "아주 크게"),
        ] {
            let response = ui.selectable_value(&mut values.chart_scale, value, label);
            crate::ui_audit::mark_scrolled(
                ui,
                &response,
                &format!("그래프 크기 {label}"),
                "button",
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("표 여백");
        for (value, label) in [
            (TableSize::Compact, "조밀"),
            (TableSize::Normal, "기본"),
            (TableSize::Spacious, "넓게"),
        ] {
            let response = ui.selectable_value(&mut values.table_size, value, label);
            crate::ui_audit::mark_scrolled(ui, &response, &format!("표 여백 {label}"), "button");
        }
    });
    ui.separator();
    ui.label("시각화 최대 너비");
    ui.weak("그래프는 기본값(1280 px)일 때 본문 너비에 맞추고, 바꾸면 그 너비를 넘지 않습니다.");
    let chart = crate::reading_tools::exact(
        ui,
        egui::Slider::new(&mut values.chart_maximum, 560..=1920)
            .step_by(20.)
            .text("그래프")
            .suffix(" px"),
    );
    crate::ui_audit::mark_scrolled(ui, &chart, "그래프 최대 너비", "slider");
    let table = crate::reading_tools::exact(
        ui,
        egui::Slider::new(&mut values.table_maximum, 600..=1800)
            .step_by(20.)
            .text("표")
            .suffix(" px"),
    );
    crate::ui_audit::mark_scrolled(ui, &table, "표 최대 너비", "slider");
    if ui.small_button("기본값 복원").clicked() {
        *values = Visualization::default();
    }
    *values != before
}

pub(crate) fn request_edge(ctx: &egui::Context, end: bool) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("premium-reader-edge"), end));
    ctx.request_repaint();
}

pub(crate) fn take_edge(ctx: &egui::Context) -> Option<bool> {
    ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::new("premium-reader-edge")))
}

/// The bar of a reader that is not a whole post (a PDF, a batch being
/// imported): the same bar as every post, with `primary` after ‹ 목록.
pub(crate) fn toolbar(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    delete: Option<bool>,
    primary: impl FnOnce(&mut Atlas, &mut egui::Ui),
    more: impl FnOnce(&mut Atlas, &mut egui::Ui),
) -> PostActionResult {
    use crate::reading_tools::{Action, Bar};
    let mut bar = Bar::new("reader-toolbar");
    bar.back = Some((
        a.t("‹ 목록", "‹ List"),
        a.t(
            "리포트 목록으로 돌아가기 · Esc",
            "Back to the reports · Esc",
        ),
    ));
    bar.delete = delete;
    bar.fullscreen = report_fullscreen::active(a);
    bar.more = true;
    bar.actions
        .push(Action::new(a.t("본문 찾기", "Find")).hint("Ctrl+F"));
    let picked = crate::reading_tools::bar(ui, a, bar, primary, more);
    if picked.action == Some(0) {
        request_find(ui.ctx());
    }
    if picked.fullscreen {
        if report_fullscreen::active(a) {
            report_fullscreen::exit(a, ui.ctx());
        } else {
            report_fullscreen::enter(a, ui.ctx());
        }
    }
    PostActionResult {
        close: picked.back,
        edit: false,
        delete: picked.delete,
    }
}

/// An editor's 읽기 설정: the same settings as Aa on a post's bar, shown
/// under the editor (`show_reading_settings`).
pub(crate) fn display_control(a: &mut Atlas, ui: &mut egui::Ui) {
    let label = a.t("읽기 설정", "Reading settings");
    let button = ui.add(
        egui::Button::new(label)
            .selected(a.desk.reading_settings)
            .corner_radius(crate::theme::RADIUS_CONTROL),
    );
    crate::ui_audit::mark(ui, &button, label, "button");
    if button.clicked() {
        a.desk.reading_settings = !a.desk.reading_settings;
        close_reader_menu(ui);
        ui.ctx().request_repaint();
    }
}

#[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
pub(crate) fn request_settings_close(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("reading-settings-close"), true));
    ctx.request_repaint();
}

pub(super) fn reading_settings_dock<R>(
    ctx: &egui::Context,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    // From the window, not the room left: the app's bar and status line stay
    // open beside a post, and the panel should not shrink for them.
    // A short window gives a little more of itself to the post, whose title
    // and first lines should stay in view while the settings change.
    let screen = ctx.screen_rect().height();
    let share = if screen < 760. { 0.36 } else { 0.42 };
    let height = (screen * share)
        .min(ctx.available_rect().height() * 0.6)
        .clamp(96., 310.);
    egui::TopBottomPanel::bottom("report-reading-settings")
        .exact_height(height)
        .show_separator_line(true)
        .frame(
            egui::Frame::new()
                .fill(ctx.style().visuals.window_fill)
                .inner_margin(10.),
        )
        .show(ctx, contents)
}

pub(crate) fn show_reading_settings(a: &mut Atlas, ctx: &egui::Context) {
    let requested = ctx
        .data_mut(|data| data.remove_temp::<bool>(egui::Id::new("reading-settings-close")))
        .unwrap_or(false);
    if !a.desk.reading_settings {
        return;
    }
    if requested {
        a.desk.reading_settings = false;
        return;
    }
    // A post's bar opens them under itself instead.
    if crate::reading_tools::on_screen(ctx) {
        return;
    }
    if !overlay_has_keyboard(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        a.desk.reading_settings = false;
        return;
    }
    let _ = reading_settings_dock(ctx, |ui| {
        let height = ui.available_height() - 40.;
        crate::reading_tools::settings_contents(ui, height.max(60.));
    });
}

pub(crate) fn byline<'a>(fields: impl IntoIterator<Item = &'a str>) -> String {
    let mut values = Vec::new();
    for value in fields
        .into_iter()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if !values.contains(&value) {
            values.push(value);
        }
    }
    values.join("  ·  ")
}

pub(crate) fn heading(ui: &mut egui::Ui, title: &str, meta: &str) {
    ui.add_space(8.);
    ui.add(egui::Label::new(theme::headline(title, 29.)).wrap_mode(egui::TextWrapMode::Truncate))
        .on_hover_text(title);
    if !meta.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(meta).weak()).truncate())
            .on_hover_text(meta);
    }
    ui.add_space(8.);
    ui.separator();
}

pub(crate) fn preview_line(raw: &str) -> String {
    use pulldown_cmark::Tag;
    let mut line = String::new();
    let mut heading = String::new();
    let mut code = false;
    // A list's excerpt is cut at a length, so a table may arrive without its
    // second line and read as a paragraph of bars; its rows are left out.
    let raw = raw
        .lines()
        .filter(|line| !line.trim_start().starts_with('|'))
        .collect::<Vec<_>>()
        .join("\n");
    let options = pulldown_cmark::Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(&raw, options) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(text) | Event::Code(text) if !code => line.push_str(&text),
            // A record opens with its section's name ("검토 목적"), which
            // says nothing in a list; it stands in only when nothing follows.
            Event::End(TagEnd::Heading(_)) => {
                let title = std::mem::take(&mut line);
                if heading.is_empty() {
                    heading = title;
                }
            }
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph | TagEnd::Item)
                if !line.trim().is_empty() =>
            {
                break
            }
            _ => {}
        }
    }
    let line = line.trim();
    if line.is_empty() {
        heading.trim().to_owned()
    } else {
        line.to_owned()
    }
}

pub(crate) fn copy_body(ui: &mut egui::Ui, source: &str) {
    if ui.button("본문 텍스트 복사").clicked() {
        copy_rendered(ui.ctx(), source);
        close_reader_menu(ui);
    }
}

pub(crate) fn copy_rendered(ctx: &egui::Context, source: &str) {
    let mut text = String::new();
    let source = presentation(source, true);
    for event in Parser::new_ext(&source, pulldown_cmark::Options::all()) {
        match event {
            Event::Text(value) | Event::Code(value) => text.push_str(&value),
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(TagEnd::Paragraph)
            | Event::End(TagEnd::Heading(_))
            | Event::End(TagEnd::Item)
            | Event::End(TagEnd::TableRow) => text.push('\n'),
            Event::End(TagEnd::TableCell) => text.push('\t'),
            _ => {}
        }
    }
    ctx.copy_text(text);
}

fn find_id() -> egui::Id {
    egui::Id::new("report-viewer-find")
}

pub(crate) fn request_find(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(find_id(), true));
    ctx.request_repaint();
}

pub(crate) fn take_find(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| data.remove_temp::<bool>(find_id()).unwrap_or(false))
}

/// Removes the leading duplicate heading for native display only.
pub(crate) fn without_duplicate_title<'a>(markdown: &'a str, title: &str) -> &'a str {
    let mut events = Parser::new(markdown).into_offset_iter();
    let Some((
        Event::Start(Tag::Heading {
            level: pulldown_cmark::HeadingLevel::H1,
            ..
        }),
        range,
    )) = events.next()
    else {
        return markdown;
    };
    let label = events
        .take_while(|(event, _)| {
            *event != Event::End(TagEnd::Heading(pulldown_cmark::HeadingLevel::H1))
        })
        .filter_map(|(event, _)| match event {
            Event::Text(text) | Event::Code(text) => Some(text.to_string()),
            Event::SoftBreak | Event::HardBreak => Some(" ".into()),
            _ => None,
        })
        .collect::<String>();
    let equal = label
        .split_whitespace()
        .map(str::to_lowercase)
        .eq(title.split_whitespace().map(str::to_lowercase));
    if equal && !label.trim().is_empty() {
        markdown[range.end..].trim_start_matches(['\r', '\n'])
    } else {
        markdown
    }
}

/// Suppresses only repeated, explicit metadata at the start of the rendered document.
/// The author a post names on its first lines ("작성자: …"), for a post
/// whose record has none, so the name joins the line under the title as it
/// does for every other post instead of standing in the body.
pub(crate) fn leading_author(markdown: &str) -> &str {
    for raw in markdown.lines().take(10) {
        let line = raw.trim().trim_start_matches(['-', '+', '*']).trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once([':', '：']) else {
            break;
        };
        let name = name.trim().trim_matches(['*', '_']).trim().to_lowercase();
        match name.as_str() {
            "작성자" | "저자" | "author" => {
                return value.trim().trim_matches(['*', '_']).trim();
            }
            "분석 기준일" | "기준일" | "작성일" | "날짜" | "date" => {}
            _ => break,
        }
    }
    ""
}

pub(crate) fn without_duplicate_byline<'a>(markdown: &'a str, date: &str, author: &str) -> &'a str {
    let mut end = 0;
    for raw in markdown.split_inclusive('\n').take(10) {
        let line = raw.trim().trim_start_matches(['-', '+', '*']).trim();
        if line.is_empty() {
            end += raw.len();
            continue;
        }
        let Some((name, value)) = line.split_once([':', '：']) else {
            break;
        };
        let name = name.trim().trim_matches(['*', '_']).trim().to_lowercase();
        let value = value.trim().trim_matches(['*', '_']).trim();
        let matches = match name.as_str() {
            "분석 기준일" | "기준일" | "작성일" | "날짜" | "date" => {
                !date.is_empty() && value == date
            }
            "작성자" | "저자" | "author" => !author.is_empty() && value == author,
            _ => false,
        };
        if !matches {
            break;
        }
        end += raw.len();
    }
    &markdown[end..]
}

/// The text after the lines at its top that only repeat details the
/// post's head already shows: 작성일, 작성자, 기준일, 출처 and the like,
/// one or several to a line ("작성일: 2024-05-02 · 작성자: 리서치팀"). Only
/// the view drops them; the saved Markdown keeps every line.
pub(crate) fn without_leading_details(markdown: &str) -> &str {
    const NAMES: [&str; 16] = [
        "작성일",
        "작성자",
        "기준일",
        "분석 기준일",
        "작성 기준일",
        "날짜",
        "저자",
        "출처",
        "증권사",
        "애널리스트",
        "발행일",
        "date",
        "author",
        "source",
        "published",
        "analyst",
    ];
    let detail = |part: &str| {
        let part = part.trim().trim_matches(['*', '_', '-', '+']).trim();
        part.split_once([':', '：']).is_some_and(|(name, value)| {
            let name = name.trim().trim_matches(['*', '_']).trim().to_lowercase();
            NAMES.contains(&name.as_str()) && !value.trim().is_empty() && value.len() <= 120
        })
    };
    let mut end = 0;
    let mut dropped = false;
    for raw in markdown.split_inclusive('\n').take(8) {
        let line = raw.trim().trim_start_matches(['>', ' ']);
        if line.is_empty() {
            end += raw.len();
            continue;
        }
        let parts: Vec<&str> = line
            .split(['·', '|'])
            .flat_map(|part| part.split("  "))
            .filter(|part| !part.trim().is_empty())
            .collect();
        if parts.is_empty() || !parts.iter().all(|part| detail(part)) {
            break;
        }
        dropped = true;
        end += raw.len();
    }
    if dropped {
        &markdown[end..]
    } else {
        markdown
    }
}

pub(crate) fn presentation(markdown: &str, local_images: bool) -> String {
    use pulldown_cmark::{CodeBlockKind, Options};
    // A report pasted inside one ```markdown fence reads as the report.
    let markdown = crate::library::rich_report::unwrap_document(markdown);
    let mut output = String::new();
    let mut previous = 0;
    let mut first_visual = true;
    let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
        if previous > range.start {
            continue;
        }
        let replacement = match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_)))
                if crate::library::rich_report::contains_extensions(&markdown[range.clone()]) =>
            {
                if std::mem::take(&mut first_visual) {
                    "\n\n*시각화는 차트 포함 보기에서 확인할 수 있습니다.*\n\n"
                } else {
                    "\n\n"
                }
            }
            Event::Start(Tag::Image { dest_url, .. })
                if !(local_images && dest_url.starts_with("bytes://")) =>
            {
                " [이미지는 차트를 포함한 보기에서 표시됩니다.] "
            }
            Event::Start(Tag::Link { dest_url, .. })
                if !["http://", "https://", "atlas://", "#"]
                    .iter()
                    .any(|prefix| dest_url.starts_with(prefix)) =>
            {
                " [연결은 차트를 포함한 보기에서 열 수 있습니다.] "
            }
            Event::Html(_) => "\n\n",
            Event::InlineHtml(_) => " ",
            _ => continue,
        };
        output.push_str(&markdown[previous..range.start]);
        output.push_str(replacement);
        previous = range.end;
    }
    output.push_str(&markdown[previous..]);
    output
}

pub(crate) fn draft_read<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub(crate) fn draft_write<T: Serialize>(path: &std::path::Path, data: &T) -> anyhow::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("초안 폴더를 찾을 수 없습니다."))?;
    std::fs::create_dir_all(directory)?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut temp, data)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub(crate) struct History {
    versions: Vec<crate::report_revisions::Revision>,
    selected: usize,
}

impl History {
    pub(crate) fn new(versions: Vec<crate::report_revisions::Revision>) -> Self {
        Self {
            versions,
            selected: 0,
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        mark_overlay(ui.ctx());
        let modal = egui::Modal::new(egui::Id::new("report-body-revisions")).show(ui.ctx(), |ui| {
            ui.set_width(
                ui.ctx()
                    .screen_rect()
                    .width()
                    .mul_add(0.65, 0.)
                    .clamp(300., 720.),
            );
            ui.label(crate::theme::headline("버전 기록", 19.));
            if let Some(version) = self.versions.get(self.selected) {
                egui::ComboBox::from_id_salt("report-body-revision")
                    .selected_text(crate::domain::local_time(&version.date))
                    .show_ui(ui, |ui| {
                        for (i, version) in self.versions.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.selected,
                                i,
                                format!("{} · {}", i + 1, crate::domain::local_time(&version.date)),
                            );
                        }
                    });
                let body = &self.versions[self.selected].body;
                if ui.button("이 버전 복사").clicked() {
                    ui.ctx().copy_text(body.clone());
                }
                egui::ScrollArea::vertical()
                    .max_height(360.)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(body).monospace())
                                .wrap()
                                .selectable(true),
                        );
                    });
            } else {
                ui.weak("이전 버전이 없습니다.");
            }
            ui.button("닫기").clicked()
        });
        modal.inner || modal.should_close()
    }
}

#[derive(Default)]
pub(crate) struct DraftPreview {
    session: Option<crate::library::rich_report::Session>,
    rendered: String,
}

impl DraftPreview {
    pub(crate) fn session(&self) -> Option<&crate::library::rich_report::Session> {
        self.session.as_ref()
    }

    pub(crate) fn show(
        &mut self,
        host: &mut crate::library::embedded_report::Host,
        ui: &mut egui::Ui,
        workspace: &std::path::Path,
        title: &str,
        markdown: &str,
        images: impl FnOnce() -> Vec<(String, Vec<u8>)>,
    ) -> bool {
        use crate::library::{embedded_report, rich_report};
        if !embedded_report::available() || host.error.is_some() {
            return false;
        }
        if self.session.is_none() {
            let ctx = ui.ctx().clone();
            let report = rich_report::ReportSource {
                title: title.into(),
                byline: Default::default(),
                text: markdown.to_owned(),
                dark: ui.visuals().dark_mode,
                summary: String::new(),
                scroll: 0,
            };
            match rich_report::read_only(report, images(), move || ctx.request_repaint()) {
                Ok(session) => {
                    self.session = Some(session.with_visuals(workspace));
                    self.rendered = markdown.to_owned();
                }
                Err(error) => {
                    host.error = Some(error.to_string());
                    return false;
                }
            }
        }
        if self.rendered != markdown {
            self.rendered = markdown.to_owned();
            host.draft(self.rendered.clone());
        }
        host.reserve(ui);
        true
    }
}

pub(crate) fn native_preview(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    cache: &mut egui_commonmark::CommonMarkCache,
    options: Options,
    markdown: &str,
) {
    let width = ui
        .available_width()
        .min(f32::from(options.visuals.table_maximum));
    egui::ScrollArea::both()
        .id_salt(id)
        .max_width(width)
        .max_height(ui.available_height())
        .show(ui, |ui| {
            ui.set_max_width(width);
            reading_size::apply_premium(ui, options.size, options.line_height);
            crate::knowledge_links::with_line_height(ui, options.line_height, |ui| {
                crate::knowledge_links::render(ui, cache, markdown, Some(width as usize))
            });
        });
}

/// The reading style a little smaller, for a preview beside an editor.
pub(crate) fn compact_reading(reading: crate::page_kit::Reading) -> crate::page_kit::Reading {
    crate::page_kit::Reading {
        size: (reading.size - 2.).max(14.),
        ..reading
    }
}

/// Line height of Markdown being written, as a multiple of its size: looser
/// than code, tighter than text being read.
const SOURCE_LINE: f32 = 1.6;

/// A preview beside a Markdown editor: the text set as the reader sets it,
/// in a box as tall as the room, scrolling on its own. `empty` shows while
/// there is no text.
pub(crate) fn reading_preview(
    ui: &mut egui::Ui,
    id: egui::Id,
    cache: &mut egui_commonmark::CommonMarkCache,
    reading: crate::page_kit::Reading,
    text: &str,
    empty: &str,
) {
    let height = ui.available_height().max(80.);
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.extreme_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::same(1))
        .show(ui, |ui| {
            let output = egui::ScrollArea::vertical()
                .id_salt(id)
                .max_height(height - 2.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(18, 14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if text.trim().is_empty() {
                                ui.weak(empty);
                            } else if let Some(target) =
                                crate::knowledge_links::render_reading(ui, cache, text, reading)
                            {
                                crate::knowledge_links::queue_open(ui.ctx(), target);
                            }
                        });
                });
            crate::page_kit::settle_scroll(ui.ctx(), &output);
        });
}

/// A bounded Markdown input, with a sibling preview on wide windows. The
/// text is set in the app's own face at `size`, the box fills its room.
pub(crate) fn editor_panes(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    focus: &mut bool,
    split: bool,
    size: f32,
    preview: impl FnOnce(&mut egui::Ui, &str),
) -> bool {
    let height = ui.available_height().max(110.);
    let width = ui.available_width();
    let side_by_side = split && width >= 680.;
    let editor_height = if split && !side_by_side {
        height * 0.48
    } else {
        height
    };
    let font = egui::FontId::proportional(size);
    let line_height = (size * SOURCE_LINE).round();
    let mut layout = |ui: &egui::Ui, text: &str, width: f32| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            font.clone(),
            ui.visuals().text_color(),
            width,
        );
        job.sections[0].format.line_height = Some(line_height);
        ui.fonts(|fonts| fonts.layout_job(job))
    };
    let mut edit = |ui: &mut egui::Ui, text: &mut String| {
        egui::ScrollArea::vertical()
            .id_salt(id.with("source"))
            .max_height(editor_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let response = ui.add(
                    egui::TextEdit::multiline(text)
                        .id(id.with("input"))
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .min_size(egui::vec2(0., editor_height))
                        .font(font.clone())
                        .layouter(&mut layout)
                        .margin(egui::Margin::symmetric(14, 12))
                        .hint_text("Markdown을 입력하거나 붙여넣으세요"),
                );
                if std::mem::take(focus) {
                    response.request_focus();
                }
                response.changed()
            })
            .inner
    };
    if side_by_side {
        let gap = ui.spacing().item_spacing.x;
        let pane = (width - gap) * 0.5;
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            let changed = ui
                .allocate_ui_with_layout(egui::vec2(pane, height), layout, |ui| {
                    ui.set_width(pane);
                    edit(ui, text)
                })
                .inner;
            ui.allocate_ui_with_layout(egui::vec2(pane, height), layout, |ui| {
                ui.set_max_width(pane);
                preview(ui, text);
            });
            changed
        })
        .inner
    } else {
        let changed = edit(ui, text);
        if split {
            preview(ui, text);
        }
        changed
    }
}

/// Extract the first Markdown paragraph under each real section heading.
pub(crate) fn excerpts(markdown: &str, title: &str) -> Vec<(String, String)> {
    use pulldown_cmark::Options;
    let mut depth = 0;
    let mut block = None;
    let mut heading = String::new();
    let mut text = String::new();
    let mut result = Vec::new();
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES) {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    block = match tag {
                        Tag::Heading { .. } => Some(true),
                        Tag::Paragraph => Some(false),
                        _ => None,
                    };
                    text.clear();
                }
                depth += 1;
            }
            Event::End(_) => {
                depth -= 1;
                if depth != 0 {
                    continue;
                }
                let value = text.split_whitespace().collect::<Vec<_>>().join(" ");
                match block.take() {
                    Some(true) => heading = value,
                    Some(false)
                        if !value.is_empty()
                            && !heading.is_empty()
                            && heading != title
                            && !["출처", "참고 문헌", "Sources", "References"]
                                .iter()
                                .any(|prefix| heading.starts_with(prefix))
                            && !result.iter().any(|(label, _)| label == &heading) =>
                    {
                        let mut chars = value.chars();
                        let mut excerpt = chars.by_ref().take(128).collect::<String>();
                        if chars.next().is_some() {
                            excerpt.push('…');
                        }
                        result.push((heading.clone(), excerpt));
                        if result.len() == 4 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(value) | Event::Code(value) if block.is_some() => {
                text.extend(value.chars().take(512usize.saturating_sub(text.len())));
            }
            Event::SoftBreak | Event::HardBreak if block.is_some() => text.push(' '),
            _ => {}
        }
    }
    result
}

/// Excerpts of a report as tiles, two per row when there is room. Tiles in a
/// row share the height of the tallest one.
pub(crate) fn summary(ui: &mut egui::Ui, items: impl IntoIterator<Item = (String, String)>) {
    let items = items.into_iter().collect::<Vec<_>>();
    let gap = 12.;
    let columns = if ui.available_width() >= 640. { 2 } else { 1 };
    let width = (ui.available_width() - (columns - 1) as f32 * gap) / columns as f32;
    let visuals = ui.visuals().clone();
    let fill = theme::tint(visuals.window_fill, visuals.panel_fill, 0.55);
    let accent = visuals.hyperlink_color;
    for (index, row) in items.chunks(columns).enumerate() {
        if index > 0 {
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
        let id = ui.id().with(("summary-row", index));
        let stored = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.);
        let mut tallest = 0_f32;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (title, excerpt) in row {
                egui::Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(
                        1_f32,
                        visuals.window_stroke.color.gamma_multiply(0.8),
                    ))
                    .corner_radius(9)
                    .inner_margin(egui::Margin::symmetric(14, 11))
                    .show(ui, |ui| {
                        // Fixed column width keeps the second column aligned
                        // even when an excerpt is shorter than the column.
                        ui.set_width(width - 30.);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.;
                                let (dot, _) = ui
                                    .allocate_exact_size(egui::vec2(6., 6.), egui::Sense::hover());
                                ui.painter().circle_filled(dot.center(), 3., accent);
                                ui.add(egui::Label::new(theme::headline(title, 15.)).truncate())
                                    .on_hover_text(title);
                            });
                            ui.label(egui::RichText::new(excerpt).color(visuals.weak_text_color()));
                            tallest = tallest.max(ui.min_rect().height());
                        });
                        ui.set_min_height(stored);
                    });
            }
        });
        if (tallest - stored).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, tallest));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_list_excerpt_is_the_first_sentence_of_the_text() {
        let line = super::preview_line;
        assert_eq!(
            line("# 검토 목적\n\n설비 **투자**를 본다.\n둘째 줄"),
            "설비 투자를 본다."
        );
        assert_eq!(line("```echart\n{\"xAxis\":1}\n```\n\n본문"), "본문");
        // Cut before its second line, a table no longer parses as one.
        assert_eq!(line("| 날짜 | 단가 |"), "");
        assert_eq!(
            line("| 날짜 | 단가 |\n| --- | --- |\n| 1 | 2 |\n\n표 아래 글"),
            "표 아래 글"
        );
        assert_eq!(line("- [ ] 신규 주문 확인"), "신규 주문 확인");
        assert_eq!(line("# 제목만"), "제목만");
        // A fence cut off before its end hides the rest.
        assert_eq!(line("# 제목\n\n```json\n{\"a\":1"), "제목");
    }

    #[test]
    fn details_the_head_shows_leave_the_top_of_the_text() {
        let text =
            "작성일: 2024-05-02 · 작성자: 합성 리서치팀\n**출처**: 예시 증권\n\n## 요약\n본문";
        assert_eq!(without_leading_details(text), "## 요약\n본문");
        // A sentence that only mentions a date stays.
        let text = "작성일 기준으로 보면 수요가 늘었다.\n본문";
        assert_eq!(without_leading_details(text), text);
        let text = "결론: 매수 유지\n본문";
        assert_eq!(without_leading_details(text), text);
    }

    use super::*;

    #[test]
    fn leading_author_is_read_from_the_first_lines_only() {
        let post = "작성일: 2026-11-30\n작성자: 합성 리서치 팀\n\n본문 첫 줄\n";
        assert_eq!(leading_author(post), "합성 리서치 팀");
        assert_eq!(leading_author("- **Author**: Kim\n"), "Kim");
        assert_eq!(leading_author("본문 첫 줄\n작성자: 늦은 이름\n"), "");
        let body = without_duplicate_byline(post, "2026-11-30", leading_author(post));
        assert_eq!(body.trim(), "본문 첫 줄");
    }

    #[test]
    fn reader_size_joins_the_shared_reading_size() {
        let mut layout = crate::workspace::Layout::default();
        layout.reader.font = Some(22.);
        migrate_reader_size(&mut layout);
        assert_eq!((layout.size, layout.reader.font), (22., None));
        // A shared size already chosen wins; a size past the shared range is held to it.
        layout.size = 16.;
        layout.reader.font = Some(30.);
        migrate_reader_size(&mut layout);
        assert_eq!((layout.size, layout.reader.font), (16., None));
        let mut large = crate::workspace::Layout::default();
        large.reader.font = Some(34.);
        migrate_reader_size(&mut large);
        assert_eq!(large.size, crate::writing::reading_size::MAX);
        // Steps of the shared size stay within it.
        let mut size = crate::writing::reading_size::MAX;
        assert!(!adjust_size(&mut size, 2.));
        assert!(adjust_size(&mut size, -2.));
        assert_eq!(size, crate::writing::reading_size::MAX - 1.);
    }

    #[test]
    fn old_text_width_steps_move_to_the_4k_steps_once() {
        let mut layout = crate::workspace::Layout::default();
        assert!(layout.reading_width_4k);
        assert_eq!(layout.document_width, 1120.);
        for (old, new) in [(680., 880.), (820., 1120.), (1000., 1400.), (760., 760.)] {
            layout.reading_width_4k = false;
            layout.document_width = old;
            migrate_reader_size(&mut layout);
            assert_eq!(layout.document_width, new);
            assert!(layout.reading_width_4k);
        }
        // Once moved, a width picked later is left alone.
        layout.document_width = 1000.;
        migrate_reader_size(&mut layout);
        assert_eq!(layout.document_width, 1000.);
        // A settings file from before the steps grew lacks the flag.
        let old: crate::workspace::Layout =
            serde_json::from_str(r#"{"document_width": 820.0}"#).unwrap();
        assert!(!old.reading_width_4k);
    }

    #[test]
    fn reader_tabs_restore_independent_preferences() {
        use crate::app::Page;
        let mut pref = Preferences::default();
        pref.visit(Page::Telegram, "same", "첫째");
        pref.font = Some(28.);
        pref.outline = Some(false);
        pref.visit(Page::Library, "same", "둘째");
        pref.font = Some(16.);
        pref.outline = Some(true);
        let mut restored: Preferences =
            serde_json::from_str(&serde_json::to_string(&pref).unwrap()).unwrap();
        restored.visit(Page::Telegram, "same", "첫째");
        assert_eq!((restored.font, restored.outline), (Some(28.), Some(false)));
        assert_eq!(restored.open_reports.len(), 2);
        restored.visit(Page::Library, "same", "둘째");
        assert_eq!(restored.font, Some(16.));
    }

    #[test]
    fn duplicate_heading_removed_only_from_display() {
        let report = "# **시장** 전망\r\n\r\n본문\r\n\r\n# 두 번째";
        assert_eq!(
            without_duplicate_title(report, "시장  전망"),
            "본문\r\n\r\n# 두 번째"
        );
        assert_eq!(without_duplicate_title(report, "시장"), report);
        assert_eq!(
            without_duplicate_title("서문\n\n# 시장", "시장"),
            "서문\n\n# 시장"
        );
        assert!(report.starts_with("# **시장**"));
    }

    #[test]
    fn preferences_default_for_older_workspace_and_bound_position_history() {
        let older: crate::workspace::Layout = serde_json::from_str(r#"{"size":24}"#).unwrap();
        assert_eq!(older.size, 24.);
        assert_eq!(older.sidebar_width, 208.);
        assert!(older.reader.outline.is_none());
        let mut prefs = older.reader;
        for id in 0..121 {
            assert!(prefs.remember(&id.to_string(), 72));
        }
        assert_eq!(prefs.position("0"), 0);
        assert_eq!(prefs.position("120"), 72);
        assert!(!prefs.remember("120", 72));
    }
}

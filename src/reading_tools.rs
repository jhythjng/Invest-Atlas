//! 글 화면의 공통 틀: 글을 보여 주는 모든 화면(수집함, 리서치 라이브러리, 텔레 블로그,
//! 종목 리포트·공시·증권사 리포트, 투자 서한, Markdown 게시판)이 같은 막대(`bar`)를
//! 같은 자리에 씁니다.
//!
//! 왼쪽: ‹ 목록, 그 글의 작업(주 작업 하나만 강조색). 오른쪽 끝에서부터: 더보기,
//! 전체 화면, 읽기 설정(Aa), 본문 글자 크기(가− 18 가+). 자리가 모자라면 작업이
//! 더보기로 옮겨 가고, 삭제는 늘 더보기 맨 끝에 빨간 글씨로 있습니다. 읽기 설정은
//! 막대 바로 아래에 펼쳐져 본문을 가리지 않고, 바꾸는 대로 본문에 바로 보입니다.
//! 키는 어느 글 화면에서나 같습니다: Ctrl+= · Ctrl+− 글자, F11 전체 화면, Esc 닫기.

use crate::{
    app::Atlas,
    document_viewer::{self as viewer, ReaderTheme, TableSize, Visualization, Width},
    fonts::Face,
    theme,
};
use eframe::egui::{self, vec2, Align, Layout, RichText};

/// Height of every control on the bar, so framed buttons, the size
/// stepper and the main action line up.
const CONTROL: f32 = 28.;

/// 줄 간격 choices, as multiples of the text size.
const LINES: [f32; 3] = [1.5, 1.8, 2.1];
/// 본문 너비 choices short of 가득.
const WIDTHS: [f32; 3] = [880., 1120., 1400.];
/// The narrowest and widest 본문 너비 set by hand.
const WIDTH_RANGE: std::ops::RangeInclusive<f32> = 640. ..=2000.;

/// How the text of a post is laid out: one set every reading screen shares
/// (설정 → 편집기 shows the same 줄 간격 and 문서 너비).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub line: f32,
    pub width: f32,
    /// 가득: the text takes the whole room.
    pub full: bool,
    /// An older 집중 읽기 kept until another width is picked.
    focus: bool,
    pub theme: ReaderTheme,
    pub visuals: Visualization,
    pub outline: Option<bool>,
    pub gap: f32,
    pub side: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            line: 1.8,
            width: 1120.,
            full: false,
            focus: false,
            theme: ReaderTheme::Studio,
            visuals: Visualization::default(),
            outline: None,
            gap: 14.,
            side: 260.,
        }
    }
}

impl Look {
    pub(crate) fn of(layout: &crate::workspace::Layout) -> Self {
        let reader = &layout.reader;
        let within = |value: f32, low: f32, high: f32, default: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                default
            }
        };
        Self {
            line: within(layout.line_spacing, 1.3, 2.2, 1.8),
            width: within(
                layout.document_width,
                *WIDTH_RANGE.start(),
                *WIDTH_RANGE.end(),
                1120.,
            ),
            full: reader.width == Width::Maximum || (reader.wide && reader.width == Width::Wide),
            focus: reader.width == Width::Focus,
            theme: reader.reader_theme,
            visuals: reader.visuals,
            outline: reader.outline,
            gap: reader.paragraph_gap.unwrap_or(14.).clamp(8., 24.),
            side: reader.outline_width.unwrap_or(260.).clamp(180., 420.),
        }
    }

    pub(crate) fn apply(self, layout: &mut crate::workspace::Layout) {
        layout.line_spacing = self.line;
        layout.document_width = self.width;
        let reader = &mut layout.reader;
        reader.width = if self.full {
            Width::Maximum
        } else if self.focus {
            Width::Focus
        } else {
            Width::Wide
        };
        reader.wide = false;
        reader.reader_theme = self.theme;
        reader.visuals = self.visuals;
        reader.outline = self.outline;
        reader.paragraph_gap = Some(self.gap);
        reader.outline_width = Some(self.side);
    }

    /// Which 줄 간격 choice the value is nearest to.
    fn line_choice(self) -> usize {
        nearest(&LINES, self.line)
    }

    /// Which 본문 너비 choice is on: 가득 is the last, none for a width set
    /// by hand between two.
    fn width_choice(self) -> Option<usize> {
        if self.full {
            return Some(WIDTHS.len());
        }
        WIDTHS
            .iter()
            .position(|width| (width - self.measure()).abs() < 0.5)
    }

    /// The longest a line of text runs on every post screen.
    pub(crate) fn measure(self) -> f32 {
        if self.full {
            f32::INFINITY
        } else if self.focus {
            (self.width * 0.8).round()
        } else {
            self.width
        }
    }
}

fn nearest(values: &[f32], value: f32) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - value).abs().total_cmp(&(b.1 - value).abs()))
        .map_or(0, |(index, _)| index)
}

/// The line height a web or outline reader sets its text at: CSS line
/// height runs a little tighter than the native one for the same look.
pub(crate) fn premium_line(layout: &crate::workspace::Layout) -> f32 {
    (Look::of(layout).line - 0.2).clamp(1.25, 2.)
}

/// What the tools need to know, published once a frame so any screen can
/// draw them without the app state at hand (`publish`).
#[derive(Clone)]
struct State {
    english: bool,
    size: f32,
    zoom: f32,
    font: Option<String>,
    root: std::path::PathBuf,
    look: Look,
    /// A reader with an outline, a theme and drawn charts.
    premium: bool,
    settings: bool,
}

/// Choices made this frame, applied after the screen is drawn (`settle`).
#[derive(Clone, Default)]
struct Pending {
    step: i8,
    size: Option<f32>,
    zoom: Option<f32>,
    font: Option<Option<Face>>,
    font_settings: bool,
    look: Option<Look>,
    settings: Option<bool>,
}

impl Pending {
    fn any(&self) -> bool {
        self.step != 0
            || self.size.is_some()
            || self.zoom.is_some()
            || self.font.is_some()
            || self.font_settings
            || self.look.is_some()
            || self.settings.is_some()
    }

    /// Adds this frame's choices to any made earlier in the frame.
    fn queue(self, ctx: &egui::Context) {
        if !self.any() {
            return;
        }
        ctx.data_mut(|d| {
            let earlier = d.get_temp_mut_or_default::<Pending>(pending_id());
            if self.step != 0 {
                earlier.step = self.step;
            }
            if self.size.is_some() {
                earlier.size = self.size;
            }
            if self.zoom.is_some() {
                earlier.zoom = self.zoom;
            }
            if self.font.is_some() {
                earlier.font = self.font;
            }
            earlier.font_settings |= self.font_settings;
            if self.look.is_some() {
                earlier.look = self.look;
            }
            if self.settings.is_some() {
                earlier.settings = self.settings;
            }
        });
        ctx.request_repaint();
    }
}

fn state_id() -> egui::Id {
    egui::Id::new("reading-tools-state")
}

fn pending_id() -> egui::Id {
    egui::Id::new("reading-tools-pending")
}

fn screen_id() -> egui::Id {
    egui::Id::new("reading-tools-screen")
}

fn request_id() -> egui::Id {
    egui::Id::new("reading-tools-fullscreen")
}

/// Before the screens draw: the values the tools show.
pub(crate) fn publish(a: &Atlas, ctx: &egui::Context) {
    let state = State {
        english: a.prefs.english,
        size: crate::writing::reading_size::normalize(a.prefs.layout.size),
        zoom: crate::fonts::normalize_zoom(a.prefs.layout.zoom),
        font: a
            .prefs
            .layout
            .fonts
            .reading
            .as_ref()
            .map(|f| f.name.clone()),
        root: a.root.clone(),
        look: Look::of(&a.prefs.layout),
        premium: viewer::focused(a)
            || (a.prefs.page == crate::app::Page::Library && crate::library::view::reading_body(a)),
        settings: a.desk.reading_settings,
    };
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// After the screens draw: applies the size, font and settings choices.
pub(crate) fn settle(a: &mut Atlas, ctx: &egui::Context) {
    let Some(pending) = ctx.data_mut(|d| d.remove_temp::<Pending>(pending_id())) else {
        return;
    };
    if pending.step != 0 {
        viewer::adjust(a, f32::from(pending.step));
    }
    if let Some(face) = pending.font {
        crate::font_settings::set_reading_face(a, ctx, face);
    }
    if pending.font_settings {
        a.desk.reading_settings = false;
        crate::font_settings::open_settings(a);
    }
    if let Some(look) = pending.look {
        if Look::of(&a.prefs.layout) != look {
            look.apply(&mut a.prefs.layout);
            a.persist();
        }
    }
    if let Some(size) = pending.size.map(crate::writing::reading_size::normalize) {
        if a.prefs.layout.size != size {
            a.prefs.layout.size = size;
            a.persist();
        }
    }
    if let Some(zoom) = pending.zoom {
        crate::font_settings::set_zoom(a, ctx, zoom);
    }
    if let Some(open) = pending.settings {
        a.desk.reading_settings = open;
        if open {
            viewer::close_reader_actions(ctx);
        }
    }
    ctx.request_repaint();
}

/// Whether a reading screen was drawn in the last frame, so keys handled
/// before the screen draws (F11) know to go to it.
pub(crate) fn on_screen(ctx: &egui::Context) -> bool {
    let frame = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(screen_id()))
        .is_some_and(|seen| seen + 1 >= frame)
}

/// Asks the reading screen to enter (or leave) full screen on its next frame.
pub(crate) fn request_fullscreen(ctx: &egui::Context) {
    let frame = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(request_id(), frame));
    ctx.request_repaint();
}

/// A request from this frame or the one before; an older one (its screen
/// has gone) is dropped rather than kept for a later screen.
fn take_request(ctx: &egui::Context) -> bool {
    let frame = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.remove_temp::<u64>(request_id()))
        .is_some_and(|asked| asked + 2 >= frame)
}

fn state(ctx: &egui::Context) -> Option<State> {
    ctx.data(|d| d.get_temp::<State>(state_id()))
}

/// A framed bar button at the bar's height.
fn framed(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(label).min_size(vec2(0., CONTROL)),
    )
}

/// One thing a post's bar does: 편집, PDF 열기, 원문 열기 …
pub(crate) struct Action {
    pub label: String,
    pub hint: String,
    pub enabled: bool,
    /// The one main action of the screen, in the accent colour.
    pub main: bool,
    /// The name the UI audit knows the button by, when not its label.
    pub mark: Option<String>,
}

impl Action {
    pub(crate) fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: String::new(),
            enabled: true,
            main: false,
            mark: None,
        }
    }

    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn main(mut self) -> Self {
        self.main = true;
        self
    }

    pub(crate) fn mark(mut self, mark: impl Into<String>) -> Self {
        self.mark = Some(mark.into());
        self
    }

    fn draw(&self, ui: &mut egui::Ui, scrolled: bool) -> bool {
        let response = if self.main {
            ui.add_enabled(
                self.enabled,
                theme::primary_button(ui, &self.label).min_size(vec2(0., CONTROL)),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            framed(ui, self.label.as_str(), self.enabled)
        };
        let response = if self.hint.is_empty() {
            response
        } else {
            response.on_hover_text(&self.hint)
        };
        let name = self.mark.as_deref().unwrap_or(&self.label);
        if scrolled {
            crate::ui_audit::mark_scrolled(ui, &response, name, "button");
        } else {
            crate::ui_audit::mark(ui, &response, name, "button");
        }
        response.clicked()
    }

    /// Room the button takes on the bar, spacing included.
    fn width(&self, ui: &egui::Ui) -> f32 {
        // Measured in the face each is drawn in: the main action in the
        // headline face of theme::primary_button, the rest as plain buttons.
        let font = if self.main {
            theme::title_font(14.)
        } else {
            egui::TextStyle::Button.resolve(ui.style())
        };
        let text = ui.fonts(|f| {
            f.layout_no_wrap(self.label.clone(), font, egui::Color32::WHITE)
                .size()
                .x
        });
        text + 2. * ui.spacing().button_padding.x + ui.spacing().item_spacing.x + 1.
    }
}

/// The bar along the top of a post (see the module's notes).
pub(crate) struct Bar<'a> {
    /// Tells this bar's 더보기 and its measures apart from another's.
    pub id: &'a str,
    /// ‹ 목록 and what it goes back to.
    pub back: Option<(&'a str, &'a str)>,
    pub actions: Vec<Action>,
    /// 삭제 at the end of 더보기, and whether it can be pressed now.
    pub delete: Option<bool>,
    /// The reading tools: off while there is no text yet.
    pub tools: bool,
    /// The post is in full screen now: the button leaves it.
    pub fullscreen: bool,
    /// The caller adds its own entries to 더보기.
    pub more: bool,
}

impl<'a> Bar<'a> {
    pub(crate) fn new(id: &'a str) -> Self {
        Self {
            id,
            back: None,
            actions: Vec::new(),
            delete: None,
            tools: true,
            fullscreen: false,
            more: false,
        }
    }
}

/// What was pressed on the bar this frame.
#[derive(Default, Debug)]
pub(crate) struct Picked {
    pub back: bool,
    /// An action, by its place in `Bar::actions`.
    pub action: Option<usize>,
    pub delete: bool,
    /// 전체 화면 (the button or F11).
    pub fullscreen: bool,
}

/// The post bar: ‹ 목록 and the actions on the left, `extra` after them
/// (a year picker, a review link …), the reading tools and 더보기 on the
/// right. `more` adds the caller's entries to 더보기, above 삭제. Under the
/// bar: the open 더보기 or 읽기 설정, then a hairline.
pub(crate) fn bar<T>(
    ui: &mut egui::Ui,
    target: &mut T,
    bar: Bar<'_>,
    extra: impl FnOnce(&mut T, &mut egui::Ui),
    more: impl FnOnce(&mut T, &mut egui::Ui),
) -> Picked {
    let ctx = ui.ctx().clone();
    let state = state(&ctx);
    let en = state.as_ref().is_some_and(|s| s.english);
    let t = |ko: &'static str, english: &'static str| if en { english } else { ko };
    let extra_id = egui::Id::new(("post-bar-extra", bar.id));
    let overflow_id = egui::Id::new(("post-bar-overflow", bar.id));
    let extra_width = ctx.data(|d| d.get_temp::<f32>(extra_id)).unwrap_or(0.);
    let overflowed = ctx
        .data(|d| d.get_temp::<bool>(overflow_id))
        .unwrap_or(false);
    let has_more = bar.more || bar.delete.is_some() || overflowed;
    let mut picked = Picked::default();
    let mut menu = None;
    let mut shown = bar.actions.len();
    let spacing = ui.spacing().item_spacing;
    ui.spacing_mut().item_spacing.y = 0.;
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = spacing;
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(CONTROL);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if has_more {
                        menu = viewer::reader_actions_button(ui, t("더보기", "More")).inner;
                    }
                    if bar.tools {
                        picked.fullscreen = show(ui, bar.fullscreen);
                    }
                    ui.add_space(6.);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let mut room = ui.available_width() - extra_width;
                        if let Some((label, hint)) = bar.back {
                            let back = framed(ui, label, true);
                            crate::ui_audit::mark(ui, &back, label, "button");
                            back_tooltip(ui, &back, hint);
                            picked.back = back.clicked();
                            room -= back.rect.width() + ui.spacing().item_spacing.x;
                            if !bar.actions.is_empty() {
                                ui.add_space(4.);
                                room -= 4.;
                            }
                        }
                        // Actions in order while they fit; the rest go to 더보기.
                        let mut used = 0.;
                        shown = 0;
                        for action in &bar.actions {
                            let width = action.width(ui);
                            if used + width > room {
                                break;
                            }
                            used += width;
                            shown += 1;
                        }
                        for (index, action) in bar.actions.iter().enumerate().take(shown) {
                            if action.draw(ui, false) {
                                picked.action = Some(index);
                            }
                        }
                        let start = ui.min_rect().right();
                        extra(target, ui);
                        let width = (ui.min_rect().right() - start).max(0.);
                        if (width - extra_width).abs() > 0.5 {
                            ctx.data_mut(|d| d.insert_temp(extra_id, width));
                            ctx.request_repaint();
                        }
                    });
                });
            });
        });
    let overflow = shown < bar.actions.len();
    if overflow != overflowed {
        ctx.data_mut(|d| d.insert_temp(overflow_id, overflow));
        ctx.request_repaint();
    }
    crate::page_kit::rule(ui);
    if let Some(menu) = menu.filter(|_| !picked.back && viewer::reader_actions_open(&ctx)) {
        let _ = viewer::reader_sheet(ui, menu, "리포트 도구 패널", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (index, action) in bar.actions.iter().enumerate().skip(shown) {
                    if action.draw(ui, true) {
                        picked.action = Some(index);
                        viewer::close_reader_menu(ui);
                    }
                }
                if overflow && bar.more {
                    ui.separator();
                }
                more(target, ui);
                if let Some(enabled) = bar.delete {
                    if overflow || bar.more {
                        ui.separator();
                    }
                    let button = ui
                        .add_enabled_ui(enabled, |ui| crate::deletion::text_button(ui, en, false))
                        .inner
                        .on_hover_text(t(
                            "이 글을 지웁니다 · 되돌릴 수 있습니다",
                            "Delete this post (can be undone)",
                        ));
                    crate::ui_audit::mark_scrolled(ui, &button, t("삭제", "Delete"), "button");
                    if button.clicked() {
                        picked.delete = true;
                        viewer::close_reader_menu(ui);
                    }
                }
            });
        });
        crate::page_kit::rule(ui);
    }
    if bar.tools && state.as_ref().is_some_and(|s| s.settings) {
        panel(ui);
        crate::page_kit::rule(ui);
    }
    ui.spacing_mut().item_spacing = spacing;
    picked
}

/// ‹ 목록's tooltip comes a little sooner than others: it says Esc does
/// the same.
fn back_tooltip(ui: &egui::Ui, back: &egui::Response, hint: &str) {
    if !ui.rect_contains_pointer(back.rect) || ui.ctx().memory(|m| m.any_popup_open()) {
        return;
    }
    let remaining = ui.input(|input| {
        0.45 - input
            .pointer
            .time_since_last_movement()
            .min(input.pointer.time_since_last_click())
    });
    if remaining <= 0. {
        egui::show_tooltip_for(ui.ctx(), back.layer_id, back.id, &back.rect, |ui| {
            ui.label(hint);
        });
    } else {
        ui.ctx().request_repaint_after_secs(remaining);
    }
}

/// The card a post is read in: the bar along its top, then the text.
pub(crate) fn card<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    theme::panel(ui)
        .inner_margin(egui::Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui)
        })
        .inner
}

/// The top of a post in its reading column: an optional overline (the
/// source or kind), the title (a link when `hint` says what it opens),
/// the line of details (`details`: dates, chips), then a hairline. Returns
/// true when the title was clicked.
pub(crate) fn heading(
    ui: &mut egui::Ui,
    reading: crate::page_kit::Reading,
    overline: &str,
    title: &str,
    hint: Option<&str>,
    details: impl FnOnce(&mut egui::Ui),
) -> bool {
    if !overline.is_empty() {
        ui.label(theme::overline(ui, overline).color(ui.visuals().hyperlink_color));
        ui.add_space(6.);
    }
    let clicked = match hint {
        Some(hint) => {
            crate::page_kit::link_title(ui, title, reading.display(), hint, "article-title")
                .clicked()
        }
        None => {
            ui.add(egui::Label::new(theme::headline(title, reading.display())).wrap());
            false
        }
    };
    ui.add_space(10.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        details(ui);
    });
    ui.add_space(18.);
    crate::page_kit::rule(ui);
    ui.add_space(22.);
    clicked
}

/// The reading tools, inside a right-to-left row: full screen at the right
/// end, then 읽기 설정 (Aa), then the text size. `fullscreen` says whether
/// the screen is in full screen now (the button then leaves it). Returns
/// true when full screen was asked for (the button or F11): the screen
/// acts on it.
pub(crate) fn show(ui: &mut egui::Ui, fullscreen: bool) -> bool {
    let ctx = ui.ctx().clone();
    let Some(state) = state(&ctx) else {
        return false;
    };
    let frame = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(screen_id(), frame));
    let en = state.english;
    let t = |ko: &'static str, english: &'static str| if en { english } else { ko };
    let mut pending = Pending::default();
    let mut asked = take_request(&ctx);
    // The keys go to the text on any reading screen, before the app's own
    // Ctrl+= (화면 크기) sees them; a field being typed in keeps them.
    if !ctx.wants_keyboard_input() {
        ctx.input_mut(|i| {
            let ctrl = egui::Modifiers::COMMAND;
            if i.consume_key(ctrl, egui::Key::Equals) || i.consume_key(ctrl, egui::Key::Plus) {
                pending.step = 1;
            } else if i.consume_key(ctrl, egui::Key::Minus) {
                pending.step = -1;
            }
        });
    }
    // Ctrl and the wheel likewise: one notch, one size.
    let notches = wheel(&ctx);
    if notches != 0 {
        pending.step = notches;
    }
    let (label, hint) = if fullscreen {
        (t("전체 화면 끝내기", "Exit full screen"), "Esc · F11")
    } else {
        (
            t("전체 화면", "Full screen"),
            t(
                "본문만 화면 가득 읽기 · F11",
                "Read on the whole screen · F11",
            ),
        )
    };
    let full = framed(ui, label, true).on_hover_text(hint);
    crate::ui_audit::mark(ui, &full, label, "button");
    asked |= full.clicked();
    let settings = ui
        .add(
            egui::Button::new(RichText::new("Aa").strong())
                .selected(state.settings)
                .corner_radius(crate::theme::RADIUS_CONTROL)
                .min_size(vec2(CONTROL + 8., CONTROL)),
        )
        .on_hover_text(t(
            "읽기 설정 · 글자 크기, 본문 너비, 화면 크기, 글꼴, 줄 간격",
            "Reading settings: text size, width, zoom, font, line spacing",
        ));
    crate::ui_audit::mark(ui, &settings, t("읽기 설정", "Reading settings"), "button");
    if settings.clicked() {
        pending.settings = Some(!state.settings);
    }
    // 가− 18 가+ as one piece (right to left: + first).
    egui::Frame::new()
        .stroke(ui.visuals().widgets.inactive.bg_stroke)
        .fill(ui.visuals().widgets.inactive.weak_bg_fill)
        .corner_radius(ui.visuals().widgets.inactive.corner_radius)
        .inner_margin(egui::Margin::symmetric(2, 0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let button = |ui: &mut egui::Ui, text: &str, hint: &str| {
                let response = ui
                    .add(
                        egui::Button::new(RichText::new(text).strong())
                            .frame(false)
                            .min_size(vec2(30., CONTROL - 2.)),
                    )
                    .on_hover_text(hint);
                crate::ui_audit::mark(ui, &response, hint, "button");
                response.clicked()
            };
            if button(
                ui,
                "가+",
                t("본문 글자 크게 · Ctrl+=", "Larger text · Ctrl+="),
            ) {
                pending.step = 1;
            }
            let number = ui
                .add_sized(
                    [30., CONTROL - 2.],
                    egui::Button::new(
                        RichText::new(format!("{:.0}", state.size))
                            .color(ui.visuals().weak_text_color()),
                    )
                    .frame(false),
                )
                .on_hover_text(t(
                    "본문 글자 크기 · 모든 글 화면이 함께 씁니다. 누르면 기본 18로 돌아갑니다. Ctrl+마우스 휠로도 바뀝니다.",
                    "Reading text size, shared by every reading screen. Click for the default, 18. Ctrl+wheel changes it too.",
                ));
            crate::ui_audit::mark(
                ui,
                &number,
                t("본문 글자 기본 크기로", "Default text size"),
                "button",
            );
            if number.clicked() {
                pending.size = Some(crate::writing::reading_size::DEFAULT);
            }
            if button(
                ui,
                "가−",
                t("본문 글자 작게 · Ctrl+−", "Smaller text · Ctrl+−"),
            ) {
                pending.step = -1;
            }
        });
    pending.queue(&ctx);
    asked
}

/// Notches the wheel turned with Ctrl held this frame: 1 away from the
/// reader (larger), -1 toward them. A touchpad sends many small steps, which
/// add up to a notch.
pub(crate) fn wheel(ctx: &egui::Context) -> i8 {
    let turned: f32 = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                } if modifiers.command => Some(match unit {
                    egui::MouseWheelUnit::Point => delta.y / 50.,
                    _ => delta.y,
                }),
                _ => None,
            })
            .sum()
    });
    if turned == 0. {
        return 0;
    }
    let id = egui::Id::new("ctrl-wheel-turned");
    ctx.data_mut(|d| {
        let kept = d.get_temp_mut_or_default::<f32>(id);
        // Turning back starts afresh.
        if *kept * turned < 0. {
            *kept = 0.;
        }
        *kept += turned;
        if kept.abs() < 0.99 {
            return 0;
        }
        let way = kept.signum();
        *kept = 0.;
        way as i8
    })
}

/// A slider with its value beside it, long enough to aim with and slim
/// enough to stand in a row of pills.
pub(crate) fn exact(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    ui.scope(|ui| {
        let line = ui.visuals().window_stroke.color;
        let spacing = ui.spacing_mut();
        spacing.slider_width = 180.;
        spacing.slider_rail_height = 4.;
        spacing.interact_size.y = 20.;
        ui.visuals_mut().widgets.inactive.bg_fill = line;
        ui.add(slider)
    })
    .inner
}

/// 본문 너비: the steps, and the exact width to set by hand. Returns true
/// when `look` changed. The same row serves 읽기 설정 and 설정.
pub(crate) fn width_row(ui: &mut egui::Ui, en: bool, look: &mut Look) -> bool {
    let t = |ko: &'static str, english: &'static str| if en { english } else { ko };
    let before = *look;
    let items = [
        t("좁게", "Narrow"),
        t("보통", "Normal"),
        t("넓게", "Wide"),
        t("가득", "Full"),
    ];
    ui.horizontal(|ui| {
        if let Some(pick) = choice(
            ui,
            t("본문 너비", "Text width"),
            &items,
            look.width_choice(),
        ) {
            look.focus = false;
            look.full = pick == WIDTHS.len();
            if let Some(width) = WIDTHS.get(pick) {
                look.width = *width;
            }
        }
        let mut width = if look.full {
            look.width
        } else {
            look.measure()
        };
        let slider = exact(
            ui,
            egui::Slider::new(&mut width, WIDTH_RANGE)
                .step_by(20.)
                .suffix(" px"),
        )
        .on_hover_text(t(
            "한 줄이 차지하는 최대 너비를 직접 정합니다. 화면이 더 좁으면 화면에 맞춥니다.",
            "The longest a line runs. A narrower screen is filled.",
        ));
        crate::ui_audit::mark_scrolled(
            ui,
            &slider,
            t("본문 너비 직접 조절", "Exact text width"),
            "slider",
        );
        if slider.changed() {
            look.focus = false;
            look.full = false;
            look.width = width;
        }
    });
    *look != before
}

/// A small pill switch for one setting. Returns the choice picked.
fn choice(ui: &mut egui::Ui, row: &str, items: &[&str], selected: Option<usize>) -> Option<usize> {
    let mut chosen = None;
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.extreme_bg_color)
        .stroke(visuals.window_stroke)
        .corner_radius(8)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.spacing_mut().button_padding = vec2(10., 2.);
                for (index, label) in items.iter().enumerate() {
                    let on = selected == Some(index);
                    let ink = if on {
                        visuals.strong_text_color()
                    } else {
                        visuals.weak_text_color()
                    };
                    let button = egui::Button::new(RichText::new(*label).size(13.).color(ink))
                        .min_size(vec2(0., 24.))
                        .corner_radius(6);
                    let button = if on {
                        button
                            .fill(visuals.faint_bg_color)
                            .stroke(egui::Stroke::new(1_f32, visuals.window_stroke.color))
                    } else {
                        button
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE)
                    };
                    let response = ui.add(button);
                    crate::ui_audit::mark_scrolled(
                        ui,
                        &response,
                        &format!("{row} {label}"),
                        "button",
                    );
                    if response.clicked() && !on {
                        chosen = Some(index);
                    }
                }
            });
        });
    chosen
}

/// 읽기 설정, opened under the bar by Aa: everything about how a post
/// reads, in one place, applied to every reading screen as it changes.
pub(crate) fn panel(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let Some(state) = state(&ctx) else {
        return;
    };
    let mut pending = Pending::default();
    if !viewer::overlay_visible(&ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        Pending {
            settings: Some(false),
            ..Default::default()
        }
        .queue(&ctx);
        return;
    }
    // On a short window the panel keeps to about a quarter of the room, so
    // the text it changes stays in view under it; the rows scroll.
    let share = if ctx.screen_rect().height() < 760. {
        0.26
    } else {
        0.45
    };
    let height = (ui.available_height() * share).clamp(100., 340.);
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::symmetric(18, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui, &state, &mut pending, height);
        });
    pending.queue(&ctx);
}

/// The settings themselves, for the panel under a post's bar and for an
/// editor's 읽기 설정.
pub(crate) fn settings_contents(ui: &mut egui::Ui, height: f32) {
    let ctx = ui.ctx().clone();
    let Some(state) = state(&ctx) else {
        return;
    };
    // The editors that open them preview a report reader: all of them apply.
    let state = State {
        premium: true,
        ..state
    };
    let mut pending = Pending::default();
    contents(ui, &state, &mut pending, height);
    pending.queue(&ctx);
}

fn contents(ui: &mut egui::Ui, state: &State, pending: &mut Pending, height: f32) {
    let en = state.english;
    let t = |ko: &'static str, english: &'static str| if en { english } else { ko };
    let mut look = state.look;
    ui.horizontal(|ui| {
        let title = ui.label(theme::headline(t("읽기 설정", "Reading settings"), 15.));
        crate::ui_audit::mark(ui, &title, "읽기 설정 패널", "heading");
        ui.label(
            RichText::new(t(
                "모든 글 화면에 함께 적용됩니다",
                "Applies to every reading screen",
            ))
            .size(12.)
            .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = ui.button(t("닫기", "Close")).on_hover_text("Esc");
            crate::ui_audit::mark(ui, &close, "읽기 설정 닫기", "button");
            if close.clicked() {
                pending.settings = Some(false);
            }
            let fonts = ui.button(t("글꼴 관리…", "Manage fonts…")).on_hover_text(t(
                "설정 → 글꼴과 크기: 글꼴 파일 추가와 화면 글꼴",
                "Settings → Fonts: add font files, interface font",
            ));
            crate::ui_audit::mark(ui, &fonts, "글꼴 관리", "button");
            pending.font_settings |= fonts.clicked();
            let reset = ui.button(t("기본값으로", "Defaults"));
            crate::ui_audit::mark(ui, &reset, "읽기 설정 기본값", "button");
            if reset.clicked() {
                look = Look::default();
                pending.size = Some(crate::writing::reading_size::DEFAULT);
                pending.zoom = Some(1.);
            }
        });
    });
    ui.add_space(10.);
    let mut rows: Vec<&'static str> = vec![
        t("글자 크기", "Text size"),
        t("본문 너비", "Text width"),
        t("화면 크기", "Zoom"),
        t("줄 간격", "Line spacing"),
        t("글꼴", "Font"),
    ];
    if state.premium {
        rows.extend([
            t("목차", "Outline"),
            t("읽기 테마", "Theme"),
            t("그래프 크기", "Chart size"),
            t("표 여백", "Table spacing"),
        ]);
    }
    let wide = ui.available_width() >= 1080.;
    egui::ScrollArea::vertical()
        .id_salt("reading-settings-scroll")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("reading-settings-grid")
                .num_columns(if wide { 4 } else { 2 })
                .spacing(vec2(14., 8.))
                .show(ui, |ui| {
                    for (index, row) in rows.iter().enumerate() {
                        let label = ui.label(
                            RichText::new(*row)
                                .size(13.)
                                .color(ui.visuals().weak_text_color()),
                        );
                        crate::ui_audit::mark_scrolled(ui, &label, row, "text");
                        match index {
                            0 => {
                                use crate::writing::reading_size;
                                let mut size = state.size;
                                let slider = exact(
                                    ui,
                                    egui::Slider::new(
                                        &mut size,
                                        reading_size::MIN..=reading_size::MAX,
                                    )
                                    .integer()
                                    .suffix(" px"),
                                );
                                crate::ui_audit::mark_scrolled(
                                    ui,
                                    &slider,
                                    t("본문 글자 크기 직접 조절", "Exact text size"),
                                    "slider",
                                );
                                if slider.changed() {
                                    pending.size = Some(size);
                                }
                            }
                            1 => {
                                width_row(ui, en, &mut look);
                            }
                            2 => {
                                if let Some(zoom) =
                                    crate::font_settings::zoom_controls(ui, en, state.zoom)
                                {
                                    pending.zoom = Some(zoom);
                                }
                            }
                            3 => {
                                let items =
                                    [t("좁게", "Tight"), t("보통", "Normal"), t("넓게", "Loose")];
                                if let Some(pick) =
                                    choice(ui, row, &items, Some(look.line_choice()))
                                {
                                    look.line = LINES[pick];
                                }
                            }
                            4 => font_row(ui, state, pending),
                            5 => {
                                let items =
                                    [t("자동", "Auto"), t("보이기", "Show"), t("숨기기", "Hide")];
                                let on = match look.outline {
                                    None => 0,
                                    Some(true) => 1,
                                    Some(false) => 2,
                                };
                                if let Some(pick) = choice(ui, row, &items, Some(on)) {
                                    look.outline = [None, Some(true), Some(false)][pick];
                                }
                            }
                            6 => {
                                let values = [
                                    ReaderTheme::Studio,
                                    ReaderTheme::Light,
                                    ReaderTheme::Sepia,
                                    ReaderTheme::Dark,
                                ];
                                let items = [
                                    t("앱과 같게", "App"),
                                    t("라이트", "Light"),
                                    t("세피아", "Sepia"),
                                    t("다크", "Dark"),
                                ];
                                let on = values.iter().position(|v| *v == look.theme);
                                if let Some(pick) = choice(ui, row, &items, on) {
                                    look.theme = values[pick];
                                }
                            }
                            7 => {
                                let values = [75, 100, 125, 150];
                                let items = [
                                    t("작게", "Small"),
                                    t("기본", "Normal"),
                                    t("크게", "Large"),
                                    t("아주 크게", "Larger"),
                                ];
                                let on = values.iter().position(|v| *v == look.visuals.chart_scale);
                                if let Some(pick) = choice(ui, row, &items, on) {
                                    look.visuals.chart_scale = values[pick];
                                }
                            }
                            _ => {
                                let values =
                                    [TableSize::Compact, TableSize::Normal, TableSize::Spacious];
                                let items = [
                                    t("조밀", "Compact"),
                                    t("기본", "Normal"),
                                    t("넓게", "Spacious"),
                                ];
                                let on = values.iter().position(|v| *v == look.visuals.table_size);
                                if let Some(pick) = choice(ui, row, &items, on) {
                                    look.visuals.table_size = values[pick];
                                }
                            }
                        }
                        if !wide || index % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            if state.premium {
                ui.add_space(6.);
                egui::CollapsingHeader::new(
                    RichText::new(t("세부 설정", "More settings"))
                        .size(13.)
                        .color(ui.visuals().weak_text_color()),
                )
                .id_salt("reading-settings-detail")
                .show(ui, |ui| {
                    let sliders: [(&mut f32, std::ops::RangeInclusive<f32>, f32, &str, &str); 2] = [
                        (
                            &mut look.gap,
                            8. ..=24.,
                            1.,
                            t("문단 간격", "Paragraph gap"),
                            " px",
                        ),
                        (
                            &mut look.side,
                            180. ..=420.,
                            5.,
                            t("목차 너비", "Outline width"),
                            " px",
                        ),
                    ];
                    for (value, range, step, label, suffix) in sliders {
                        let response = exact(
                            ui,
                            egui::Slider::new(value, range)
                                .step_by(f64::from(step))
                                .text(label)
                                .suffix(suffix),
                        );
                        crate::ui_audit::mark_scrolled(ui, &response, label, "slider");
                    }
                    let chart = exact(
                        ui,
                        egui::Slider::new(&mut look.visuals.chart_maximum, 560..=1920)
                            .step_by(20.)
                            .text(t("그래프 최대 너비", "Chart maximum"))
                            .suffix(" px"),
                    );
                    crate::ui_audit::mark_scrolled(ui, &chart, "그래프 최대 너비", "slider");
                    let table = exact(
                        ui,
                        egui::Slider::new(&mut look.visuals.table_maximum, 600..=1800)
                            .step_by(20.)
                            .text(t("표 최대 너비", "Table maximum"))
                            .suffix(" px"),
                    );
                    crate::ui_audit::mark_scrolled(ui, &table, "표 최대 너비", "slider");
                });
            }
        });
    if look != state.look {
        pending.look = Some(look);
    }
}

/// 글꼴: the reading font, picked from a list that drops down.
fn font_row(ui: &mut egui::Ui, state: &State, pending: &mut Pending) {
    let en = state.english;
    let face = state.font.clone().unwrap_or_else(|| {
        if en {
            "Same as interface".to_owned()
        } else {
            "화면 글꼴과 같게".to_owned()
        }
    });
    let combo = egui::ComboBox::from_id_salt("reading-settings-font")
        .selected_text(face)
        .width(220.)
        .height(380.)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            // A drop-down over a web body hides the body while it is open.
            viewer::mark_overlay(ui.ctx());
            ui.set_min_width(250.);
            if let Some(face) =
                crate::font_settings::reading_font_choices(ui, en, &state.root, state.font.clone())
            {
                pending.font = Some(face);
                ui.memory_mut(|m| m.close_popup());
            }
        });
    crate::ui_audit::mark_scrolled(
        ui,
        &combo.response,
        if en { "Reading font" } else { "본문 글꼴" },
        "combobox",
    );
}

/// Plain text (a feed post, a filing, a report summary, a letter) as
/// Markdown for the full screen reader: each line a paragraph, nothing read
/// as Markdown syntax.
pub(crate) fn plain_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        for ch in line.chars() {
            if matches!(
                ch,
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '$' | '~'
            ) {
                out.push('\\');
            }
            out.push(ch);
        }
        out.push_str("\n\n");
    }
    // A line that starts like a list or a numbered item stays text.
    out.lines()
        .map(|line| {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            if line.starts_with(['-', '+'])
                || (digits > 0 && line[digits..].starts_with(['.', ')']))
            {
                format!("\\{line}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, fullscreen: bool) -> bool {
        let mut asked = false;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 600.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        asked = show(ui, fullscreen);
                    });
                });
            },
        );
        asked
    }

    fn publish_for_test(ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.insert_temp(
                state_id(),
                State {
                    english: false,
                    size: 18.,
                    zoom: 1.,
                    font: None,
                    root: std::path::PathBuf::new(),
                    look: Look::default(),
                    premium: false,
                    settings: false,
                },
            )
        });
    }

    #[test]
    fn keys_queue_the_text_size_and_f11_asks_the_screen_for_full_screen() {
        let ctx = egui::Context::default();
        // With nothing published (a test that draws a screen alone) the tools stay out.
        assert!(!frame(&ctx, vec![], false));
        assert!(!on_screen(&ctx));
        publish_for_test(&ctx);
        assert!(!frame(&ctx, vec![], false));
        assert!(on_screen(&ctx));
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        frame(&ctx, vec![key(egui::Key::Equals)], false);
        let pending = ctx.data(|d| d.get_temp::<Pending>(pending_id())).unwrap();
        assert_eq!(pending.step, 1);
        ctx.data_mut(|d| d.remove_temp::<Pending>(pending_id()));
        frame(&ctx, vec![key(egui::Key::Minus)], false);
        let pending = ctx.data(|d| d.get_temp::<Pending>(pending_id())).unwrap();
        assert_eq!(pending.step, -1);
        // F11 from the app's keys: the screen acts on it in its next frame.
        request_fullscreen(&ctx);
        assert!(frame(&ctx, vec![], false));
        assert!(!frame(&ctx, vec![], true));
        // A request its screen never saw is not kept for a later one.
        request_fullscreen(&ctx);
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |_| {});
        }
        assert!(!frame(&ctx, vec![], false));
    }

    #[test]
    fn one_look_for_every_reader_and_old_reader_settings_carry_over() {
        let mut layout = crate::workspace::Layout::default();
        assert_eq!(Look::of(&layout), Look::default());
        let mut look = Look::of(&layout);
        look.full = true;
        look.line = LINES[2];
        look.apply(&mut layout);
        assert_eq!(layout.reader.width, Width::Maximum);
        assert_eq!(Look::of(&layout).width_choice(), Some(WIDTHS.len()));
        // A width set by hand is no step, and reads as it was set.
        look.full = false;
        look.width = 1240.;
        look.apply(&mut layout);
        assert_eq!(Look::of(&layout).width_choice(), None);
        assert_eq!(Look::of(&layout).measure(), 1240.);
        assert_eq!(Look::of(&layout).line_choice(), 2);
        // The web and outline readers set the same 줄 간격 a little tighter.
        assert!((premium_line(&layout) - 1.9).abs() < 1e-4);
        // A line height chosen in the old reader settings joins the shared one.
        let mut old = crate::workspace::Layout::default();
        old.reader.line_height = Some(1.45);
        viewer::migrate_reader_size(&mut old);
        assert_eq!(old.reader.line_height, None);
        assert!((old.line_spacing - 1.65).abs() < 1e-4);
    }

    #[test]
    fn a_narrow_bar_moves_its_actions_into_more() {
        let ctx = egui::Context::default();
        publish_for_test(&ctx);
        let run = |width: f32| {
            let mut picked = Picked::default();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut bar = Bar::new("test-bar");
                        bar.back = Some(("‹ 목록", "목록"));
                        bar.actions = ["편집", "Markdown 복사", "전체 편집기", "원문 열기"]
                            .into_iter()
                            .map(Action::new)
                            .collect();
                        picked = bar_for_test(ui, bar);
                    });
                },
            );
            ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("post-bar-overflow", "test-bar"))))
                .unwrap_or(false)
        };
        assert!(!run(1400.));
        assert!(!run(1400.));
        assert!(run(560.));
        assert!(run(560.));
    }

    fn bar_for_test(ui: &mut egui::Ui, bar: Bar<'_>) -> Picked {
        super::bar(ui, &mut (), bar, |_, _| {}, |_, _| {})
    }

    #[test]
    fn plain_text_reads_as_paragraphs_with_no_markdown() {
        let text =
            "# 제목 아님\n- 목록 아님\n1. 번호 아님\n*강조 아님*\n\n둘째 문단 [링크 아님](x)";
        let md = plain_markdown(text);
        let events: Vec<_> = pulldown_cmark::Parser::new(&md)
            .filter(|e| matches!(e, pulldown_cmark::Event::Start(_)))
            .collect();
        assert!(events.iter().all(|e| matches!(
            e,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Paragraph)
        )));
        assert_eq!(events.len(), 5);
        assert!(md.contains("둘째 문단"));
    }
}

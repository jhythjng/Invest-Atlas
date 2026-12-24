/// The widest a page runs: the room a 4K screen at 150 % leaves beside
/// the sidebar, so a page fills it and stops short of absurd lines at 100 %.
pub(crate) const WORKSPACE_WIDTH: f32 = 2560.;
/// A company page, which has no side panel, spreads wider.
pub(crate) const COMPANY_WIDTH: f32 = 2880.;

pub(crate) fn constrain(ui: &mut egui::Ui, maximum: f32) {
    ui.set_width(ui.available_width().min(maximum));
}

pub(crate) fn workspace<R>(
    ui: &mut egui::Ui,
    maximum: f32,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let mut rect = ui.available_rect_before_wrap();
    rect.set_width(rect.width().min(maximum));
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_width(rect.width());
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            contents(ui)
        },
    )
    .inner
}

/// A page column: as wide as `maximum` at most and centred in the room
/// left over, so a 4K window keeps even margins on both sides instead of an
/// empty strip on the right. The toolbar ends at [`page_edge`], the edge of
/// the widest column, so its buttons stay put when a narrower page opens.
pub(crate) fn page<R>(
    ui: &mut egui::Ui,
    maximum: f32,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let mut rect = ui.available_rect_before_wrap();
    let edge = rect.right() - (rect.width() - maximum.max(WORKSPACE_WIDTH)).max(0.) / 2.;
    let spare = (rect.width() - maximum).max(0.);
    rect.min.x += spare / 2.;
    rect.set_width(rect.width().min(maximum));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx()
        .data_mut(|data| data.insert_temp(page_edge_id(), (pass, edge)));
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_width(rect.width());
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            contents(ui)
        },
    )
    .inner
}

fn page_edge_id() -> egui::Id {
    egui::Id::new("page-column-edge")
}

/// The right edge of the widest page column in the last pass, if a page
/// column was drawn then.
pub(crate) fn page_edge(ctx: &egui::Context) -> Option<f32> {
    let (pass, right) = ctx.data(|data| data.get_temp::<(u64, f32)>(page_edge_id()))?;
    (pass + 2 >= ctx.cumulative_pass_nr()).then_some(right)
}

use crate::domain::Kind;
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke, TextStyle,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Theme {
    Studio,
    #[default]
    ProfessionalDark,
    ProfessionalLight,
    Graphite,
    Midnight,
    Paper,
    Oled,
}

impl Theme {
    pub const ALL: [Self; 7] = [
        Self::ProfessionalDark,
        Self::ProfessionalLight,
        Self::Studio,
        Self::Paper,
        Self::Graphite,
        Self::Midnight,
        Self::Oled,
    ];

    pub fn is_dark(self) -> bool {
        matches!(
            self,
            Self::ProfessionalDark | Self::Graphite | Self::Midnight | Self::Oled
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::ProfessionalDark => "Professional Dark",
            Self::ProfessionalLight => "Professional Light",
            Self::Graphite => "Graphite",
            Self::Midnight => "Midnight",
            Self::Paper => "Paper",
            Self::Oled => "OLED Black",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub surface: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub selection: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub accent: Color32,
    pub rail: Color32,
    pub muted: Color32,
    pub positive: Color32,
    pub negative: Color32,
    /// Light tone the sidebar mixes into its own colour for hover and fills.
    pub rail_tint: Color32,
    /// Sidebar indicator, focus ring and active icon colour.
    pub rail_accent: Color32,
    /// Sidebar text colour.
    pub rail_ink: Color32,
}

pub fn palette(theme: Theme) -> Palette {
    let [canvas, surface, control, hover, selection, line, ink, accent, rail] = match theme {
        // Graphite canvas, ivory ink and a champagne accent: the default
        // dark theme reads like a private-banking terminal.
        Theme::ProfessionalDark => [
            0x0E1014, 0x16191F, 0x1D2128, 0x252A33, 0x37322A, 0x272C35, 0xEEE9E0, 0xD4B57C,
            0x0A0B0E,
        ],
        // Ivory paper, espresso ink and a bronze accent.
        Theme::ProfessionalLight => [
            0xF5F3EE, 0xFFFFFF, 0xEEEBE4, 0xE7E2D8, 0xEFE4CF, 0xE0DACF, 0x1C1A17, 0x7A5A20,
            0x16171B,
        ],
        Theme::Studio => [
            0xEDF2F8, 0xFFFFFF, 0xE9EFF8, 0xE2EBFA, 0xDBE8FF, 0xD5DFED, 0x182944, 0x254EBB,
            0x192D4B,
        ],
        Theme::Paper => [
            0xF3F1ED, 0xFFFDFA, 0xF0EBE2, 0xEAE6F5, 0xE8DFF5, 0xDDD7CE, 0x282337, 0x574189,
            0x352D48,
        ],
        Theme::Graphite => [
            0x232D3D, 0x2D394A, 0x3A485E, 0x42546E, 0x394F76, 0x43536A, 0xF3F7FF, 0xC6DBFF,
            0x19263C,
        ],
        Theme::Midnight => [
            0x1C2750, 0x263663, 0x324673, 0x3C5084, 0x405587, 0x465A84, 0xF1F5FF, 0xD3DCFF,
            0x152042,
        ],
        Theme::Oled => [
            0x000000, 0x0E0F12, 0x17191D, 0x202329, 0x2E2A22, 0x22252B, 0xF2EEE6, 0xD6B87F,
            0x000000,
        ],
    };
    let warm = matches!(
        theme,
        Theme::ProfessionalDark | Theme::ProfessionalLight | Theme::Oled
    );
    let (muted, positive, negative) = match (warm, theme.is_dark()) {
        (true, true) => (0xA19B91, 0x7DC4A2, 0xE58C8E),
        (true, false) => (0x655F55, 0x1D7552, 0xA4363B),
        (false, true) => (0xA3AFBF, 0x72C9AA, 0xF18A92),
        (false, false) => (0x526174, 0x08795F, 0xA52E40),
    };
    let [rail_tint, rail_accent, rail_ink] = if warm {
        [0xCFC6B6, 0xD9BC84, 0xEFEAE1]
    } else {
        [0x9CB8EF, 0xA7C3FF, 0xEDF3FF]
    };
    Palette {
        canvas: rgb(canvas),
        surface: rgb(surface),
        control: rgb(control),
        hover: rgb(hover),
        selection: rgb(selection),
        line: rgb(line),
        ink: rgb(ink),
        accent: rgb(accent),
        rail: rgb(rail),
        muted: rgb(muted),
        positive: rgb(positive),
        negative: rgb(negative),
        rail_tint: rgb(rail_tint),
        rail_accent: rgb(rail_accent),
        rail_ink: rgb(rail_ink),
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions(system_fallback(), &Chosen::default()));
}

/// The family that reading surfaces (documents, reports, letters, posts)
/// set their text in: the reading font when one is chosen, else the
/// interface font.
pub const READING: &str = "reading";

pub fn reading_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(READING.into()))
}

/// Fonts the user chose, already read from disk.
#[derive(Default)]
pub struct Chosen {
    pub ui: Option<crate::fonts::Loaded>,
    pub reading: Option<crate::fonts::Loaded>,
}

/// Installs the user's font choice, once per change. A font that cannot be
/// read is left out for Pretendard, and `crate::fonts::problem` says why.
/// The name of the face body text is set in, when one was chosen (the
/// reading face, else the interface face), for a web page to ask for.
#[cfg_attr(
    not(any(windows, all(target_os = "linux", feature = "embedded-webkit"))),
    allow(dead_code)
)]
pub(crate) fn reading_face(ctx: &egui::Context) -> Option<String> {
    let installed = ctx.data(|d| {
        d.get_temp::<(crate::fonts::Choice, std::path::PathBuf)>(egui::Id::new(
            "installed-font-choice",
        ))
    })?;
    let choice = installed.0;
    choice.reading.or(choice.ui).map(|face| face.name)
}

pub fn install_choice(ctx: &egui::Context, choice: &crate::fonts::Choice, root: &std::path::Path) {
    let key = egui::Id::new("installed-font-choice");
    let wanted = (choice.clone(), root.to_path_buf());
    if ctx
        .data(|d| d.get_temp::<(crate::fonts::Choice, std::path::PathBuf)>(key))
        .is_some_and(|installed| installed == wanted)
    {
        return;
    }
    let mut problems = Vec::new();
    let mut load = |face: &Option<crate::fonts::Face>, what: &str| {
        face.as_ref().and_then(|face| {
            crate::fonts::load(face, root)
                .map_err(|why| {
                    problems.push(format!(
                        "{what} '{}': {why}. 기본 글꼴로 표시합니다.",
                        face.name
                    ))
                })
                .ok()
        })
    };
    let chosen = Chosen {
        ui: load(&choice.ui, "화면 글꼴"),
        reading: load(&choice.reading, "본문 글꼴"),
    };
    crate::fonts::set_problem((!problems.is_empty()).then(|| problems.join("\n")));
    ctx.set_fonts(font_definitions(system_fallback(), &chosen));
    ctx.data_mut(|d| d.insert_temp(key, wanted));
}

/// Names of the system font that draws what the bundled fonts lack.
const FALLBACK: &str = "system-hanja";
const FALLBACK_BOLD: &str = "system-hanja-bold";

/// Malgun Gothic regular and bold from the Windows fonts folder.
struct Fallback {
    regular: Vec<u8>,
    bold: Option<Vec<u8>>,
}

/// The bundled Pretendard faces first, then egui's own, then `fallback`
/// last, so it only draws what the others lack: the hanja in headlines
/// (美 · 中 · 北 …) and other CJK characters.
fn font_definitions(fallback: Option<&'static Fallback>, chosen: &Chosen) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let regular = include_bytes!("../assets/fonts/Pretendard-Regular.otf");
    let semibold = include_bytes!("../assets/fonts/Pretendard-SemiBold.otf");
    for (name, data) in [
        ("studio", regular.as_slice()),
        ("studio-semibold", semibold.as_slice()),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
    }
    let mut proportional = fonts
        .families
        .remove(&FontFamily::Proportional)
        .unwrap_or_default();
    proportional.insert(0, "studio".into());
    let mut display = proportional.clone();
    display[0] = "studio-semibold".into();
    // A chosen font goes first; Pretendard stays behind it for any letter it
    // lacks. Titles use its heavier face, or its regular one when it has none.
    if let Some(ui) = &chosen.ui {
        let bold = ui.bold.as_ref().unwrap_or(&ui.regular);
        for (name, (data, index)) in [("chosen", &ui.regular), ("chosen-bold", bold)] {
            let mut font = FontData::from_owned(data.clone());
            font.index = *index;
            fonts.font_data.insert(name.into(), font.into());
        }
        proportional.insert(0, "chosen".into());
        display.insert(0, "chosen-bold".into());
    }
    let mut reading = proportional.clone();
    if let Some(body) = &chosen.reading {
        let (data, index) = &body.regular;
        let mut font = FontData::from_owned(data.clone());
        font.index = *index;
        fonts.font_data.insert("chosen-reading".into(), font.into());
        reading.insert(0, "chosen-reading".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("studio-semibold".into()), display);
    fonts
        .families
        .insert(FontFamily::Name(READING.into()), reading);
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("studio".into());
    if let Some(fallback) = fallback {
        let bold = fallback.bold.as_deref().unwrap_or(&fallback.regular);
        for (name, data) in [
            (FALLBACK, fallback.regular.as_slice()),
            (FALLBACK_BOLD, bold),
        ] {
            fonts
                .font_data
                .insert(name.into(), FontData::from_static(data).into());
        }
        for (family, name) in [
            (FontFamily::Proportional, FALLBACK),
            (FontFamily::Monospace, FALLBACK),
            (FontFamily::Name("studio-semibold".into()), FALLBACK_BOLD),
            (FontFamily::Name(READING.into()), FALLBACK),
        ] {
            fonts.families.entry(family).or_default().push(name.into());
        }
    }
    fonts
}

/// Malgun Gothic, read once per run; none off Windows or when it is missing.
fn system_fallback() -> Option<&'static Fallback> {
    static CACHE: std::sync::OnceLock<Option<Fallback>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| fonts_folder().and_then(|dir| fallback_from(&dir)))
        .as_ref()
}

fn fonts_folder() -> Option<std::path::PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(|dir| std::path::PathBuf::from(dir).join("Fonts"))
}

fn fallback_from(dir: &std::path::Path) -> Option<Fallback> {
    Some(Fallback {
        regular: hanja_font(&dir.join("malgun.ttf"))?,
        bold: hanja_font(&dir.join("malgunbd.ttf")),
    })
}

/// A font file only when it reads as egui reads fonts and draws hanja, so a
/// missing, old or damaged file is passed over instead of stopping the app.
fn hanja_font(path: &std::path::Path) -> Option<Vec<u8>> {
    use ab_glyph::Font;
    let data = std::fs::read(path).ok()?;
    let usable = ab_glyph::FontRef::try_from_slice(&data).is_ok_and(|font| {
        font.units_per_em()
            .is_some_and(|units| (16.0..=16384.0).contains(&units))
            && font.glyph_id('美').0 != 0
    });
    usable.then_some(data)
}

pub fn headline(text: impl Into<String>, size: f32) -> RichText {
    // Display sizes are set slightly tighter, as in print typography.
    let tracking = if size >= 18. { -size * 0.012 } else { 0. };
    RichText::new(text)
        .font(title_font(size))
        .extra_letter_spacing(tracking)
}

pub fn title_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("studio-semibold".into()))
}

pub fn apply(ctx: &egui::Context, size: f32, theme: Theme, custom_accent: Option<[u8; 3]>) {
    let colors = palette(theme);
    let dark = theme.is_dark();
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let requested = custom_accent.map_or(colors.accent, |[r, g, b]| Color32::from_rgb(r, g, b));
    let accent = readable_accent(requested, colors);
    visuals.panel_fill = colors.canvas;
    visuals.window_fill = colors.surface;
    if dark {
        visuals.warn_fg_color = rgb(0xE2A85C);
    } else {
        visuals.warn_fg_color = rgb(0x845314);
    }
    visuals.faint_bg_color = colors.control;
    // Inputs sit a shade below the panels they are placed on.
    visuals.extreme_bg_color = if dark {
        mix(colors.canvas, colors.surface, 0.45)
    } else {
        colors.surface
    };
    visuals.code_bg_color = colors.control;
    visuals.selection.bg_fill = colors.selection;
    visuals.selection.stroke = Stroke::new(1_f32, accent);
    visuals.hyperlink_color = accent;
    visuals.window_stroke = Stroke::new(1_f32, colors.line);
    visuals.window_corner_radius = egui::CornerRadius::same(RADIUS_WINDOW);
    visuals.menu_corner_radius = egui::CornerRadius::same(RADIUS_PANEL);
    let shadow = Color32::from_black_alpha(if dark { 140 } else { 36 });
    visuals.window_shadow = egui::Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: shadow,
    };
    visuals.popup_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: shadow,
    };
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, colors.line);
    visuals.widgets.noninteractive.fg_stroke.color = colors.ink;
    // Weak text fades toward this colour; use the canvas so muted labels keep
    // the theme's warm or cool undertone.
    visuals.widgets.noninteractive.weak_bg_fill = colors.canvas;
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(RADIUS_CONTROL);
    visuals.error_fg_color = colors.negative;
    // Hairline edges give controls a crisp, tailored outline; hovering lifts
    // the edge toward the ink colour instead of flooding the fill.
    let edge = mix(colors.line, colors.control, 0.15);
    for (widget, fill, stroke) in [
        (&mut visuals.widgets.inactive, colors.control, edge),
        (
            &mut visuals.widgets.hovered,
            colors.hover,
            mix(colors.line, colors.ink, 0.22),
        ),
        (&mut visuals.widgets.active, colors.selection, accent),
        (
            &mut visuals.widgets.open,
            colors.selection,
            mix(colors.line, accent, 0.5),
        ),
    ] {
        widget.corner_radius = egui::CornerRadius::same(RADIUS_CONTROL);
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.fg_stroke.color = colors.ink;
        widget.bg_stroke = Stroke::new(1_f32, stroke);
        widget.expansion = 0.;
    }
    visuals.widgets.inactive.fg_stroke.color = mix(colors.ink, colors.muted, 0.12);
    visuals.slider_trailing_fill = true;
    ctx.style_mut(|style| {
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8., 8.);
        style.spacing.button_padding = egui::vec2(8., 4.);
        style.spacing.interact_size.y = 30.;
        // Menus hold rows of the taller control height; keep short option
        // lists (up to about seven items) fully visible without scrolling.
        style.spacing.combo_height = 300.;
        style.spacing.window_margin = egui::Margin::same(18);
        style.spacing.menu_margin = egui::Margin::same(8);
        for ty in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(ty, FontId::proportional(size));
        }
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional((size - 1.).max(11.)));
        style
            .text_styles
            .insert(TextStyle::Heading, title_font(size + 13.));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(size));
    });
}

/// Corner radius of buttons, inputs and menus' rows.
pub const RADIUS_CONTROL: u8 = 7;
/// Corner radius of cards and menus.
pub const RADIUS_PANEL: u8 = 12;
/// Corner radius of windows and dialogs.
pub const RADIUS_WINDOW: u8 = 14;

fn readable_accent(mut accent: Color32, colors: Palette) -> Color32 {
    for _ in 0..10 {
        if [
            colors.canvas,
            colors.surface,
            colors.hover,
            colors.selection,
        ]
        .iter()
        .all(|surface| contrast(accent, *surface) >= 4.5)
        {
            return accent;
        }
        accent = mix(accent, colors.ink, 0.20);
    }
    colors.ink
}

/// Blend `amount` (0–1) of `toward` into `base`.
pub fn tint(base: Color32, toward: Color32, amount: f32) -> Color32 {
    mix(base, toward, amount)
}

fn mix(from: Color32, to: Color32, weight: f32) -> Color32 {
    let blend = |start: u8, end: u8| {
        (f32::from(start) * (1. - weight) + f32::from(end) * weight).round() as u8
    };
    Color32::from_rgb(
        blend(from.r(), to.r()),
        blend(from.g(), to.g()),
        blend(from.b(), to.b()),
    )
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |c: Color32| {
        let rgb = egui::Rgba::from(c);
        rgb.r() * 0.2126 + rgb.g() * 0.7152 + rgb.b() * 0.0722
    };
    let (first, second) = (luminance(a), luminance(b));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn single_line(
    ui: &egui::Ui,
    area: egui::Rect,
    text: impl Into<String>,
    font: FontId,
    ink: Color32,
) {
    let mut job = egui::text::LayoutJob::simple(text.into(), font, ink, area.width().max(0.));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let galley = painter.layout_job(job);
    painter.galley(area.min, galley, ink);
}

pub fn panel(ui: &egui::Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.window_fill)
        .stroke(visuals.window_stroke)
        .corner_radius(RADIUS_PANEL)
        .inner_margin(18)
        .shadow(egui::Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(if visuals.dark_mode { 60 } else { 12 }),
        })
}

/// The labels of a chart drawn in the app: the interface's small text, never
/// under 12.
pub fn chart_font(ui: &egui::Ui) -> FontId {
    let small = ui.style().text_styles.get(&TextStyle::Small);
    FontId::proportional(small.map_or(13., |font| font.size).max(12.))
}

/// Small, letter-spaced label that names a section or a figure, set in the
/// muted ink so the value or heading below it carries the weight.
pub fn overline(ui: &egui::Ui, text: impl Into<String>) -> RichText {
    let size = (ui.text_style_height(&TextStyle::Small) - 2.).clamp(12., 14.);
    RichText::new(text)
        .font(title_font(size))
        .extra_letter_spacing(0.6)
        .color(ui.visuals().weak_text_color())
}

/// Underlined page tab: the current tab is set in ink with an accent rule,
/// the others in the muted colour.
pub fn tab(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let ink = if selected {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let response = ui.add(
        egui::Button::new(headline(text, 14.).color(ink))
            .frame(false)
            .min_size(egui::vec2(0., 30.)),
    );
    let rect = response.rect;
    let painter = ui.painter();
    if selected {
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + 6., rect.bottom() - 2.),
                egui::pos2(rect.right() - 6., rect.bottom()),
            ),
            1.,
            ui.visuals().hyperlink_color,
        );
    } else if response.hovered() {
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + 6., rect.bottom() - 1.),
                egui::pos2(rect.right() - 6., rect.bottom()),
            ),
            1.,
            ui.visuals().widgets.hovered.bg_stroke.color,
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            RADIUS_CONTROL,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, text));
    response
}

pub fn rail_style(ui: &mut egui::Ui, theme: Theme) {
    let colors = palette(theme);
    let rail = colors.rail;
    let tint = colors.rail_tint;
    let v = ui.visuals_mut();
    v.dark_mode = true;
    v.panel_fill = rail;
    v.window_fill = mix(rail, tint, 0.10);
    v.hyperlink_color = colors.rail_accent;
    v.override_text_color = None;
    v.widgets.noninteractive.fg_stroke.color = colors.rail_ink;
    v.widgets.noninteractive.weak_bg_fill = rail;
    v.widgets.noninteractive.bg_stroke.color = mix(rail, tint, 0.16);
    v.selection.bg_fill = mix(rail, tint, 0.11);
    v.selection.stroke = Stroke::new(1_f32, colors.rail_accent);
    for (widget, amount) in [
        (&mut v.widgets.inactive, 0.07),
        (&mut v.widgets.hovered, 0.13),
        (&mut v.widgets.active, 0.18),
        (&mut v.widgets.open, 0.11),
    ] {
        let fill = mix(rail, tint, amount);
        widget.weak_bg_fill = fill;
        widget.bg_fill = fill;
        widget.fg_stroke.color = colors.rail_ink;
        widget.bg_stroke = Stroke::NONE;
    }
    v.widgets.inactive.fg_stroke.color = mix(colors.rail_ink, rail, 0.22);
    v.widgets.active.bg_stroke = Stroke::new(1_f32, colors.rail_accent);
    v.extreme_bg_color = mix(rail, tint, 0.06);
}

pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let response = ui.add(primary_button(ui, text));
    crate::ui_audit::mark(ui, &response, text, "button");
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Primary button that starts a new item of the page; `label` names what it
/// creates (＋ 새 일기, ＋ 새 리서치 …).
pub(crate) fn new_record(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(enabled, primary_button(ui, label));
    crate::ui_audit::mark(ui, &response, label, "button");
    response
}

/// Readable text colour on a filled shape of `fill`.
pub fn ink_on(fill: Color32) -> Color32 {
    if contrast(fill, Color32::WHITE) >= 4.5 {
        Color32::WHITE
    } else {
        rgb(0x17140E)
    }
}

pub fn primary_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let fill = ui.visuals().hyperlink_color;
    let ink = ink_on(fill);
    egui::Button::new(headline(text, 14.).color(ink))
        .fill(fill)
        .stroke(Stroke::new(1_f32, mix(fill, Color32::WHITE, 0.18)))
        .min_size(egui::vec2(0., 30.))
}

/// Single-line input with the shared control height and a vertically centred
/// hint, so search boxes line up with the buttons and menus beside them.
pub fn field(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .margin(egui::vec2(10., 5.))
        .min_size(egui::vec2(0., FIELD_HEIGHT))
        .vertical_align(egui::Align::Center)
}

pub const FIELD_HEIGHT: f32 = 30.;

/// Multi-line input with the same inset as `field`.
pub fn area(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text).margin(egui::vec2(10., 7.))
}

/// `ui.checkbox` in the app's look; every checkbox goes through here.
pub fn check(
    ui: &mut egui::Ui,
    on: &mut bool,
    label: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.add(Check::new(on, label))
}

/// A checkbox drawn as a square with an edge that shows on every panel, and
/// filled with the accent when ticked. egui's own takes the buttons' fill and
/// radius, which leaves it a faint disc on this theme.
pub struct Check<'a> {
    on: &'a mut bool,
    label: egui::WidgetText,
}

impl<'a> Check<'a> {
    /// Side of the box.
    const BOX: f32 = 16.;

    pub fn new(on: &'a mut bool, label: impl Into<egui::WidgetText>) -> Self {
        Self {
            on,
            label: label.into(),
        }
    }
}

impl egui::Widget for Check<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let Self { on, label } = self;
        let gap = 7.;
        let height = ui.spacing().interact_size.y;
        let (galley, size) = if label.is_empty() {
            // Beside a row's text, not a line of its own: small enough for
            // the slot a list keeps for it, or it would sit off its middle.
            (None, egui::Vec2::splat(Self::BOX + 4.))
        } else {
            let room = (ui.available_width() - Self::BOX - gap).max(1.);
            let galley = label.into_galley(ui, None, room, TextStyle::Button);
            let size = egui::vec2(
                Self::BOX + gap + galley.size().x,
                galley.size().y.max(height),
            );
            (Some(galley), size)
        };
        let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                ui.is_enabled(),
                *on,
                galley.as_ref().map_or("", |galley| galley.text()),
            )
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let visuals = ui.visuals();
        let accent = visuals.hyperlink_color;
        let lit = response.hovered() || response.has_focus();
        let square = egui::Rect::from_center_size(
            egui::pos2(
                if galley.is_some() {
                    rect.left() + Self::BOX / 2.
                } else {
                    rect.center().x
                },
                rect.center().y,
            ),
            egui::Vec2::splat(Self::BOX),
        );
        let (fill, edge) = if *on {
            (accent, accent)
        } else {
            let ink = visuals.weak_text_color();
            let edge = if lit {
                accent
            } else {
                mix(visuals.window_fill, ink, 0.62)
            };
            (visuals.extreme_bg_color, edge)
        };
        let painter = ui.painter();
        painter.rect(
            square,
            4.,
            fill,
            Stroke::new(1_f32, edge),
            egui::StrokeKind::Inside,
        );
        if response.has_focus() {
            painter.rect_stroke(
                square.expand(2.),
                6.,
                visuals.selection.stroke,
                egui::StrokeKind::Outside,
            );
        }
        if *on {
            let at = |x: f32, y: f32| square.min + egui::vec2(x, y) * (Self::BOX / 16.);
            painter.line(
                vec![at(4., 8.4), at(7., 11.2), at(12., 5.2)],
                Stroke::new(1.8_f32, ink_on(fill)),
            );
        }
        if let Some(galley) = galley {
            let at = egui::pos2(square.right() + gap, rect.center().y - galley.size().y / 2.);
            painter.galley(at, galley, ui.style().interact(&response).text_color());
        }
        response
    }
}

pub fn kind_colors(kind: Kind, dark: bool) -> (Color32, Color32) {
    let (ink, light, night, night_ink) = match kind {
        Kind::Journal => (0x2F4F86, 0xE9EEF6, 0x232C3B, 0xB9CBEA),
        Kind::Review => (0x5E4683, 0xF0EBF5, 0x2B2536, 0xD6C6EC),
        Kind::Thesis => (0x1F6650, 0xE4F0EA, 0x1E2E29, 0xA9DCC6),
        Kind::Note | Kind::Macro => (0x23606A, 0xE3EFF0, 0x1E2C30, 0xAED8DD),
        Kind::Decision => (0x84483A, 0xF5EAE5, 0x33262A, 0xEEC4B6),
        Kind::Event | Kind::Industry => (0x72561F, 0xF4EEDF, 0x302A1F, 0xE6D09E),
    };
    if dark {
        (rgb(night), rgb(night_ink))
    } else {
        (rgb(light), rgb(ink))
    }
}

pub fn kind_label(ui: &mut egui::Ui, kind: Kind, text: &str) {
    let (background, ink) = kind_colors(kind, ui.visuals().dark_mode);
    egui::Frame::new()
        .fill(background)
        .stroke(Stroke::new(1_f32, mix(background, ink, 0.18)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| ui.label(headline(text, 12.).color(ink)));
}

pub fn icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../assets/atlas.rgba").to_vec(),
        width: 64,
        height: 64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the fonts made from `fallback` have a glyph for each character.
    fn draws(fallback: Option<&'static Fallback>, text: &str) -> [bool; 2] {
        let ctx = egui::Context::default();
        ctx.set_fonts(font_definitions(fallback, &Chosen::default()));
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        [FontId::proportional(14.), title_font(19.)]
            .map(|font| ctx.fonts(|fonts| fonts.has_glyphs(&font, text)))
    }

    #[test]
    fn the_bundled_fonts_alone_have_no_hanja() {
        assert_eq!(draws(None, "가나다 ABC 123"), [true, true]);
        assert_eq!(draws(None, "美"), [false, false]);
    }

    /// A sign the fonts lack is drawn as an empty box.
    #[test]
    fn the_bundled_fonts_draw_every_sign_in_the_interface() {
        fn files(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.ends_with("ui_audit") {
                    // Its signs go to report files, not to the screen.
                } else if path.is_dir() {
                    files(&path, found);
                } else if path.extension().is_some_and(|kind| kind == "rs") {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        files(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        let ctx = egui::Context::default();
        ctx.set_fonts(font_definitions(None, &Chosen::default()));
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let font = FontId::proportional(14.);
        let mut missing = std::collections::BTreeSet::new();
        for path in found {
            let source = std::fs::read_to_string(&path).unwrap();
            let code = source
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"));
            for sign in code.flat_map(str::chars) {
                // Arrows, technical and geometric signs, symbols and dingbats.
                if ('\u{2190}'..='\u{27bf}').contains(&sign)
                    && !ctx.fonts(|fonts| fonts.has_glyph(&font, sign))
                {
                    missing.insert((sign, path.file_name().map(|name| name.to_owned())));
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn a_missing_broken_or_hanja_less_font_is_passed_over() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(fallback_from(dir.path()).is_none());
        std::fs::write(dir.path().join("malgun.ttf"), b"not a font")?;
        assert!(fallback_from(dir.path()).is_none());
        // A real font without hanja is no help either.
        std::fs::write(
            dir.path().join("malgun.ttf"),
            include_bytes!("../assets/fonts/Pretendard-Regular.otf"),
        )?;
        assert!(fallback_from(dir.path()).is_none());
        Ok(())
    }

    /// Every Windows since 8 ships Malgun Gothic with hanja.
    #[cfg(windows)]
    #[test]
    fn windows_draws_hanja_with_malgun_gothic() {
        let fallback = system_fallback();
        assert!(fallback.is_some(), "Malgun Gothic was not read");
        assert_eq!(draws(fallback, "美 中 北 연준 ABC"), [true, true]);
    }

    #[test]
    fn custom_accents_remain_readable_on_studio_surfaces() {
        for theme in Theme::ALL {
            let colors = palette(theme);
            for candidate in [
                colors.accent,
                Color32::BLACK,
                Color32::WHITE,
                colors.selection,
                Color32::YELLOW,
            ] {
                let accent = readable_accent(candidate, colors);
                for background in [
                    colors.canvas,
                    colors.surface,
                    colors.hover,
                    colors.selection,
                ] {
                    assert!(contrast(accent, background) >= 4.5, "{theme:?}");
                }
            }
        }
    }
}

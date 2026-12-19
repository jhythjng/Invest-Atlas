use eframe::egui::{self, TextStyle};

pub(crate) const MIN: f32 = 14.;
pub(crate) const MAX: f32 = 28.;
pub(crate) const DEFAULT: f32 = 18.;

pub(crate) fn normalize(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(MIN, MAX)
    } else {
        DEFAULT
    }
}

/// Body text in the reading font (the interface font unless one is chosen).
/// Headings keep the title face, so a 명조 body still reads under 고딕 titles.
fn reading_family(ui: &mut egui::Ui) {
    let family = egui::FontFamily::Name(crate::theme::READING.into());
    if !ui.fonts(|f| f.families().contains(&family)) {
        return;
    }
    for style in [TextStyle::Body, TextStyle::Small] {
        if let Some(font) = ui.style_mut().text_styles.get_mut(&style) {
            if font.family == egui::FontFamily::Proportional {
                font.family = family.clone();
            }
        }
    }
}

pub(crate) fn apply(ui: &mut egui::Ui, size: f32) {
    let size = normalize(size);
    for (style, points) in [
        (TextStyle::Body, size),
        (TextStyle::Small, size - 2.),
        (TextStyle::Heading, (size + 10.).clamp(26., 36.)),
        (TextStyle::Monospace, size - 1.),
    ] {
        let mut font = style.resolve(ui.style());
        font.size = points;
        ui.style_mut().text_styles.insert(style, font);
    }
    reading_family(ui);
    ui.spacing_mut().item_spacing.y = 6.;
}

pub(crate) fn apply_premium(ui: &mut egui::Ui, size: f32, line_height: f32) {
    apply(ui, size.min(MAX));
    for (style, points) in [
        (TextStyle::Body, size),
        (TextStyle::Small, size - 2.),
        (TextStyle::Heading, 32.),
        (TextStyle::Monospace, (size - 2.).max(14.)),
    ] {
        let mut font = style.resolve(ui.style());
        font.size = points;
        ui.style_mut().text_styles.insert(style, font);
    }
    reading_family(ui);
    ui.spacing_mut().item_spacing.y = (size * (line_height - 1.) * 0.55).max(3.);
}

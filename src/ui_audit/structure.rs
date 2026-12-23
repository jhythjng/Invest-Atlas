use eframe::egui::{self, Color32, Context, Pos2, Rect, Shape};
use serde::Serialize;

#[derive(Clone, Serialize)]
pub(super) struct Element {
    pub id: String,
    pub role: &'static str,
    pub name: String,
    pub bounds: [f32; 4],
    pub clip: [f32; 4],
    pub visible_bounds: [f32; 4],
    pub visible: bool,
    pub enabled: Option<bool>,
    pub font_points: Option<f32>,
    pub rgba: Option<[u8; 4]>,
    pub elided: bool,
    pub clipped: bool,
    pub clip_reason: Option<&'static str>,
}

#[derive(Clone, Serialize)]
pub(super) struct Snapshot {
    pub source: &'static str,
    pub logical_size: [f32; 2],
    pub pixels_per_point: f32,
    pub native_scale: Option<f32>,
    pub canvas_rgba: [u8; 4],
    pub elements: Vec<Element>,
}

#[derive(Clone)]
struct Control {
    id: String,
    label: String,
    role: &'static str,
    rect: Rect,
    clip: Rect,
    enabled: bool,
    scroll_content: bool,
}

fn control_id() -> egui::Id {
    egui::Id::new("ui-audit-controls")
}

pub(crate) fn mark(ui: &egui::Ui, response: &egui::Response, label: &str, role: &'static str) {
    register(ui, response, label, role, false);
}

pub(crate) fn mark_scrolled(
    ui: &egui::Ui,
    response: &egui::Response,
    label: &str,
    role: &'static str,
) {
    register(ui, response, label, role, true);
}

fn register(
    ui: &egui::Ui,
    response: &egui::Response,
    label: &str,
    role: &'static str,
    scroll_content: bool,
) {
    if super::worker_active() {
        ui.ctx().data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<Control>>(control_id())
                .push(Control {
                    id: format!("widget-{:016x}", response.id.value()),
                    label: label.into(),
                    role,
                    rect: response.rect,
                    clip: ui.clip_rect(),
                    enabled: response.enabled(),
                    scroll_content,
                });
        });
    }
}

pub(super) fn reset(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<Vec<Control>>(control_id()));
}

fn coords(rect: Rect) -> [f32; 4] {
    let p = rect.min;
    [p.x, p.y, rect.width().max(0.), rect.height().max(0.)].map(|value| {
        if value.is_finite() {
            (value * 10.).round() / 10.
        } else {
            0.
        }
    })
}

fn words(shape: &Shape, clip: Rect, screen: Rect, output: &mut Vec<Element>) {
    if output.len() >= 2400 {
        return;
    }
    match shape {
        Shape::Vec(children) => {
            for child in children {
                words(child, clip, screen, output);
            }
        }
        Shape::Text(text) if !text.galley.job.text.trim().is_empty() => {
            let rect = text.visual_bounding_rect();
            let visible = rect.intersect(clip).intersect(screen);
            // Egui avoids painting offscreen widgets entirely. The capture is a visible-frame inventory.
            if !visible.is_positive() {
                return;
            }
            let format = text
                .galley
                .job
                .sections
                .first()
                .map(|section| &section.format);
            let color = text.override_text_color.unwrap_or_else(|| {
                format
                    .map(|format| format.color)
                    .filter(|color| *color != Color32::PLACEHOLDER)
                    .unwrap_or(text.fallback_color)
            });
            output.push(Element {
                id: format!("paint-{:04}", output.len() + 1),
                role: "painted_text",
                name: text.galley.job.text.chars().take(350).collect(),
                bounds: coords(rect),
                clip: coords(clip.intersect(screen)),
                visible_bounds: coords(visible),
                visible: true,
                enabled: None,
                font_points: format.map(|format| format.font_id.size),
                rgba: Some(color.to_array()),
                elided: text.galley.elided,
                clip_reason: None,
                clipped: rect.width() - visible.width() > 2.
                    || rect.height() - visible.height() > 2.,
            });
        }
        _ => {}
    }
}

impl Snapshot {
    pub(super) fn new(ctx: &Context) -> Self {
        let screen = ctx.screen_rect();
        let layers = ctx.memory(|memory| memory.layer_ids().collect::<Vec<_>>());
        let transforms = layers
            .iter()
            .filter_map(|layer| {
                ctx.layer_transform_to_global(*layer)
                    .map(|transform| (*layer, transform))
            })
            .collect();
        let shapes = ctx
            .graphics(|graphics| graphics.clone())
            .drain(&layers, &transforms);
        let mut elements = Vec::new();
        for painted in shapes {
            words(&painted.shape, painted.clip_rect, screen, &mut elements);
        }
        for ctrl in ctx
            .data(|data| data.get_temp::<Vec<Control>>(control_id()))
            .unwrap_or_default()
        {
            let visible = ctrl.rect.intersect(ctrl.clip).intersect(screen);
            let clipped = ctrl.rect.width() - visible.width().max(0.) > 2.
                || ctrl.rect.height() - visible.height().max(0.) > 2.;
            let vertical_scroll = ctrl.scroll_content
                && ctrl.rect.left() >= ctrl.clip.left() - 2.
                && ctrl.rect.right() <= ctrl.clip.right() + 2.;
            elements.push(Element {
                id: ctrl.id,
                role: ctrl.role,
                name: ctrl.label,
                bounds: coords(ctrl.rect),
                clip: coords(ctrl.clip.intersect(screen)),
                visible_bounds: coords(visible),
                visible: visible.is_positive(),
                enabled: Some(ctrl.enabled),
                font_points: None,
                rgba: None,
                elided: false,
                clipped,
                clip_reason: clipped.then_some(if vertical_scroll {
                    "scroll_viewport"
                } else {
                    "control_outside_clip"
                }),
            });
        }
        Self {
            source: "egui paint output & registered controls",
            logical_size: [screen.width(), screen.height()],
            pixels_per_point: ctx.pixels_per_point(),
            native_scale: ctx.input(|input| input.viewport().native_pixels_per_point),
            canvas_rgba: ctx.style().visuals.panel_fill.to_array(),
            elements,
        }
    }

    pub(super) fn contains(&self, needle: &str) -> bool {
        self.elements
            .iter()
            .any(|element| element.visible && element.name.contains(needle))
    }

    pub(super) fn anchor(&self, label: &str) -> Option<Pos2> {
        let matches = || {
            self.elements
                .iter()
                .filter(|element| element.name.trim() == label)
        };
        let semantic = matches().any(|element| element.enabled.is_some());
        matches()
            .find(|item| {
                if !item.visible {
                    return false;
                }
                if !semantic {
                    return true;
                }
                item.enabled == Some(true)
                    && item.visible_bounds[3] >= item.bounds[3].min(12.)
                    && item.visible_bounds[2] >= item.bounds[2].min(12.)
            })
            .map(|item| {
                let [x, y, w, h] = item.visible_bounds;
                egui::pos2(x + w / 2., y + h / 2.)
            })
    }

    pub(super) fn reveal(&self, label: &str) -> Option<(Pos2, f32)> {
        let control = self.elements.iter().find(|item| {
            item.name == label
                && item.enabled == Some(true)
                && item.visible_bounds[3] < item.bounds[3].min(12.)
                && item.clip_reason == Some("scroll_viewport")
        })?;
        let [x, y, w, h] = control.clip;
        if h < 15. || w < 15. {
            return None;
        }
        let distance = (y + h / 2.) - (control.bounds[1] + control.bounds[3] / 2.);
        Some((
            egui::pos2(x + w * 0.65, y + h / 2.),
            distance.clamp(-650., 650.),
        ))
    }

    pub(super) fn fingerprint(&self) -> Vec<(&str, [i16; 4])> {
        self.elements
            .iter()
            .filter(|el| el.visible)
            .map(|el| {
                (
                    el.name.as_str(),
                    el.bounds.map(|value| value.round() as i16),
                )
            })
            .collect()
    }

    /// The first elements that differ between two frames, for a screen that
    /// does not settle.
    pub(super) fn moved(&self, now: &Self) -> String {
        let (before, after) = (self.fingerprint(), now.fingerprint());
        let changed = |from: &[(&str, [i16; 4])], other: &[(&str, [i16; 4])]| {
            from.iter()
                .filter(|item| !other.contains(item))
                .take(3)
                .map(|(name, bounds)| {
                    let name: String = name.chars().take(24).collect();
                    format!("{name} {bounds:?}")
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "[{}] → [{}]",
            changed(&before, &after),
            changed(&after, &before)
        )
    }

    pub(super) fn candidates(&self) -> Vec<String> {
        self.elements.iter().filter(|element| {
            element.enabled == Some(true) && element.clip_reason == Some("control_outside_clip")
        }).take(12).map(|element| format!(
            "‘{}’ 컨트롤의 {}×{}pt 영역 중 {}×{}pt가 표시됩니다. 컨트롤의 접근 가능 영역을 확인하세요.",
            element.name, element.bounds[2], element.bounds[3], element.visible_bounds[2],element.visible_bounds[3]
        )).collect()
    }
}

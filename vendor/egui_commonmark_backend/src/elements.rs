use egui::{self, epaint, RichText, Sense, TextStyle, Ui, Vec2};

#[inline]
pub fn rule(ui: &mut Ui, end_line: bool) {
    ui.add(egui::Separator::default().horizontal());
    // This does not add a new line, but instead ends the separator
    if end_line {
        newline(ui);
    }
}

#[inline]
pub fn soft_break(ui: &mut Ui) {
    ui.label(" ");
}

#[inline]
pub fn newline(ui: &mut Ui) {
    // Investment Atlas: nothing is drawn yet in this part of the text (its
    // start, or the start of a list item), so a blank line would only push
    // the first heading or paragraph down. A block quote keeps the one it
    // opens with, which pads its bar evenly (see `blockquote`).
    let fresh = ui.min_rect().width() == 0.0 && ui.min_rect().height() == 0.0;
    let quote = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(egui::Id::new(QUOTE_OPENS)))
        .unwrap_or(false);
    if fresh && !quote {
        return;
    }
    ui.label("\n");
}

/// Investment Atlas: set while a block quote's first line is still to come.
const QUOTE_OPENS: &str = "egui_commonmark_quote_opens";
/// Investment Atlas: the bullet of the list item being drawn, which a task
/// box at its start takes the place of.
const ITEM_BULLET: &str = "egui_commonmark_item_bullet";

pub fn bullet_point(ui: &mut Ui) {
    let (rect, middle) = marker(ui);
    let shape = ui.painter().add(epaint::Shape::circle_filled(
        egui::pos2(rect.center().x, middle),
        height_body(ui) / 6.0,
        ui.visuals().strong_text_color(),
    ));
    set_item_bullet(ui, Some(shape));
}

pub fn bullet_point_hollow(ui: &mut Ui) {
    let (rect, middle) = marker(ui);
    let shape = ui.painter().add(epaint::Shape::circle_stroke(
        egui::pos2(rect.center().x, middle),
        height_body(ui) / 6.0,
        egui::Stroke::new(0.6_f32, ui.visuals().strong_text_color()),
    ));
    set_item_bullet(ui, Some(shape));
}

/// Investment Atlas: remember the bullet just drawn, or that the item has
/// none (a number), for `ImmutableCheckbox`.
fn set_item_bullet(ui: &Ui, shape: Option<egui::layers::ShapeIdx>) {
    let key = egui::Id::new(ITEM_BULLET);
    let entry = shape.map(|shape| (ui.layer_id(), ui.ctx().cumulative_pass_nr(), shape));
    ui.ctx().data_mut(|d| match entry {
        Some(entry) => d.insert_temp(key, entry),
        None => d.remove::<(egui::LayerId, u64, egui::layers::ShapeIdx)>(key),
    });
}

pub fn number_point(ui: &mut Ui, number: &str) {
    set_item_bullet(ui, None);
    let (rect, middle) = marker(ui);
    ui.painter().text(
        egui::pos2(rect.right(), middle),
        egui::Align2::RIGHT_CENTER,
        format!("{number}."),
        TextStyle::Body.resolve(ui.style()),
        ui.visuals().strong_text_color(),
    );
}

/// Investment Atlas: room for a list marker, and the height of the middle of
/// the item's first letters. The parser puts the item's text in a
/// `horizontal_wrapped` child after the marker, `interact_size.y` high and
/// set to the bottom of the row as it stands, and egui sets letters at the top
/// of their line, so the marker follows where those letters will be. Upstream
/// it sat a few points high, and a line height made it worse.
fn marker(ui: &mut Ui) -> (egui::Rect, f32) {
    let letters = height_body(ui);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width_body_space(ui) * 4.0, letters),
        Sense::hover(),
    );
    let row = ui.cursor();
    let child = ui.spacing().interact_size.y;
    let top = row.top() + (row.height() - child).max(0.0);
    (rect, top + letters / 2.0)
}

/// Investment Atlas: the height of a line of body text, and of its letters.
fn body_line(ui: &Ui) -> (f32, f32) {
    let letters = height_body(ui);
    let line = crate::misc::line_height(ui).map_or(letters, |factor| {
        let size = TextStyle::Body.resolve(ui.style()).size;
        (size * factor).round().max(letters)
    });
    (line, letters)
}

#[inline]
pub fn footnote_start(ui: &mut Ui, note: &str) {
    ui.label(RichText::new(note).raised().strong().small());
}

pub fn footnote(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width_body_space(ui) * 4.0, height_body(ui)),
        Sense::hover(),
    );
    ui.painter().text(
        rect.right_top(),
        egui::Align2::RIGHT_TOP,
        format!("{text}."),
        TextStyle::Small.resolve(ui.style()),
        ui.visuals().strong_text_color(),
    );
}

fn height_body(ui: &Ui) -> f32 {
    ui.text_style_height(&TextStyle::Body)
}

fn width_body_space(ui: &Ui) -> f32 {
    let id = TextStyle::Body.resolve(ui.style());
    ui.fonts(|f| f.glyph_width(&id, ' '))
}

/// Enhanced/specialized version of egui's code blocks. This one features copy button and borders
pub fn code_block<'t>(
    ui: &mut Ui,
    max_width: f32,
    text: &str,
    layouter: &'t mut dyn FnMut(&Ui, &str, f32) -> std::sync::Arc<egui::Galley>,
) {
    let mut text = text.strip_suffix('\n').unwrap_or(text);

    // To manually add background color to the code block, we imitate what
    // TextEdit does internally
    let where_to_put_background = ui.painter().add(egui::Shape::Noop);

    // We use a `TextEdit` to make the text selectable.
    // Note that we take a `&mut` to a non-`mut` `&str`, which is
    // the how to tell `egui` that the text is not editable.
    let output = egui::TextEdit::multiline(&mut text)
        .layouter(layouter)
        // Investment Atlas: a block inside a list starts to the right of the
        // page's edge and must still end inside it.
        .desired_width(max_width.min(ui.available_width()))
        // prevent trailing lines
        .desired_rows(1)
        .show(ui);

    // Background color + frame (This is lost when TextEdit it not editable)
    let frame_rect = output.response.rect;
    ui.painter().set(
        where_to_put_background,
        epaint::RectShape::new(
            frame_rect,
            ui.style().noninteractive().corner_radius,
            ui.visuals().extreme_bg_color,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Outside,
        ),
    );

    // Copy icon
    let spacing = &ui.style().spacing;
    let position = egui::pos2(
        frame_rect.right_top().x - spacing.icon_width * 0.5 - spacing.button_padding.x,
        frame_rect.right_top().y + spacing.button_padding.y * 2.0,
    );

    // Check if we should show ✔ instead of 🗐 if the text was copied and the mouse is hovered
    let persistent_id = ui.make_persistent_id(output.response.id);
    let copied_icon = ui.memory_mut(|m| *m.data.get_temp_mut_or_default::<bool>(persistent_id));

    let copy_button = ui
        .put(
            egui::Rect {
                min: position,
                max: position,
            },
            egui::Button::new(if copied_icon { "✔" } else { "🗐" })
                .small()
                .frame(false)
                .fill(egui::Color32::TRANSPARENT),
        )
        // workaround for a regression after egui 0.27 where the edit cursor was shown even when
        // hovering over the button. We try interact_cursor first to allow the cursor to be
        // overriden
        .on_hover_cursor(
            ui.visuals()
                .interact_cursor
                .unwrap_or(egui::CursorIcon::Default),
        );

    // Update icon state in persistent memory
    if copied_icon && !copy_button.hovered() {
        ui.memory_mut(|m| *m.data.get_temp_mut_or_default(persistent_id) = false);
    }
    if !copied_icon && copy_button.clicked() {
        ui.memory_mut(|m| *m.data.get_temp_mut_or_default(persistent_id) = true);
    }

    if copy_button.clicked() {
        use egui::TextBuffer as _;
        let copy_text = if let Some(cursor) = output.cursor_range {
            let selected_chars = cursor.as_sorted_char_range();
            let selected_text = text.char_range(selected_chars);
            if selected_text.is_empty() {
                text.to_owned()
            } else {
                selected_text.to_owned()
            }
        } else {
            text.to_owned()
        };
        ui.ctx().copy_text(copy_text);
    }
}

// Stripped down version of egui's Checkbox. The only difference is that this
// creates a noninteractive checkbox. ui.add_enabled could have been used instead,
// but it makes the checkbox too grey.
pub struct ImmutableCheckbox<'a> {
    checked: &'a mut bool,
}

impl<'a> ImmutableCheckbox<'a> {
    pub fn without_text(checked: &'a mut bool) -> Self {
        ImmutableCheckbox { checked }
    }
}

impl<'a> egui::Widget for ImmutableCheckbox<'a> {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let ImmutableCheckbox { checked } = self;

        // Investment Atlas: a task item shows its box where the bullet was.
        type Bullet = (egui::LayerId, u64, egui::layers::ShapeIdx);
        let key = egui::Id::new(ITEM_BULLET);
        let bullet = ui.ctx().data_mut(|d| {
            let bullet = d.get_temp::<Bullet>(key);
            d.remove::<Bullet>(key);
            bullet
        });
        if let Some((layer, pass, shape)) = bullet {
            if layer == ui.layer_id() && pass == ui.ctx().cumulative_pass_nr() {
                ui.painter().set(shape, epaint::Shape::Noop);
            }
        }

        // Investment Atlas: a box the size of the letters, in the middle of
        // them like the list markers, drawn in the text's own colours, and
        // with a little room before the words.
        let (line, letters) = body_line(ui);
        let side = (letters * 0.72).round();
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(side + letters * 0.4, line), Sense::click());

        if ui.is_rect_visible(rect) {
            let visuals = ui.visuals();
            let tone = visuals.weak_text_color();
            let icon = egui::Rect::from_center_size(
                egui::pos2(rect.left() + side / 2.0, rect.top() + letters / 2.0),
                Vec2::splat(side),
            );
            ui.painter().add(epaint::RectShape::new(
                icon,
                3.0,
                if *checked {
                    visuals.selection.bg_fill
                } else {
                    egui::Color32::TRANSPARENT
                },
                egui::Stroke::new(1.2_f32, tone),
                egui::StrokeKind::Inside,
            ));

            if *checked {
                // Check mark:
                let small = icon.shrink(side * 0.22);
                ui.painter().add(egui::Shape::line(
                    vec![
                        egui::pos2(small.left(), small.center().y),
                        egui::pos2(small.left() + small.width() * 0.4, small.bottom()),
                        egui::pos2(small.right(), small.top()),
                    ],
                    egui::Stroke::new(1.6_f32, visuals.strong_text_color()),
                ));
            }
        }

        response
    }
}

pub fn blockquote(ui: &mut Ui, accent: egui::Color32, add_contents: impl FnOnce(&mut Ui)) {
    let start = ui.painter().add(egui::Shape::Noop);
    let opens = egui::Id::new(QUOTE_OPENS);
    ui.ctx().data_mut(|d| d.insert_temp(opens, true));
    let response = egui::Frame::new()
        // offset the frame so that we can use the space for the horizontal line and other stuff
        // By not using a separator we have better control
        .outer_margin(egui::Margin {
            left: 10,
            ..Default::default()
        })
        .show(ui, add_contents)
        .response;
    ui.ctx().data_mut(|d| d.remove::<bool>(opens));

    // FIXME: Add some rounding

    ui.painter().set(
        start,
        egui::epaint::Shape::line_segment(
            [
                egui::pos2(response.rect.left_top().x, response.rect.left_top().y + 5.0),
                egui::pos2(
                    response.rect.left_bottom().x,
                    response.rect.left_bottom().y - 5.0,
                ),
            ],
            egui::Stroke::new(3.0_f32, accent),
        ),
    );
}

//! 수집함(글로벌 인텔리전스, 자료 수신함, 텔레그램, 채널·블로그, 리서치 라이브러리), 기록, 종목 화면이
//! 함께 쓰는 화면 요소: 페이지 머리말, 하위 화면 전환, 최신 자료 카드, 저장 목록 패널과
//! 행 강조.

use crate::theme;
use eframe::egui::{self, pos2, vec2, Align, Layout, Rect, RichText, Sense, Stroke};

/// Gap between the blocks of a page.
pub(crate) const GAP: f32 = 16.;

/// Accent overline that names the area a page belongs to.
fn eyebrow(ui: &egui::Ui, text: &str) -> RichText {
    theme::overline(ui, text).color(ui.visuals().hyperlink_color)
}

/// Page heading: an accent overline, the title and a one-line note on the
/// left, `actions` on the right. `actions` is laid out right to left, so add
/// the rightmost control first. When the pane is too narrow for both, the
/// actions move below the note and wrap, still aligned to the right edge.
pub(crate) fn header(
    ui: &mut egui::Ui,
    overline: &str,
    title: &str,
    note: &str,
    actions: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.id().with(("inbox-header-actions", title));
    let measured = ui.ctx().data(|d| d.get_temp::<f32>(id));
    let width = ui.available_width();
    let text = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.label(eyebrow(ui, overline));
        ui.label(theme::headline(title, 28.));
        if !note.is_empty() {
            ui.add(
                egui::Label::new(RichText::new(note).color(ui.visuals().weak_text_color())).wrap(),
            );
        }
    };
    // The actions' width is only known once they are laid out, so the
    // previous frame's width decides whether they fit beside the title.
    let actions_width = measured.unwrap_or(300.);
    let laid_out = |ui: &mut egui::Ui| {
        actions(ui);
        ui.min_rect().width()
    };
    let used = if width - actions_width - GAP >= 340. {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width - actions_width - GAP, 0.),
                Layout::top_down(Align::Min),
                text,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), laid_out)
                .inner
        })
        .inner
    } else {
        ui.vertical(text);
        ui.add_space(4.);
        ui.with_layout(
            Layout::right_to_left(Align::Center).with_main_wrap(true),
            laid_out,
        )
        .inner
    };
    if measured.is_none_or(|old| (old - used).abs() > 0.5) {
        ui.ctx().data_mut(|d| d.insert_temp(id, used));
        ui.ctx().request_repaint();
    }
}

/// Pill-shaped switch between the sub-pages of one page. Returns the
/// index the user picked when it differs from `selected`.
pub(crate) fn segmented(ui: &mut egui::Ui, items: &[&str], selected: usize) -> Option<usize> {
    let mut chosen = None;
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.extreme_bg_color)
        .stroke(visuals.window_stroke)
        .corner_radius(10)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.spacing_mut().button_padding = vec2(14., 4.);
                for (index, label) in items.iter().enumerate() {
                    let on = index == selected;
                    let ink = if on {
                        visuals.strong_text_color()
                    } else {
                        visuals.weak_text_color()
                    };
                    let button = egui::Button::new(theme::headline(*label, 14.).color(ink))
                        .min_size(vec2(0., 28.))
                        .corner_radius(7);
                    let button = if on {
                        button
                            .fill(visuals.faint_bg_color)
                            .stroke(Stroke::new(1_f32, visuals.window_stroke.color))
                    } else {
                        // Keep the frame (and its padding) but draw nothing,
                        // so both segments have the same size.
                        button.fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE)
                    };
                    let response = ui
                        .add(button)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    crate::ui_audit::mark(ui, &response, label, "tab");
                    if response.clicked() && !on {
                        chosen = Some(index);
                    }
                }
            });
        });
    chosen
}

/// Card for the newest saved report: an accent rule on the left, the label
/// and byline, the title and a read button, then `body` (excerpts). Returns
/// true when the title or the read button was clicked.
pub(crate) fn latest(
    ui: &mut egui::Ui,
    label: &str,
    title: &str,
    byline: &str,
    english: bool,
    body: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut open = false;
    let shown = theme::panel(ui)
        .inner_margin(egui::Margin {
            left: 26,
            right: 20,
            top: 16,
            bottom: 18,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal(|ui| {
                ui.label(eyebrow(ui, label));
                if !byline.is_empty() {
                    ui.label(
                        RichText::new(byline)
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let read = ui
                        .add(egui::Button::new(if english {
                            "Read ›"
                        } else {
                            "읽기 ›"
                        }))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    open |= read.clicked();
                });
            });
            let response = ui
                .scope(|ui| {
                    ui.spacing_mut().button_padding = vec2(0., 2.);
                    ui.add(
                        egui::Button::new(theme::headline(title, 24.))
                            .frame(false)
                            .truncate(),
                    )
                })
                .inner
                .on_hover_text(title)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            open |= response.clicked();
            ui.add_space(4.);
            body(ui);
        });
    let rect = shown.response.rect;
    ui.painter().rect_filled(
        Rect::from_min_max(
            pos2(rect.left() + 11., rect.top() + 18.),
            pos2(rect.left() + 14., rect.bottom() - 18.),
        ),
        2.,
        ui.visuals().hyperlink_color,
    );
    open
}

/// Empty or first-run state: a quiet card with a title and a hint.
pub(crate) fn empty(ui: &mut egui::Ui, title: &str, note: &str) {
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(24, 22))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::headline(title, 19.));
            ui.add_space(2.);
            ui.add(
                egui::Label::new(RichText::new(note).color(ui.visuals().weak_text_color())).wrap(),
            );
        });
}

/// Message strip tinted with `tone`, with a dismiss button on the right.
/// Returns true when the button was clicked.
pub(crate) fn banner(ui: &mut egui::Ui, text: &str, tone: egui::Color32, dismiss: &str) -> bool {
    banner_with(ui, text, tone, &[dismiss]) == Some(0)
}

/// A banner with several buttons on the right, the first rightmost.
/// Returns the index of the button clicked.
pub(crate) fn banner_with(
    ui: &mut egui::Ui,
    text: &str,
    tone: egui::Color32,
    buttons: &[&str],
) -> Option<usize> {
    let visuals = ui.visuals().clone();
    let mut clicked = None;
    let room = 8. + 64. * buttons.len() as f32;
    egui::Frame::new()
        .fill(theme::tint(visuals.window_fill, tone, 0.08))
        .stroke(Stroke::new(
            1_f32,
            theme::tint(visuals.window_stroke.color, tone, 0.35),
        ))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
                let width = (ui.available_width() - room).max(120.);
                // Laid out first so the row centres the message on its real
                // height, level with the buttons; asked for with no height it
                // would start at the row's middle and hang below them.
                let galley = egui::WidgetText::from(text).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Wrap),
                    width,
                    egui::TextStyle::Body,
                );
                let message = ui
                    .allocate_ui_with_layout(
                        vec2(width, galley.size().y),
                        Layout::left_to_right(Align::Center).with_main_wrap(true),
                        |ui| ui.add(egui::Label::new(galley).wrap()).rect,
                    )
                    .inner;
                // Beside the first line of the message, however many it runs to.
                let middle = message.top() + ui.text_style_height(&egui::TextStyle::Body) / 2.;
                ui.painter()
                    .circle_filled(pos2(dot.center().x, middle), 3.5, tone);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (index, label) in buttons.iter().enumerate() {
                        if ui.small_button(*label).clicked() {
                            clicked = Some(index);
                        }
                    }
                });
            });
        });
    clicked
}

/// Panel holding a saved list: the title with an optional count chip and
/// actions on the right, then `contents` (filters, column captions, rows).
pub(crate) fn list<R>(
    ui: &mut egui::Ui,
    title: &str,
    count: Option<&str>,
    actions: impl FnOnce(&mut egui::Ui),
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline(title, 19.));
                if let Some(count) = count {
                    chip(ui, count);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), actions);
            });
            ui.add_space(2.);
            contents(ui)
        })
        .inner
}

/// Widest a list's search field grows; the filters sit beside it.
pub(crate) const SEARCH_WIDTH: f32 = 440.;

/// The search field that opens a list's filter row, the same on every list:
/// field look, width, and a clear button inside its right end, so the filters
/// sit right beside it and do not move while typing. `room` is the width kept for
/// those filters. `changed()` is also true when the clear button emptied it.
pub(crate) fn search(
    ui: &mut egui::Ui,
    query: &mut String,
    hint: &str,
    id: egui::Id,
    room: f32,
) -> egui::Response {
    const CLEAR: f32 = 22.;
    let width =
        (ui.available_width() - room - ui.spacing().item_spacing.x).clamp(160., SEARCH_WIDTH);
    let mut response = ui.add(
        theme::field(query)
            .id(id)
            .hint_text(hint)
            .margin(egui::Margin {
                left: 10,
                right: CLEAR as i8 + 4,
                top: 5,
                bottom: 5,
            })
            .desired_width(width),
    );
    if !query.is_empty() {
        let slot = Rect::from_center_size(
            pos2(
                response.rect.right() - CLEAR / 2. - 2.,
                response.rect.center().y,
            ),
            vec2(CLEAR, CLEAR),
        );
        // In its own layer of layout, so the row's cursor stays where the
        // field left it.
        let clear = ui
            .new_child(egui::UiBuilder::new().max_rect(slot))
            .put(
                slot,
                egui::Button::new(RichText::new("×").color(ui.visuals().weak_text_color()))
                    .frame(false),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("검색어 지우기");
        crate::ui_audit::mark(ui, &clear, "검색어 지우기", "button");
        if clear.clicked() {
            query.clear();
            response.mark_changed();
            response.request_focus();
        }
    }
    response
}

/// What a list says when it has nothing to show, inside its panel: a short
/// title and a hint, the same on every list.
pub(crate) fn list_empty(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.add_space(8.);
    ui.label(theme::headline(title, 16.));
    if !note.is_empty() {
        ui.add(egui::Label::new(RichText::new(note).color(ui.visuals().weak_text_color())).wrap());
    }
    ui.add_space(4.);
}

/// A list's count for the chip beside its title: "12건", or "100건 이상"
/// when only the first page is known.
pub(crate) fn count(n: usize, more: bool, english: bool) -> String {
    match (english, more) {
        (false, false) => format!("{n}건"),
        (false, true) => format!("{n}건 이상"),
        (true, false) => n.to_string(),
        (true, true) => format!("{n}+"),
    }
}

/// A heading that acts as a link: underlined with a pointing hand on hover,
/// with `hint` as its tooltip. `audit` names it for the UI audit.
pub(crate) fn link_title(
    ui: &mut egui::Ui,
    text: &str,
    size: f32,
    hint: &str,
    audit: &str,
) -> egui::Response {
    let response = ui
        .add(
            egui::Label::new(theme::headline(text, size))
                .wrap()
                .sense(Sense::click()),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint);
    if response.hovered() {
        let rect = response.rect;
        let y = rect.bottom() - 1.;
        ui.painter().line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.5_f32, ui.visuals().hyperlink_color),
        );
    }
    crate::ui_audit::mark(ui, &response, audit, "button");
    response
}

/// egui keeps a scroll offset when the content later fits without a scroll
/// bar, and the area then shows nothing. Pulls such an offset back so the
/// next frame draws the content.
pub(crate) fn settle_scroll<R>(
    ctx: &egui::Context,
    output: &egui::scroll_area::ScrollAreaOutput<R>,
) {
    let mut state = output.state;
    let mut changed = false;
    for d in 0..2 {
        let max = (output.content_size[d] - output.inner_rect.size()[d]).max(0.);
        let offset = state.offset[d];
        let settled = if offset.is_finite() {
            offset.clamp(0., max)
        } else {
            0.
        };
        if settled != offset {
            state.offset[d] = settled;
            changed = true;
        }
    }
    if changed {
        state.store(ctx, output.id);
        ctx.request_repaint();
    }
}

/// How text meant to be read through looks: a broker's summary, a filing,
/// a post. It follows the editor's 본문 글자 크기 · 줄 간격 · 문서 너비
/// (설정 → 편집기), so one setting changes every such screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    /// Size of the text.
    pub size: f32,
    /// Height of a line, as a multiple of `size`.
    pub line: f32,
    /// The longest a line of text runs; infinite at 가득, which fills the
    /// room.
    pub width: f32,
}

/// Room each side of the text inside the card that holds it.
pub(crate) const READING_PAD: i8 = 24;

impl Reading {
    pub(crate) fn of(layout: &crate::workspace::Layout) -> Self {
        let within = |value: f32, low: f32, high: f32, default: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                default
            }
        };
        Self {
            size: crate::writing::reading_size::normalize(layout.size),
            line: within(layout.line_spacing, 1.3, 2.2, 1.8),
            width: crate::reading_tools::Look::of(layout).measure(),
        }
    }

    /// The title above the text, a step larger than it.
    pub(crate) fn title(self) -> f32 {
        (self.size + 6.).max(22.)
    }

    /// The text and the card around it.
    pub(crate) fn column(self) -> f32 {
        self.width + 2. * f32::from(READING_PAD)
    }

    /// The title over a Markdown article: above the largest heading its
    /// text can hold (`knowledge_links::reading_heading`).
    pub(crate) fn display(self) -> f32 {
        self.title() + 4.
    }
}

/// Room around an article in its column: the reading pad at the sides, a
/// little more below the text than above the title.
pub(crate) fn article_margin() -> egui::Margin {
    egui::Margin {
        left: READING_PAD,
        right: READING_PAD,
        top: 20,
        bottom: 28,
    }
}

/// A line of details beside the chips under a title, such as a date.
pub(crate) fn meta(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(13.)
            .color(ui.visuals().weak_text_color()),
    );
}

/// Room a column that fills its room keeps at the right, for the scroll
/// bar that floats there.
const SCROLL_GUTTER: f32 = 12.;

/// A column `width` wide in the middle of the room: the shape of a page
/// being read. Where the room is too narrow, it fills it from the left,
/// short of the scroll bar.
pub(crate) fn reading_column<R>(
    ui: &mut egui::Ui,
    width: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let room = ui.available_width();
    let (width, margin) = if width + SCROLL_GUTTER > room {
        ((room - SCROLL_GUTTER).max(0.), 0.)
    } else {
        (width, ((room - width) / 2.).floor())
    };
    let spacing = ui.spacing().item_spacing;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.add_space(margin);
        ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = spacing;
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}

/// Text to read through, at the reading size and line height. Each line of
/// `text` is a paragraph, set a little apart from the next; a blank line
/// between two opens a wider gap. It can be selected and copied.
pub(crate) fn prose(ui: &mut egui::Ui, reading: Reading, text: &str) {
    let line_height = (reading.size * reading.line).round();
    let (near, far) = ((reading.size * 0.5).round(), (reading.size * 1.1).round());
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let mut gap = None;
        for line in text.lines().map(str::trim_end) {
            if line.trim().is_empty() {
                gap = gap.map(|_| far);
                continue;
            }
            if let Some(gap) = gap {
                ui.add_space(gap);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(line)
                        .size(reading.size)
                        .line_height(Some(line_height)),
                )
                .wrap()
                .selectable(true),
            );
            gap = Some(near);
        }
    });
}

/// Small rounded counter or status label.
pub(crate) fn chip(ui: &mut egui::Ui, text: &str) {
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(Stroke::new(1_f32, visuals.window_stroke.color))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(8, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        });
}

/// Coloured status label with a leading dot, for review states in a list.
pub(crate) fn status(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let (dot, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, color);
        ui.label(RichText::new(text).small().color(color));
    });
}

/// Column captions of a list on a faint band.
pub(crate) fn columns(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let full = ui.available_rect_before_wrap().x_range();
    let slot = ui.painter().add(egui::Shape::Noop);
    let rect = ui.horizontal(contents).response.rect;
    let band = Rect::from_x_y_ranges(full, rect.y_range()).expand2(vec2(8., 3.));
    ui.painter().set(
        slot,
        egui::Shape::rect_filled(band, 6., ui.visuals().faint_bg_color),
    );
}

/// One list row that lights up under the pointer.
pub(crate) fn row<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let full = ui.available_rect_before_wrap().x_range();
    let slot = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal(contents);
    let rect = Rect::from_x_y_ranges(full, inner.response.rect.y_range()).expand2(vec2(8., 3.));
    if ui.rect_contains_pointer(rect) {
        let visuals = ui.visuals();
        ui.painter().set(
            slot,
            egui::Shape::rect_filled(
                rect,
                6.,
                theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045),
            ),
        );
    }
    inner.inner
}

/// Hairline between list rows.
pub(crate) fn rule(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1_f32, ui.visuals().window_stroke.color.gamma_multiply(0.7)),
    );
}

/// Tile and ink colours for an industry. The same industry always gets the
/// same pair, taken from the record-kind palette so the colours stay in the
/// design system; a company without an industry gets a neutral tile.
pub(crate) fn industry_colors(
    visuals: &egui::Visuals,
    industry: &str,
) -> (egui::Color32, egui::Color32) {
    use crate::domain::Kind;
    let name = industry.trim();
    if name.is_empty() {
        return (visuals.faint_bg_color, visuals.weak_text_color());
    }
    // FNV-1a keeps the choice stable across runs and builds.
    let hash = name.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    let kinds = [
        Kind::Journal,
        Kind::Thesis,
        Kind::Event,
        Kind::Review,
        Kind::Note,
        Kind::Decision,
    ];
    theme::kind_colors(kinds[hash as usize % kinds.len()], visuals.dark_mode)
}

/// Rounded tile with the first letter of a company name, coloured by its
/// industry.
pub(crate) fn monogram(ui: &egui::Ui, rect: Rect, name: &str, industry: &str) {
    letter_tile(ui, rect, name, industry_colors(ui.visuals(), industry));
}

/// Rounded tile with the first letter of `name` in the given tile and ink colours.
pub(crate) fn letter_tile(
    ui: &egui::Ui,
    rect: Rect,
    name: &str,
    (tile, ink): (egui::Color32, egui::Color32),
) {
    let radius = (rect.height() * 0.24).round();
    let painter = ui.painter();
    painter.rect_filled(rect, radius, tile);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1_f32, theme::tint(tile, ink, 0.18)),
        egui::StrokeKind::Inside,
    );
    let letter = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        letter,
        theme::title_font((rect.height() * 0.44).round()),
        ink,
    );
}

/// A pill that names a category or topic with its count, for a row of tabs.
pub(crate) fn tab_pill(ui: &mut egui::Ui, label: &str, count: usize, on: bool) -> egui::Response {
    let visuals = ui.visuals().clone();
    let ink = if on {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        label,
        0.,
        egui::TextFormat::simple(theme::title_font(14.), ink),
    );
    job.append(
        &count.to_string(),
        6.,
        egui::TextFormat::simple(egui::FontId::proportional(12.), visuals.weak_text_color()),
    );
    let (fill, stroke) = if on {
        (
            theme::tint(visuals.window_fill, visuals.hyperlink_color, 0.16),
            egui::Stroke::new(1_f32, visuals.hyperlink_color),
        )
    } else {
        (visuals.faint_bg_color, visuals.window_stroke)
    };
    let response = ui
        .add(
            egui::Button::new(job)
                .fill(fill)
                .stroke(stroke)
                .corner_radius(14)
                .min_size(egui::vec2(0., 28.)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, label)
    });
    crate::ui_audit::mark_scrolled(ui, &response, label, "tab");
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame `room` wide with nothing around it: each text painted, its
    /// rectangle and its size.
    fn painted(
        ctx: &egui::Context,
        room: f32,
        mut add: impl FnMut(&mut egui::Ui),
    ) -> Vec<(String, Rect, f32)> {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(room, 1600.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| add(ui));
            },
        );
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                    text.galley.job.sections[0].format.font_id.size,
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn reading_follows_the_editor_settings_within_bounds() {
        let mut layout = crate::workspace::Layout::default();
        let reading = Reading::of(&layout);
        assert_eq!(
            reading,
            Reading {
                size: 18.,
                line: 1.8,
                width: 1120.
            }
        );
        assert_eq!(reading.title(), 24.);
        assert_eq!(reading.column(), 1168.);
        layout.size = 22.;
        layout.line_spacing = 2.;
        layout.document_width = 760.;
        assert_eq!(
            Reading::of(&layout),
            Reading {
                size: 22.,
                line: 2.,
                width: 760.
            }
        );
        // Broken or far-off values fall back or hold to the edge.
        layout.size = f32::NAN;
        layout.line_spacing = 9.;
        layout.document_width = f32::INFINITY;
        assert_eq!(
            Reading::of(&layout),
            Reading {
                size: 18.,
                line: 2.2,
                width: 1120.
            }
        );
        // 가득 fills whatever room the column stands in.
        layout.reader.width = crate::document_viewer::Width::Maximum;
        assert_eq!(Reading::of(&layout).column(), f32::INFINITY);
    }

    #[test]
    fn prose_sets_lines_apart_as_paragraphs_and_a_blank_line_further() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let reading = Reading {
            size: 18.,
            line: 1.8,
            width: 400.,
        };
        let long = "가상 문장이 길게 이어집니다 ".repeat(12);
        let text = format!("\n첫 문단\n둘째 문단  \n\n\n{long}\n");
        let shown = painted(&ctx, 400., |ui| prose(ui, reading, &text));
        let lines: Vec<&str> = shown.iter().map(|(t, ..)| t.as_str()).collect();
        assert_eq!(lines, ["첫 문단", "둘째 문단", long.trim_end()]);
        assert!(shown.iter().all(|(_, _, size)| *size == 18.));
        // A line is 32 (18 × 1.8); paragraphs stand 9 apart, a blank line
        // makes it 20.
        assert_eq!(shown[0].1.height(), 32.);
        assert_eq!(shown[1].1.top() - shown[0].1.bottom(), 9.);
        assert_eq!(shown[2].1.top() - shown[1].1.bottom(), 20.);
        // A long paragraph wraps inside the room, a line every 32.
        assert!(shown[2].1.width() <= 400.);
        assert!(shown[2].1.height() >= 3. * 32.);
        assert_eq!(shown[2].1.height() % 32., 0.);
    }

    #[test]
    fn a_reading_column_sits_in_the_middle_of_the_room_or_fills_a_narrow_one() {
        let ctx = egui::Context::default();
        let column = |room: f32| {
            let mut rect = Rect::NOTHING;
            painted(&ctx, room, |ui| {
                rect = reading_column(ui, 876., |ui| ui.max_rect());
            });
            rect
        };
        let wide = column(2000.);
        assert_eq!((wide.left(), wide.width()), (562., 876.));
        // Too narrow: from the left edge, short of the scroll bar.
        let narrow = column(600.);
        assert_eq!((narrow.left(), narrow.width()), (0., 588.));
        let close = column(880.);
        assert_eq!((close.left(), close.width()), (0., 868.));
    }

    #[test]
    fn a_banner_sets_its_message_level_with_its_button() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, 14., theme::Theme::ProfessionalDark, None);
        let texts = painted(&ctx, 900., |ui| {
            banner(ui, "저장했습니다.", ui.visuals().warn_fg_color, "닫기");
        });
        let middle = |label: &str| {
            texts
                .iter()
                .find(|(text, ..)| text == label)
                .map(|(_, rect, _)| rect.center().y)
                .unwrap_or_else(|| panic!("{label} {texts:?}"))
        };
        let (message, button) = (middle("저장했습니다."), middle("닫기"));
        assert!((message - button).abs() <= 1.5, "{message} {button}");
    }
}

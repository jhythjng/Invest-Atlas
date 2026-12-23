use std::iter::Peekable;
use std::ops::Range;

use crate::{CommonMarkCache, CommonMarkOptions};

use egui::{self, Id, Pos2, TextStyle, Ui};

use crate::List;
use egui_commonmark_backend::elements::*;
use egui_commonmark_backend::misc::*;
use egui_commonmark_backend::pulldown::*;
use pulldown_cmark::{CowStr, HeadingLevel};

/// Newline logic is constructed by the following:
/// All elements try to insert a newline before them (if they are allowed)
/// and end their own line.
struct Newline {
    /// Whether an element should insert a newline before it
    should_start_newline: bool,
    /// Whether an element should end it's own line using a newline
    /// This will have to be set to false in cases such as when blocks are within
    /// a list.
    should_end_newline: bool,
    /// only false when the widget is the last one.
    should_end_newline_forced: bool,
}

impl Default for Newline {
    fn default() -> Self {
        Self {
            // Default as false as the first line should not have a newline above it
            should_start_newline: false,
            should_end_newline: true,
            should_end_newline_forced: true,
        }
    }
}

impl Newline {
    pub fn can_insert_end(&self) -> bool {
        self.should_end_newline && self.should_end_newline_forced
    }

    pub fn can_insert_start(&self) -> bool {
        self.should_start_newline
    }

    pub fn try_insert_start(&self, ui: &mut Ui) {
        if self.should_start_newline {
            newline(ui);
        }
    }

    pub fn try_insert_end(&self, ui: &mut Ui) {
        if self.can_insert_end() {
            newline(ui);
        }
    }
}

type Cell<'e> = Vec<(pulldown_cmark::Event<'e>, Range<usize>)>;

/// Investment Atlas: the room a table column asks for, without padding.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Need {
    /// With every cell on one line.
    full: f32,
    /// With cells wrapped as far as they read well.
    least: f32,
}

/// Investment Atlas: column widths, padding included, for a table in `room`.
/// Where every cell fits on one line the columns grow alike to fill the
/// page. Otherwise short columns keep their one line and the long ones
/// share what is left by how much they hold, none under its least width.
fn column_widths(needs: &[Need], pad: f32, room: f32) -> Vec<f32> {
    if needs.is_empty() {
        return Vec::new();
    }
    let full: f32 = needs.iter().map(|need| need.full + pad).sum();
    if full <= room {
        let factor = room / full;
        return needs.iter().map(|need| (need.full + pad) * factor).collect();
    }
    let least: f32 = needs.iter().map(|need| need.least + pad).sum();
    if least >= room {
        return needs.iter().map(|need| need.least + pad).collect();
    }
    let mut settled: Vec<Option<f32>> = vec![None; needs.len()];
    loop {
        let left = room - settled.iter().flatten().sum::<f32>();
        let open: Vec<usize> = (0..needs.len()).filter(|i| settled[*i].is_none()).collect();
        let weight = |i: usize| (needs[i].full + pad).sqrt();
        let weights: f32 = open.iter().map(|i| weight(*i)).sum();
        let share = |i: usize| left * weight(i) / weights;
        // Columns that need more than their share come first: what they take
        // is no longer there for the others to leave unused.
        let short: Vec<usize> = open
            .iter()
            .copied()
            .filter(|i| needs[*i].least + pad > share(*i))
            .collect();
        if !short.is_empty() {
            for i in short {
                settled[i] = Some(needs[i].least + pad);
            }
            continue;
        }
        let fits: Vec<usize> = open
            .iter()
            .copied()
            .filter(|i| needs[*i].full + pad < share(*i))
            .collect();
        if fits.is_empty() {
            return (0..needs.len())
                .map(|i| settled[i].unwrap_or_else(|| share(i)))
                .collect();
        }
        for i in fits {
            settled[i] = Some(needs[i].full + pad);
        }
    }
}

/// Investment Atlas: the width of one cell's text on a single line.
fn cell_width(ui: &Ui, cell: &Cell<'_>) -> f32 {
    let mut width = 0.0;
    for (event, _) in cell {
        let (text, style) = match event {
            pulldown_cmark::Event::Text(text) => (text, TextStyle::Body),
            pulldown_cmark::Event::Code(text) => (text, TextStyle::Monospace),
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { .. }) => {
                return f32::INFINITY;
            }
            _ => continue,
        };
        let font = style.resolve(ui.style());
        width += ui.fonts(|f| {
            f.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE)
                .size()
                .x
        });
    }
    width.ceil() + 2.0
}

/// Investment Atlas: whether a piece of inline HTML is a line break.
fn is_break(html: &str) -> bool {
    let tag = html.trim().trim_start_matches('<').trim_end_matches('>');
    tag.trim_end_matches('/').trim().eq_ignore_ascii_case("br")
}

#[derive(Default)]
struct DefinitionList {
    is_first_item: bool,
    is_def_list_def: bool,
}

pub struct CommonMarkViewerInternal {
    curr_table: usize,
    text_style: Style,
    list: List,
    link: Option<Link>,
    image: Option<Image>,
    line: Newline,
    code_block: Option<CodeBlock>,

    /// Only populated if the html_fn option has been set
    html_block: String,
    is_list_item: bool,
    def_list: DefinitionList,
    is_table: bool,
    table_alignments: Vec<pulldown_cmark::Alignment>,
    is_blockquote: bool,
    checkbox_events: Vec<CheckboxClickEvent>,
}

pub(crate) struct CheckboxClickEvent {
    pub(crate) checked: bool,
    pub(crate) span: Range<usize>,
}

impl CommonMarkViewerInternal {
    pub fn new() -> Self {
        Self {
            curr_table: 0,
            text_style: Style::default(),
            list: List::default(),
            link: None,
            image: None,
            line: Newline::default(),
            is_list_item: false,
            def_list: Default::default(),
            code_block: None,
            html_block: String::new(),
            is_table: false,
            table_alignments: Vec::new(),
            is_blockquote: false,
            checkbox_events: Vec::new(),
        }
    }
}

fn parser_options_math(is_math_enabled: bool) -> pulldown_cmark::Options {
    if is_math_enabled {
        parser_options() | pulldown_cmark::Options::ENABLE_MATH
    } else {
        parser_options()
    }
}

impl CommonMarkViewerInternal {
    /// Be aware that this acquires egui::Context internally.
    /// If split Id is provided then split points will be populated
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
        split_points_id: Option<Id>,
    ) -> (egui::InnerResponse<()>, Vec<CheckboxClickEvent>) {
        let max_width = options.max_width(ui);
        let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);

        let re = ui.allocate_ui_with_layout(egui::vec2(max_width, 0.0), layout, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let height = ui.text_style_height(&TextStyle::Body);
            ui.set_row_height(height);

            let mut events = pulldown_cmark::Parser::new_ext(
                text,
                parser_options_math(options.math_fn.is_some()),
            )
            .into_offset_iter()
            .enumerate()
            .peekable();

            while let Some((index, (e, src_span))) = events.next() {
                let start_position = ui.next_widget_position();
                let is_element_end = matches!(e, pulldown_cmark::Event::End(_));
                let should_add_split_point = self.list.is_inside_a_list() && is_element_end;

                if events.peek().is_none() {
                    self.line.should_end_newline_forced = false;
                }

                self.process_event(ui, &mut events, e, src_span, cache, options, max_width);

                if let Some(source_id) = split_points_id {
                    if should_add_split_point {
                        let scroll_cache = scroll_cache(cache, &source_id);
                        let end_position = ui.next_widget_position();

                        let split_point_exists = scroll_cache
                            .split_points
                            .iter()
                            .any(|(i, _, _)| *i == index);

                        if !split_point_exists {
                            scroll_cache
                                .split_points
                                .push((index, start_position, end_position));
                        }
                    }
                }

                if index == 0 {
                    self.line.should_start_newline = true;
                }
            }

            if let Some(source_id) = split_points_id {
                scroll_cache(cache, &source_id).page_size =
                    Some(ui.next_widget_position().to_vec2());
            }
        });

        (re, std::mem::take(&mut self.checkbox_events))
    }

    pub(crate) fn show_scrollable(
        &mut self,
        source_id: Id,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
    ) {
        let available_size = ui.available_size();
        let scroll_id = source_id.with("_scroll_area");

        let Some(page_size) = scroll_cache(cache, &source_id).page_size else {
            egui::ScrollArea::vertical()
                .id_salt(scroll_id)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    self.show(ui, cache, options, text, Some(source_id));
                });
            // Prevent repopulating points twice at startup
            scroll_cache(cache, &source_id).available_size = available_size;
            return;
        };

        let events =
            pulldown_cmark::Parser::new_ext(text, parser_options_math(options.math_fn.is_some()))
                .into_offset_iter()
                .collect::<Vec<_>>();

        let num_rows = events.len();

        egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            // Elements have different widths, so the scroll area cannot try to shrink to the
            // content, as that will mean that the scroll bar will move when loading elements
            // with different widths.
            .auto_shrink([false, true])
            .show_viewport(ui, |ui, viewport| {
                ui.set_height(page_size.y);
                let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);

                let max_width = options.max_width(ui);
                ui.allocate_ui_with_layout(egui::vec2(max_width, 0.0), layout, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let scroll_cache = scroll_cache(cache, &source_id);

                    // finding the first element that's not in the viewport anymore
                    let (first_event_index, _, first_end_position) = scroll_cache
                        .split_points
                        .iter()
                        .filter(|(_, _, end_position)| end_position.y < viewport.min.y)
                        .nth_back(1)
                        .copied()
                        .unwrap_or((0, Pos2::ZERO, Pos2::ZERO));

                    // finding the last element that's just outside the viewport
                    let last_event_index = scroll_cache
                        .split_points
                        .iter()
                        .filter(|(_, start_position, _)| start_position.y > viewport.max.y)
                        .nth(1)
                        .map(|(index, _, _)| *index)
                        .unwrap_or(num_rows);

                    ui.allocate_space(first_end_position.to_vec2());

                    // only rendering the elements that are inside the viewport
                    let mut events = events
                        .into_iter()
                        .enumerate()
                        .skip(first_event_index)
                        .take(last_event_index - first_event_index)
                        .peekable();

                    while let Some((i, (e, src_span))) = events.next() {
                        if events.peek().is_none() {
                            self.line.should_end_newline_forced = false;
                        }

                        self.process_event(ui, &mut events, e, src_span, cache, options, max_width);

                        if i == 0 {
                            self.line.should_start_newline = true;
                        }
                    }
                });
            });

        // Forcing full re-render to repopulate split points for the new size
        let scroll_cache = scroll_cache(cache, &source_id);
        if available_size != scroll_cache.available_size {
            scroll_cache.available_size = available_size;
            scroll_cache.page_size = None;
            scroll_cache.split_points.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn process_event<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        self.event(ui, event, src_span, cache, options, max_width);

        self.def_list_def_wrapping(events, max_width, cache, options, ui);
        self.item_list_wrapping(events, max_width, cache, options, ui);
        self.table(events, cache, options, ui, max_width);
        self.blockquote(events, max_width, cache, options, ui);
    }

    fn def_list_def_wrapping<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.def_list.is_def_list_def {
            self.def_list.is_def_list_def = false;

            let item_events = delayed_events(events, |tag| {
                matches!(tag, pulldown_cmark::TagEnd::DefinitionListDefinition)
            });

            let mut events_iter = item_events.into_iter().enumerate().peekable();

            self.line.try_insert_start(ui);

            // Proccess a single event separately so that we do not insert spaces where we do not
            // want them
            self.line.should_start_newline = false;
            if let Some((_, (e, src_span))) = events_iter.next() {
                self.process_event(ui, &mut events_iter, e, src_span, cache, options, max_width);
            }

            ui.label(" ".repeat(options.indentation_spaces));
            self.line.should_start_newline = true;
            self.line.should_end_newline = false;
            // Required to ensure that the content is aligned with the identation
            ui.horizontal_wrapped(|ui| {
                while let Some((_, (e, src_span))) = events_iter.next() {
                    self.process_event(
                        ui,
                        &mut events_iter,
                        e,
                        src_span,
                        cache,
                        options,
                        max_width,
                    );
                }
            });
            self.line.should_end_newline = true;

            // Only end the definition items line if it is not the last element in the list
            if !matches!(
                events.peek(),
                Some((
                    _,
                    (
                        pulldown_cmark::Event::End(pulldown_cmark::TagEnd::DefinitionList),
                        _
                    )
                ))
            ) {
                self.line.try_insert_end(ui);
            }
        }
    }

    fn item_list_wrapping<'e>(
        &mut self,
        events: &mut impl Iterator<Item = EventIteratorItem<'e>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.is_list_item {
            self.is_list_item = false;

            let item_events = delayed_events_list_item(events);
            let mut events_iter = item_events.into_iter().enumerate().peekable();

            // Required to ensure that the content of the list item is aligned with
            // the * or - when wrapping
            ui.horizontal_wrapped(|ui| {
                while let Some((_, (e, src_span))) = events_iter.next() {
                    self.process_event(
                        ui,
                        &mut events_iter,
                        e,
                        src_span,
                        cache,
                        options,
                        max_width,
                    );
                }
            });
        }
    }

    fn blockquote<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.is_blockquote {
            // Investment Atlas: only the events inside are processed from here,
            // and a quote inside the quote closes itself first.
            self.is_blockquote = false;
            let mut depth = 0;
            let mut collected_events = Vec::new();
            for (_, (event, span)) in events.by_ref() {
                match &event {
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::BlockQuote(_)) => depth += 1,
                    pulldown_cmark::Event::End(pulldown_cmark::TagEnd::BlockQuote(_))
                        if depth == 0 =>
                    {
                        break
                    }
                    pulldown_cmark::Event::End(pulldown_cmark::TagEnd::BlockQuote(_)) => depth -= 1,
                    _ => {}
                }
                collected_events.push((event, span));
            }
            let end_forced = self.line.should_end_newline_forced;
            self.line.try_insert_start(ui);

            // Currently the blockquotes are made in such a way that they need a newline at the end
            // and the start so when this is the first element in the markdown the newline must be
            // manually enabled
            self.line.should_start_newline = true;
            if let Some(alert) = parse_alerts(&options.alerts, &mut collected_events) {
                egui_commonmark_backend::alert_ui(alert, ui, |ui| {
                    let mut inner = collected_events.into_iter().enumerate().peekable();
                    while let Some((_, (event, src_span))) = inner.next() {
                        self.process_event(
                            ui, &mut inner, event, src_span, cache, options, max_width,
                        );
                    }
                })
            } else {
                blockquote(ui, ui.visuals().weak_text_color(), |ui| {
                    self.text_style.quote = true;
                    // Investment Atlas: a list or a table inside a quote is
                    // drawn as one outside it, wrapping under its marker.
                    let mut inner = collected_events.into_iter().enumerate().peekable();
                    while let Some((_, (event, src_span))) = inner.next() {
                        self.process_event(
                            ui, &mut inner, event, src_span, cache, options, max_width,
                        );
                    }
                    self.text_style.quote = false;
                });
            }
            self.line.should_end_newline_forced = end_forced;

            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            self.line.try_insert_end(ui);
        }
    }

    /// Investment Atlas: a table no wider than its room. Cells wrap at column
    /// widths shared out by what they hold (`column_widths`); only a table
    /// whose narrowest columns still do not fit scrolls sideways, inside its
    /// own frame. Upstream drew an `egui::Grid`, whose cells never wrap: a
    /// long one pushed the table, and every paragraph after it, past the
    /// edge of the page.
    fn table<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
        _max_width: f32,
    ) {
        if self.is_table {
            self.line.try_insert_start(ui);

            let id = ui.id().with("_table").with(self.curr_table);
            self.curr_table += 1;
            let Table { header, rows } = parse_table(events);
            let mut rows = rows;
            rows.insert(0, header);
            // `parse_table` ends with a row that holds nothing.
            rows.retain(|row| !row.is_empty());

            let room = ui.available_width().max(1.0);
            let size = TextStyle::Body.resolve(ui.style()).size;
            let pad = egui::vec2((size * 0.7).round(), (size * 0.4).round());
            let needs = self.cell_needs(ui, id, &rows);
            let widths = column_widths(&needs, 2.0 * pad.x, room);
            let total: f32 = widths.iter().sum();
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(room, 0.0), layout, |ui| {
                if total > room + 0.5 {
                    egui::ScrollArea::horizontal()
                        .id_salt(id)
                        .max_width(room)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            self.table_rows(ui, rows, &widths, &needs, pad, cache, options);
                            ui.add_space(8.0);
                        });
                } else {
                    self.table_rows(ui, rows, &widths, &needs, pad, cache, options);
                }
                // The text above ends a little above the table; the text
                // below keeps as far from it.
                ui.add_space((size * 0.8).round());
            });

            self.is_table = false;
            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            self.line.try_insert_end(ui);
        }
    }

    /// Investment Atlas: what every column asks for, kept until the table's
    /// text or the look of the text changes.
    fn cell_needs(&mut self, ui: &Ui, id: Id, rows: &[Vec<Cell<'_>>]) -> Vec<Need> {
        use std::hash::{Hash as _, Hasher as _};
        let body = TextStyle::Body.resolve(ui.style());
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        body.hash(&mut hasher);
        TextStyle::Monospace.resolve(ui.style()).hash(&mut hasher);
        ui.ctx().pixels_per_point().to_bits().hash(&mut hasher);
        for row in rows {
            row.len().hash(&mut hasher);
            for (event, _) in row.iter().flatten() {
                match event {
                    pulldown_cmark::Event::Text(text) => text.hash(&mut hasher),
                    pulldown_cmark::Event::Code(text) => (1_u8, text).hash(&mut hasher),
                    pulldown_cmark::Event::InlineHtml(text) => (2_u8, text).hash(&mut hasher),
                    _ => std::mem::discriminant(event).hash(&mut hasher),
                }
            }
        }
        let key = hasher.finish();
        if let Some((_, needs)) = ui
            .ctx()
            .data(|d| d.get_temp::<(u64, Vec<Need>)>(id))
            .filter(|(kept, _)| *kept == key)
        {
            return needs;
        }

        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut needs = vec![Need::default(); columns];
        for row in rows {
            for (need, cell) in needs.iter_mut().zip(row) {
                let (mut line, mut widest) = (0.0_f32, 0.0_f32);
                let mut code = false;
                for (event, _) in cell {
                    let text = match event {
                        pulldown_cmark::Event::Text(text) => text,
                        pulldown_cmark::Event::Code(text) => {
                            code = true;
                            text
                        }
                        pulldown_cmark::Event::InlineHtml(text) => {
                            if is_break(text) {
                                line = 0.0;
                                continue;
                            }
                            text
                        }
                        pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { .. }) => {
                            line += 160.0;
                            widest = widest.max(line);
                            continue;
                        }
                        _ => continue,
                    };
                    let font = if std::mem::take(&mut code) {
                        TextStyle::Monospace.resolve(ui.style())
                    } else {
                        body.clone()
                    };
                    let measure = |text: &str| {
                        ui.fonts(|f| {
                            f.layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
                                .size()
                                .x
                        })
                    };
                    line += measure(text);
                    widest = widest.max(line);
                    for word in text.split_whitespace() {
                        // Hangul and Han break anywhere, so a few letters
                        // are room enough; a figure or a name should not.
                        let limit = if word.chars().any(|c| c >= '\u{1100}') {
                            6.0
                        } else {
                            14.0
                        };
                        need.least = need.least.max(measure(word).min(limit * body.size));
                    }
                }
                // Room to spare, so a cell that fits is not wrapped over a
                // rounding error.
                need.full = need.full.max(widest.ceil() + 2.0);
            }
        }
        for need in &mut needs {
            need.least = (need.least.ceil() + 2.0).max(3.0 * body.size).min(need.full.max(1.0));
        }
        ui.ctx()
            .data_mut(|d| d.insert_temp(id, (key, needs.clone())));
        needs
    }

    /// Investment Atlas: the rows of a table at the given column widths, in a
    /// rounded frame with the header on a band and a hairline between rows.
    #[allow(clippy::too_many_arguments)]
    fn table_rows(
        &mut self,
        ui: &mut Ui,
        rows: Vec<Vec<Cell<'_>>>,
        widths: &[f32],
        needs: &[Need],
        pad: egui::Vec2,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) {
        let origin = ui.cursor().min;
        let total: f32 = widths.iter().sum();
        let radius = 8;
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let line_height = ui.text_style_height(&TextStyle::Body);
        let band = ui.painter().add(egui::Shape::Noop);
        let mut y = origin.y;
        let count = rows.len();
        let aligns = std::mem::take(&mut self.table_alignments);

        for (index, row) in rows.into_iter().enumerate() {
            let mut x = origin.x;
            let mut height = line_height;
            for (column, cell) in row.into_iter().enumerate() {
                let Some(width) = widths.get(column) else {
                    break;
                };
                let inner = (width - 2.0 * pad.x).max(1.0);
                let spare = (inner - needs[column].full).max(0.0);
                // Alignment shifts the column's text block as a whole; a
                // single short cell is set against its own width below.
                let align = match aligns.get(column) {
                    Some(pulldown_cmark::Alignment::Right) => 1.0,
                    Some(pulldown_cmark::Alignment::Center) => 0.5,
                    _ => 0.0,
                };
                let own = if align > 0.0 {
                    cell_width(ui, &cell).min(inner)
                } else {
                    inner
                };
                let shift = if align > 0.0 && (spare > 0.0 || own < inner) {
                    ((inner - own) * align).floor()
                } else {
                    0.0
                };
                let rect = egui::Rect::from_min_size(
                    egui::pos2(x + pad.x + shift, y + pad.y),
                    egui::vec2(inner - shift, 10_000.0),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("cell", index, column))
                        .max_rect(rect)
                        .layout(
                            egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true),
                        ),
                );
                child.spacing_mut().item_spacing = egui::Vec2::ZERO;
                child.set_row_height(line_height);
                let strong = self.text_style.strong;
                self.text_style.strong |= index == 0;
                let start = std::mem::replace(&mut self.line.should_start_newline, false);
                let end = std::mem::replace(&mut self.line.should_end_newline, false);
                for (event, span) in cell {
                    self.event(&mut child, event, span, cache, options, inner);
                    if index == 0 {
                        // `**bold**` inside a header must not end its weight.
                        self.text_style.strong = true;
                    }
                }
                self.line.should_start_newline = start;
                self.line.should_end_newline = end;
                self.text_style.strong = strong;
                height = height.max(child.min_rect().bottom() - rect.top());
                x += width;
            }
            y += (height + 2.0 * pad.y).ceil();
            if index + 1 < count {
                ui.painter()
                    .hline(origin.x..=origin.x + total, y, line);
            }
            if index == 0 {
                let head = egui::Rect::from_min_max(origin, egui::pos2(origin.x + total, y));
                let corners = egui::CornerRadius {
                    nw: radius,
                    ne: radius,
                    sw: 0,
                    se: 0,
                };
                ui.painter().set(
                    band,
                    egui::Shape::rect_filled(head, corners, ui.visuals().faint_bg_color),
                );
            }
        }
        let rect = egui::Rect::from_min_max(origin, egui::pos2(origin.x + total, y));
        ui.painter()
            .rect_stroke(rect, radius, line, egui::StrokeKind::Inside);
        ui.allocate_rect(rect, egui::Sense::hover());
    }

    fn event(
        &mut self,
        ui: &mut Ui,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        match event {
            pulldown_cmark::Event::Start(tag) => self.start_tag(ui, tag, options),
            pulldown_cmark::Event::End(tag) => self.end_tag(ui, tag, cache, options, max_width),
            pulldown_cmark::Event::Text(text) => {
                self.event_text(text, ui);
            }
            pulldown_cmark::Event::Code(text) => {
                self.text_style.code = true;
                self.event_text(text, ui);
                self.text_style.code = false;
            }
            // Investment Atlas: `<br>`, the only way to break a line in a
            // table cell, breaks it.
            pulldown_cmark::Event::InlineHtml(text) if is_break(&text) => newline(ui),
            pulldown_cmark::Event::InlineHtml(text) => {
                self.event_text(text, ui);
            }

            pulldown_cmark::Event::Html(text) => {
                if options.html_fn.is_some() {
                    self.html_block.push_str(&text);
                } else {
                    self.event_text(text, ui);
                }
            }
            pulldown_cmark::Event::FootnoteReference(footnote) => {
                footnote_start(ui, &footnote);
            }
            pulldown_cmark::Event::SoftBreak => {
                soft_break(ui);
            }
            pulldown_cmark::Event::HardBreak => newline(ui),
            pulldown_cmark::Event::Rule => {
                self.line.try_insert_start(ui);
                rule(ui, self.line.can_insert_end());
            }
            pulldown_cmark::Event::TaskListMarker(mut checkbox) => {
                if options.mutable {
                    if ui
                        .add(egui::Checkbox::without_text(&mut checkbox))
                        .clicked()
                    {
                        self.checkbox_events.push(CheckboxClickEvent {
                            checked: checkbox,
                            span: src_span,
                        });
                    }
                } else {
                    ui.add(ImmutableCheckbox::without_text(&mut checkbox));
                }
            }
            pulldown_cmark::Event::InlineMath(tex) => {
                if let Some(math_fn) = options.math_fn {
                    math_fn(ui, &tex, true);
                }
            }
            pulldown_cmark::Event::DisplayMath(tex) => {
                if let Some(math_fn) = options.math_fn {
                    math_fn(ui, &tex, false);
                }
            }
        }
    }

    fn event_text(&mut self, text: CowStr, ui: &mut Ui) {
        let rich_text = self.text_style.to_richtext(ui, &text);
        if let Some(image) = &mut self.image {
            image.alt_text.push(rich_text);
        } else if let Some(block) = &mut self.code_block {
            block.content.push_str(&text);
        } else if let Some(link) = &mut self.link {
            link.text.push(rich_text);
        } else {
            ui.label(rich_text);
        }
    }

    fn start_tag(&mut self, ui: &mut Ui, tag: pulldown_cmark::Tag, options: &CommonMarkOptions) {
        match tag {
            pulldown_cmark::Tag::Paragraph => {
                self.line.try_insert_start(ui);
            }
            pulldown_cmark::Tag::Heading { level, .. } => {
                // Headings should always insert a newline even if it is at the start.
                // Whether this is okay in all scenarios is a different question.
                newline(ui);
                self.text_style.heading = Some(match level {
                    HeadingLevel::H1 => 0,
                    HeadingLevel::H2 => 1,
                    HeadingLevel::H3 => 2,
                    HeadingLevel::H4 => 3,
                    HeadingLevel::H5 => 4,
                    HeadingLevel::H6 => 5,
                });
            }

            // deliberately not using the built in alerts from pulldown-cmark as
            // the markdown itself cannot be localized :( e.g: [!TIP]
            pulldown_cmark::Tag::BlockQuote(_) => {
                self.is_blockquote = true;
            }
            pulldown_cmark::Tag::CodeBlock(c) => {
                match c {
                    pulldown_cmark::CodeBlockKind::Fenced(lang) => {
                        self.code_block = Some(crate::CodeBlock {
                            lang: Some(lang.to_string()),
                            content: "".to_string(),
                        });
                    }
                    pulldown_cmark::CodeBlockKind::Indented => {
                        self.code_block = Some(crate::CodeBlock {
                            lang: None,
                            content: "".to_string(),
                        });
                    }
                }
                self.line.try_insert_start(ui);
            }

            pulldown_cmark::Tag::List(point) => {
                if !self.list.is_inside_a_list() && self.line.can_insert_start() {
                    newline(ui);
                }

                if let Some(number) = point {
                    self.list.start_level_with_number(number);
                } else {
                    self.list.start_level_without_number();
                }
                self.line.should_start_newline = false;
                self.line.should_end_newline = false;
            }

            pulldown_cmark::Tag::Item => {
                self.is_list_item = true;
                self.list.start_item(ui, options);
            }

            pulldown_cmark::Tag::FootnoteDefinition(note) => {
                self.line.try_insert_start(ui);

                self.line.should_start_newline = false;
                self.line.should_end_newline = false;
                footnote(ui, &note);
            }
            pulldown_cmark::Tag::Table(alignments) => {
                self.table_alignments = alignments;
                self.is_table = true;
            }
            pulldown_cmark::Tag::TableHead => {}
            pulldown_cmark::Tag::TableRow => {}
            pulldown_cmark::Tag::TableCell => {}
            pulldown_cmark::Tag::Emphasis => {
                self.text_style.emphasis = true;
            }
            pulldown_cmark::Tag::Strong => {
                self.text_style.strong = true;
            }
            pulldown_cmark::Tag::Strikethrough => {
                self.text_style.strikethrough = true;
            }
            pulldown_cmark::Tag::Link { dest_url, .. } => {
                self.link = Some(crate::Link {
                    destination: dest_url.to_string(),
                    text: Vec::new(),
                });
            }
            pulldown_cmark::Tag::Image { dest_url, .. } => {
                self.image = Some(crate::Image::new(&dest_url, options));
            }
            pulldown_cmark::Tag::HtmlBlock => {
                self.line.try_insert_start(ui);
            }
            pulldown_cmark::Tag::MetadataBlock(_) => {}

            pulldown_cmark::Tag::DefinitionList => {
                self.line.try_insert_start(ui);
                self.def_list.is_first_item = true;
            }
            pulldown_cmark::Tag::DefinitionListTitle => {
                // we disable newline as the first title should not insert a newline
                // as we have already done that upon the DefinitionList Tag
                if !self.def_list.is_first_item {
                    self.line.try_insert_start(ui)
                } else {
                    self.def_list.is_first_item = false;
                }
            }
            pulldown_cmark::Tag::DefinitionListDefinition => {
                self.def_list.is_def_list_def = true;
            }
        }
    }

    fn end_tag(
        &mut self,
        ui: &mut Ui,
        tag: pulldown_cmark::TagEnd,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        match tag {
            pulldown_cmark::TagEnd::Paragraph => {
                self.line.try_insert_end(ui);
            }
            pulldown_cmark::TagEnd::Heading { .. } => {
                self.line.try_insert_end(ui);
                self.text_style.heading = None;
            }
            pulldown_cmark::TagEnd::BlockQuote(_) => {}
            pulldown_cmark::TagEnd::CodeBlock => {
                self.end_code_block(ui, cache, options, max_width);
            }

            pulldown_cmark::TagEnd::List(_) => {
                self.line.should_start_newline = true;
                self.line.should_end_newline = true;

                self.list.end_level(ui, self.line.can_insert_end());

                if !self.list.is_inside_a_list() {
                    // Reset all the state and make it ready for the next list that occurs
                    self.list = List::default();
                }
            }
            pulldown_cmark::TagEnd::Item => {}
            pulldown_cmark::TagEnd::FootnoteDefinition => {
                self.line.should_start_newline = true;
                self.line.should_end_newline = true;
                self.line.try_insert_end(ui);
            }
            pulldown_cmark::TagEnd::Table => {}
            pulldown_cmark::TagEnd::TableHead => {}
            pulldown_cmark::TagEnd::TableRow => {}
            pulldown_cmark::TagEnd::TableCell => {}
            pulldown_cmark::TagEnd::Emphasis => {
                self.text_style.emphasis = false;
            }
            pulldown_cmark::TagEnd::Strong => {
                self.text_style.strong = false;
            }
            pulldown_cmark::TagEnd::Strikethrough => {
                self.text_style.strikethrough = false;
            }
            pulldown_cmark::TagEnd::Link { .. } => {
                if let Some(link) = self.link.take() {
                    link.end(ui, cache);
                }
            }
            pulldown_cmark::TagEnd::Image { .. } => {
                if let Some(image) = self.image.take() {
                    image.end(ui, options);
                }
            }
            pulldown_cmark::TagEnd::HtmlBlock => {
                if let Some(html_fn) = options.html_fn {
                    html_fn(ui, &self.html_block);
                    self.html_block.clear();
                }
            }

            pulldown_cmark::TagEnd::MetadataBlock(_) => {}

            pulldown_cmark::TagEnd::DefinitionList => self.line.try_insert_end(ui),
            pulldown_cmark::TagEnd::DefinitionListTitle
            | pulldown_cmark::TagEnd::DefinitionListDefinition => {}
        }
    }

    fn end_code_block(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if let Some(block) = self.code_block.take() {
            block.end(ui, cache, options, max_width);
            self.line.try_insert_end(ui);
        }
    }
}

use super::reading_size;
use crate::{document_viewer, knowledge_links, theme};
use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

const INLINE_OUTLINE: f32 = 780.;

/// Room each side of the 목차 beside the text.
const SIDE_PAD: f32 = 14.;
/// Least room between the outline and the text column.
const GUTTER: f32 = 40.;

/// The column the text runs in: 넓게 보기 is the 문서 너비 every post
/// screen shares, 집중 읽기 a little narrower, 최대 너비 the whole room.
fn prose_width(available: f32, measure: f32, width: document_viewer::Width) -> f32 {
    use document_viewer::Width;
    match width {
        Width::Focus => available.min((measure * 0.8).round()),
        Width::Wide => available.min(measure),
        Width::Maximum => available,
    }
}

/// Section titles as the other reading screens set them
/// (`knowledge_links::reading_heading` for the first level, then the
/// steps egui_commonmark takes down from it).
/// Footnotes numbered in the order they are first cited, as printed
/// reports number them: the reader shows a raised `1`, not the label a
/// writer gave the note (`[^basis]`). Text in code is left alone.
fn number_footnotes(text: String) -> String {
    let options = Options::ENABLE_FOOTNOTES;
    let mut numbers = std::collections::HashMap::<String, usize>::new();
    let mut edits = Vec::new();
    for (event, range) in Parser::new_ext(&text, options).into_offset_iter() {
        let label = match &event {
            Event::FootnoteReference(label) => label,
            Event::Start(Tag::FootnoteDefinition(label)) => label,
            _ => continue,
        };
        let next = numbers.len() + 1;
        let number = *numbers.entry(label.to_string()).or_insert(next);
        // The label as written sits after the `[^` that opens the range.
        let written = &text[range.clone()];
        if let Some(start) = written.find("[^") {
            let from = range.start + start + 2;
            if let Some(len) = text[from..].find(']') {
                edits.push((from..from + len, number.to_string()));
            }
        }
    }
    if edits.is_empty() || numbers.keys().all(|label| label.parse::<usize>().is_ok()) {
        return text;
    }
    edits.sort_by_key(|(range, _)| range.start);
    edits.dedup_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, number) in edits {
        if range.start < at {
            continue;
        }
        out.push_str(&text[at..range.start]);
        out.push_str(&number);
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

fn heading_size(body: f32, level: usize) -> f32 {
    let step = match level {
        1 => 1.,
        2 => 0.835,
        3 => 0.668,
        4 => 0.501,
        5 => 0.334,
        _ => 0.167,
    };
    body + (knowledge_links::reading_heading(body) - body) * step
}

struct Heading {
    block: usize,
    label: String,
    level: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
    /// Where the reader starts on screen: the app's bar and menu coming or
    /// going (full screen) move it without changing its size.
    top: f32,
    /// 문서 너비, which sets where lines wrap.
    column: f32,
    outline: bool,
    measure: document_viewer::Width,
    font: f32,
    outline_width: f32,
    line_height: f32,
}

#[derive(Default)]
pub(crate) struct Outline {
    original: String,
    markdown: String,
    marker_prefix: String,
    uris: std::collections::BTreeSet<String>,
    headings: Vec<Heading>,
    blocks: Vec<Range<usize>>,
    first_level: usize,
    tables: Rc<std::collections::BTreeMap<usize, String>>,
    table_cache: Rc<RefCell<CommonMarkCache>>,
    active_block: usize,
    active_offset: f32,
    reading_anchor: Option<(usize, f32)>,
    outline_viewport: Option<(Option<usize>, f32)>,
    search_open: bool,
    toc_query: String,
    collapsed: std::collections::BTreeSet<usize>,
    query: String,
    matches: Vec<usize>,
    match_index: usize,
    scroll_y: f32,
    scroll_changed: Option<Instant>,
    previous_layout: Option<Layout>,
    /// The section to come back to once a changed layout has held still
    /// for a frame: a scroll asked for in the frame that moves the reader
    /// lands off by the distance it moved.
    settling: Option<(usize, f32)>,
    progress: f32,
    /// The kind of text over its title (리포트 보관함, 매크로 분석 …), in the
    /// accent colour as every post's heading has it.
    overline: String,
    /// Left edge and width of the whole reading area this frame, so the text
    /// column stands in its middle whether or not the outline is beside it.
    area: (f32, f32),
}

impl Outline {
    pub(crate) fn new(text: String) -> Self {
        let text = number_footnotes(text);
        let mut blocks = Vec::new();
        let mut headings = Vec::new();
        let mut tables = std::collections::BTreeMap::new();
        let mut depth = 0;
        let mut current = None::<Heading>;
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_DEFINITION_LIST;
        for (event, range) in Parser::new_ext(&text, options).into_offset_iter() {
            match event {
                Event::Start(tag) => {
                    if depth == 0
                        && matches!(
                            tag,
                            Tag::Paragraph
                                | Tag::Heading { .. }
                                | Tag::CodeBlock(_)
                                | Tag::List(_)
                                | Tag::BlockQuote(_)
                                | Tag::Table(_)
                        )
                    {
                        if let Tag::Heading { level, .. } = tag {
                            current = Some(Heading {
                                block: blocks.len(),
                                label: String::new(),
                                level: level as usize,
                            });
                        }
                        if matches!(tag, Tag::Table(_)) {
                            tables.insert(blocks.len(), text[range.clone()].to_owned());
                        }
                        blocks.push(range);
                    }
                    depth += 1;
                }
                Event::End(tag) => {
                    depth -= 1;
                    if depth == 0 && matches!(tag, TagEnd::Heading(_)) {
                        if let Some(mut heading) = current.take() {
                            heading.label = heading
                                .label
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ");
                            if !heading.label.is_empty() {
                                headings.push(heading);
                            }
                        }
                    }
                }
                Event::Text(text) | Event::Code(text) => {
                    if let Some(heading) = &mut current {
                        heading.label.push_str(&text);
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    if let Some(heading) = &mut current {
                        heading.label.push(' ');
                    }
                }
                _ => {}
            }
        }
        let marker_prefix = format!("<!--atlas-{}:", crate::domain::id());
        let mut markdown = String::with_capacity(text.len());
        let mut previous = 0;
        for (index, range) in blocks.iter().enumerate() {
            markdown.push_str(&text[previous..range.start]);
            markdown.push_str(&format!("{marker_prefix}{index}-->\n"));
            previous = if tables.contains_key(&index) {
                range.end
            } else {
                range.start
            };
        }
        markdown.push_str(&text[previous..]);
        let first_level = headings
            .iter()
            .map(|heading| heading.level)
            .min()
            .unwrap_or(1);
        let uris = knowledge_links::atlas_uris(&text);
        Self {
            original: text,
            uris,
            markdown,
            marker_prefix,
            headings,
            blocks,
            first_level,
            tables: Rc::new(tables),
            ..Self::default()
        }
    }

    /// Sets the line over the title: the kind of text or where it is kept.
    pub(crate) fn set_overline(&mut self, text: &str) {
        if self.overline != text {
            self.overline = text.to_owned();
        }
    }

    pub(crate) fn restore(&mut self, y: u32) {
        self.scroll_y = y as f32;
    }

    pub(crate) fn position(&self) -> u32 {
        self.scroll_y.max(0.).round() as u32
    }

    fn current_heading(&self) -> Option<&Heading> {
        self.headings
            .iter()
            .rfind(|h| h.level <= 4 && h.block <= self.active_block)
            .or_else(|| self.headings.first())
    }

    #[cfg(feature = "ui-audit")]
    pub(crate) fn current_section(&self) -> Option<&str> {
        self.current_heading().map(|heading| heading.label.as_str())
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        id: egui::Id,
        options: document_viewer::Options,
        identity: (&str, &str),
    ) -> Option<u32> {
        let width = ui
            .available_width()
            .min(ui.clip_rect().right() - ui.min_rect().left())
            .max(1.);
        self.area = (ui.available_rect_before_wrap().left(), width);
        let mut target = self.search(ui, id).map(|block| (block, 0.));
        let inline = width >= INLINE_OUTLINE;
        let outline = !self.headings.is_empty() && options.outline.unwrap_or(inline);
        let layout = Layout {
            width,
            height: ui.available_height(),
            top: ui.available_rect_before_wrap().top().round(),
            column: options.measure,
            outline,
            measure: options.width,
            font: options.size,
            outline_width: options.outline_width,
            line_height: options.line_height,
        };
        let changed = self
            .previous_layout
            .replace(layout)
            .is_some_and(|before| before != layout);
        if target.is_some() {
            self.settling = None;
        } else if changed {
            if self.scroll_y > 30. && self.settling.is_none() {
                self.settling = Some((self.active_block, self.active_offset));
            }
            ui.ctx().request_repaint();
        } else if let Some(anchor) = self.settling.take() {
            target = Some(anchor);
        }
        let edge = document_viewer::take_edge(ui.ctx()).or_else(|| {
            for (key, end) in [(egui::Key::Home, false), (egui::Key::End, true)] {
                if ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, key)) {
                    return Some(end);
                }
            }
            None
        });
        if let Some(end) = edge {
            self.settling = None;
            self.scroll_y = if end { 1.0e7 } else { 0. };
            target = None;
            self.reading_anchor = None;
        }
        if !outline {
            self.outline_viewport = None;
        }
        if outline && inline {
            let side = options.outline_width.min(width * 0.37);
            let height = ui.available_height().max(1.);
            ui.horizontal_top(|ui| {
                ui.add_space(SIDE_PAD);
                ui.allocate_ui_with_layout(
                    egui::vec2(side, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(side);
                        ui.add_space(14.);
                        self.outline_head(ui, side);
                        if let Some(selected) = self.sections(ui, id, height - 92.) {
                            target = Some((selected, 0.));
                        }
                    },
                );
                ui.add_space(SIDE_PAD);
                let (line, _) =
                    ui.allocate_exact_size(egui::vec2(1., height), egui::Sense::hover());
                ui.painter().vline(
                    line.center().x,
                    line.y_range(),
                    egui::Stroke::new(1_f32, ui.visuals().window_stroke.color.gamma_multiply(0.7)),
                );
                let body_width = (width - side - 2. * SIDE_PAD - 28.).max(1.);
                ui.allocate_ui_with_layout(
                    egui::vec2(body_width, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.body(ui, cache, id, target, (body_width, options), identity),
                );
            });
        } else {
            if outline {
                let height = ui.available_height() * 0.56;
                document_viewer::reader_menu(ui, "문서 목차", |ui| {
                    let side = options.outline_width.min(width * 0.7);
                    ui.set_width(side);
                    self.outline_head(ui, side);
                    if let Some(selected) = self.sections(ui, id, height) {
                        target = Some((selected, 0.));
                        ui.close_menu();
                    }
                });
            }
            self.body(ui, cache, id, target, (width, options), identity);
        }
        if let Some(time) = self.scroll_changed {
            let delay = Duration::from_millis(350);
            if time.elapsed() >= delay {
                self.scroll_changed = None;
                return Some(self.position());
            }
            ui.ctx()
                .request_repaint_after(delay - time.elapsed().min(delay));
        }
        None
    }

    /// The 목차 label and how far through the text the reader is: a thin
    /// accent line with the share read beside the label.
    fn outline_head(&self, ui: &mut egui::Ui, width: f32) {
        ui.horizontal(|ui| {
            ui.label(theme::overline(ui, "목차"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let read = ui.label(
                    egui::RichText::new(format!("{:.0}%", self.progress * 100.))
                        .size(12.)
                        .color(ui.visuals().weak_text_color()),
                );
                crate::ui_audit::mark(ui, &read, "읽은 비율", "status");
            });
        });
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 3.), egui::Sense::hover());
        let visuals = ui.visuals();
        ui.painter()
            .rect_filled(rect, 1.5, visuals.extreme_bg_color);
        let mut done = rect;
        done.set_width(rect.width() * self.progress.clamp(0., 1.));
        ui.painter().rect_filled(done, 1.5, visuals.hyperlink_color);
        ui.add_space(6.);
    }

    fn search(&mut self, ui: &mut egui::Ui, id: egui::Id) -> Option<usize> {
        let requested = document_viewer::take_find(ui.ctx());
        self.search_open |= requested;
        let jump = ui
            .ctx()
            .data_mut(|data| data.remove_temp::<usize>(id.with("jump")));
        if !self.search_open {
            return jump;
        }
        let mut target = jump;
        ui.horizontal(|ui| {
            let response = ui.add(
                crate::theme::field(&mut self.query)
                    .desired_width(180.)
                    .hint_text("본문에서 찾기"),
            );
            crate::ui_audit::mark(ui, &response, "본문 검색 입력", "searchbox");
            if requested {
                response.request_focus();
            }
            if response.changed() {
                let query = self.query.trim().to_lowercase();
                self.matches.clear();
                if !query.is_empty() {
                    self.matches
                        .extend(self.blocks.iter().enumerate().filter_map(|(i, range)| {
                            self.original[range.clone()]
                                .to_lowercase()
                                .contains(&query)
                                .then_some(i)
                        }));
                }
                self.match_index = 0;
                target = self.matches.first().copied();
            }
            let enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let previous =
                ui.small_button("이전").clicked() || (enter && ui.input(|i| i.modifiers.shift));
            if (ui.small_button("다음").clicked() || enter || previous) && !self.matches.is_empty()
            {
                let len = self.matches.len();
                self.match_index = if previous {
                    (self.match_index + len - 1) % len
                } else {
                    (self.match_index + 1) % len
                };
                target = self.matches.get(self.match_index).copied();
                response.request_focus();
            }
            if !self.query.is_empty() {
                ui.weak(if self.matches.is_empty() {
                    "일치 없음".into()
                } else {
                    format!("{} / {}", self.match_index + 1, self.matches.len())
                });
            }
            if ui.small_button("닫기").clicked() {
                self.search_open = false;
            }
        });
        target
    }

    fn sections(&mut self, ui: &mut egui::Ui, id: egui::Id, height: f32) -> Option<usize> {
        // A short outline is read at a glance; only a long one gets a search.
        let long = self.headings.iter().filter(|h| h.level <= 4).count() > 14;
        if long {
            ui.add(
                crate::theme::field(&mut self.toc_query)
                    .hint_text("목차 검색")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(4.);
        } else {
            self.toc_query.clear();
        }
        let filter = self.toc_query.trim().to_lowercase();
        let current = self.current_heading().map(|h| h.block);
        let view = (current, height.round());
        let follow = self.outline_viewport.replace(view) != Some(view) && filter.is_empty();
        let mut target = None;
        let pane =
            egui::ScrollArea::vertical()
                .id_salt(id.with("sections"))
                .max_height(height.max(44.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut hidden_below = None;
                    for (i, heading) in self
                        .headings
                        .iter()
                        .enumerate()
                        .filter(|(_, h)| h.level <= 4)
                    {
                        if !filter.is_empty() {
                            if !heading.label.to_lowercase().contains(&filter) {
                                continue;
                            }
                        } else if let Some(level) = hidden_below {
                            if heading.level > level {
                                continue;
                            }
                            hidden_below = None;
                        }
                        let parent = self
                            .headings
                            .get(i + 1)
                            .is_some_and(|h| h.level > heading.level && h.level <= 4);
                        let closed = filter.is_empty() && self.collapsed.contains(&heading.block);
                        if closed {
                            hidden_below = Some(heading.level);
                        }
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            let depth = heading.level.saturating_sub(self.first_level);
                            ui.add_space(8. + (depth as f32 * 12.).min(36.));
                            if parent && filter.is_empty() {
                                let toggle = ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(if closed { "▶" } else { "▼" })
                                                .size(9.)
                                                .color(ui.visuals().weak_text_color()),
                                        )
                                        .frame(false)
                                        .min_size(egui::vec2(16., 0.)),
                                    )
                                    .on_hover_text("하위 목차 접기 또는 펼치기");
                                if toggle.clicked() {
                                    if closed {
                                        self.collapsed.remove(&heading.block);
                                    } else {
                                        self.collapsed.insert(heading.block);
                                    }
                                }
                            } else {
                                ui.add_space(16.);
                            }
                            let active = current == Some(heading.block);
                            // Top sections in the text colour, deeper ones quieter;
                            // the one being read in the accent with a bar beside it.
                            let mut label = egui::RichText::new(&heading.label)
                                .size(if depth == 0 { 14.5 } else { 13.5 });
                            label = if active {
                                label.strong().color(ui.visuals().hyperlink_color)
                            } else if depth == 0 {
                                label.color(ui.visuals().text_color())
                            } else {
                                label.color(ui.visuals().weak_text_color())
                            };
                            let response = ui.add(egui::Button::new(label).wrap().frame(false));
                            if active {
                                let rect = response.rect;
                                let x = ui.max_rect().left() + 1.;
                                ui.painter().vline(
                                    x,
                                    rect.y_range().shrink(2.),
                                    egui::Stroke::new(2.5_f32, ui.visuals().hyperlink_color),
                                );
                            }
                            if active && follow && !ui.clip_rect().contains_rect(response.rect) {
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::Button,
                                    response.enabled(),
                                    active,
                                    &heading.label,
                                )
                            });
                            crate::ui_audit::mark_scrolled(ui, &response, &heading.label, "link");
                            if active {
                                crate::ui_audit::mark_scrolled(
                                    ui,
                                    &response,
                                    &format!("현재 목차 항목 · {}", heading.label),
                                    "status",
                                );
                            }
                            if response
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(&heading.label)
                                .clicked()
                            {
                                target = Some(heading.block);
                            }
                        });
                    }
                });
        if crate::ui_audit::worker_active() {
            let region = ui.interact(
                pane.inner_rect,
                id.with("outline-audit-region"),
                egui::Sense::hover(),
            );
            crate::ui_audit::mark(ui, &region, "목차 항목", "region");
        }
        target
    }

    fn body(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        id: egui::Id,
        target: Option<(usize, f32)>,
        layout: (f32, document_viewer::Options),
        identity: (&str, &str),
    ) {
        let (width, options) = layout;
        let active = Rc::new(Cell::new((0, 0.)));
        let viewport_top = ui.available_rect_before_wrap().top();
        let scroll_spacing = ui.spacing().item_spacing.y;
        let highlight = self
            .search_open
            .then(|| self.matches.get(self.match_index).copied())
            .flatten();
        let out = egui::ScrollArea::vertical()
            .id_salt(id.with("body"))
            .vertical_scroll_offset(self.scroll_y)
            .max_width(width)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let measure = prose_width(width, options.measure, options.width);
                // A column narrower than the room stands in the middle of the
                // whole reading area, title and all, as a page does: where the
                // outline is beside it the text keeps the place it has on every
                // other post (clear of the outline by at least `GUTTER`).
                let room = (width - measure).max(0.);
                let (left, full) = self.area;
                let centred = left + ((full - measure) / 2.) - ui.max_rect().left();
                let margin = if room >= 2. * GUTTER {
                    centred.clamp(GUTTER, room - GUTTER)
                } else {
                    room / 2.
                }
                .floor();
                ui.set_min_width(width);
                ui.horizontal_top(|ui| {
                    let spacing = ui.spacing().item_spacing;
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.add_space(margin);
                    ui.allocate_ui_with_layout(
                        egui::vec2(measure, 0.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing = spacing;
                            ui.set_width(measure);
                            // Short windows keep the same rhythm, tighter, so
                            // the first lines stay in view under a dock.
                            let roomy = ui.ctx().screen_rect().height() >= 760.;
                            let gap = |large: f32, small: f32| if roomy { large } else { small };
                            ui.add_space(gap(20., 14.));
                            if !identity.0.is_empty() {
                                if !self.overline.is_empty() {
                                    ui.label(
                                        theme::overline(ui, &self.overline)
                                            .color(ui.visuals().hyperlink_color),
                                    );
                                    ui.add_space(6.);
                                }
                                let reading = crate::page_kit::Reading {
                                    size: options.size,
                                    line: options.line_height,
                                    width: options.measure,
                                };
                                let title = ui.add(
                                    egui::Label::new(theme::headline(
                                        identity.0,
                                        reading.display(),
                                    ))
                                    .wrap()
                                    .selectable(true),
                                );
                                crate::ui_audit::mark_scrolled(
                                    ui,
                                    &title,
                                    "읽기 본문 제목",
                                    "heading",
                                );
                                if !identity.1.is_empty() {
                                    ui.add_space(gap(10., 6.));
                                    crate::page_kit::meta(ui, identity.1);
                                }
                                ui.add_space(gap(18., 12.));
                                crate::page_kit::rule(ui);
                                ui.add_space(gap(22., 14.));
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(measure, 0.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_max_width(measure);
                                    reading_size::apply_premium(
                                        ui,
                                        options.size,
                                        options.line_height,
                                    );
                                    ui.style_mut().interaction.selectable_labels = true;
                                    ui.spacing_mut().item_spacing.y =
                                        (options.paragraph_gap - 10.).clamp(3., 10.);
                                    let current = Rc::clone(&active);
                                    let marker_prefix = self.marker_prefix.clone();
                                    let audit = crate::ui_audit::worker_active();
                                    let headings = self
                                        .headings
                                        .iter()
                                        .map(|h| {
                                            (h.block, (h.level, audit.then(|| h.label.clone())))
                                        })
                                        .collect::<std::collections::BTreeMap<_, _>>();
                                    let tables = Rc::clone(&self.tables);
                                    let table_cache = Rc::clone(&self.table_cache);
                                    let anchor = move |ui: &mut egui::Ui, html: &str| {
                                        if let Some(index) = html
                                            .trim()
                                            .strip_prefix(&marker_prefix)
                                            .and_then(|text| text.strip_suffix("-->"))
                                            .and_then(|text| text.parse::<usize>().ok())
                                        {
                                            let heading = headings.get(&index);
                                            if let Some((level, _)) = heading {
                                                let factor = match level {
                                                    1 => 1.,
                                                    2 => 0.835,
                                                    3 => 0.668,
                                                    4 => 0.501,
                                                    5 => 0.334,
                                                    _ => 0.167,
                                                };
                                                let size = heading_size(options.size, *level);
                                                if let Some(font) = ui
                                                    .style_mut()
                                                    .text_styles
                                                    .get_mut(&egui::TextStyle::Heading)
                                                {
                                                    font.size = (options.size
                                                        + (size - options.size) / factor)
                                                        .max(1.);
                                                }
                                            }
                                            let point = ui.next_widget_position();
                                            if let Some((_, Some(title))) = heading {
                                                let rect = egui::Rect::from_min_size(
                                                    point,
                                                    egui::vec2(4., options.size),
                                                );
                                                if ui.is_rect_visible(rect) {
                                                    let response = ui.interact(
                                                        rect,
                                                        id.with(("audit-heading", index)),
                                                        egui::Sense::hover(),
                                                    );
                                                    crate::ui_audit::mark_scrolled(
                                                        ui,
                                                        &response,
                                                        &format!("본문 절 · {title}"),
                                                        "heading",
                                                    );
                                                }
                                            }
                                            if Some(index) == highlight {
                                                ui.painter().rect_filled(
                                                    egui::Rect::from_min_size(
                                                        point,
                                                        egui::vec2(3., options.size),
                                                    ),
                                                    1.,
                                                    ui.visuals().hyperlink_color,
                                                );
                                                ui.add_space(2.);
                                            }
                                            if point.y <= viewport_top + 32. {
                                                current.set((index, viewport_top - point.y));
                                            }
                                            if let Some((_, offset)) =
                                                target.filter(|(block, _)| *block == index)
                                            {
                                                ui.scroll_to_rect_animation(
                                                    egui::Rect::from_min_size(
                                                        // egui's top alignment subtracts the surrounding
                                                        // scroll area's spacing from the target offset.
                                                        point
                                                            + egui::vec2(
                                                                0.,
                                                                offset + scroll_spacing,
                                                            ),
                                                        egui::Vec2::splat(1.),
                                                    ),
                                                    Some(egui::Align::Min),
                                                    egui::style::ScrollAnimation::none(),
                                                );
                                            }
                                            if let Some(table) = tables.get(&index) {
                                                ui.push_id((id, index), |ui| {
                                                    // As wide as the text around it: a
                                                    // long cell wraps, so the page keeps
                                                    // one right edge.
                                                    let table_width = measure.min(f32::from(
                                                        options.visuals.table_maximum,
                                                    ));
                                                    ui.set_max_width(table_width);
                                                    egui::ScrollArea::horizontal()
                                                        .max_width((table_width - 6.).max(1.))
                                                        .auto_shrink([true, true])
                                                        .show(ui, |ui| {
                                                            let mut cache =
                                                                table_cache.borrow_mut();
                                                            reading_size::apply_premium(
                                                                ui,
                                                                options.size,
                                                                options.line_height,
                                                            );
                                                            CommonMarkViewer::new()
                                                                .show(ui, &mut cache, table);
                                                        });
                                                    ui.add_space(8.);
                                                    ui.set_max_width(measure);
                                                });
                                            }
                                        } else {
                                            ui.label(html);
                                        }
                                    };
                                    for uri in &self.uris {
                                        cache.add_link_hook(uri);
                                    }
                                    knowledge_links::with_line_height(
                                        ui,
                                        options.line_height,
                                        |ui| {
                                            CommonMarkViewer::new()
                                                .explicit_image_uri_scheme(true)
                                                .max_image_width(Some(measure as usize))
                                                .render_html_fn(Some(&anchor))
                                                .show(ui, cache, &self.markdown);
                                        },
                                    );
                                    for uri in &self.uris {
                                        if cache.remove_link_hook(uri) == Some(true) {
                                            if let Some(target) =
                                                knowledge_links::Target::parse(uri)
                                            {
                                                knowledge_links::queue_open(ui.ctx(), target);
                                            }
                                        }
                                    }
                                },
                            );
                        },
                    );
                });
            });
        let y = out.state.offset.y;
        let visible_anchor = active.get();
        // An enlarged viewport can reach the end before the chosen section reaches its top.
        // Keep the logical position until the reader scrolls again: the
        // eased scroll toward the section moves the page too, so only the
        // reader's own new wheel step, drag or keys end it (not the eased
        // rest of a turn that came before the click).
        let reader_scrolled = ui.input(|input| {
            input.raw_scroll_delta.y != 0.
                || input.pointer.is_decidedly_dragging()
                || [
                    egui::Key::PageUp,
                    egui::Key::PageDown,
                    egui::Key::ArrowUp,
                    egui::Key::ArrowDown,
                    egui::Key::Space,
                    egui::Key::Home,
                    egui::Key::End,
                ]
                .into_iter()
                .any(|key| input.key_pressed(key))
        });
        if target.is_some() {
            self.reading_anchor = target;
        } else if reader_scrolled
            || self
                .reading_anchor
                .is_some_and(|(block, _)| visible_anchor.0 >= block)
        {
            self.reading_anchor = None;
        }
        (self.active_block, self.active_offset) = self
            .settling
            .or(self.reading_anchor)
            .unwrap_or(visible_anchor);
        if (y - self.scroll_y).abs() >= 1. {
            self.scroll_changed = Some(Instant::now());
            ui.ctx().request_repaint();
        }
        self.scroll_y = y;
        let max = (out.content_size.y - out.inner_rect.height()).max(0.);
        self.progress = if max > 1. {
            (y / max).clamp(0., 1.)
        } else {
            1.
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarged_headings_stay_above_body_and_prose_is_bounded() {
        use document_viewer::Width;
        assert_eq!(prose_width(3547., 820., Width::Wide), 820.);
        assert_eq!(prose_width(3547., 820., Width::Focus), 656.);
        assert_eq!(prose_width(3547., 820., Width::Maximum), 3547.);
        assert_eq!(prose_width(595., 820., Width::Wide), 595.);
        for font in [16., 20., 24., 28., 36.] {
            let [title, section, topic] = [1, 2, 3].map(|level| heading_size(font, level));
            assert!(title > section && section > topic && topic > font);
        }
        assert_eq!(heading_size(18., 1), knowledge_links::reading_heading(18.));
    }

    #[test]
    fn footnotes_are_numbered_in_order_and_code_is_kept() {
        let text = "근거[^basis]와 출처[^src], 다시[^basis].\n\n```\n[^code]\n```\n\n[^src]: 출처\n[^basis]: 기준\n";
        let numbered = number_footnotes(text.into());
        assert_eq!(
            numbered,
            "근거[^1]와 출처[^2], 다시[^1].\n\n```\n[^code]\n```\n\n[^2]: 출처\n[^1]: 기준\n"
        );
        let plain = "숫자[^1]\n\n[^1]: 이미 번호\n".to_string();
        assert_eq!(number_footnotes(plain.clone()), plain);
    }

    #[test]
    fn outline_links_real_headings_without_changing_reference_links() {
        let source = "# **시장** [보고서][link]\r\n\r\n본문\r\n\r\n```md\r\n# 코드 안 제목\r\n```\r\n\r\n다음 `단계`\r\n---\r\n\r\n## 회사\r\n\r\n## 회사\r\n\r\n[link]: https://example.org\r\n";
        let outline = Outline::new(source.into());
        let labels: Vec<_> = outline
            .headings
            .iter()
            .map(|h| (h.level, h.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                (1, "시장 보고서"),
                (2, "다음 단계"),
                (2, "회사"),
                (2, "회사")
            ]
        );
        let anchors = Parser::new(&outline.markdown).filter(|event| {
            matches!(event, Event::Html(text) if text.starts_with(&outline.marker_prefix))
        }).count();
        assert_eq!(anchors, outline.blocks.len());
        assert!(Parser::new(&outline.markdown).any(|event| matches!(event,
            Event::Start(Tag::Link { dest_url, .. }) if dest_url.as_ref() == "https://example.org")));
        assert!(Outline::new("제목 없는 본문".into()).headings.is_empty());
    }
}

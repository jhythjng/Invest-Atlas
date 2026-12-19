use crate::{app::Atlas, domain::Document, theme};
use eframe::egui;
use std::{ops::Range, sync::Arc};

/// Byte ranges of nonempty Markdown blocks. Delimiters stay in the source buffer.
fn block_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = None;
    let mut end = 0;
    let mut offset = 0;
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() && fence.is_none() {
            if let Some(start) = start.take() {
                ranges.push(start..end);
            }
        } else {
            start.get_or_insert(offset);
            end = offset + line.trim_end_matches(['\r', '\n']).len();
            if let Some(marker @ ('`' | '~')) = trimmed.chars().next() {
                let width = trimmed
                    .bytes()
                    .take_while(|byte| *byte == marker as u8)
                    .count();
                if width >= 3 {
                    match fence {
                        None => fence = Some((marker, width)),
                        Some((open, minimum))
                            if open == marker
                                && minimum <= width
                                && trimmed[width..].trim().is_empty() =>
                        {
                            fence = None
                        }
                        _ => {}
                    }
                }
            }
        }
        offset += line.len();
    }
    if let Some(start) = start {
        ranges.push(start..end);
    }
    ranges
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextKind {
    Paragraph,
    Heading,
    Subheading,
    Bullet,
    Task,
    Quote,
}

impl TextKind {
    const ALL: [Self; 6] = [
        Self::Paragraph,
        Self::Heading,
        Self::Subheading,
        Self::Bullet,
        Self::Task,
        Self::Quote,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Paragraph => "문단",
            Self::Heading => "제목",
            Self::Subheading => "소제목",
            Self::Bullet => "글머리 기호",
            Self::Task => "할 일",
            Self::Quote => "인용",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Paragraph => "",
            Self::Heading => "## ",
            Self::Subheading => "### ",
            Self::Bullet => "- ",
            Self::Task => "- [ ] ",
            Self::Quote => "> ",
        }
    }
}

fn task(source: &str) -> Option<(bool, &str)> {
    let bytes = source.as_bytes();
    match bytes {
        [b'-' | b'*' | b'+', b' ', b'[', check @ (b' ' | b'x' | b'X'), b']', ..]
            if bytes.len() == 5 || bytes[5] == b' ' =>
        {
            Some((*check != b' ', source.get(6..).unwrap_or_default()))
        }
        _ => None,
    }
}

fn simple_text(source: &str) -> Option<(TextKind, &str)> {
    if source.contains(['\r', '\n']) {
        return None;
    }
    if let Some((_, text)) = task(source) {
        return Some((TextKind::Task, text));
    }
    let heading = source.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&heading) {
        let text = source[heading..].strip_prefix(' ')?;
        let kind = if heading <= 2 {
            TextKind::Heading
        } else {
            TextKind::Subheading
        };
        return Some((kind, text));
    }
    for (prefix, kind) in [
        ("> ", TextKind::Quote),
        ("- ", TextKind::Bullet),
        ("* ", TextKind::Bullet),
        ("+ ", TextKind::Bullet),
    ] {
        if let Some(text) = source.strip_prefix(prefix) {
            return Some((kind, text));
        }
    }
    if source.starts_with([' ', '\t', '|', '<', '>'])
        || source.starts_with("```")
        || source.starts_with("~~~")
        || source.bytes().filter(|b| *b != b' ').all(|b| b == b'-')
    {
        return None;
    }
    Some((TextKind::Paragraph, source))
}

fn convert(source: &str, kind: TextKind) -> Option<String> {
    let (original, text) = simple_text(source)?;
    (original != kind && !text.trim().is_empty()).then(|| format!("{}{text}", kind.prefix()))
}

fn separator(body: &str) -> &'static str {
    if body.contains("\r\n") {
        "\r\n\r\n"
    } else {
        "\n\n"
    }
}

fn insert(body: &mut String, ranges: &[Range<usize>], slot: usize, text: &str) {
    let gap = separator(body);
    if let Some(previous) = slot.checked_sub(1).and_then(|index| ranges.get(index)) {
        body.insert_str(previous.end, &format!("{gap}{text}"));
    } else if let Some(first) = ranges.first() {
        body.insert_str(first.start, &format!("{text}{gap}"));
    } else {
        *body = text.to_owned();
    }
}

fn move_block(body: &mut String, ranges: &[Range<usize>], from: usize, to: usize) {
    let start = from.min(to);
    let end = from.max(to);
    let scope = &ranges[start..=end];
    let mut blocks: Vec<_> = scope.iter().map(|r| &body[r.clone()]).collect();
    let item = blocks.remove(from - start);
    blocks.insert(to - start, item);
    let mut output = String::from(blocks[0]);
    for (pair, block) in scope.windows(2).zip(blocks.iter().skip(1)) {
        output.push_str(&body[pair[0].end..pair[1].start]);
        output.push_str(block);
    }
    body.replace_range(scope[0].start..scope[scope.len() - 1].end, &output);
}

enum Action {
    Draft(usize, TextKind),
    Insert(usize, &'static str),
    Duplicate(usize),
    Delete(usize),
    Convert(usize, TextKind),
    Move(usize, usize),
}

#[derive(Clone, Default)]
struct EditState {
    generation: u64,
    draft: Option<Draft>,
    undo: Option<(Arc<str>, Arc<str>)>,
}

#[derive(Clone)]
struct Draft {
    slot: usize,
    kind: TextKind,
    text: String,
}

fn insertion_menu(ui: &mut egui::Ui, slot: usize, action: &mut Option<Action>) {
    for kind in TextKind::ALL {
        if ui.button(kind.label()).clicked() {
            *action = Some(Action::Draft(slot, kind));
            ui.close_menu();
        }
    }
    ui.separator();
    if ui.button("구분선").clicked() {
        *action = Some(Action::Insert(slot, "---"));
        ui.close_menu();
    }
    if ui.button("코드").clicked() {
        *action = Some(Action::Insert(slot, "```\n\n```"));
        ui.close_menu();
    }
    for &(label, template) in super::BLOCKS
        .iter()
        .filter(|(_, text)| text.contains("| ---"))
    {
        if ui.button(label).clicked() {
            *action = Some(Action::Insert(slot, template));
            ui.close_menu();
        }
    }
}

fn block_label<'a>(source: &'a str, analysis: Option<&AnalysisTable<'a>>) -> &'a str {
    if let Some(table) = analysis {
        return table
            .title
            .map_or("표", |title| title.trim_start_matches("### "));
    }
    let first = source.lines().next().unwrap_or_default().trim_start();
    if first.starts_with('|') {
        "표"
    } else if first.starts_with("```") || first.starts_with("~~~") {
        "코드"
    } else if first == "---" {
        "구분선"
    } else {
        simple_text(first).map_or("문단", |(kind, _)| kind.label())
    }
}

fn edit_checklist(
    ui: &mut egui::Ui,
    source: &str,
    state_id: egui::Id,
    can_toggle: bool,
) -> Option<String> {
    let mut result = String::new();
    let rows = source.split_inclusive('\n').map(|line| {
        let end = line.trim_end_matches(['\r', '\n']).len();
        (&line[..end], &line[end..])
    });
    if !rows.clone().all(|(line, _)| task(line).is_some()) {
        return None;
    }
    for (index, (line, newline)) in rows.enumerate() {
        let (mut checked, label) = task(line).expect("validated task");
        let mut label = label.to_owned();
        let (toggle, edited) = ui
            .horizontal(|ui| {
                let toggle = ui
                    .add_enabled(can_toggle, egui::Checkbox::without_text(&mut checked))
                    .on_hover_text(if checked {
                        "미완료로 표시"
                    } else {
                        "완료로 표시"
                    })
                    .changed();
                let edited = ui
                    .add(
                        egui::TextEdit::singleline(&mut label)
                            .id(state_id.with(index))
                            .desired_width(f32::INFINITY)
                            .frame(false)
                            .hint_text("할 일"),
                    )
                    .changed();
                (toggle, edited)
            })
            .inner;
        if toggle || edited {
            result.push_str(&line[..3]);
            result.push(if toggle {
                if checked {
                    'x'
                } else {
                    ' '
                }
            } else {
                char::from(line.as_bytes()[3])
            });
            result.push_str("] ");
            result.push_str(&label);
        } else {
            result.push_str(line);
        }
        result.push_str(newline);
    }
    Some(result)
}

fn draft(
    ui: &mut egui::Ui,
    key: egui::Id,
    state: &mut EditState,
    index: usize,
    can_restructure: bool,
) -> Option<(usize, String)> {
    let draft = state.draft.as_mut()?;
    if draft.slot != index {
        return None;
    }
    let id = key.with("draft");
    let (response, cancel) = ui
        .horizontal(|ui| {
            ui.label(draft.kind.label());
            let response = ui.add(
                egui::TextEdit::singleline(&mut draft.text)
                    .id(id)
                    .desired_width((ui.available_width() - 70.).max(60.))
                    .hint_text("내용 입력"),
            );
            (response, ui.small_button("취소").clicked())
        })
        .inner;
    let interrupted = !can_restructure
        && (response.lost_focus()
            || ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Disabled)))
            }));
    if interrupted {
        draft.text.clear();
    }
    if cancel {
        state.draft = None;
        return None;
    }
    if response.changed() && !draft.text.trim().is_empty() && can_restructure {
        let text = format!("{}{}", draft.kind.prefix(), draft.text);
        state.draft = None;
        return Some((index, text));
    }
    None
}

pub(super) fn edit(a: &mut Atlas, ui: &mut egui::Ui, doc: &mut Document) {
    let key = egui::Id::new(("block-editor", &doc.id));
    let mut state = ui
        .data(|data| data.get_temp::<EditState>(key))
        .unwrap_or_default();
    let can_restructure = !a.desk.ime_preedit;
    let ranges = block_ranges(&doc.body);
    let mut action = None;
    let mut inserted = None;
    let mut changes = Vec::new();
    let mut undo = false;
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(can_restructure, |ui| {
            ui.menu_button(
                if ranges.is_empty() {
                    "＋ 첫 블록 추가"
                } else {
                    "＋ 블록 추가"
                },
                |ui| {
                    insertion_menu(ui, ranges.len(), &mut action);
                },
            );
            if state
                .undo
                .as_ref()
                .is_some_and(|(_, current)| current.as_ref() == doc.body)
            {
                undo = ui.small_button("블록 작업 취소").clicked();
            }
        });
    });
    if undo {
        if let Some((previous, _)) = state.undo.take() {
            doc.body = previous.to_string();
            state.generation += 1;
            state.draft = None;
            ui.data_mut(|data| data.insert_temp(key, state));
            return;
        }
    }
    for (index, range) in ranges.iter().enumerate() {
        if let Some(value) = draft(ui, key, &mut state, index, can_restructure) {
            inserted = Some(value);
        }
        let source = &doc.body[range.clone()];
        let mut analysis = AnalysisTable::parse(source);
        let editor_id = key.with((state.generation, index));
        ui.push_id(editor_id, |ui| {
            let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
            let card = egui::Frame::new()
                .stroke(stroke)
                .corner_radius(5)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let grip = ui
                            .add_enabled(
                                can_restructure,
                                egui::Label::new("⋮⋮").sense(egui::Sense::drag()),
                            )
                            .on_hover_text("드래그하여 이동");
                        grip.dnd_set_drag_payload((key, index));
                        ui.small(block_label(source, analysis.as_ref()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(can_restructure, |ui| {
                                block_menu(ui, index, ranges.len(), source, &mut action);
                                ui.menu_button("＋", |ui| {
                                    insertion_menu(ui, index + 1, &mut action)
                                })
                                .response
                                .on_hover_text("아래에 블록 추가");
                            });
                        });
                    });
                    let change = if let Some(table) = &mut analysis {
                        table.editor(ui).then(|| table.markdown())
                    } else {
                        edit_content(ui, source, editor_id, a.prefs.layout.size, can_restructure)
                    };
                    if let Some(text) = change.filter(|text| text != source) {
                        changes.push((range.clone(), text));
                    }
                })
                .response;
            let is_target = |(document, from): (egui::Id, usize)| {
                document == key && from != index && from < ranges.len()
            };
            if can_restructure
                && card
                    .dnd_hover_payload()
                    .is_some_and(|drag| is_target(*drag))
            {
                ui.painter().rect_stroke(
                    card.rect,
                    5,
                    egui::Stroke::new(1.5_f32, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
                if let Some(drag) = card.dnd_release_payload::<(egui::Id, usize)>() {
                    action = Some(Action::Move(drag.1, index));
                }
            }
        });
    }
    if let Some(value) = draft(ui, key, &mut state, ranges.len(), can_restructure) {
        inserted = Some(value);
    }
    let structure_unchanged = changes.is_empty();
    for (range, text) in changes.into_iter().rev() {
        doc.body.replace_range(range, &text);
    }
    if can_restructure && structure_unchanged {
        if let Some((slot, text)) = inserted {
            restructure(&mut doc.body, &mut state, |body| {
                insert(body, &ranges, slot, &text)
            });
            let editor = key.with((state.generation, slot));
            let focus = if task(&text).is_some() {
                editor.with(0)
            } else {
                editor
            };
            ui.memory_mut(|memory| memory.request_focus(focus));
        } else if let Some(action) = action {
            apply_action(ui, key, &mut doc.body, &ranges, &mut state, action);
        }
    }
    ui.data_mut(|data| data.insert_temp(key, state));
}

fn block_menu(
    ui: &mut egui::Ui,
    index: usize,
    len: usize,
    source: &str,
    action: &mut Option<Action>,
) {
    ui.menu_button("···", |ui| {
        ui.menu_button("위에 블록 추가", |ui| {
            insertion_menu(ui, index, action)
        });
        if let Some((kind, _)) = simple_text(source).filter(|(_, text)| !text.trim().is_empty()) {
            ui.menu_button("블록 유형 변경", |ui| {
                for target in TextKind::ALL.into_iter().filter(|target| *target != kind) {
                    if ui.button(target.label()).clicked() {
                        *action = Some(Action::Convert(index, target));
                        ui.close_menu();
                    }
                }
            });
        }
        if ui
            .add_enabled(index > 0, egui::Button::new("위로 이동"))
            .clicked()
        {
            *action = Some(Action::Move(index, index - 1));
            ui.close_menu();
        }
        if ui
            .add_enabled(index + 1 < len, egui::Button::new("아래로 이동"))
            .clicked()
        {
            *action = Some(Action::Move(index, index + 1));
            ui.close_menu();
        }
        if ui.button("블록 복제").clicked() {
            *action = Some(Action::Duplicate(index));
            ui.close_menu();
        }
        if crate::deletion::icon(ui, "블록 삭제").clicked() {
            *action = Some(Action::Delete(index));
            ui.close_menu();
        }
    })
    .response
    .on_hover_text("블록 작업");
}

fn edit_content(
    ui: &mut egui::Ui,
    source: &str,
    id: egui::Id,
    size: f32,
    can_restructure: bool,
) -> Option<String> {
    if let Some(text) = edit_checklist(ui, source, id, can_restructure) {
        return Some(text);
    }
    if source.trim() == "---" {
        ui.separator();
        return None;
    }
    if let Some((kind @ (TextKind::Heading | TextKind::Subheading), label)) = simple_text(source) {
        let prefix = &source[..source.len() - label.len()];
        let mut label = label.to_owned();
        let heading_size = if kind == TextKind::Heading {
            size + 6.
        } else {
            size + 2.
        };
        return ui
            .add(
                egui::TextEdit::singleline(&mut label)
                    .id(id)
                    .font(theme::title_font(heading_size))
                    .frame(false)
                    .desired_width(f32::INFINITY),
            )
            .changed()
            .then(|| format!("{prefix}{label}"));
    }
    let mut text = source.to_owned();
    ui.add(
        egui::TextEdit::multiline(&mut text)
            .id(id)
            .frame(false)
            .font(egui::FontId::proportional(size))
            .desired_width(f32::INFINITY)
            .desired_rows(1),
    )
    .changed()
    .then_some(text)
}

fn restructure(body: &mut String, state: &mut EditState, action: impl FnOnce(&mut String)) {
    let previous: Arc<str> = Arc::from(body.as_str());
    action(body);
    if previous.as_ref() != body {
        state.generation += 1;
        state.draft = None;
        state.undo = Some((previous, Arc::from(body.as_str())));
    }
}

fn apply_action(
    ui: &egui::Ui,
    key: egui::Id,
    body: &mut String,
    ranges: &[Range<usize>],
    state: &mut EditState,
    action: Action,
) {
    if let Action::Draft(slot, kind) = action {
        state.draft = Some(Draft {
            slot,
            kind,
            text: String::new(),
        });
        ui.memory_mut(|memory| memory.request_focus(key.with("draft")));
        return;
    }
    restructure(body, state, |body| match action {
        Action::Draft(..) => unreachable!(),
        Action::Insert(slot, template) => {
            let line_end = if separator(body) == "\r\n\r\n" {
                "\r\n"
            } else {
                "\n"
            };
            let text = template.replace('\n', line_end);
            insert(body, ranges, slot, &text);
        }
        Action::Duplicate(index) => {
            let text = body[ranges[index].clone()].to_owned();
            insert(body, ranges, index + 1, &text);
        }
        Action::Delete(index) => {
            let range = &ranges[index];
            let deletion = if let Some(next) = ranges.get(index + 1) {
                range.start..next.start
            } else if index > 0 {
                ranges[index - 1].end..range.end
            } else {
                range.clone()
            };
            body.replace_range(deletion, "");
        }
        Action::Convert(index, kind) => {
            let range = ranges[index].clone();
            if let Some(text) = convert(&body[range.clone()], kind) {
                body.replace_range(range, &text);
            }
        }
        Action::Move(from, to) => move_block(body, ranges, from, to),
    });
}

/// Recognize pipe tables, including the built-in titled analysis templates.
struct AnalysisTable<'a> {
    title: Option<&'a str>,
    header: &'a str,
    divider: &'a str,
    fields: Vec<String>,
    edited_header: bool,
    rows: Vec<Vec<String>>,
    line_end: &'static str,
}

fn markdown_cells(line: &str) -> Option<Vec<String>> {
    let content = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut escaped = false;
    for ch in content.chars() {
        if ch == '|' && !escaped {
            cells.push(cell.trim().to_owned());
            cell.clear();
        } else {
            cell.push(ch);
        }
        escaped = ch == '\\' && !escaped;
    }
    if escaped {
        return None;
    }
    cells.push(cell.trim().to_owned());
    Some(cells)
}

fn markdown_cell_text(value: &str) -> String {
    let mut escaped = false;
    let mut text = String::new();
    for ch in value.trim().chars() {
        if ch == '|' && !escaped {
            text.push('\\');
        }
        text.push(ch);
        escaped = ch == '\\' && !escaped;
    }
    text
}

impl<'a> AnalysisTable<'a> {
    fn parse(source: &'a str) -> Option<Self> {
        let mut lines = source.lines();
        let first = lines.next()?;
        let title = matches!(
            first,
            "### 실적 추정" | "### 밸류에이션" | "### 시나리오 분석" | "### 추적 지표"
        )
        .then_some(first);
        let header = match title {
            Some(_) => lines.next()?,
            None => first,
        };
        let fields = markdown_cells(header)?;
        let divider = lines.next()?;
        let alignment = markdown_cells(divider)?;
        if alignment.len() != fields.len()
            || alignment.iter().any(|cell| {
                let hyphens = cell.trim_matches(':');
                hyphens.len() < 3 || !hyphens.bytes().all(|byte| byte == b'-')
            })
        {
            return None;
        }
        let rows: Vec<_> = lines.map(markdown_cells).collect::<Option<_>>()?;
        if rows.iter().any(|row| row.len() != fields.len()) {
            return None;
        }
        let line_end = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        Some(Self {
            title,
            header,
            divider,
            fields,
            edited_header: false,
            rows,
            line_end,
        })
    }

    fn markdown(&self) -> String {
        let mut text = String::new();
        if let Some(title) = self.title {
            text.push_str(title);
            text.push_str(self.line_end);
        }
        if self.edited_header {
            write_table_cells(&mut text, &self.fields);
        } else {
            text.push_str(self.header);
        }
        text.push_str(self.line_end);
        text.push_str(self.divider);
        for row in &self.rows {
            text.push_str(self.line_end);
            write_table_cells(&mut text, row);
        }
        text
    }

    fn editor(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let mut header_changed = false;
        let mut remove = None;
        let can_remove = self.rows.len() > 1;
        let column_width =
            ((ui.available_width() - 55.) / self.fields.len() as f32).clamp(80., 220.);
        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("block-table").striped(true).show(ui, |ui| {
                for field in &mut self.fields {
                    if self.title.is_none() {
                        header_changed |= ui
                            .add(
                                egui::TextEdit::singleline(field)
                                    .font(egui::TextStyle::Small)
                                    .desired_width(column_width)
                                    .hint_text("열 이름"),
                            )
                            .changed();
                    } else {
                        ui.label(crate::theme::headline(field.as_str(), 13.));
                    }
                }
                ui.end_row();
                for (index, row) in self.rows.iter_mut().enumerate() {
                    for cell in row {
                        changed |= ui
                            .add(egui::TextEdit::singleline(cell).desired_width(column_width))
                            .changed();
                    }
                    if can_remove && crate::deletion::icon(ui, "행 삭제").clicked() {
                        remove = Some(index);
                    }
                    ui.end_row();
                }
            });
        });
        self.edited_header = header_changed;
        if let Some(index) = remove {
            self.rows.remove(index);
            changed = true;
        }
        if ui.small_button("+ 행 추가").clicked() {
            self.rows.push(vec![String::new(); self.fields.len()]);
            changed = true;
        }
        changed || header_changed
    }
}

fn write_table_cells(output: &mut String, cells: &[String]) {
    output.push_str("| ");
    for cell in cells {
        output.push_str(&markdown_cell_text(cell));
        output.push_str(" | ");
    }
    output.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_table_edits_preserve_crlf_and_escape_pipes() {
        let original = "### 실적 추정\r\n| 연도 | 매출 | 순이익 | 단위 | 근거 |\r\n| --- | --- | --- | --- | --- |\r\n| 2028 | 10 | 2 | 조 | 출처 \\| 공시 |";
        let mut table = AnalysisTable::parse(original).unwrap();
        assert_eq!(table.markdown(), original);
        table.rows[0][4] = "출처 | 증권사".into();
        let changed = table.markdown();
        assert!(changed.ends_with("| 2028 | 10 | 2 | 조 | 출처 \\| 증권사 |"));
        assert_eq!(AnalysisTable::parse(&changed).unwrap().rows.len(), 1);
        assert!(AnalysisTable::parse("### 실적 추정\n| 다른 | 머리글 |").is_none());
    }

    #[test]
    fn markdown_block_ranges_keep_korean_crlf_and_fences() {
        let body = "\r\n## 제목\r\n\r\n```md\r\n\r\n내용\r\n```\r\n\r\n- [ ] 체크\r\n";
        let blocks: Vec<_> = block_ranges(body)
            .into_iter()
            .map(|range| &body[range])
            .collect();
        assert_eq!(
            blocks,
            ["## 제목", "```md\r\n\r\n내용\r\n```", "- [ ] 체크"]
        );
    }

    #[test]
    fn block_moves_and_insertions_keep_delimiters_and_fenced_content() {
        let mut body =
            "## 근거\r\n\r\n```md\r\n\r\n- 예시\r\n```\r\n \r\n- [ ] 검토\r\n".to_string();
        let ranges = block_ranges(&body);
        move_block(&mut body, &ranges, 2, 0);
        assert_eq!(
            body,
            "- [ ] 검토\r\n\r\n## 근거\r\n \r\n```md\r\n\r\n- 예시\r\n```\r\n"
        );
        let ranges = block_ranges(&body);
        insert(&mut body, &ranges, 1, "> 새 근거");
        assert!(body.starts_with("- [ ] 검토\r\n\r\n> 새 근거\r\n\r\n## 근거"));
        assert_eq!(block_ranges(&body).len(), 4);
    }

    #[test]
    fn conversion_uses_prose_without_converting_tables_or_fences() {
        assert_eq!(
            convert("## 매수 [[검토]]", TextKind::Task).as_deref(),
            Some("- [ ] 매수 [[검토]]")
        );
        assert_eq!(task("* [X] 정리"), Some((true, "정리")));
        assert!(task("- [ ]문자").is_none());
        assert!(convert("| 항목 | 값 |", TextKind::Heading).is_none());
        assert!(convert("```\n값\n```", TextKind::Quote).is_none());
    }

    #[test]
    fn generic_table_headers_can_change_without_rewriting_alignment() {
        let source = "| 제목 | 값 |\n| :--- | ---: |\n| 수치 | 0 |";
        let mut table = AnalysisTable::parse(source).unwrap();
        assert_eq!(table.markdown(), source);
        table.fields[0] = "분기 | 실적".into();
        table.edited_header = true;
        assert_eq!(
            table.markdown(),
            "| 분기 \\| 실적 | 값 |\n| :--- | ---: |\n| 수치 | 0 |"
        );
    }
}

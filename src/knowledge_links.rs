use crate::{
    app::{Atlas, Page},
    database::{validate_id, Database},
    domain::{Document, Kind, Stock},
    library::view::{self, job},
    theme, workspace,
};
use anyhow::Result;
use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use rusqlite::{params, OptionalExtension};
use std::{
    collections::BTreeSet,
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Document(String),
    Stock(String),
    Report(String),
    Intelligence(String),
    Telegram(String),
}

impl Target {
    fn uri(&self) -> String {
        let (kind, id) = match self {
            Self::Document(id) => ("record", id),
            Self::Stock(id) => ("stock", id),
            Self::Report(id) => ("report", id),
            Self::Intelligence(id) => ("intelligence", id),
            Self::Telegram(id) => ("telegram", id),
        };
        format!("atlas://{kind}/{id}")
    }

    pub(crate) fn parse(uri: &str) -> Option<Self> {
        let (kind, id) = uri.strip_prefix("atlas://")?.split_once('/')?;
        validate_id(id).ok()?;
        let id = id.to_owned();
        match kind {
            "record" => Some(Self::Document(id)),
            "stock" => Some(Self::Stock(id)),
            "report" => Some(Self::Report(id)),
            "intelligence" => Some(Self::Intelligence(id)),
            "telegram" if id.parse::<i64>().is_ok_and(|id| id > 0) => Some(Self::Telegram(id)),
            _ => None,
        }
    }

    fn label(&self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Document(_), false) => "문서",
            (Self::Stock(_), false) => "종목",
            (Self::Report(_), false) => "리포트",
            (Self::Document(_), true) => "Document",
            (Self::Stock(_), true) => "Company",
            (Self::Report(_), true) => "Report",
            (Self::Intelligence(_), false) | (Self::Intelligence(_), true) => "글로벌 인텔리전스",
            (Self::Telegram(_), false) => "텔레그램",
            (Self::Telegram(_), true) => "Telegram",
        }
    }
}

fn parser(body: &str) -> Parser<'_> {
    Parser::new_ext(
        body,
        Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_DEFINITION_LIST,
    )
}

pub(crate) fn atlas_uris(body: &str) -> BTreeSet<String> {
    if !body
        .as_bytes()
        .windows(6)
        .any(|bytes| bytes.eq_ignore_ascii_case(b"atlas:"))
    {
        return BTreeSet::new();
    }
    parser(body)
        .filter_map(|event| match event {
            Event::Start(Tag::Link { dest_url, .. })
                if dest_url
                    .get(..6)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("atlas:")) =>
            {
                Some(dest_url.into_string())
            }
            _ => None,
        })
        .collect()
}

/// Native links use CommonMark's local hooks so they never reach the OS URL handler.
pub(crate) fn render(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    body: &str,
    max_image_width: Option<usize>,
) -> Option<Target> {
    let uris = atlas_uris(body);
    for uri in &uris {
        cache.add_link_hook(uri);
    }
    CommonMarkViewer::new()
        .max_image_width(max_image_width)
        .show(ui, cache, body);
    let mut clicked = None;
    for uri in uris {
        if cache.remove_link_hook(&uri) == Some(true) && clicked.is_none() {
            clicked = Target::parse(&uri);
        }
    }
    clicked
}

/// Key under which the Markdown renderer (`vendor/egui_commonmark_backend`)
/// looks for a line height, as a multiple of the text size.
const LINE_HEIGHT_KEY: &str = "egui_commonmark_line_height";

/// The size of section titles over text of `size`: the first level a step
/// larger, the others between it and the text, all in the heading face.
pub(crate) fn reading_heading(size: f32) -> f32 {
    size + 7.
}

/// `body` set as the app's other reading screens set their text: at the
/// reading size and line height, with section titles in the heading face a
/// step larger. Lines run the width of `ui`; the caller sets the column.
pub(crate) fn render_reading(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    body: &str,
    reading: crate::page_kit::Reading,
) -> Option<Target> {
    ui.scope(|ui| {
        crate::writing::reading_size::apply(ui, reading.size);
        let style = ui.style_mut();
        if let Some(font) = style.text_styles.get_mut(&egui::TextStyle::Heading) {
            font.size = reading_heading(reading.size);
        }
        // The line height sets lines apart, inside a paragraph and between
        // the pieces of one (bold words, links) alike.
        style.spacing.item_spacing.y = 0.;
        let width = ui.available_width().max(1.) as usize;
        with_line_height(ui, reading.line, |ui| render(ui, cache, body, Some(width)))
    })
    .inner
}

/// Markdown drawn by `add` sets its lines `factor` times their size apart,
/// headings a little closer. Without it the renderer keeps the font's own.
pub(crate) fn with_line_height<R>(
    ui: &mut egui::Ui,
    factor: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let key = egui::Id::new(LINE_HEIGHT_KEY);
    ui.ctx().data_mut(|data| data.insert_temp(key, factor));
    let result = add(ui);
    ui.ctx().data_mut(|data| data.remove::<f32>(key));
    result
}

fn pending_open() -> egui::Id {
    egui::Id::new("knowledge-link-navigation")
}

pub(crate) fn queue_open(ctx: &egui::Context, target: Target) {
    ctx.data_mut(|data| data.insert_temp(pending_open(), target));
}

enum Destination {
    Document(String, Kind),
    Stock(Box<Stock>),
    Report(String),
    Intelligence(String, String),
    Telegram(crate::telegram::legacy::Message),
}

fn kind(key: &str) -> Kind {
    Kind::ALL
        .into_iter()
        .find(|kind| kind.key() == key)
        .unwrap_or(Kind::Note)
}

fn destination(db: &Database, target: Target) -> Result<Option<Destination>> {
    Ok(match target {
        Target::Document(id) => db
            .conn
            .query_row(
                "SELECT kind FROM documents WHERE id=? AND deleted=0",
                [&id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|key| Destination::Document(id, kind(&key))),
        Target::Stock(id) => {
            let json = db
                .conn
                .query_row(
                    "SELECT json FROM stocks WHERE id=? AND deleted=0",
                    [&id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            json.as_deref()
                .map(serde_json::from_str)
                .transpose()?
                .map(Destination::Stock)
        }
        Target::Report(id) => db
            .conn
            .query_row(
                "SELECT id FROM research_reports WHERE id=? AND deleted=0",
                [&id],
                |row| row.get(0),
            )
            .optional()?
            .map(Destination::Report),
        Target::Intelligence(id) => crate::intelligence::store::saved_batch(&db.conn, &id)?
            .map(|batch| Destination::Intelligence(batch, id)),
        Target::Telegram(id) => {
            crate::telegram::legacy::read(&db.conn, &id)?.map(Destination::Telegram)
        }
    })
}

pub(crate) fn finish_frame(a: &mut Atlas, ctx: &egui::Context) {
    let target = ctx.data_mut(|data| {
        if data
            .get_temp::<Picker>(picker_id())
            .is_some_and(|picker| a.selected.as_deref() != Some(&picker.document))
        {
            data.remove::<Picker>(picker_id());
        }
        let target = data.get_temp::<Target>(pending_open());
        data.remove::<Target>(pending_open());
        target
    });
    let Some(target) = target else {
        return;
    };
    let origin = location(a);
    job(
        a,
        move |db| destination(db, target),
        move |a, destination| {
            if location(a) != origin {
                return;
            }
            match destination {
                Some(Destination::Document(id, kind)) => {
                    if a.selected.as_deref() != Some(&id) {
                        workspace::open_doc(a, id, kind);
                    }
                }
                Some(Destination::Stock(stock)) => {
                    let id = stock.id.clone();
                    if let Some(item) = a.stocks.iter_mut().find(|item| item.id == id) {
                        *item = *stock;
                    } else {
                        a.stocks.push(*stock);
                    }
                    if a.active_stock.as_deref() != Some(&id) || a.editor.is_some() {
                        workspace::open_stock(a, &id);
                    }
                }
                Some(Destination::Report(id)) => {
                    if a.prefs.page != Page::Library || a.prefs.library.selected != id {
                        a.navigate(Page::Library);
                        view::open(a, id, None);
                    }
                }
                Some(Destination::Intelligence(batch, id)) => {
                    crate::intelligence::open_item(a, batch, id)
                }
                Some(Destination::Telegram(message)) => crate::telegram::open_legacy(a, message),
                None => {
                    a.error = Some(
                        a.t(
                            "연결된 항목이 삭제됐거나 찾을 수 없습니다.",
                            "The linked item was deleted or could not be found.",
                        )
                        .into(),
                    );
                }
            }
        },
    );
}

fn location(a: &Atlas) -> (Page, Option<String>, Option<String>, String) {
    (
        a.prefs.page,
        a.selected.clone(),
        a.active_stock.clone(),
        a.prefs.library.selected.clone(),
    )
}

#[derive(Clone, Debug)]
struct Entry {
    target: Target,
    title: String,
    detail: String,
    kind: Option<Kind>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    All,
    Documents,
    Stocks,
    Reports,
}

impl Category {
    fn key(self) -> i32 {
        match self {
            Self::All => 0,
            Self::Documents => 1,
            Self::Stocks => 2,
            Self::Reports => 3,
        }
    }
}

fn search(db: &Database, query: &str, category: Category, source: &str) -> Result<Vec<Entry>> {
    let mut stmt = db.conn.prepare(
        "SELECT id, source, title, detail, doc_kind FROM (
            SELECT id, 1 AS source, coalesce(nullif(trim(title), ''), '제목 없는 기록') AS title,
                   date AS detail, kind AS doc_kind, updated,
                   CASE WHEN lower(title)=lower(?1) THEN 0
                        WHEN instr(lower(title),lower(?1))=1 THEN 1 ELSE 2 END AS rank
            FROM documents WHERE deleted=0 AND id<>?3 AND ?2 IN (0,1)
                AND (?1='' OR instr(lower(title||' '||tags),lower(?1))>0)
            UNION ALL
            SELECT id, 2, name, ticker, '', coalesce(json_extract(json,'$.created'),''),
                   CASE WHEN lower(ticker)=lower(?1) OR lower(name)=lower(?1) THEN 0
                        WHEN instr(lower(name),lower(?1))=1 THEN 1 ELSE 2 END
            FROM stocks WHERE deleted=0 AND ?2 IN (0,2)
                AND (?1='' OR instr(lower(name||' '||ticker||' '||
                    coalesce(json_extract(json,'$.english_name'),'')||' '||
                    coalesce(json_extract(json,'$.aliases'),'')),lower(?1))>0)
            UNION ALL
            SELECT id, 3, coalesce(nullif(trim(json_extract(meta,'$.title')),''),'제목 없는 리포트'),
                   coalesce(cast(json_extract(meta,'$.published_date') AS TEXT),''),
                   '', updated,
                   CASE WHEN lower(json_extract(meta,'$.title'))=lower(?1) THEN 0
                        WHEN instr(lower(json_extract(meta,'$.title')),lower(?1))=1 THEN 1 ELSE 2 END
            FROM research_reports WHERE deleted=0 AND ?2 IN (0,3)
                AND (?1='' OR instr(lower(coalesce(json_extract(meta,'$.title'),'')||' '||
                    coalesce(json_extract(meta,'$.institution'),'')),lower(?1))>0)
         ) ORDER BY rank, updated DESC, title, id LIMIT 30"
    )?;
    let rows = stmt.query_map(params![query, category.key(), source], |row| {
        let id: String = row.get(0)?;
        let source: i32 = row.get(1)?;
        let doc_kind: String = row.get(4)?;
        Ok(Entry {
            target: match source {
                1 => Target::Document(id),
                2 => Target::Stock(id),
                _ => Target::Report(id),
            },
            title: row.get(2)?,
            detail: row.get(3)?,
            kind: (source == 1).then(|| kind(&doc_kind)),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Clone)]
struct Picker {
    token: u64,
    document: String,
    range: Range<usize>,
    original: String,
    query: String,
    category: Category,
    focus_pending: bool,
    deadline: Instant,
    pending: bool,
    request: u64,
    results: Vec<Entry>,
    selected: usize,
    error: Option<String>,
}

fn picker_id() -> egui::Id {
    egui::Id::new("knowledge-link-picker")
}

pub(crate) fn picker_active(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<Picker>(picker_id()).is_some())
}

fn char_slice(text: &str, range: Range<usize>) -> Option<&str> {
    let mut boundaries = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain([text.len()]);
    let start = boundaries.nth(range.start)?;
    if range.start == range.end {
        return Some(&text[start..start]);
    }
    let remaining = range.end.checked_sub(range.start + 1)?;
    let end = boundaries.nth(remaining)?;
    Some(&text[start..end])
}

pub(crate) fn typed_trigger(body: &str, caret: usize) -> Option<Range<usize>> {
    let start = caret.checked_sub(2)?;
    let range = start..caret;
    if char_slice(body, range.clone())? != "[[" {
        return None;
    }
    let before = char_slice(body, 0..start)?;
    if before.ends_with('[') || before.ends_with('\\') {
        return None;
    }
    Some(range)
}

pub(crate) fn start_picker(ctx: &egui::Context, d: &Document, range: Range<usize>) {
    if d.deleted || picker_active(ctx) {
        return;
    }
    let Some(original) = char_slice(&d.body, range.clone()) else {
        return;
    };
    static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
    let mut text = original.to_owned();
    if original == "[[" {
        text.clear();
    }
    let default_query = if text.chars().count() <= 64 {
        text
    } else {
        String::new()
    };
    let picker = Picker {
        token: NEXT_TOKEN.fetch_add(1, Ordering::Relaxed),
        document: d.id.clone(),
        range,
        original: original.to_owned(),
        query: default_query,
        category: Category::All,
        focus_pending: true,
        deadline: Instant::now(),
        pending: false,
        request: 0,
        results: vec![],
        selected: 0,
        error: None,
    };
    ctx.data_mut(|data| data.insert_temp(picker_id(), picker));
}

fn markdown_link(title: &str, target: &Target) -> String {
    let mut label = String::new();
    for ch in title.trim().chars() {
        match ch {
            '\\' | '[' | ']' | '*' | '_' | '`' | '<' | '>' | '&' | '~' => {
                label.push('\\');
                label.push(ch);
            }
            '\r' | '\n' => label.push(' '),
            ch => label.push(ch),
        }
    }
    format!("[{label}]({})", target.uri())
}

pub(crate) fn picker(
    a: &mut Atlas,
    ctx: &egui::Context,
    d: &Document,
) -> Option<(Range<usize>, String)> {
    let mut state = ctx.data(|data| data.get_temp::<Picker>(picker_id()))?;
    if state.document != d.id {
        return None;
    }
    let mut cancel = false;
    let mut choice = None;
    let can_select = !a.desk.ime_preedit
        && !ctx.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        });
    let modal = egui::Modal::new(picker_id()).show(ctx, |ui| {
        ui.set_width((ctx.screen_rect().width() - 40.).clamp(260., 500.));
        ui.label(theme::headline(
            a.t("내부 링크 삽입", "Insert internal link"),
            20.,
        ));
        let query = ui.add(
            crate::theme::field(&mut state.query)
                .hint_text(a.t("제목, 종목명, 종목 코드", "Title, company or symbol"))
                .desired_width(f32::INFINITY)
                .char_limit(120),
        );
        if state.focus_pending {
            query.request_focus();
            state.focus_pending = false;
        }
        let before = state.category;
        ui.horizontal_wrapped(|ui| {
            for (category, label) in [
                (Category::All, a.t("전체", "All")),
                (Category::Documents, a.t("문서", "Documents")),
                (Category::Stocks, a.t("종목", "Companies")),
                (Category::Reports, a.t("리포트", "Reports")),
            ] {
                ui.selectable_value(&mut state.category, category, label);
            }
        });
        if query.changed() || before != state.category {
            state.results.clear();
            state.request = 0;
            state.selected = 0;
            state.pending = false;
            state.error = None;
            state.deadline = Instant::now() + Duration::from_millis(125);
            ctx.request_repaint_after(Duration::from_millis(130));
        }
        if can_select && !state.results.is_empty() {
            let count = state.results.len();
            ctx.input_mut(|input| {
                if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    state.selected = (state.selected + 1) % count;
                } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    state.selected = (state.selected + count - 1) % count;
                }
                if input.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                    choice = Some(state.selected);
                }
            });
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height((ctx.screen_rect().height() - 180.).clamp(90., 330.))
            .show(ui, |ui| {
                if let Some(error) = &state.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                } else if state.pending || state.request == 0 {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(a.t("검색 중", "Searching"));
                    });
                } else if state.results.is_empty() {
                    ui.weak(a.t("일치하는 항목이 없습니다.", "No matches."));
                }
                for (index, entry) in state.results.iter().enumerate() {
                    if ui
                        .selectable_label(
                            state.selected == index,
                            entry_caption(entry, a.prefs.english),
                        )
                        .clicked()
                    {
                        choice = Some(index);
                    }
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !state.results.is_empty(),
                    egui::Button::new(a.t("삽입", "Insert")),
                )
                .clicked()
            {
                choice = Some(state.selected);
            }
            cancel = ui.button(a.t("취소", "Cancel")).clicked();
        });
    });
    if cancel || modal.should_close() || choice.is_some() {
        ctx.data_mut(|data| data.remove::<Picker>(picker_id()));
        let entry = state.results.get(choice?)?;
        if char_slice(&d.body, state.range.clone())? != state.original {
            a.error = Some(
                a.t(
                    "본문이 바뀌었습니다. 링크를 다시 삽입하세요.",
                    "The text changed. Insert the link again.",
                )
                .into(),
            );
            return None;
        }
        return Some((state.range, markdown_link(&entry.title, &entry.target)));
    }
    if can_select && state.request == 0 && Instant::now() >= state.deadline {
        request_picker(a, ctx, &mut state);
    }
    ctx.data_mut(|data| data.insert_temp(picker_id(), state));
    None
}

fn entry_caption(entry: &Entry, english: bool) -> String {
    let category = entry
        .kind
        .map_or_else(|| entry.target.label(english), |kind| kind.label(english));
    if entry.detail.is_empty() {
        format!("{}  ·  {category}", entry.title)
    } else {
        format!("{}  ·  {category}  ·  {}", entry.title, entry.detail)
    }
}

fn request_picker(a: &Atlas, ctx: &egui::Context, picker: &mut Picker) {
    let query = picker.query.trim().to_owned();
    let category = picker.category;
    let source = picker.document.clone();
    let token = picker.token;
    static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    picker.request = request;
    picker.pending = true;
    let ctx = ctx.clone();
    job(
        a,
        move |db| Ok(search(db, &query, category, &source).map_err(|e| e.to_string())),
        move |_, result| {
            ctx.data_mut(|data| {
                if let Some(mut picker) = data.get_temp::<Picker>(picker_id()) {
                    if picker.token == token && picker.request == request {
                        picker.pending = false;
                        match result {
                            Ok(entries) => picker.results = entries,
                            Err(error) => picker.error = Some(error),
                        };
                        data.insert_temp(picker_id(), picker);
                    }
                }
            });
        },
    );
}

pub(crate) fn outgoing(a: &Atlas, ui: &mut egui::Ui, d: &Document) {
    if d.body.contains("atlas:") {
        let mut entries = vec![];
        let mut current = None;
        let mut label = String::new();
        let mut seen = BTreeSet::new();
        for event in parser(&d.body) {
            match event {
                Event::Start(Tag::Link { dest_url, .. }) => {
                    label.clear();
                    current = Target::parse(&dest_url);
                }
                Event::Text(text) | Event::Code(text) if current.is_some() => label.push_str(&text),
                Event::End(TagEnd::Link) => {
                    if let Some(target) = current.take() {
                        if seen.insert(target.uri()) {
                            entries.push((target, label.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        if !entries.is_empty() {
            ui.collapsing(
                format!(
                    "{} {}",
                    a.t("본문 링크", "Links in this note"),
                    entries.len()
                ),
                |ui| {
                    for (target, label) in entries {
                        let label = if label.trim().is_empty() {
                            target.label(a.prefs.english)
                        } else {
                            &label
                        };
                        if ui.link(label).clicked() {
                            queue_open(ui.ctx(), target);
                        }
                    }
                },
            );
        }
    }
}

fn incoming(db: &Database, target: &Target) -> Result<Vec<Entry>> {
    let uri = target.uri();
    let excluded = match target {
        Target::Document(id) => (id.as_str(), ""),
        Target::Report(id) => ("", id.as_str()),
        Target::Stock(_) | Target::Intelligence(_) | Target::Telegram(_) => ("", ""),
    };
    let mut stmt = db.conn.prepare(
        "SELECT id, source, title, detail, doc_kind, body, second_body FROM (
           SELECT id, 1 AS source, coalesce(nullif(trim(title),''),'제목 없는 기록') AS title,
                  date AS detail, kind AS doc_kind, json_extract(json,'$.body') AS body,
                  '' AS second_body, updated
           FROM documents WHERE deleted=0 AND id<>?2 AND instr(body,?1)>0
               AND rowid IN (SELECT rowid FROM search_index WHERE search_index MATCH ?4)
           UNION ALL
           SELECT id, 3, coalesce(nullif(trim(json_extract(meta,'$.title')),''),'제목 없는 리포트'),
                  coalesce(cast(json_extract(meta,'$.published_date') AS TEXT),''), '', analysis, personal, updated
           FROM research_reports WHERE deleted=0 AND id<>?3
               AND (instr(analysis,?1)>0 OR instr(personal,?1)>0)
               AND id IN (SELECT report FROM research_fts WHERE research_fts MATCH ?4
                          AND source IN ('AI 분석','개인 노트'))
        ) ORDER BY updated DESC,id LIMIT 120",
    )?;
    let fts_phrase = format!("body:\"{uri}\"");
    let mut rows = stmt.query(params![uri, excluded.0, excluded.1, fts_phrase])?;
    let mut links = Vec::new();
    while let Some(row) = rows.next()? {
        let body: String = row.get(5)?;
        let second_body: String = row.get(6)?;
        if !atlas_uris(&body).contains(&uri) && !atlas_uris(&second_body).contains(&uri) {
            continue;
        }
        let id = row.get(0)?;
        let source: i32 = row.get(1)?;
        let doc_kind: String = row.get(4)?;
        links.push(Entry {
            target: if source == 1 {
                Target::Document(id)
            } else {
                Target::Report(id)
            },
            title: row.get(2)?,
            detail: row.get(3)?,
            kind: (source == 1).then(|| kind(&doc_kind)),
        });
        if links.len() == 24 {
            break;
        }
    }
    Ok(links)
}

#[derive(Clone)]
struct Backlinks {
    root: std::path::PathBuf,
    target: Target,
    generation: u64,
    updated: Instant,
    results: Option<Result<Vec<Entry>, String>>,
}

pub(crate) fn backlinks(a: &mut Atlas, ui: &mut egui::Ui, target: &Target) {
    let state_id = egui::Id::new("knowledge-link-incoming");
    let ctx = ui.ctx().clone();
    let state = ctx
        .data(|data| data.get_temp::<Backlinks>(state_id))
        .filter(|state| {
            state.root == a.root
                && state.target == *target
                && state.generation == a.filter.generation
                && state.updated.elapsed() < Duration::from_secs(6)
        });
    let label = a.t("이 항목을 참조한 기록", "Linked from");
    let label = match state.as_ref().and_then(|s| s.results.as_ref()) {
        Some(Ok(rows)) => format!("{label}  {}", rows.len()),
        _ => label.to_owned(),
    };
    egui::CollapsingHeader::new(label)
        .id_salt(target.uri())
        .show(ui, |ui| {
            if let Some(current) = &state {
                match &current.results {
                    Some(Ok(rows)) if rows.is_empty() => {
                        ui.weak(a.t("아직 연결한 기록이 없습니다.", "No incoming links yet."));
                    }
                    Some(Ok(rows)) => {
                        for entry in rows {
                            if ui.link(entry_caption(entry, a.prefs.english)).clicked() {
                                queue_open(ui.ctx(), entry.target.clone());
                            }
                        }
                    }
                    Some(Err(error)) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    None => {
                        ui.spinner();
                    }
                }
                return;
            }
            ui.spinner();
            let generation = a.filter.generation;
            let target = target.clone();
            let root = a.root.clone();
            let snapshot = Backlinks {
                root,
                target: target.clone(),
                generation,
                updated: Instant::now(),
                results: None,
            };
            ctx.data_mut(|data| data.insert_temp(state_id, snapshot.clone()));
            job(
                a,
                move |db| Ok(incoming(db, &target).map_err(|e| e.to_string())),
                move |_, results| {
                    ctx.data_mut(|data| {
                        if let Some(mut current) = data.get_temp::<Backlinks>(state_id) {
                            if current.target == snapshot.target
                                && current.root == snapshot.root
                                && current.generation == snapshot.generation
                                && current.updated == snapshot.updated
                            {
                                current.results = Some(results);
                                data.insert_temp(state_id, current);
                            }
                        }
                    })
                },
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_links_resolve_ids_and_respect_markdown() {
        let target = Target::Report("report-123".into());
        let link = markdown_link(r"가설 [검토] *부록* \ 삼성", &target);
        assert!(atlas_uris(&link).contains(&target.uri()));
        assert_eq!(Target::parse(&target.uri()), Some(target));
        assert!(Target::parse("atlas://stock/../bad").is_none());
        assert!(Target::parse("atlas://record/id?extra").is_none());
        assert!(atlas_uris(&format!("```\n{link}\n```")).is_empty());
        assert_eq!(typed_trigger("삼성 [[", 5), Some(3..5));
        assert_eq!(typed_trigger("삼성 [[ 기록", 5), Some(3..5));
        assert!(typed_trigger("삼성 \\[[", 6).is_none());
    }

    #[test]
    fn backlinks_ignore_plain_mentions_and_survive_target_renames() -> Result<()> {
        use crate::library::store::{self, Report};
        let folder = tempfile::tempdir()?;
        let mut db = Database::open(folder.path())?;
        let mut target_doc = Document::new(Kind::Thesis);
        target_doc.title = "실적 개선".into();
        db.save_document(&target_doc, "검증")?;
        let target = Target::Document(target_doc.id.clone());
        let company = Stock {
            name: "삼성전자".into(),
            ticker: "005930".into(),
            ..Default::default()
        };
        db.save_stock(&company)?;
        let mut evidence = Report::new();
        evidence.analysis = markdown_link(&target_doc.title, &target);
        store::save(&mut db, &evidence, "검증")?;
        let mut source = Document::new(Kind::Journal);
        source.title = "투자 일기".into();
        source.body = format!(
            "{}\n{}",
            markdown_link(&target_doc.title, &target),
            markdown_link(&company.name, &Target::Stock(company.id.clone()))
        );
        db.save_document(&source, "검증")?;
        let mut example = Document::new(Kind::Note);
        example.body = format!("`{}`", markdown_link(&target_doc.title, &target));
        db.save_document(&example, "검증")?;
        target_doc.title = "새 가설 제목".into();
        db.save_document(&target_doc, "이름 변경")?;

        let entries = incoming(&db, &target)?;
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .any(|e| e.target == Target::Document(source.id.clone())));
        assert!(entries
            .iter()
            .any(|e| e.target == Target::Report(evidence.id.clone())));
        assert_eq!(incoming(&db, &Target::Stock(company.id.clone()))?.len(), 1);
        assert_eq!(
            search(&db, "005930", Category::All, &source.id)?[0].target,
            Target::Stock(company.id)
        );
        assert!(search(&db, "투자 일기", Category::Documents, &source.id)?.is_empty());
        db.set_documents_deleted(std::slice::from_ref(&source.id), true)?;
        assert_eq!(incoming(&db, &target)?.len(), 1);
        Ok(())
    }

    #[test]
    fn typing_brackets_inserts_and_opens_a_native_link() -> Result<()> {
        use eframe::App as _;
        let folder = tempfile::tempdir()?;
        let mut db = Database::open(folder.path())?;
        let mut linked = Document::new(Kind::Thesis);
        linked.title = "상호 연결 동작 확인".into();
        db.save_document(&linked, "인덱스 준비")?;
        let ctx = egui::Context::default();
        let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        workspace::compose(&mut app, Kind::Journal);
        let frame = |app: &mut Atlas, events| {
            app.poll();
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1600., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| crate::ui::render(app, ctx),
            )
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("[[".into())]);
        assert!(picker_active(&ctx));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ctx.data(|data| {
            data.get_temp::<Picker>(picker_id())
                .is_some_and(|p| p.results.iter().any(|entry| entry.title == linked.title))
        }) {
            assert!(Instant::now() < deadline, "picker lookup stalled");
            frame(&mut app, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!picker_active(&ctx));
        let target = Target::Document(linked.id.clone());
        assert_eq!(
            app.editor.as_ref().unwrap().body,
            markdown_link(&linked.title, &target)
        );
        app.desk.read = true;
        let output = frame(&mut app, vec![]);
        let position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(label) if label.galley.job.text == linked.title => {
                    Some(label.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("rendered inline link not visible");
        let click = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut app,
            vec![egui::Event::PointerMoved(position), click(true)],
        );
        frame(&mut app, vec![click(false)]);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.selected.as_deref() != Some(&linked.id) {
            assert!(Instant::now() < deadline, "inline link did not navigate");
            frame(&mut app, vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        app.on_exit(None);
        Ok(())
    }
}

#[cfg(test)]
mod reading_tests {
    use super::*;
    use crate::page_kit::Reading;
    use egui::{epaint::Shape, Rect};

    const READING: Reading = Reading {
        size: 18.,
        line: 1.8,
        width: 420.,
    };

    struct Text {
        text: String,
        rect: Rect,
        rows: Vec<Rect>,
        size: f32,
        family: egui::FontFamily,
    }

    #[derive(Default)]
    struct Page {
        texts: Vec<Text>,
        dots: Vec<f32>,
        boxes: Vec<Rect>,
        letters: f32,
    }

    impl Page {
        fn text(&self, text: &str) -> &Text {
            self.texts
                .iter()
                .find(|t| t.text == text)
                .unwrap_or_else(|| panic!("{text} is not drawn"))
        }
    }

    /// `markdown` drawn as the reader draws it, with the app's own fonts and
    /// text styles, on its second frame.
    fn read(markdown: &str) -> Page {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, 14., crate::theme::Theme::ProfessionalDark, None);
        let mut cache = CommonMarkCache::default();
        let mut page = Page::default();
        for _ in 0..2 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(READING.width, 1600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            render_reading(ui, &mut cache, markdown, READING);
                        });
                },
            );
            page = Page {
                letters: ctx.fonts(|f| f.row_height(&egui::FontId::proportional(READING.size))),
                ..Page::default()
            };
            fn walk(shape: &Shape, page: &mut Page) {
                match shape {
                    Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, page)),
                    Shape::Text(t) => page.texts.push(Text {
                        text: t.galley.text().to_owned(),
                        rect: t.galley.rect.translate(t.pos.to_vec2()),
                        rows: t
                            .galley
                            .rows
                            .iter()
                            .map(|row| row.rect.translate(t.pos.to_vec2()))
                            .collect(),
                        size: t.galley.job.sections[0].format.font_id.size,
                        family: t.galley.job.sections[0].format.font_id.family.clone(),
                    }),
                    Shape::Circle(c) => page.dots.push(c.center.y),
                    Shape::Rect(r) if r.rect.width() < 30. && r.rect.height() < 30. => {
                        page.boxes.push(r.rect)
                    }
                    _ => {}
                }
            }
            for clipped in &output.shapes {
                walk(&clipped.shape, &mut page);
            }
        }
        page
    }

    #[test]
    fn markdown_reads_at_the_reading_size_with_titles_in_the_heading_face() {
        let long = "가상 문단이 길게 이어집니다 ".repeat(8);
        let page = read(&format!("{long}\n\n## 합성 소제목\n\n둘째 문단"));
        let body = page.text(long.trim_end());
        assert_eq!(body.size, READING.size);
        assert!(body.rows.len() >= 2, "the paragraph wraps");
        // Lines of a paragraph stand 18 × 1.8 apart.
        assert_eq!(body.rows[1].top() - body.rows[0].top(), 32.);
        let heading = page.text("합성 소제목");
        assert_eq!(
            heading.family,
            egui::FontFamily::Name("studio-semibold".into())
        );
        assert!(heading.size > READING.size + 4. && heading.size < reading_heading(READING.size));
        assert!(heading.rect.top() > body.rect.bottom());
        assert_eq!(page.text("둘째 문단").size, READING.size);
    }

    #[test]
    fn list_markers_stand_beside_the_middle_of_the_letters() {
        let page = read("- 항목 하나\n- 항목 둘\n\n1. 첫째\n\n- [x] 한 일\n\n문단\n\n- 느슨한 하나\n\n- 느슨한 둘");
        let middle = |text: &str| page.text(text).rect.top() + page.letters / 2.;
        // A task box takes the place of its item's bullet.
        let bulleted = ["항목 하나", "항목 둘", "느슨한 하나", "느슨한 둘"];
        assert_eq!(page.dots.len(), bulleted.len());
        for (dot, text) in page.dots.iter().zip(bulleted) {
            assert!(
                (dot - middle(text)).abs() <= 1.5,
                "{text}: {dot} vs {}",
                middle(text)
            );
        }
        let number = page.text("1.").rect.center().y;
        assert!((number - middle("첫째")).abs() <= 1.5);
        let [check] = page.boxes[..] else {
            panic!("one check box: {:?}", page.boxes);
        };
        assert!((check.center().y - middle("한 일")).abs() <= 1.5);
    }

    #[test]
    fn a_heading_that_opens_the_text_starts_at_its_top() {
        let page = read("## 합성 첫 소제목\n\n본문");
        assert!(page.text("합성 첫 소제목").rect.top() < 4.);
        let page = read("본문 먼저\n\n## 합성 소제목");
        let (body, heading) = (page.text("본문 먼저"), page.text("합성 소제목"));
        // Further down, a section title keeps a blank line above it.
        assert!(heading.rect.top() - body.rect.bottom() >= page.letters - 1.);
    }

    /// No row of text drawn past the page's right edge.
    fn within(page: &Page, width: f32) {
        for text in &page.texts {
            for row in &text.rows {
                assert!(
                    row.right() <= width + 0.5 && row.left() >= -0.5,
                    "{:?} runs to {}",
                    text.text,
                    row.right()
                );
            }
        }
    }

    #[test]
    fn a_wide_table_wraps_in_its_cells_and_the_text_after_it_keeps_the_page() {
        let cell = "가상 고대역폭 메모리 계약 가격이 분기 대비 올랐고 공급은 빠듯하다 ".repeat(3);
        let after = "표 다음 문단도 본문 너비 안에서 줄을 바꿔야 합니다 ".repeat(6);
        let page = read(&format!(
            "앞 문단\n\n| 구분 | 현재 가격 | 의미 |\n| --- | ---: | --- |\n\
             | **DRAM** | 1,234.5 | {cell}[근거](https://example.com) |\n\
             | NAND | 87.0 | 짧은 칸<br>둘째 줄 |\n\n{after}\n\n- 항목 {after}\n  1. 안쪽 {after}\n\n> 인용 {after}\n>\n> - 인용 안 항목 {after}\n"
        ));
        within(&page, READING.width);
        assert!(page.text(after.trim_end()).rows.len() >= 3);
        // The long cell takes several lines; the short ones keep one.
        let long = page
            .texts
            .iter()
            .find(|t| t.text.starts_with("가상 고대역폭"))
            .unwrap();
        assert!(long.rows.len() >= 3);
        for short in ["DRAM", "1,234.5", "87.0", "구분"] {
            assert_eq!(page.text(short).rows.len(), 1, "{short}");
        }
        // A row starts on one line, and figures end at one edge.
        assert_eq!(page.text("DRAM").rect.top(), long.rect.top());
        let edges = (
            page.text("1,234.5").rect.right(),
            page.text("87.0").rect.right(),
        );
        assert!((edges.0 - edges.1).abs() < 2., "{edges:?}");
        assert!(page.text("둘째 줄").rect.top() > page.text("짧은 칸").rect.top());
        assert!(page.text("NAND").rect.top() > long.rect.bottom());
    }

    #[test]
    fn a_table_of_many_columns_scrolls_inside_the_page() {
        let row = |cell: &str| format!("|{}\n", format!(" {cell} |").repeat(14));
        let after = "많은 열 뒤의 문단 ".repeat(20);
        let page = read(&format!(
            "{}{}{}\n{after}",
            row("2024년"),
            row("---"),
            row("1,234,567"),
        ));
        let text = page.text(after.trim_end());
        assert!(text.rows.len() >= 3);
        assert!(text.rows.iter().all(|r| r.right() <= READING.width + 0.5));
        assert!(page.text("1,234,567").rows.len() == 1);
    }

    #[test]
    fn long_words_code_and_links_stay_on_the_page() {
        let url = format!("https://example.com/{}", "very-long-path/".repeat(20));
        let page = read(&format!(
            "<{url}>\n\n`{}`\n\n- 목록\n\n  ```\n  {}\n  ```\n\n{}",
            "code_".repeat(60),
            "long code line ".repeat(20),
            "뒤 문단 ".repeat(60),
        ));
        within(&page, READING.width);
    }

    #[test]
    fn a_quote_keeps_its_own_text_and_the_page_goes_on_after_it() {
        let page = read("앞\n\n> 바깥 인용\n>\n> > 안쪽 인용\n>\n> 다시 바깥\n\n뒤 문단\n\n마지막");
        let left = |text: &str| page.text(text).rect.left();
        assert_eq!(left("앞"), left("뒤 문단"));
        assert!(left("바깥 인용") > left("앞"));
        assert!(left("안쪽 인용") > left("바깥 인용"));
        assert_eq!(left("다시 바깥"), left("바깥 인용"));
        assert!(page.text("마지막").rect.top() > page.text("뒤 문단").rect.bottom() + 8.);
    }
}

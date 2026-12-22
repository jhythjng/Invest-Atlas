#[path = "search_facets.rs"]
pub(crate) mod facets;
use super::*;
use crate::database::Database;
use anyhow::Result;
pub struct Feed {
    pub research: Option<crate::research_desk::ResearchDesk>,
    pub deleted_documents: std::collections::HashSet<String>,
    pub samples: Vec<crate::tracking::Sample>,
    pub weights: Vec<crate::tracking::Weight>,
    pub points: Vec<crate::research_view::Point>,
    pub upcoming: Vec<Summary>,
    pub risks: Vec<Summary>,
    pub decisions: Vec<Summary>,
    pub context: Vec<Document>,
    /// Days that have an event, for the calendar beside the event list.
    pub event_days: std::collections::HashSet<String>,
}
impl Feed {
    /// Days (YYYY-MM-DD) with an event that is neither deleted nor archived.
    pub fn event_days(db: &Database) -> Result<std::collections::HashSet<String>> {
        let mut stmt = db.conn.prepare(
            "SELECT DISTINCT substr(date,1,10) FROM documents WHERE kind='event' AND deleted=0
               AND coalesce(json_extract(json,'$.archived'),0)=0",
        )?;
        let days = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(days)
    }
    pub fn load(db: &Database, stock: Option<&str>) -> Result<Self> {
        let fetch = |sql: &str| -> Result<Vec<Summary>> {
            let mut stmt = db.conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|row| {
                let d: Document = serde_json::from_str(&row?)?;
                Ok(Summary {
                    decision: d
                        .decision_process
                        .as_ref()
                        .map(crate::domain::DecisionSummary::from_process),
                    has_indicator: d.indicator.is_some(),
                    state: if d.kind == Kind::Thesis {
                        d.status.clone()
                    } else {
                        String::new()
                    },
                    done: d.kind == Kind::Event && d.traded,
                    id: d.id,
                    kind: d.kind,
                    title: d.title,
                    date: d.date,
                    updated: d.updated,
                    deleted: d.deleted,
                    tags: d.tags,
                    topics: Vec::new(),
                    excerpt: d.body.chars().take(96).collect(),
                    stock_names: String::new(),
                })
            })
            .collect()
        };
        let decisions=fetch("SELECT json FROM documents WHERE kind='decision' AND deleted=0 ORDER BY updated DESC LIMIT 4")?;
        let upcoming=fetch("SELECT json FROM documents WHERE kind='event' AND deleted=0 AND date>=date('now','localtime') AND coalesce(json_extract(json,'$.traded'),0)=0 AND coalesce(json_extract(json,'$.archived'),0)=0 ORDER BY date,id LIMIT 8")?;
        let risks=fetch("SELECT json FROM documents WHERE kind='thesis' AND deleted=0 AND json_extract(json,'$.status') IN ('약화됨','반증됨') ORDER BY updated DESC LIMIT 5")?;
        let mut context = vec![];
        if let Some(id) = stock {
            for kind in [
                Kind::Review,
                Kind::Thesis,
                Kind::Event,
                Kind::Decision,
                Kind::Note,
            ] {
                let mut s=db.conn.prepare("SELECT d.json FROM documents d JOIN entity_links l ON l.document_id=d.id WHERE l.stock_id=?1 AND d.kind=?2 AND d.deleted=0 ORDER BY d.updated DESC LIMIT 1")?;
                let mut rows = s.query(rusqlite::params![id, kind.key()])?;
                if let Some(row) = rows.next()? {
                    context.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
                }
            }
        }
        let points = if let Some(id) = stock {
            crate::research_view::history(db, id)?
        } else {
            vec![]
        };
        let mut deleted = db
            .conn
            .prepare("SELECT id FROM documents WHERE deleted=1")?;
        let deleted_documents = deleted
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            research: None,
            deleted_documents,
            samples: crate::tracking::samples(db, stock)?,
            weights: crate::tracking::weights(db)?,
            points,
            decisions,
            upcoming,
            risks,
            context,
            event_days: Default::default(),
        })
    }
}
pub fn is_main(p: Page) -> bool {
    HUBS.iter()
        .flat_map(|hub| hub.pages.iter())
        .any(|(_, _, page)| *page == p)
}
type PageLink = (&'static str, &'static str, Page);

/// Company pages that have no sidebar entry. 관심 종목, 투자 가설 and 투자 판단
/// already sit in the sidebar, so the menu lists only these.
const ANALYSIS_LINKS: &[PageLink] = &[
    (
        "종목 리뷰 모음",
        "All company reviews",
        Page::Documents(Kind::Review),
    ),
    ("PER 가치 평가", "PER valuation", Page::Valuation),
    ("투자 시나리오", "Scenarios", Page::Scenarios),
    ("리뷰 비교", "Compare reviews", Page::Compare),
];

pub(crate) fn section_navigation(a: &mut Atlas, ui: &mut egui::Ui) {
    if group(a.prefs.page) != Some(5) {
        return;
    }
    ui.menu_button(a.t("분석 도구 ▼", "Tools ▼"), |ui| {
        for &(ko, en, page) in ANALYSIS_LINKS {
            let active = a.prefs.page == page;
            if ui.selectable_label(active, a.t(ko, en)).clicked() {
                if !active {
                    open_tool(a, page);
                }
                ui.close_menu();
            }
        }
    });
}

/// Opens an analysis tool for the company on screen: its own calculator tab,
/// or the comparison of its reviews. Without one, the general page.
fn open_tool(a: &mut Atlas, page: Page) {
    let stock = a.active_stock.clone();
    if let Some(id) = stock.as_ref().filter(|_| a.editor.is_some()) {
        // Saves and closes the record being written on the company page.
        crate::workspace::open_stock(a, id);
    }
    match (stock, page) {
        (Some(_), Page::Valuation) => {
            crate::research_view::select_company_tab(a, crate::calculators::VALUATION_TAB)
        }
        (Some(_), Page::Scenarios) => {
            crate::research_view::select_company_tab(a, crate::calculators::SCENARIO_TAB)
        }
        (Some(stock), Page::Compare) => {
            a.navigate(page);
            a.switch_comparison_company(stock);
        }
        _ => a.navigate(page),
    }
}

#[derive(Clone)]
enum Action {
    Report(String, Option<i32>),
    Daily(String),
    Telegram(String),
    New(Kind),
    Stock(String),
    Doc(String, Kind),
    Go(Page),
    Letter(String, String, Option<usize>),
    Theme,
    Backup,
    QuickCapture,
    Inspector,
    ReadMode,
    BlockMode,
    FocusMode,
    ReopenTab,
    NoteCapture,
    NoteList,
    /// Zoom: 1 larger, -1 smaller, 0 default.
    Zoom(i8),
    FontSettings,
    More,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PaletteGroup {
    Quick,
    Recent,
    Editor,
    Stocks,
    Documents,
    Theses,
    Journals,
    Research,
    Letters,
    Indicators,
    Navigation,
    Commands,
    More,
}

impl PaletteGroup {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Quick => ("바로 실행", "Quick actions"),
            Self::Recent => ("최근 문서", "Recent documents"),
            Self::Editor => ("현재 문서", "Current document"),
            Self::Stocks => ("종목", "Companies"),
            Self::Documents => ("문서", "Documents"),
            Self::Theses => ("투자 가설", "Investment theses"),
            Self::Journals => ("투자 일기", "Investment journal"),
            Self::Research => ("연구 자료", "Research notes"),
            Self::Letters => ("투자 서한", "Investment letters"),
            Self::Indicators => ("추적 지표", "Tracked indicators"),
            Self::Navigation => ("화면 이동", "Go to"),
            Self::Commands => ("작업 공간 명령", "Workspace actions"),
            Self::More => ("전체 검색", "Global search"),
        }
    }

    fn title(self, a: &Atlas) -> &'static str {
        let (ko, en) = self.label();
        a.t(ko, en)
    }
}

#[derive(Clone)]
struct PaletteItem {
    group: PaletteGroup,
    title: String,
    detail: String,
    shortcut: Option<String>,
    action: Action,
}

fn palette_items(a: &Atlas) -> Vec<PaletteItem> {
    let query = a.palette_query.trim().to_lowercase();
    let mut items = vec![];
    let mut add = |group: PaletteGroup,
                   title: &str,
                   detail: &str,
                   shortcut: Option<&str>,
                   aliases: &str,
                   action: Action| {
        let (group_ko, group_en) = group.label();
        if query.is_empty()
            || [
                title,
                detail,
                aliases,
                shortcut.unwrap_or_default(),
                group_ko,
                group_en,
            ]
            .into_iter()
            .any(|part| part.to_lowercase().contains(&query))
        {
            items.push(PaletteItem {
                group,
                title: title.into(),
                detail: detail.into(),
                shortcut: shortcut.map(str::to_owned),
                action,
            });
        }
    };
    for (ko, en, shortcut, action) in [
        (
            "새 투자 일기",
            "New journal entry",
            None,
            Action::New(Kind::Journal),
        ),
        (
            "새 종목 리뷰",
            "New company review",
            None,
            Action::New(Kind::Review),
        ),
        (
            "빠른 자료 수집",
            "Quick capture",
            Some("Ctrl+Shift+N"),
            Action::QuickCapture,
        ),
    ] {
        add(
            PaletteGroup::Quick,
            a.t(ko, en),
            "",
            shortcut,
            a.t(en, ko),
            action,
        );
    }

    if query.is_empty() {
        for (id, kind, title) in a.prefs.layout.recent.iter().take(4) {
            let title = if title.trim().is_empty() {
                a.t("제목 없는 기록", "Untitled")
            } else {
                title
            };
            add(
                PaletteGroup::Recent,
                title,
                kind.label(a.prefs.english),
                None,
                "",
                Action::Doc(id.clone(), *kind),
            );
        }
    }

    if a.editor.is_some() {
        for (ko, en, shortcut, action) in [
            (
                "읽기 모드 전환",
                "Toggle reading mode",
                None,
                Action::ReadMode,
            ),
            (
                "블록 모드 전환",
                "Toggle block editor",
                None,
                Action::BlockMode,
            ),
            (
                "집중 작성 모드 전환",
                "Toggle focus mode",
                Some("Ctrl+Shift+Enter"),
                Action::FocusMode,
            ),
        ] {
            add(
                PaletteGroup::Editor,
                a.t(ko, en),
                "",
                shortcut,
                a.t(en, ko),
                action,
            );
        }
    }

    let keys = &a.prefs.layout.shortcuts;
    for (ko, en, shortcut, action) in [
        (
            "새 투자 가설",
            "New investment thesis",
            None,
            Action::New(Kind::Thesis),
        ),
        (
            "새 투자 판단",
            "New investment decision",
            None,
            Action::New(Kind::Decision),
        ),
        (
            "설정 열기",
            "Open settings",
            None,
            Action::Go(Page::Settings),
        ),
        (
            "인스펙터 전환",
            "Toggle inspector",
            keys.get(9).map(String::as_str),
            Action::Inspector,
        ),
        ("테마 변경", "Switch theme", None, Action::Theme),
        ("전체 백업", "Back up workspace", None, Action::Backup),
        (
            "개선 메모 남기기",
            "Leave an improvement note",
            keys.get(crate::improvement_notes_view::SHORTCUT)
                .map(String::as_str)
                .filter(|key| !key.is_empty()),
            Action::NoteCapture,
        ),
        (
            "개선 메모 목록",
            "Improvement notes",
            None,
            Action::NoteList,
        ),
        ("화면 크게", "Zoom in", Some("Ctrl+="), Action::Zoom(1)),
        ("화면 작게", "Zoom out", Some("Ctrl+-"), Action::Zoom(-1)),
        (
            "화면 기본 크기",
            "Reset zoom",
            Some("Ctrl+0"),
            Action::Zoom(0),
        ),
        (
            "글꼴과 크기 설정",
            "Font and size settings",
            None,
            Action::FontSettings,
        ),
    ] {
        let aliases = if matches!(action, Action::Go(Page::Settings)) {
            "환경설정 설정 및 백업 Settings & backup"
        } else {
            a.t(en, ko)
        };
        add(
            PaletteGroup::Commands,
            a.t(ko, en),
            "",
            shortcut,
            aliases,
            action,
        );
    }
    if !a.desk.closed_tabs.is_empty() {
        add(
            PaletteGroup::Commands,
            a.t("닫은 탭 다시 열기", "Reopen closed tab"),
            "",
            Some("Ctrl+Shift+T"),
            a.t("Reopen closed tab", "닫은 탭 다시 열기"),
            Action::ReopenTab,
        );
    }
    if !query.is_empty() {
        for page in Page::menu()
            .into_iter()
            .chain([
                Page::Telegram,
                Page::Feeds,
                Page::Themes,
                Page::Letters,
                Page::LetterNotes,
                Page::Collections,
                Page::ResearchInbox,
                Page::Documents(Kind::Note),
            ])
            .filter(|page| !matches!(page, Page::Search | Page::Settings))
        {
            let title = HUBS
                .iter()
                .flat_map(|hub| hub.pages.iter())
                .find(|(_, _, target)| *target == page)
                .map_or_else(|| page.label(a.prefs.english), |(ko, en, _)| a.t(ko, en));
            add(
                PaletteGroup::Navigation,
                title,
                "",
                None,
                &format!("{} {}", page.label(false), page.label(true)),
                Action::Go(page),
            );
        }
    }

    let stocks = a.stocks.iter().filter(|stock| !stock.deleted);
    let suggestions = stocks
        .clone()
        .filter(|stock| query.is_empty() && a.prefs.pinned.contains(&stock.id))
        .chain(stocks.filter(|stock| !query.is_empty() || !a.prefs.pinned.contains(&stock.id)));
    for stock in suggestions.take(if query.is_empty() { 3 } else { usize::MAX }) {
        add(
            PaletteGroup::Stocks,
            &stock.name,
            &stock.ticker,
            None,
            &stock.industry,
            Action::Stock(stock.id.clone()),
        );
    }
    let suggestions = a.desk.hits.iter().filter(|doc| {
        !query.is_empty() || !a.prefs.layout.recent.iter().any(|(id, _, _)| *id == doc.id)
    });
    for doc in suggestions.take(if query.is_empty() { 3 } else { usize::MAX }) {
        let group = if query.is_empty() {
            PaletteGroup::Recent
        } else if doc.has_indicator {
            PaletteGroup::Indicators
        } else {
            match doc.kind {
                Kind::Note => PaletteGroup::Research,
                Kind::Thesis => PaletteGroup::Theses,
                Kind::Journal => PaletteGroup::Journals,
                _ => PaletteGroup::Documents,
            }
        };
        let title = if doc.title.is_empty() {
            a.t("제목 없는 기록", "Untitled").into()
        } else {
            doc.title.clone()
        };
        let detail = [
            doc.kind.label(a.prefs.english),
            &doc.date,
            &doc.stock_names,
            doc.excerpt
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        items.push(PaletteItem {
            group,
            title,
            detail,
            shortcut: None,
            action: Action::Doc(doc.id.clone(), doc.kind),
        });
    }
    for r in &a.library.palette_hits {
        items.push(PaletteItem {
            group: PaletteGroup::Research,
            title: r.get("title"),
            detail: library_hit_detail(a, r),
            shortcut: None,
            action: Action::Report(
                r.id.clone(),
                r.hit
                    .strip_prefix("PDF p.")
                    .and_then(|page| page.parse().ok()),
            ),
        });
    }
    items.extend(a.desk.report_hits.iter().map(|report| PaletteItem {
        group: PaletteGroup::Research,
        title: report.title.clone(),
        detail: report.detail.clone(),
        shortcut: None,
        action: if report.page == Page::Telegram {
            Action::Telegram(report.id.clone())
        } else {
            Action::Daily(report.id.clone())
        },
    }));
    if !query.is_empty() {
        for (title, detail, (collection, letter, block)) in crate::letters_view::palette(a, &query)
        {
            items.push(PaletteItem {
                group: PaletteGroup::Letters,
                title,
                detail,
                shortcut: None,
                action: Action::Letter(collection, letter, block),
            });
        }
    }
    items.sort_by_key(|item| item.group);
    items
}

fn library_hit_detail(a: &Atlas, row: &crate::library::store::Row) -> String {
    let stocks = a
        .stocks
        .iter()
        .filter(|stock| row.stocks.contains(&stock.id))
        .map(|stock| stock.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    [
        "리포트".to_owned(),
        row.get("published_date"),
        row.get("analysts"),
        row.get("institution"),
        stocks,
        row.snippet.replace(['\r', '\n'], " "),
    ]
    .into_iter()
    .filter(|part| !part.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

fn palette_row(ui: &mut egui::Ui, item: &PaletteItem, selected: bool) -> egui::Response {
    let height = if item.detail.is_empty() { 32. } else { 48. };
    let response = ui.add_sized(
        [ui.available_width(), height],
        egui::Button::new("")
            .frame(false)
            .selected(selected)
            .corner_radius(crate::theme::RADIUS_CONTROL),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &item.title)
    });
    let rect = response.rect.shrink(1.);
    let visuals = ui.visuals();
    if selected || response.hovered() {
        let fill = if selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.hovered.weak_bg_fill
        };
        ui.painter().rect_filled(rect, 6., fill);
    }
    if selected {
        let marker = egui::Rect::from_center_size(
            rect.left_center() + egui::vec2(2., 0.),
            egui::vec2(3., 15.),
        );
        ui.painter()
            .rect_filled(marker, 2., visuals.selection.stroke.color);
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 6., visuals.selection.stroke, egui::StrokeKind::Inside);
    }
    let mut right = rect.right() - 8.;
    if let Some(shortcut) = &item.shortcut {
        let hint = ui.painter().layout_no_wrap(
            shortcut.clone(),
            egui::FontId::monospace(11.),
            visuals.weak_text_color(),
        );
        let badge = egui::Rect::from_min_size(
            egui::pos2(right - hint.size().x - 12., rect.center().y - 9.),
            hint.size() + egui::vec2(12., 6.),
        );
        ui.painter().rect_filled(badge, 4., visuals.faint_bg_color);
        ui.painter()
            .galley(badge.min + egui::vec2(6., 3.), hint, visuals.text_color());
        right = badge.left() - 8.;
    }
    let area = egui::Rect::from_min_max(
        rect.left_top() + egui::vec2(12., 7.),
        egui::pos2(right, rect.bottom() - 2.),
    );
    theme::single_line(
        ui,
        area,
        &item.title,
        theme::title_font(14.),
        visuals.text_color(),
    );
    if !item.detail.is_empty() {
        theme::single_line(
            ui,
            area.with_min_y(area.top() + 20.),
            &item.detail,
            egui::FontId::proportional(12.),
            visuals.weak_text_color(),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn overlays(a: &mut Atlas, ctx: &egui::Context) {
    if a.desk.quick {
        #[cfg(windows)]
        if crate::writing::image_paste_shortcut(ctx) {
            a.desk.capture_image =
                crate::writing::clipboard_bitmap().or(a.desk.capture_image.take());
        }
        ctx.input(|input| {
            for file in &input.raw.dropped_files {
                if let Some(path) = &file.path {
                    a.desk.capture_files.push(path.clone());
                }
            }
        });
        egui::Window::new(a.t("자료 수집", "Capture research"))
            .id(egui::Id::new("quick-capture"))
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .default_width(500.)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.add(
                    crate::theme::field(&mut a.desk.capture_title)
                        .desired_width(f32::INFINITY)
                        .hint_text("제목 (선택)"),
                );
                ui.add(
                    crate::theme::area(&mut a.desk.capture_text)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY)
                        .hint_text("텍스트 또는 URL을 붙여넣으세요."),
                );
                ui.horizontal(|ui| {
                    if ui.button("파일 추가").clicked() {
                        if let Some(paths) = rfd::FileDialog::new().pick_files() {
                            a.desk.capture_files.extend(paths);
                        }
                    }
                    #[cfg(windows)]
                    if ui.button("클립보드 이미지").clicked() {
                        if let Some(bytes) = crate::writing::clipboard_bitmap() {
                            a.desk.capture_image = Some(bytes);
                        } else {
                            a.error = Some("클립보드에 이미지가 없습니다.".into());
                        }
                    }
                    ui.small("이미지 또는 PDF를 끌어 놓을 수 있습니다.");
                });
                let mut remove = None;
                for (index, path) in a.desk.capture_files.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").clicked() {
                            remove = Some(index);
                        }
                        ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                    });
                }
                if let Some(index) = remove {
                    a.desk.capture_files.remove(index);
                }
                if a.desk.capture_image.is_some() {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").clicked() {
                            a.desk.capture_image = None;
                        }
                        ui.label("클립보드 이미지");
                    });
                }
                let has_content = a.desk.capture_image.is_some()
                    || !a.desk.capture_title.trim().is_empty()
                    || !a.desk.capture_text.trim().is_empty()
                    || !a.desk.capture_files.is_empty();
                if ui
                    .add_enabled(has_content, egui::Button::new("연구 노트로 저장"))
                    .clicked()
                {
                    compose(a, Kind::Note);
                    if let Some(document) = &mut a.editor {
                        document.capture = Some(Default::default());
                        document.title = std::mem::take(&mut a.desk.capture_title);
                        document.body = std::mem::take(&mut a.desk.capture_text);
                    }
                    a.flush("자료 수집");
                    if let Some(id) = a.selected.clone() {
                        if let Some(bytes) = a.desk.capture_image.take() {
                            a.send(Command::Image(id.clone(), bytes, None));
                        }
                        for path in std::mem::take(&mut a.desk.capture_files) {
                            a.send(Command::Attach(id.clone(), path, None));
                        }
                    }
                    a.desk.quick = false;
                }
            });
    }
    if !a.palette {
        return;
    }
    let mut command = None;
    let width = (ctx.screen_rect().width() - 50.).clamp(260., 620.);
    let results_height = (ctx.screen_rect().height() - 240.).clamp(110., 388.);
    egui::Window::new("검색 및 명령")
        .id(egui::Id::new("atlas-search"))
        .anchor(egui::Align2::CENTER_TOP, [0., 62.])
        .default_width(width)
        .max_width(width)
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::headline(
                    a.t("검색 및 명령", "Search and commands"),
                    17.,
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("Esc")
                        .on_hover_text(a.t("검색 닫기", "Close search"))
                        .clicked()
                    {
                        a.palette = false;
                    }
                });
            });
            let hint = a.t(
                "명령, 종목 또는 문서 검색",
                "Search commands, companies, or documents",
            );
            // Take Enter before the search box sees it: a single-line input
            // hands focus to the next widget on Enter, and that widget (the
            // first result row) would then treat the same key as a click.
            let enter = !a.desk.ime_preedit
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let r = ui.add(
                egui::TextEdit::singleline(&mut a.palette_query)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(13, 9))
                    .font(egui::FontId::proportional(16.))
                    .hint_text(hint),
            );
            ui.separator();
            if a.desk.search_focus {
                r.request_focus();
                a.desk.search_focus = false;
            }
            if r.changed() {
                a.desk.hit_index = 0;
                search(a);
            }
            let mut items = palette_items(a);
            if items.is_empty() {
                ui.weak(a.t("일치하는 항목이 없습니다.", "No matching items."));
            }
            items.push(PaletteItem {
                group: PaletteGroup::More,
                title: a
                    .t("전체 검색에서 계속 보기", "Continue in global search")
                    .into(),
                detail: String::new(),
                shortcut: a.prefs.layout.shortcuts.get(4).cloned(),
                action: Action::More,
            });
            let (down, up) = if a.desk.ime_preedit {
                (false, false)
            } else {
                ctx.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    )
                })
            };
            if down {
                a.desk.hit_index += 1;
            }
            if up {
                a.desk.hit_index = a.desk.hit_index.saturating_sub(1);
            }
            a.desk.hit_index = a.desk.hit_index.min(items.len() - 1);
            if !a.desk.ime_preedit {
                command = items
                    .iter()
                    .filter_map(|item| Some((parse_key(item.shortcut.as_deref()?)?, &item.action)))
                    .find_map(|((modifiers, key), action)| {
                        ctx.input_mut(|input| input.consume_key(modifiers, key))
                            .then(|| action.clone())
                    });
                if command.is_none() && enter {
                    command = Some(items[a.desk.hit_index].action.clone());
                }
            }
            let mut results = egui::ScrollArea::vertical()
                .id_salt("atlas-command-results")
                .max_height(results_height);
            if r.changed() {
                results = results.vertical_scroll_offset(0.);
            }
            results.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.;
                let mut previous = None;
                for (index, item) in items.into_iter().enumerate() {
                    if previous != Some(item.group) {
                        ui.add_space(6.);
                        ui.label(
                            theme::headline(item.group.title(a), 12.)
                                .color(ui.visuals().hyperlink_color),
                        );
                        previous = Some(item.group);
                    }
                    let selected = index == a.desk.hit_index;
                    let response = palette_row(ui, &item, selected);
                    if crate::ui_audit::worker_active() {
                        let label = format!("{} 검색 결과", item.title);
                        crate::ui_audit::mark_scrolled(ui, &response, &label, "button");
                    }
                    if response.gained_focus() && !r.has_focus() {
                        a.desk.hit_index = index;
                    }
                    if selected && (up || down) {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        command = Some(item.action);
                    }
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.weak(a.t("↑ ↓  이동", "↑ ↓  Navigate"));
                ui.weak(a.t("Enter  실행", "Enter  Run"));
                ui.weak(a.t("Esc  닫기", "Esc  Close"));
            });
        });
    if let Some(action) = command {
        run_action(a, ctx, action);
    }
}

fn run_action(a: &mut Atlas, ctx: &egui::Context, action: Action) {
    a.palette = false;
    match action {
        Action::New(k) => compose(a, k),
        Action::Stock(id) => open_stock(a, &id),
        Action::Doc(id, k) => open_doc(a, id, k),
        Action::Go(p) => a.navigate(p),
        Action::Letter(collection, letter, block) => {
            crate::letters_view::open_at(a, collection, letter, block)
        }
        Action::Theme => {
            a.prefs.layout.theme = if a.prefs.layout.theme.is_dark() {
                theme::Theme::Studio
            } else {
                theme::Theme::Midnight
            };
            a.prefs.dark = a.prefs.layout.theme.is_dark();
            apply_layout(a, ctx);
            a.persist();
        }
        Action::Report(id, page) => {
            a.navigate(Page::Library);
            crate::library::view::open(a, id, page);
        }
        Action::Daily(id) => crate::intelligence::open_recent(a, id),
        Action::Telegram(id) => crate::telegram::open_report(a, id),
        Action::Backup => crate::decision_workspace::backup(a),
        Action::QuickCapture => a.desk.quick = true,
        Action::Inspector => {
            a.prefs.right_panel = !a.prefs.right_panel;
            a.persist();
        }
        Action::ReadMode => {
            a.focus = false;
            a.desk.read = !a.desk.read;
        }
        Action::BlockMode => {
            a.focus = false;
            a.desk.read = false;
            a.desk.block_edit = !a.desk.block_edit;
        }
        Action::FocusMode => a.focus = !a.focus,
        Action::ReopenTab => reopen_document_tab(a),
        Action::NoteCapture => crate::improvement_notes_view::request(a),
        Action::NoteList => crate::improvement_notes_view::show_list(a),
        Action::Zoom(direction) => crate::font_settings::step(a, ctx, direction),
        Action::FontSettings => crate::font_settings::open_settings(a),
        Action::More => {
            a.navigate(Page::Search);
            a.filter.query = a.palette_query.clone();
            a.desk.search_focus = true;
            super::search(a);
        }
    }
}

pub(crate) fn show_search(a: &mut Atlas, ui: &mut egui::Ui) {
    theme::constrain(ui, 1220.);
    crate::page_kit::header(
        ui,
        a.t("빠른 찾기", "Quick find"),
        a.t("전체 검색", "Global search"),
        a.t(
            "종목 · 기록 · 리서치 · 명령을 한 번에 찾습니다. ↑↓로 옮기고 Enter로 엽니다.",
            "Companies, records, research and commands. ↑↓ to move, Enter to open.",
        ),
        |_| {},
    );
    ui.add_space(crate::page_kit::GAP - ui.spacing().item_spacing.y);
    let ctx = ui.ctx().clone();
    let filter_id = ui.make_persistent_id("search-result-type");
    let mut filter = ui
        .data(|data| data.get_temp::<Option<PaletteGroup>>(filter_id))
        .flatten();
    let before = filter;
    let entry = ui
        .horizontal(|ui| {
            const KIND: f32 = 150.;
            // `desired_width` leaves out the field's own side margins.
            let room = ui.available_width() - KIND - ui.spacing().item_spacing.x - 20.;
            let entry = ui.add(
                crate::theme::field(&mut a.palette_query)
                    .id_salt("global-search-input")
                    .desired_width(room)
                    .hint_text("제목, 본문, 종목 또는 명령"),
            );
            egui::ComboBox::from_id_salt("search-result-filter")
                .width(KIND)
                .selected_text(filter.map_or("모든 결과", |g| g.title(a)))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut filter, None, "모든 결과");
                    for g in [
                        PaletteGroup::Stocks,
                        PaletteGroup::Documents,
                        PaletteGroup::Theses,
                        PaletteGroup::Journals,
                        PaletteGroup::Research,
                        PaletteGroup::Indicators,
                        PaletteGroup::Navigation,
                        PaletteGroup::Commands,
                    ] {
                        ui.selectable_value(&mut filter, Some(g), g.title(a));
                    }
                });
            entry
        })
        .inner;
    // The palette laid over this page (Ctrl+K) keeps the focus and the
    // arrow, Enter and Esc keys; the page drew first and took them.
    let overlay = a.palette;
    if !overlay && std::mem::take(&mut a.desk.search_focus) {
        entry.request_focus();
    }
    if !a.desk.ime_preedit && a.filter.query != a.palette_query {
        a.filter.query.clone_from(&a.palette_query);
        super::search(a);
    }
    if !overlay && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        a.navigate(a.desk.search_origin.unwrap_or(Page::Dashboard));
        return;
    }
    facets::controls(a, ui);
    if filter != before {
        ui.data_mut(|data| data.insert_temp(filter_id, filter));
        a.desk.hit_index = 0;
    }
    let items: Vec<_> = if facets::active(a) {
        let matches = a
            .desk
            .facets
            .rows
            .iter()
            .filter(|item| filter.is_none_or(|g| g == item.group));
        let count = matches.clone().count();
        let key = ui
            .id()
            .with(("search-page", a.desk.generation, filter.map(|f| f as u8)));
        let mut page = ui
            .data(|d| d.get_temp::<usize>(key))
            .unwrap_or(0)
            .min(count.saturating_sub(1) / 60);
        if count > 60 {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(page > 0, egui::Button::new("이전"))
                    .clicked()
                {
                    page -= 1;
                    a.desk.hit_index = 0;
                }
                ui.label(format!(
                    "{}–{} / {count}",
                    page * 60 + 1,
                    ((page + 1) * 60).min(count)
                ));
                if ui
                    .add_enabled((page + 1) * 60 < count, egui::Button::new("다음"))
                    .clicked()
                {
                    page += 1;
                    a.desk.hit_index = 0;
                }
            });
            ui.data_mut(|d| d.insert_temp(key, page));
        }
        matches.skip(page * 60).take(60).cloned().collect()
    } else {
        palette_items(a)
            .into_iter()
            .filter(|item| filter.is_none_or(|g| g == item.group))
            .collect()
    };
    if items.is_empty() {
        let (title, note) = if a.palette_query.trim().is_empty() {
            (
                "검색어를 입력하세요.",
                "제목 · 본문 · 종목 이름과 코드 · 메뉴 이름으로 찾습니다.",
            )
        } else {
            (
                "표시할 검색 결과가 없습니다.",
                "검색어를 줄이거나 결과 종류와 상세 필터를 바꿔 보세요.",
            )
        };
        theme::panel(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::page_kit::list_empty(ui, title, note);
        });
        return;
    }
    let (down, up, enter) = if a.desk.ime_preedit || overlay {
        (false, false, false)
    } else {
        ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            )
        })
    };
    if down {
        a.desk.hit_index = a.desk.hit_index.saturating_add(1);
    }
    if up {
        a.desk.hit_index = a.desk.hit_index.saturating_sub(1);
    }
    a.desk.hit_index = a.desk.hit_index.min(items.len() - 1);
    let mut chosen = enter.then(|| items[a.desk.hit_index].action.clone());
    ui.add_space(4.);
    let mut hovered = None;
    let result_list =
        |ui: &mut egui::Ui, hovered: &mut Option<usize>, chosen: &mut Option<Action>| {
            theme::panel(ui)
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("global-search-results")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let mut group = None;
                            for (index, item) in items.iter().enumerate() {
                                if group != Some(item.group) {
                                    if group.is_some() {
                                        ui.add_space(6.);
                                    }
                                    ui.label(theme::overline(ui, item.group.title(a)));
                                    ui.add_space(3.);
                                    group = Some(item.group);
                                }
                                let selected = a.desk.hit_index == index;
                                let response = palette_row(ui, item, selected);
                                crate::ui_audit::mark_scrolled(
                                    ui,
                                    &response,
                                    &format!("{} 검색 결과", item.title),
                                    "button",
                                );
                                if selected && (up || down) {
                                    response.scroll_to_me(None);
                                }
                                if response.hovered() {
                                    *hovered = Some(index);
                                }
                                if response.clicked() {
                                    *chosen = Some(item.action.clone());
                                }
                            }
                        });
                });
        };
    let width = ui.available_width();
    if width >= 880. {
        let gutter = ui.spacing().item_spacing.x;
        let preview_width = 310.;
        let results_width = width - preview_width - gutter;
        let layout = egui::Layout::top_down(egui::Align::Min);
        // The results column takes the rest of the page's height; a zero
        // height left the scroll area at its 64-point minimum, about one row.
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(results_width, height), layout, |ui| {
                ui.set_width(results_width);
                result_list(ui, &mut hovered, &mut chosen);
            });
            ui.allocate_ui_with_layout(egui::vec2(preview_width, 0.), layout, |ui| {
                ui.set_width(preview_width);
                let item = &items[hovered.unwrap_or(a.desk.hit_index)];
                theme::panel(ui).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(theme::headline(a.t("결과 미리보기", "Result preview"), 17.));
                    ui.weak(item.group.title(a));
                    ui.add_space(4.);
                    ui.strong(&item.title);
                    if !item.detail.trim().is_empty() {
                        ui.label(&item.detail);
                    }
                    ui.add_space(6.);
                    if theme::primary(ui, a.t("결과 열기", "Open result")).clicked() {
                        chosen = Some(item.action.clone());
                    }
                });
            });
        });
    } else {
        result_list(ui, &mut hovered, &mut chosen);
    }
    if let Some(action) = chosen {
        run_action(a, &ctx, action);
    }
}

use super::{
    decision,
    fixtures::{self, Fixtures},
    pack::Bundle,
    plan::{self, Action, Case, View},
    structure::{self, Snapshot},
    Job, Progress,
};
use crate::{
    app::{Atlas, Page},
    database::Database,
    domain::Kind,
    theme::Theme,
    workspace,
};
use anyhow::{ensure, Context, Result};
use eframe::{
    egui::{self, Context as UiContext},
    App,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SETTLE_LIMIT: Duration = Duration::from_secs(6);
const SETTLE_FRAMES: u32 = 5;
const TICK: Duration = Duration::from_millis(70);
type Completion = Arc<Mutex<Option<Result<Progress>>>>;

struct Runner {
    atlas: Atlas,
    alternate: Option<Atlas>,
    showing_empty_desk: bool,
    fixture: Fixtures,
    job: Job,
    progress_path: PathBuf,
    completion: Completion,
    bundle: Option<Bundle>,
    verification: Database,
    cases: Vec<Case>,
    case: usize,
    step: usize,
    entered: bool,
    performed: bool,
    since: Instant,
    last: Option<Snapshot>,
    stable: u8,
    staged: Vec<egui::Event>,
    /// Where `ScrollTo` last saw its target, to tell when the page stopped.
    reached: Option<egui::Pos2>,
    /// Events for the frames after the staged ones, one batch a frame, for
    /// actions such as a drag that need the pointer held across frames.
    queued: std::collections::VecDeque<Vec<egui::Event>>,
    /// Frames drawn since the step began or its last event.
    frames: u32,
    pending: Option<(Snapshot, Option<String>)>,
    fullscreen_anchor: Option<u32>,
}

/// An app instance whose market indicators are fixed; the audit never touches the network.
fn audit_atlas(cc: &eframe::CreationContext<'_>, database: Database) -> Atlas {
    let mut atlas = Atlas::new(cc, database);
    atlas.pulse.install(crate::market_pulse::sample(
        chrono::Local::now().date_naive(),
    ));
    let feeds = crate::feeds::sample(chrono::Utc::now());
    atlas.prefs.feeds.sources = feeds.iter().map(|(source, _)| source.clone()).collect();
    atlas.feeds.install(feeds);
    atlas
}

pub(super) fn run(job: Job, progress_dir: &Path) -> Result<Progress> {
    job.config.validate()?;
    let cases: Vec<_> = plan::build(&job.config)
        .into_iter()
        .filter(|case| job.retry.is_empty() || job.retry.contains(&case.id))
        .collect();
    ensure!(!cases.is_empty(), "실행할 시나리오가 없습니다.");
    let temp = tempfile::Builder::new().prefix("atlas-audit-").tempdir()?;
    let mut database = Database::open(&temp.path().join("fixture"))?;
    let fixture = fixtures::seed(&mut database)?;
    let empty = cases
        .iter()
        .any(|case| case.id.starts_with("desk-review-empty-"))
        .then(|| Database::open(&temp.path().join("empty-desk")))
        .transpose()?;
    let verification = Database {
        conn: rusqlite::Connection::open_with_flags(
            database.root.join("atlas.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?,
        root: database.root.clone(),
    };
    let mut bundle = Bundle::new(temp.path().join("package"), &cases)?;
    bundle.state.total = cases.len();
    let width = cases[0].size.0 as f32;
    let height = cases[0].size.1 as f32;
    // WINIT_X11_SCALE_FACTOR=1.75 runs the window at that display scale: the
    // size asked for stays in pixels, as a 4K screen's does.
    let scale = std::env::var("WINIT_X11_SCALE_FACTOR")
        .ok()
        .and_then(|scale| scale.parse::<f32>().ok())
        .filter(|scale| (0.5..=4.).contains(scale))
        .unwrap_or(1.);
    let progress_path = progress_dir.join("progress.json");
    super::write_json(&progress_path, &bundle.state)?;
    let result = Completion::default();
    let completion = Arc::clone(&result);
    eframe::run_native(
        "Investment Atlas Studio · AI UI Audit",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([width / scale, height / scale])
                .with_decorations(false)
                .with_icon(crate::theme::icon()),
            persist_window: false,
            persistence_path: Some(temp.path().join("window.ron")),
            ..Default::default()
        },
        Box::new(move |cc| {
            Ok(Box::new(Runner {
                atlas: audit_atlas(cc, database),
                alternate: empty.map(|db| audit_atlas(cc, db)),
                showing_empty_desk: false,
                fixture,
                job,
                progress_path,
                completion,
                bundle: Some(bundle),
                verification,
                cases,
                case: 0,
                step: 0,
                entered: false,
                performed: false,
                since: Instant::now(),
                last: None,
                stable: 0,
                staged: Vec::new(),
                reached: None,
                queued: Default::default(),
                frames: 0,
                pending: None,
                fullscreen_anchor: None,
            }))
        }),
    )
    .map_err(|error| anyhow::anyhow!("감사 창 시작 또는 렌더링 실패: {error}"))?;
    let state = result
        .lock()
        .map_err(|_| anyhow::anyhow!("Audit worker state lost"))?
        .take()
        .context("검토 창이 패키지 생성 전에 종료됐습니다.")?;
    state
}

impl Runner {
    fn state(&self) -> &Progress {
        &self.bundle.as_ref().unwrap().state
    }

    fn enter(&mut self, ctx: &UiContext, case: &Case) -> Result<()> {
        self.fullscreen_anchor = None;
        let empty = case.id.starts_with("desk-review-empty-");
        if empty != self.showing_empty_desk {
            let alternate = self
                .alternate
                .as_mut()
                .context("Empty research desk not prepared")?;
            std::mem::swap(&mut self.atlas, alternate);
            self.showing_empty_desk = empty;
        }
        let a = &mut self.atlas;
        crate::report_fullscreen::exit(a, ctx);
        // Clear transient overlays and prior reader sessions between scenario runs.
        ctx.memory_mut(|memory| {
            memory.close_popup();
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        a.palette = false;
        a.error = None;
        a.removal = None;
        a.stock_editor = None;
        a.desk.quick = false;
        a.desk.review_drawer = false;
        a.prefs.layout.inspector_by_page.remove("desk");
        a.material_import = None;
        a.desk.reading_settings = false;
        crate::decision_workspace::dismiss_report_link(a);
        crate::library::view::close_embedded(a);
        a.library = Default::default();
        a.telegram = Default::default();
        a.intelligence = Default::default();
        for draft in [
            "daily-reader.draft",
            "telegram-reader.draft",
            "library-reader.draft",
        ] {
            let path = a.root.join("drafts").join(draft);
            if let Err(error) = std::fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(error.into());
                }
            }
        }
        a.prefs.layout.reader = Default::default();
        a.prefs.library.selected.clear();
        if case.id.contains("-reading-settings-") {
            a.prefs.library.positions.remove(&self.fixture.pdf);
        }
        a.prefs.library.report_scroll.clear();
        a.prefs.library.list_scroll = 0.;
        a.prefs.layout.sidebar_expanded = case.id.starts_with("desk-navigation-").then_some(true);
        a.prefs.sidebar = true;
        a.prefs.layout.size = f32::from(case.font);
        a.prefs.layout.zoom = 1.;
        a.prefs.layout.fonts = Default::default();
        a.prefs.font = 14.;
        // A run can check the balance at another zoom or with another
        // interface font: ATLAS_AUDIT_ZOOM=1.25, ATLAS_AUDIT_UI_FONT=<file>.
        if let Some(zoom) = std::env::var("ATLAS_AUDIT_ZOOM")
            .ok()
            .and_then(|z| z.parse::<f32>().ok())
        {
            a.prefs.layout.zoom = crate::fonts::normalize_zoom(zoom);
        }
        if let Some(path) = std::env::var_os("ATLAS_AUDIT_UI_FONT") {
            a.prefs.layout.fonts.ui = Some(crate::fonts::Face {
                name: "audit".into(),
                regular: crate::fonts::FontFile {
                    path: path.into(),
                    index: 0,
                },
                bold: None,
            });
        }
        a.prefs.layout.theme = if case.light {
            Theme::ProfessionalLight
        } else {
            Theme::ProfessionalDark
        };
        a.prefs.dark = !case.light;
        crate::improvement_notes_view::audit_reset(a);
        // The scale under test is the one the audit was started at.
        a.prefs.layout.screen_fit = Some(false);
        workspace::apply_layout(a, ctx);
        let scale = ctx.native_pixels_per_point().unwrap_or(1.);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
            egui::vec2(case.size.0 as f32, case.size.1 as f32) / scale,
        ));
        let bundle = self.bundle.as_mut().unwrap();
        bundle.state.current = format!("{} · {}", case.menu.name, case.id);
        bundle.begin_case(case);
        super::write_json(&self.progress_path, self.state())?;
        self.staged.push(egui::Event::PointerGone);
        self.entered = true;
        Ok(())
    }

    fn open(&mut self, view: View) {
        let a = &mut self.atlas;
        match view {
            View::Main(page) => {
                a.material_import = None;
                a.navigate(page);
                if page == Page::Feeds {
                    crate::feeds_view::reset(a);
                }
                if page == Page::Themes {
                    crate::themes_view::audit_reset(a, false, None);
                }
                if matches!(page, Page::Letters | Page::LetterNotes) {
                    crate::letters_view::audit_reset(a);
                }
                if page == Page::Research {
                    a.prefs.layout.research_reports = false;
                    a.prefs.layout.research_industry = false;
                    crate::md_board::enter(a, crate::md_board::Slot::Research);
                    crate::md_board::close_post(a, crate::md_board::Slot::Research);
                }
            }
            View::DeskTop => {
                a.material_import = None;
                a.navigate(Page::Dashboard);
                a.desk.audit_desk_top = true;
            }
            View::Settings(section) => {
                a.navigate(Page::Settings);
                a.desk.settings_tab = section;
            }
            View::Company(tab) => {
                workspace::open_stock(a, &self.fixture.stock);
                crate::research_view::select_company_tab(a, tab);
            }
            View::Decision => workspace::open_doc(a, self.fixture.decision.clone(), Kind::Decision),
            View::DecisionSample => {
                crate::decision_workspace::focus_detail(a, self.fixture.decision_sample.clone())
            }
            View::DecisionCompass => {
                crate::decision_workspace::focus(a, self.fixture.decision_sample.clone())
            }
            View::DecisionCatalog => {
                crate::decision_workspace::filter(
                    a,
                    crate::decision_engine::ReviewStatus::Deferred,
                );
            }
            View::RecordEmpty => {
                a.navigate(Page::Documents(Kind::Note));
                a.filter.query = "검토용으로 일치하지 않는 검색어".into();
                a.refresh();
            }
            View::Library | View::LibraryConnections => {
                a.navigate(Page::Library);
                crate::library::view::open(a, self.fixture.pdf.clone(), None);
                if matches!(view, View::LibraryConnections) {
                    a.library.tab = 7;
                }
            }
            View::Pdf => {
                a.navigate(Page::Library);
                crate::library::view::open_pdf(a, self.fixture.pdf.clone());
            }
            View::Telegram => crate::telegram::open_report(a, self.fixture.telegram.clone()),
            View::FeedsTopics => {
                use crate::feeds::{Platform, Source};
                use crate::feeds_topics::Topic;
                a.material_import = None;
                a.navigate(Page::Feeds);
                crate::feeds_view::reset(a);
                let topics = [
                    (Topic::Semiconductor, "semi"),
                    (Topic::Bio, "bio"),
                    (Topic::Battery, "battery"),
                    (Topic::Macro, "macro"),
                ];
                let found = topics
                    .iter()
                    .flat_map(|(topic, name)| {
                        (1..=5).map(move |n| Source {
                            platform: Platform::Naver,
                            handle: format!("audit_{name}_{n}"),
                            title: format!("검토용 {} 블로그 {n}", topic.label(false)),
                            topic: Some(*topic),
                            chosen: true,
                            ..Source::default()
                        })
                    })
                    .collect();
                a.feeds.import(&mut a.prefs.feeds.sources, found);
            }
            View::FeedsTroubled => {
                a.material_import = None;
                a.navigate(Page::Feeds);
                crate::feeds_view::reset(a);
                crate::feeds_view::add_troubled(a);
            }
            View::FeedsLinked => {
                a.material_import = None;
                a.navigate(Page::Feeds);
                crate::feeds_view::reset(a);
                a.feed_link.install(true);
            }
            View::CompanyNews(tab, failure) => {
                a.material_import = None;
                // An invented KOSDAQ company, kept off every list as a theme
                // row leaves one it opens.
                let code = "900020";
                let id = match crate::stock_suggest::saved_listing(&a.stocks, code) {
                    Some(stock) => stock.id.clone(),
                    None => {
                        let stock = crate::domain::Stock {
                            name: "새솔정밀".into(),
                            ticker: code.into(),
                            exchange: "KOSDAQ".into(),
                            country: "KR".into(),
                            currency: "KRW".into(),
                            unlisted: true,
                            ..Default::default()
                        };
                        let id = stock.id.clone();
                        a.stocks.push(stock.clone());
                        a.send(crate::app::Command::Stock(Box::new(stock), String::new()));
                        id
                    }
                };
                crate::stock_news_view::audit_reset(a, failure);
                // Invented prices, so the overview shows its chart offline.
                a.market_history.install_sample(code);
                workspace::open_stock(a, &id);
                crate::research_view::select_company_tab(a, tab);
                // A tab remembered from an earlier step must not hide the list.
                a.desk.tab = tab;
            }
            View::BrokerReports(failure) => {
                a.material_import = None;
                a.navigate(Page::Research);
                a.prefs.layout.research_reports = true;
                crate::broker_reports_view::audit_reset(a, failure);
            }
            View::ThemesDetail | View::ThemesFailed | View::ThemesStale => {
                a.material_import = None;
                a.navigate(Page::Themes);
                crate::themes_view::audit_reset(
                    a,
                    matches!(view, View::ThemesDetail),
                    match view {
                        View::ThemesFailed => Some(false),
                        View::ThemesStale => Some(true),
                        _ => None,
                    },
                );
            }
            View::Daily => crate::intelligence::open_recent(a, self.fixture.daily.clone()),
            View::Palette => workspace::open_palette(a),
            View::NotesClean | View::NotesBlocked => {
                a.navigate(Page::Dashboard);
                if let Err(error) = crate::improvement_notes_view::audit_fixture(
                    a,
                    matches!(view, View::NotesBlocked),
                ) {
                    a.error = Some(format!("개선 메모 검토 준비 실패 · {error:#}"));
                }
            }
            View::Error => {
                a.navigate(Page::Dashboard);
                a.error = Some(
                    "검토용 오류 · 합성 데이터가 준비되지 않았을 때 표시되는 안내입니다.".into(),
                );
            }
        }
    }

    fn perform(&mut self, ctx: &UiContext, action: Action) -> Result<bool> {
        use egui::{Event, Modifiers, PointerButton};
        let key_event = |key, modifiers, pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        };
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let events = match action {
            Action::Open(view) => {
                if matches!(view, View::Company(_))
                    && !self
                        .atlas
                        .stocks
                        .iter()
                        .any(|stock| stock.id == self.fixture.stock)
                {
                    return Ok(false);
                }
                self.open(view);
                return Ok(true);
            }
            Action::Restart => {
                self.atlas.on_exit(None);
                ctx.memory_mut(|memory| *memory = Default::default());
                let db = Database::open(&self.verification.root)?;
                let cc = eframe::CreationContext::_new_kittest(ctx.clone());
                self.atlas = audit_atlas(&cc, db);
                return Ok(true);
            }
            Action::Click(label) => {
                let Some(pos) = self.last.as_ref().and_then(|last| last.anchor(label)) else {
                    if let Some((center, distance)) =
                        self.last.as_ref().and_then(|last| last.reveal(label))
                    {
                        self.staged = vec![
                            Event::PointerMoved(center),
                            Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0., distance * 0.4),
                                modifiers: Modifiers::NONE,
                            },
                        ];
                    }
                    return Ok(false);
                };
                if self.stable < 2 {
                    return Ok(false);
                }
                vec![
                    Event::PointerMoved(pos),
                    pointer(pos, true),
                    pointer(pos, false),
                ]
            }
            Action::DoubleClick(label) => {
                // Both clicks share one frame. An earlier click still inside
                // egui's window would make it a triple click, so wait it out.
                let Some(pos) = self.last.as_ref().and_then(|last| last.anchor(label)) else {
                    return Ok(false);
                };
                if self.stable < 2
                    || ctx.input(|input| input.pointer.time_since_last_click() <= 0.7)
                {
                    return Ok(false);
                }
                vec![
                    Event::PointerMoved(pos),
                    pointer(pos, true),
                    pointer(pos, false),
                    pointer(pos, true),
                    pointer(pos, false),
                ]
            }
            Action::Drag(from, to, dx) => {
                let Some((start, end)) = self.last.as_ref().and_then(|last| {
                    Some((last.anchor(from)?, last.anchor(to)? + egui::vec2(dx, 0.)))
                }) else {
                    return Ok(false);
                };
                if self.stable < 2 {
                    return Ok(false);
                }
                // Past egui's click distance first, so the press becomes a drag.
                let nudge = start + egui::vec2(if end.x < start.x { -10. } else { 10. }, 0.);
                self.queued = [
                    vec![Event::PointerMoved(nudge)],
                    vec![Event::PointerMoved(start.lerp(end, 0.5))],
                    vec![Event::PointerMoved(end)],
                    vec![Event::PointerMoved(end)],
                    vec![pointer(end, false)],
                ]
                .into();
                vec![Event::PointerMoved(start), pointer(start, true)]
            }
            Action::Hover(label) => {
                // Egui suppresses a tooltip if a move comes within 100 ms after a click.
                // Wait until the prior click is outside that window before moving once.
                if ctx.input(|input| input.pointer.time_since_last_click() <= 0.15) {
                    return Ok(false);
                }
                let Some(pos) = self.last.as_ref().and_then(|last| last.anchor(label)) else {
                    return Ok(false);
                };
                vec![Event::PointerMoved(pos)]
            }
            Action::Paste(text) => vec![Event::Paste(text.into())],
            Action::Compose(text) => vec![
                Event::Ime(egui::ImeEvent::Enabled),
                Event::Ime(egui::ImeEvent::Preedit(text.into())),
            ],
            Action::Commit(text, key) => vec![
                Event::Ime(egui::ImeEvent::Commit(text.into())),
                key_event(key, Modifiers::NONE, true),
                key_event(key, Modifiers::NONE, false),
            ],
            Action::Replace(text) => {
                let modifiers = Modifiers {
                    ctrl: true,
                    command: true,
                    ..Modifiers::NONE
                };
                vec![
                    key_event(egui::Key::A, modifiers, true),
                    key_event(egui::Key::A, modifiers, false),
                    Event::Paste(text.into()),
                ]
            }
            Action::Chord(modifiers, key) => vec![
                key_event(key, modifiers, true),
                key_event(key, modifiers, false),
            ],
            Action::ScrollTo(label) => {
                let Some(last) = self.last.as_ref() else {
                    return Ok(false);
                };
                // The wheel moves on for some frames after its last event, so the
                // target counts as reached once it stands still.
                if let Some(at) = last.anchor(label) {
                    let still = self.reached == Some(at);
                    self.reached = (!still).then_some(at);
                    ctx.request_repaint();
                    return Ok(still);
                }
                self.reached = None;
                if let Some((center, distance)) = last.reveal(label) {
                    self.staged = vec![
                        Event::PointerMoved(center),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0., distance * 0.4),
                            modifiers: Modifiers::NONE,
                        },
                    ];
                }
                return Ok(false);
            }
            Action::Scroll(y) | Action::ScrollAt(_, y) => {
                let center = if let Action::ScrollAt(label, _) = action {
                    let Some(point) = self.last.as_ref().and_then(|last| last.anchor(label)) else {
                        return Ok(false);
                    };
                    point
                } else {
                    ctx.screen_rect().center()
                };
                vec![
                    Event::PointerMoved(center),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., y),
                        modifiers: Modifiers::NONE,
                    },
                ]
            }
        };
        self.staged = events;
        Ok(true)
    }

    fn next_case(&mut self, case: &Case, error: Option<String>) -> Result<()> {
        self.bundle
            .as_mut()
            .unwrap()
            .end_case(case, self.step, error);
        self.case += 1;
        self.step = 0;
        self.entered = false;
        self.reset_step();
        super::write_json(&self.progress_path, self.state())?;
        Ok(())
    }

    fn reset_step(&mut self) {
        // A step that timed out mid-drag still lets the button go.
        if let Some(last) = self.queued.pop_back() {
            self.queued.clear();
            self.staged.extend(last);
        }
        self.performed = false;
        self.since = Instant::now();
        self.stable = 0;
        self.frames = 0;
        self.pending = None;
    }

    fn finish(&mut self, ctx: &UiContext, result: Result<Progress>) {
        *self.completion.lock().expect("audit completion") = Some(result);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn check(&mut self, ctx: &UiContext, frame: &mut eframe::Frame) -> Result<Option<Progress>> {
        let Some(bundle) = &mut self.bundle else {
            return Ok(None);
        };
        if self.case >= self.cases.len()
            || self.progress_path.with_file_name("cancel").is_file()
            || ctx.input(|input| input.viewport().close_requested())
        {
            bundle.state.cancelled = self.case < self.cases.len();
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            bundle.state.current = "ZIP 작성 및 무결성 검사".into();
            super::write_json(&self.progress_path, &bundle.state)?;
            let output = self.bundle.take().unwrap().finish(&self.job.config)?;
            super::write_json(&self.progress_path, &output)?;
            return Ok(Some(output));
        }
        let case = self.cases[self.case].clone();
        if !self.entered {
            self.enter(ctx, &case)?;
            self.since = Instant::now();
        }
        let step = case.steps[self.step].clone();
        // In pixels, so a window at 175 % is still 3840×2160.
        let scale = ctx.native_pixels_per_point().unwrap_or(1.);
        let screen = ctx.screen_rect().size();
        let size = screen * scale;
        let fits = |scale: f32| {
            (screen.x * scale - case.size.0 as f32).abs() <= 2.
                && (screen.y * scale - case.size.1 as f32).abs() <= 2.
        };
        // Changing 화면 크기 inside a step leaves the window as it was.
        let correct_size = fits(scale) || fits(ctx.pixels_per_point());
        let monitor_full = ctx.input(|input| input.viewport().fullscreen == Some(true));
        let reader_settings = case.id.contains("-reading-settings-");
        let settings_step = reader_settings && step.id.starts_with("settings-");
        let actions_step = case.id.contains("-reader-actions-") && step.id.starts_with("actions-");
        let fullscreen_tools = case.id.contains("-fullscreen-") && (settings_step || actions_step);
        let dimension_ready = if fullscreen_tools
            || matches!(
                step.id,
                "active" | "diagram-full" | "conditions" | "research-map"
            ) {
            monitor_full
        } else {
            correct_size
        };
        if !self.performed
            && self.pending.is_none()
            && (dimension_ready || self.step > 0 || matches!(step.action, Action::Open(_)))
        {
            self.performed = self.perform(ctx, step.action)?;
            if self.performed {
                // Locating a control by scrolling and settling after its action are separate waits.
                self.since = Instant::now();
                self.stable = 0;
                self.frames = 0;
            }
        }
        // A step also gets enough drawn frames to scroll to its control, and a
        // few after its last event: software graphics can take seconds over
        // one 4K frame.
        if self.performed && !(self.staged.is_empty() && self.queued.is_empty()) {
            self.frames = 0;
        } else {
            self.frames = self.frames.saturating_add(1);
        }
        let waited = self.since.elapsed();
        let drawn = self.frames > if self.performed { SETTLE_FRAMES } else { 60 };
        let expired = waited >= SETTLE_LIMIT && (drawn || waited >= SETTLE_LIMIT * 5);
        structure::reset(ctx);
        self.atlas.update(ctx, frame);
        if ctx.will_discard() {
            return Ok(None);
        }
        let now = Snapshot::new(ctx);
        if self
            .last
            .as_ref()
            .is_some_and(|last| last.fingerprint() == now.fingerprint())
        {
            self.stable = self.stable.saturating_add(1);
        } else {
            self.stable = 0;
        }
        let previous = self.last.replace(now.clone());
        let capture = ctx.input(|input| {
            input.events.iter().find_map(|event| {
                if let egui::Event::Screenshot {
                    image, user_data, ..
                } = event
                {
                    // The app's own 개선 메모 capture is not an audit picture.
                    (!crate::improvement_notes_view::is_ours(user_data)).then(|| image.clone())
                } else {
                    None
                }
            })
        });
        if let Some(image) = capture {
            if let Some((snapshot, error)) = self.pending.take() {
                let completed = error.is_none();
                self.bundle.as_mut().unwrap().save(
                    &case,
                    &step,
                    snapshot,
                    &image,
                    completed,
                    self.job.config.profile,
                )?;
                if completed {
                    self.step += 1;
                }
                if error.is_some() || self.step == case.steps.len() {
                    self.next_case(&case, error)?;
                } else {
                    self.reset_step();
                    super::write_json(&self.progress_path, self.state())?;
                }
                return Ok(None);
            }
        }
        if self.pending.is_some() {
            if self.since.elapsed() > SETTLE_LIMIT + Duration::from_secs(4) {
                self.next_case(&case, Some("프레임버퍼 캡처 응답 시간 초과".into()))?;
            }
            return Ok(None);
        }
        // Use application load state, screen geometry, expected UI evidence, and frame stability.
        let ready = match self.atlas.prefs.page {
            Page::Library => crate::library::view::audit_ready(&self.atlas),
            Page::Telegram => crate::telegram::audit_ready(&self.atlas),
            Page::Intelligence | Page::ResearchInbox => {
                crate::intelligence::audit_ready(&self.atlas)
            }
            Page::Dashboard => {
                self.atlas.pending == 0 && crate::research_desk::audit_ready(&self.atlas)
            }
            _ => self.atlas.pending == 0,
        };
        let read_ready = if step.id.starts_with("reading") {
            crate::document_viewer::focused(&self.atlas)
                && now.contains("읽기 본문 제목")
                && !now.contains("Markdown 편집")
        } else {
            true
        };
        let search_target = if case.id.contains("-find-past-report-")
            && matches!(step.id, "result" | "linked-pdf")
        {
            self.atlas.library.report.as_ref().is_some_and(|report| {
                report.id == self.fixture.pdf
                    && report.hash.is_some()
                    && report.analysis.contains("## 수요와 재고 사이클")
                    && report.analysis.contains("분기별 추가 근거 18")
            }) && if step.id == "linked-pdf" {
                crate::library::view::reading_pdf(&self.atlas)
            } else {
                crate::library::view::premium_reading(&self.atlas)
            }
        } else {
            true
        };
        let stable_source = if case.id.starts_with("library-reader-") && step.id == "reading" {
            self.atlas.library.report.as_ref().is_some_and(|report| {
                report.id == self.fixture.pdf && report.analysis.contains("분기별 추가 근거 18")
            })
        } else {
            true
        };
        let create_visible = !case.id.starts_with("global-reader-return-")
            || !matches!(step.id, "returned" | "back-button")
            || now.elements.iter().any(|element| {
                element.name == "＋ 글 올리기"
                    && element.role == "button"
                    && element.visible
                    && !element.clipped
            });
        let rail_ready = !case.id.starts_with("desk-navigation-")
            || match step.id {
                "expanded" | "expanded-again" => {
                    workspace::sidebar_expanded(&self.atlas, ctx) && now.contains("내 라이브러리")
                }
                "collapsed" => {
                    !workspace::sidebar_expanded(&self.atlas, ctx) && !now.contains("내 라이브러리")
                }
                _ => true,
            };
        // A post being read keeps the app's menu, as every post screen does;
        // only full screen and 전체 화면으로 읽기 hide it.
        let shell = !now.contains("문서 탭 닫기")
            && (!crate::document_viewer::focused(&self.atlas)
                || crate::report_fullscreen::active(&self.atlas)
                || self.atlas.md_reader.is_some()
                || now.contains("사이드바 접기")
                || now.contains("사이드바 펼치기"));
        let minimal_article = !case.id.contains("-reader-shell-")
            || match step.id {
                "global-body" | "global-return" | "telegram-body" | "library-body" => {
                    !now.contains(super::fixtures::READER_TAG)
                        && crate::document_viewer::focused(&self.atlas)
                }
                _ => true,
            };
        let reader_scrolled = !case.id.starts_with("library-reading-tools-")
            || step.id != "scrolled"
            || crate::library::view::audit_reader_position(&self.atlas)
                .is_some_and(|position| position > 50);
        let thesis_target = !case.id.starts_with("thesis-record-reader-")
            || step.id != "reading"
            || (self.atlas.selected.as_deref() == Some(&self.fixture.thesis)
                && self
                    .atlas
                    .editor
                    .as_ref()
                    .is_some_and(|item| item.id == self.fixture.thesis));
        let fullscreen_retained = !case.id.starts_with("library-fullscreen-")
            || !matches!(step.id, "mid-section" | "active" | "after")
            || (self
                .atlas
                .library
                .report
                .as_ref()
                .is_some_and(|item| item.id == self.fixture.pdf)
                && crate::library::view::audit_reader_section(&self.atlas)
                    == Some("분기별 추가 근거 9")
                && (step.id != "after"
                    || (!monitor_full
                        && !crate::report_fullscreen::active(&self.atlas)
                        && self
                            .fullscreen_anchor
                            .zip(crate::library::view::audit_reader_position(&self.atlas))
                            .is_some_and(|(before, after)| before.abs_diff(after) <= 24))));
        let desk_ready = if case.id.starts_with("desk-review-layout-") && step.id == "aligned" {
            let title = |name| {
                now.elements
                    .iter()
                    .find(|e| e.visible && e.role == "painted_text" && e.name == name)
            };
            let latest = title("최신 투자 인텔리전스").zip(title("최신 텔레그램 분석"));
            latest.is_some_and(|(first, second)| {
                (first.bounds[1] - second.bounds[1]).abs() <= 2.
                    && if case.size.0 as f32 / scale >= 1456. {
                        // Today's focus is a banner above both columns; the
                        // review panel now starts with the ongoing reviews.
                        title("진행 중 투자 검토").is_some_and(|rail| {
                            let width = rail.clip[0] + rail.clip[2] - first.clip[0];
                            (first.bounds[1] - rail.bounds[1]).abs() <= 2.
                                && rail.bounds[0] > second.bounds[0]
                                && (scale != 1.
                                    || case.size.0 != 3840
                                    || (first.clip[0] - 524.).abs() <= 6.
                                        && (width - 3000.).abs() <= 6.)
                                && (case.size.0 != 2560 || (width - 2304.).abs() <= 6.)
                                && (case.size.0 != 1920 || (width - 1664.).abs() <= 6.)
                        })
                    } else {
                        title("진행 중 투자 검토").is_none()
                    }
            })
        } else if case.id.starts_with("desk-review-drawer-") {
            match step.id {
                "drawer" | "drawer-scrolled" | "drawer-keyboard" => self.atlas.desk.review_drawer,
                "drawer-escape" | "drawer-close" => {
                    !self.atlas.desk.review_drawer && !now.contains("검토 패널 닫기")
                }
                _ => true,
            }
        } else if case.id.starts_with("desk-review-routes-") {
            match step.id {
                "focus-case" | "risk-case" => {
                    crate::decision_workspace::audit_active(&self.atlas)
                        == Some((
                            self.fixture.decision_sample.as_str(),
                            crate::decision_engine::Stage::Portfolio,
                        ))
                }
                "linked-report" => self
                    .atlas
                    .library
                    .report
                    .as_ref()
                    .is_some_and(|r| r.id == self.fixture.pdf && !r.stocks.is_empty()),
                "linked-event" => self
                    .atlas
                    .editor
                    .as_ref()
                    .is_some_and(|d| d.id == self.fixture.event && d.kind == Kind::Event),
                "calendar" => {
                    self.atlas.prefs.page == Page::Documents(Kind::Event)
                        && self.atlas.editor.is_none()
                }
                "material" => self.atlas.material_import.is_some(),
                "thesis" => self
                    .atlas
                    .editor
                    .as_ref()
                    .is_some_and(|d| d.kind == Kind::Thesis),
                "journal" => self
                    .atlas
                    .editor
                    .as_ref()
                    .is_some_and(|d| d.id == self.fixture.journal),
                "new-decision" => crate::decision_workspace::audit_active(&self.atlas).is_some_and(
                    |(id, stage)| {
                        id != self.fixture.decision_sample
                            && stage == crate::decision_engine::Stage::Start
                    },
                ),
                _ => true,
            }
        } else {
            true
        };
        let reader_body_visible = !(settings_step || actions_step)
            || if case.id.contains("-pdf-") {
                crate::library::view::reading_pdf(&self.atlas)
                    && crate::library::view::audit_ready(&self.atlas)
            } else if case.id.starts_with("macro-") {
                now.contains("의 근거를 기록합니다")
            } else {
                now.contains("복수의 가설을 분리")
            };
        let settings_ready = !settings_step || {
            let open = !matches!(step.id, "settings-close" | "settings-escape");
            self.atlas.desk.reading_settings == open
                && now.contains("읽기 설정 패널") == open
                && (!open || !crate::document_viewer::overlay_visible(ctx))
        };
        let actions_ready = !actions_step || {
            let open = matches!(step.id, "actions-open" | "actions-reopen");
            crate::document_viewer::reader_actions_open(ctx) == open
                && now.contains("리포트 도구 패널") == open
                && !crate::document_viewer::overlay_visible(ctx)
                && (!fullscreen_tools || monitor_full)
        };
        let expected = shell
            && settings_ready
            && actions_ready
            && reader_body_visible
            && desk_ready
            && minimal_article
            && reader_scrolled
            && thesis_target
            && fullscreen_retained
            && rail_ready
            && read_ready
            && search_target
            && stable_source
            && create_visible
            && step.expect.is_none_or(|text| now.contains(text))
            && match step.action {
                Action::Open(View::Main(page)) => {
                    self.atlas.prefs.page == page
                        && (page != Page::Dashboard
                            || case.id.starts_with("desk-navigation-")
                            || case.size.0 >= 1024
                            || !workspace::sidebar_expanded(&self.atlas, ctx))
                }
                _ => true,
            };
        let settled = self.staged.is_empty() && self.queued.is_empty();
        let verification = if expected && self.performed && settled && ready {
            if reader_settings && matches!(step.id, "settings-scroll" | "settings-close") {
                (|| {
                    use crate::document_viewer::{ReaderTheme, TableSize, Width};
                    let saved = self
                        .verification
                        .setting("preferences")?
                        .context("읽기 설정을 저장하지 않았습니다.")?;
                    let prefs = serde_json::from_str::<crate::app::Preferences>(&saved)?;
                    let reader = prefs.layout.reader;
                    ensure!(
                        reader.width == Width::Maximum
                            && reader.reader_theme == ReaderTheme::Sepia
                            && reader.visuals.chart_scale == 125
                            && reader.visuals.table_size == TableSize::Spacious,
                        "변경한 읽기·시각화 설정이 작업 공간에 반영되지 않았습니다."
                    );
                    Ok(())
                })()
            } else if case.id.starts_with("journal-edit-")
                && matches!(step.id, "saved" | "reopened")
            {
                self.verification
                    .document(&self.fixture.journal)
                    .and_then(|document| {
                        anyhow::ensure!(
                            document.body == "투자 일기 편집 저장 검증",
                            "편집한 본문이 저장되지 않았습니다."
                        );
                        Ok(())
                    })
            } else if case.id.contains("-connect-to-review-")
                && matches!(step.id, "linked" | "restored")
            {
                (|| {
                    use crate::decision_engine::{self as decisions, Direction, SourceKind, Stage};
                    let (kind, source, expected_stage) = match case.menu.id.as_str() {
                        "library" => (SourceKind::Research, &self.fixture.pdf, Stage::Evidence),
                        "global" => (SourceKind::Daily, &self.fixture.daily, Stage::Start),
                        _ => (SourceKind::Telegram, &self.fixture.telegram, Stage::Start),
                    };
                    let (id, stage) = crate::decision_workspace::audit_active(&self.atlas)
                        .context("연결한 투자 검토를 열지 못했습니다.")?;
                    ensure!(
                        stage == expected_stage,
                        "연결한 검토의 단계가 일치하지 않습니다."
                    );
                    ensure!(
                        (id == self.fixture.decision_sample) == (kind == SourceKind::Research),
                        "연결할 투자 검토 ID가 일치하지 않습니다."
                    );
                    let saved = decisions::load(&self.verification, id)?;
                    let expected = decisions::source_reference(&self.verification, kind, source)?;
                    ensure!(
                        saved
                            .evidence
                            .iter()
                            .filter(|item| item.reference == expected
                                && item.direction == Direction::Opposing
                                && !item.confirmed)
                            .count()
                            == 1,
                        "저장된 근거의 원문, 버전 또는 방향이 일치하지 않습니다."
                    );
                    Ok(())
                })()
            } else if case.id.starts_with("desk-collect-find-review-")
                && matches!(step.id, "saved" | "read" | "linked" | "restored")
            {
                (|| {
                    use crate::decision_engine::{self as decisions, Direction, SourceKind, Stage};
                    let (title, markdown, _) = super::plan::desk_material(case.size.0);
                    let id: String = self.verification.conn.query_row(
                        "SELECT id FROM research_reports WHERE deleted=0 AND json_extract(meta,'$.title')=?1",
                        [title],
                        |row| row.get(0),
                    )?;
                    let report = crate::library::store::load(&self.verification.conn, &id)?;
                    ensure!(
                        report.analysis.trim() == markdown.trim(),
                        "가져온 Markdown 원문이 일치하지 않습니다."
                    );
                    if matches!(step.id, "saved" | "read") {
                        ensure!(
                            self.atlas
                                .library
                                .report
                                .as_ref()
                                .is_some_and(|row| row.id == id),
                            "가져오기 또는 검색에서 선택한 리포트 ID가 일치하지 않습니다."
                        );
                    } else {
                        let (case_id, stage) = crate::decision_workspace::audit_active(&self.atlas)
                            .context("새 투자 검토를 열지 못했습니다.")?;
                        let case = decisions::load(&self.verification, case_id)?;
                        let source = decisions::source_reference(
                            &self.verification,
                            SourceKind::Research,
                            &id,
                        )?;
                        ensure!(
                            stage == Stage::Start
                                && case.evidence.len() == 1
                                && case.evidence[0].reference == source
                                && case.evidence[0].direction == Direction::Supporting
                                && !case.evidence[0].confirmed,
                            "새 검토에 저장한 근거가 가져온 리포트와 일치하지 않습니다."
                        );
                    }
                    Ok(())
                })()
            } else if case.id.starts_with("decision-engine-scroll-inputs-")
                && step.id == "basis-confirmed"
            {
                (|| {
                    let (id, stage) = crate::decision_workspace::audit_active(&self.atlas)
                        .context("열린 검토가 없습니다.")?;
                    ensure!(
                        stage == crate::decision_engine::Stage::Portfolio,
                        "위험 검토 단계가 아닙니다."
                    );
                    let case = crate::decision_engine::load(&self.verification, id)?;
                    let values = case
                        .finance
                        .valuation
                        .as_ref()
                        .context("가치 평가가 저장되지 않았습니다.")?;
                    ensure!(
                        values.input.multiple == 16.25 && values.input.current == 19000.,
                        "키보드로 편집한 가치 평가가 저장되지 않았습니다."
                    );
                    ensure!(
                        case.finance.risk.current_cash == Some(9.)
                            && case.finance.risk.confirmed_basis,
                        "현금 비중 또는 확인란이 저장되지 않았습니다."
                    );
                    Ok(())
                })()
            } else if case.id.contains("-post-delete-undo-")
                && matches!(step.id, "deleted" | "undone" | "reading-restored")
            {
                (|| {
                    let (ids, target): (Vec<String>, _) = if case.menu.id == "global" {
                        (
                            crate::intelligence::store::saved_sources(
                                &self.verification.conn,
                                &Default::default(),
                            )?
                            .into_iter()
                            .map(|row| row.batch)
                            .collect(),
                            &self.fixture.daily,
                        )
                    } else {
                        (
                            crate::telegram::store::listing(
                                &self.verification.conn,
                                &Default::default(),
                            )?
                            .rows
                            .into_iter()
                            .map(|row| row.id)
                            .collect(),
                            &self.fixture.telegram,
                        )
                    };
                    ensure!(
                        ids.iter().filter(|id| *id == target).count()
                            == usize::from(step.id != "deleted"),
                        "삭제 또는 복구 뒤 원래 리포트 ID가 목록과 일치하지 않습니다."
                    );
                    Ok(())
                })()
            } else {
                step.verify
                    .map(|check| {
                        decision::check(check, &self.verification, &self.fixture, &self.atlas)
                    })
                    .transpose()
                    .map(|_| ())
            }
        } else {
            Ok(())
        };
        let valid = dimension_ready
            && self.performed
            && settled
            && ready
            && expected
            && verification.is_ok()
            && !now.elements.is_empty()
            && self.stable >= 2
            && (self.atlas.error.is_none() || matches!(step.action, Action::Open(View::Error)));
        if (valid && previous.is_some()) || expired {
            if valid && case.id.starts_with("library-fullscreen-") && step.id == "mid-section" {
                self.fullscreen_anchor = crate::library::view::audit_reader_position(&self.atlas);
            }
            let error = if valid {
                None
            } else if !dimension_ready {
                Some(format!(
                    "요청 창 크기 {}×{}px, 실제 {:.0}×{:.0}px. 이 크기는 미검증입니다.",
                    case.size.0, case.size.1, size.x, size.y
                ))
            } else if !self.performed {
                Some(format!(
                    "동작 대상이 표시되지 않았습니다. {}",
                    step.action.description()
                ))
            } else if !ready {
                Some("데이터 또는 PDF 렌더링 준비 확인 시간 초과".into())
            } else if let Err(error) = verification {
                Some(format!("저장 상태 검증 실패 · {error}"))
            } else if expected && self.stable < 2 {
                Some(format!(
                    "화면 안정화 확인 시간 초과 · 움직인 요소 {}",
                    previous
                        .as_ref()
                        .map(|last| last.moved(&now))
                        .unwrap_or_default()
                ))
            } else {
                Some(format!(
                    "예상 화면을 확인할 수 없습니다. {}",
                    step.expect.unwrap_or(step.id)
                ))
            };
            self.pending = Some((now, error));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        Ok(None)
    }
}

impl App for Runner {
    fn raw_input_hook(&mut self, _ctx: &UiContext, raw: &mut egui::RawInput) {
        raw.events
            .retain(|event| matches!(event, egui::Event::Screenshot { .. }));
        raw.focused = true;
        raw.dropped_files.clear();
        raw.hovered_files.clear();
        raw.events.append(&mut self.staged);
        if let Some(next) = self.queued.pop_front() {
            self.staged = next;
        }
    }

    fn update(&mut self, ctx: &UiContext, frame: &mut eframe::Frame) {
        match self.check(ctx, frame) {
            Ok(Some(state)) => self.finish(ctx, Ok(state)),
            Err(error) => self.finish(ctx, Err(error)),
            Ok(None) => {}
        }
        ctx.request_repaint_after(TICK);
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.atlas.on_exit(gl);
    }
}

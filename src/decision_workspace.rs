use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, Response};

use crate::{
    app::{Atlas, Command, Page},
    decision_diagram::{self as diagram, status, Diagram},
    decision_engine::{
        self as engine, CaseSummary, DecisionCase, DecisionSnapshot, FinalAction, Gate, GateIssue,
        GateState, PlannedAction, PolicyVersion, ReviewMode, ReviewStatus, SourceKind, SourceRef,
        Stage, StageStatus,
    },
    domain::Kind,
    library::view::job,
    page_kit,
    theme::{self, Palette},
};

const PAGE: Page = Page::Documents(Kind::Decision);
mod brief;
mod report_link;
pub(crate) use report_link::{
    button as report_link_button, show as show_report_link, start as start_report_link, Origin,
};

#[derive(Default)]
pub(crate) struct State {
    catalog: Option<Vec<CaseSummary>>,
    current: Option<DecisionCase>,
    history: Vec<DecisionSnapshot>,
    policy: Option<PolicyVersion>,
    live_issues: Vec<GateIssue>,
    shown_issues: Option<Vec<GateIssue>>,
    check_sources: bool,
    backup_requested: bool,
    scope: Scope,
    catalog_query: String,
    queue: Option<Request>,
    dirty: Option<Instant>,
    activity: Option<Activity>,
    save_error: bool,
    error: String,
    legacy: bool,
    catalog_open: bool,
    inspector_open: Option<bool>,
    list_mode: bool,
    diagram: Diagram,
    confirm: bool,
    source_return: bool,
    report_link: Option<report_link::Draft>,
    generation: u64,
    view: CaseView,
    compass_step: usize,
}

/// How an open review is shown: the guided compass or the full stage workbench.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CaseView {
    #[default]
    Compass,
    Detail,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    All,
    Ongoing,
    Active,
    Research,
    Scheduled,
    Final,
    Deferred,
    Reviewed,
    Closed,
}

impl Scope {
    const ALL: [Self; 9] = [
        Self::All,
        Self::Ongoing,
        Self::Active,
        Self::Research,
        Self::Scheduled,
        Self::Final,
        Self::Deferred,
        Self::Reviewed,
        Self::Closed,
    ];

    fn of(status: ReviewStatus) -> Self {
        match status {
            ReviewStatus::Draft | ReviewStatus::Review | ReviewStatus::Ready => Self::Active,
            ReviewStatus::Research | ReviewStatus::Blocked => Self::Research,
            ReviewStatus::Scheduled => Self::Scheduled,
            ReviewStatus::Decided => Self::Final,
            ReviewStatus::Deferred => Self::Deferred,
            ReviewStatus::Reviewed => Self::Reviewed,
            ReviewStatus::Closed => Self::Closed,
        }
    }

    fn includes(self, status: ReviewStatus) -> bool {
        match self {
            Self::All => true,
            Self::Ongoing => matches!(
                Self::of(status),
                Self::Active | Self::Research | Self::Scheduled
            ),
            _ => self == Self::of(status),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "모든 검토",
            Self::Ongoing => "진행·조사·재검토",
            Self::Active => "진행 중",
            Self::Research => "추가 조사 필요",
            Self::Scheduled => "검토 예정",
            Self::Final => "판단 완료",
            Self::Deferred => "보류",
            Self::Reviewed => "사후 검증 완료",
            Self::Closed => "종료",
        }
    }
}

enum Request {
    /// Open a review in the given view, optionally at one workbench stage.
    Load(String, Option<Stage>, CaseView),
    New(Option<String>),
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Catalog,
    Load,
    Save,
    Approval,
}

fn disabled_for_switch(state: &State) -> bool {
    matches!(state.activity, Some(Activity::Load | Activity::Approval))
}

fn busy_saving(state: &State) -> bool {
    state.dirty.is_some() || matches!(state.activity, Some(Activity::Save | Activity::Approval))
}

pub(crate) fn has_unsaved(a: &Atlas) -> bool {
    let state = &a.desk.decision;
    busy_saving(state)
        || state
            .report_link
            .as_ref()
            .is_some_and(|draft| draft.submitted)
}

pub(crate) fn failed(a: &Atlas) -> bool {
    a.desk.decision.save_error
}

pub(crate) fn report_link_open(a: &Atlas) -> bool {
    a.desk.decision.report_link.is_some()
}

pub(crate) fn dismiss_report_link(a: &mut Atlas) {
    let draft = &mut a.desk.decision.report_link;
    if draft.as_ref().is_some_and(|draft| !draft.submitted) {
        *draft = None;
    }
}

pub(crate) fn invalidate(a: &mut Atlas) {
    let generation = a.desk.decision.generation + 1;
    a.desk.decision = State {
        generation,
        ..Default::default()
    };
}

pub(crate) fn legacy(a: &Atlas) -> bool {
    a.desk.decision.legacy
}

pub(crate) fn legacy_toggle(a: &mut Atlas, ui: &mut egui::Ui) {
    if button(ui, "‹ 의사결정 워크스페이스").clicked() {
        a.desk.decision.legacy = false;
    }
}

pub(crate) fn start(a: &mut Atlas, stock_id: Option<String>) {
    a.navigate(PAGE);
    a.desk.decision.scope = Scope::Active;
    a.desk.decision.legacy = false;
    a.desk.decision.queue = Some(Request::New(stock_id));
}

/// Opens a review on its decision compass.
pub(crate) fn focus(a: &mut Atlas, id: String) {
    queue_load(a, Request::Load(id, None, CaseView::Compass));
}

/// Opens a review on the detailed workbench, at its saved stage.
pub(crate) fn focus_detail(a: &mut Atlas, id: String) {
    queue_load(a, Request::Load(id, None, CaseView::Detail));
}

/// Opens a review on the detailed workbench, at `stage` when one is given.
pub(crate) fn focus_at(a: &mut Atlas, id: String, stage: Option<Stage>) {
    queue_load(a, Request::Load(id, stage, CaseView::Detail));
}

fn queue_load(a: &mut Atlas, request: Request) {
    a.navigate(PAGE);
    a.desk.decision.legacy = false;
    a.desk.decision.scope = Scope::All;
    a.desk.decision.catalog_open = false;
    a.desk.decision.queue = Some(request);
}

#[cfg(feature = "ui-audit")]
pub(crate) fn filter(a: &mut Atlas, status: ReviewStatus) {
    open_catalog(a, Scope::of(status));
}

pub(crate) fn ongoing(a: &mut Atlas) {
    open_catalog(a, Scope::Ongoing);
}

pub(crate) fn is_ongoing(status: ReviewStatus) -> bool {
    Scope::Ongoing.includes(status)
}

fn open_catalog(a: &mut Atlas, scope: Scope) {
    a.navigate(PAGE);
    a.desk.decision.legacy = false;
    a.desk.decision.scope = scope;
    a.desk.decision.catalog_query.clear();
    a.desk.decision.catalog_open = true;
    a.desk.decision.queue = Some(Request::Clear);
}

#[cfg(feature = "ui-audit")]
pub(crate) fn audit_active(a: &Atlas) -> Option<(&str, Stage)> {
    let state = &a.desk.decision;
    state
        .current
        .as_ref()
        .filter(|_| focused(a) && state.queue.is_none())
        .map(|case| (case.id.as_str(), case.stage))
}

pub(crate) fn focused(a: &Atlas) -> bool {
    a.prefs.page == PAGE
        && a.editor.is_none()
        && !a.desk.decision.legacy
        && a.desk.decision.current.is_some()
        && !a.desk.decision.catalog_open
}

pub(crate) fn diagram_fullscreen(a: &Atlas) -> bool {
    a.prefs.page == PAGE && a.desk.decision.diagram.fullscreen.is_some()
}

pub(crate) fn hard_close_fullscreen(a: &mut Atlas, ctx: &egui::Context) {
    if let Some(prior) = a.desk.decision.diagram.fullscreen.take() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(prior));
    }
}

pub(crate) fn open_source(a: &mut Atlas, ctx: &egui::Context, source: &SourceRef) {
    if source.id.is_empty() {
        return;
    }
    use crate::knowledge_links::{queue_open, Target};
    if source.kind == SourceKind::Telegram {
        crate::telegram::open_report(a, source.id.clone());
    } else {
        let target = match source.kind {
            SourceKind::Research => Target::Report(source.id.clone()),
            SourceKind::Daily => Target::Intelligence(source.id.clone()),
            _ => Target::Document(source.id.clone()),
        };
        queue_open(ctx, target);
    }
    a.desk.decision.source_return = true;
}

pub(crate) fn return_available(a: &Atlas) -> bool {
    a.desk.decision.source_return
        && (a.prefs.page != PAGE || a.desk.reader.is_some() || a.editor.is_some())
}

pub(crate) fn return_button(a: &mut Atlas, ui: &mut egui::Ui) {
    if button(ui, "‹ 투자 검토로 돌아가기").clicked() {
        a.desk.decision.source_return = false;
        a.desk.decision.legacy = false;
        a.desk.decision.check_sources = true;
        a.navigate(PAGE);
    }
}

pub(super) fn button(ui: &mut egui::Ui, label: &str) -> Response {
    let response = ui.button(label);
    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
    response
}

fn input(ui: &mut egui::Ui, name: &str, field: &mut String, hint: &str, multiline: bool) {
    ui.label(name);
    let text = if multiline {
        crate::theme::area(field).desired_rows(3)
    } else {
        crate::theme::field(field)
    };
    let response = ui.add(
        text.hint_text(hint)
            .desired_width(ui.available_width().min(620.)),
    );
    crate::ui_audit::mark_scrolled(ui, &response, name, "textbox");
}

fn selector<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    name: &str,
    selected: &mut T,
    choices: &[T],
    title: impl Fn(T) -> &'static str,
) {
    // Fit every option when the window allows it, so the last choice is not
    // hidden behind a scroll in a 900×600 window.
    let spacing = ui.spacing();
    let wanted = choices.len() as f32 * (spacing.interact_size.y + spacing.item_spacing.y) + 16.;
    let limit = ui.ctx().screen_rect().height() * 0.6;
    let response = egui::ComboBox::from_id_salt(name)
        .selected_text(title(*selected))
        .height(wanted.min(limit).max(120.))
        .show_ui(ui, |ui| {
            for value in choices {
                let label = title(*value);
                let response = ui.selectable_value(selected, *value, label);
                crate::ui_audit::mark(ui, &response, label, "option");
            }
        });
    crate::ui_audit::mark_scrolled(ui, &response.response, name, "combobox");
}

fn choices<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    name: &str,
    selected: &mut T,
    values: &[T],
    label: impl Fn(T) -> &'static str,
) {
    ui.horizontal_wrapped(|ui| {
        for &value in values {
            let response = ui.radio_value(selected, value, label(value));
            crate::ui_audit::mark_scrolled(ui, &response, label(value), "radio");
        }
        crate::ui_audit::mark(ui, &ui.response(), name, "group");
    });
}

fn load_catalog(a: &Atlas, state: &mut State) {
    state.activity = Some(Activity::Catalog);
    let generation = state.generation;
    job(
        a,
        |db| Ok(engine::list(db, None)),
        move |a, result| {
            let state = &mut a.desk.decision;
            if state.generation != generation {
                return;
            }
            state.activity = None;
            match result {
                Ok(rows) => {
                    let keep = state.current.is_none()
                        && state.queue.is_none()
                        && !state.legacy
                        && state.scope == Scope::All;
                    if keep {
                        let view = if a.prefs.layout.decision_detail {
                            CaseView::Detail
                        } else {
                            CaseView::Compass
                        };
                        state.queue = a
                            .prefs
                            .layout
                            .decision_case
                            .as_ref()
                            .filter(|id| rows.iter().any(|case| &case.id == *id))
                            .map(|id| Request::Load(id.clone(), None, view));
                    }
                    state.catalog = Some(rows);
                }
                Err(error) => {
                    state.error = format!("검토 목록을 읽지 못했습니다. {error}");
                    state.catalog = Some(Vec::new());
                }
            }
        },
    );
}

fn select(a: &mut Atlas, requested: Request) {
    let state = &mut a.desk.decision;
    state.confirm = false;
    state.catalog_open = false;
    state.diagram = Diagram::default();
    state.error.clear();
    state.live_issues.clear();
    state.shown_issues = None;
    state.check_sources = false;
    match requested {
        Request::Clear => {
            state.current = None;
            state.history.clear();
            a.prefs.layout.decision_case = None;
            a.persist();
        }
        Request::New(stock) => {
            let matched = stock
                .as_ref()
                .and_then(|id| a.stocks.iter().find(|s| s.id == *id && !s.deleted));
            state.view = CaseView::Compass;
            state.compass_step = 0;
            state.current = Some(new_case(matched));
            state.history.clear();
            state.dirty = Some(Instant::now());
            read_policy(a);
        }
        Request::Load(id, stage, view) => {
            let reopened = state.view != view;
            state.view = view;
            if let Some(case) = state.current.as_mut().filter(|case| case.id == id) {
                if view == CaseView::Compass && (reopened || state.compass_step == 0) {
                    state.compass_step = compass_start(case.status);
                }
                if let Some(stage) = stage.filter(|&stage| stage != case.stage) {
                    case.stage = stage;
                    state.dirty = Some(Instant::now());
                }
                state.check_sources = true;
                return;
            }
            state.compass_step = 0;
            state.activity = Some(Activity::Load);
            let generation = state.generation;
            job(
                a,
                move |db| {
                    Ok((|| {
                        let case = engine::load(db, &id)?;
                        let history = engine::snapshots(db, &id)?;
                        let issues = case.reference_issues(db)?;
                        Ok::<_, anyhow::Error>((case, history, engine::policy(db)?, issues))
                    })())
                },
                move |a, result| {
                    let state = &mut a.desk.decision;
                    if state.generation != generation {
                        return;
                    }
                    state.activity = None;
                    match result {
                        Ok((mut case, history, policy, issues)) => {
                            a.prefs.layout.decision_case = Some(case.id.clone());
                            if let Some(stage) = stage.filter(|&stage| stage != case.stage) {
                                case.stage = stage;
                                state.dirty = Some(Instant::now());
                            }
                            state.compass_step = compass_start(case.status);
                            state.current = Some(case);
                            state.history = history;
                            state.policy = policy;
                            state.live_issues = issues;
                            a.persist();
                        }
                        Err(error) => state.error = format!("검토를 열지 못했습니다. {error}"),
                    }
                },
            );
        }
    }
}

/// A finished review opens on its verdict rather than the first question.
fn compass_start(status: ReviewStatus) -> usize {
    if brief::is_finalized(status) || status == ReviewStatus::Closed {
        crate::decision_compass_view::RESULT_STEP
    } else {
        0
    }
}

fn new_case(stock: Option<&crate::domain::Stock>) -> DecisionCase {
    let mut case = DecisionCase::new(stock.map_or_else(String::new, |stock| stock.id.clone()));
    if let Some(stock) = stock {
        case.title = format!("{} 투자 검토", stock.name);
        case.holding = Some(stock.holding);
    }
    case
}

pub(crate) fn source_changed(a: &mut Atlas, id: &str) {
    let state = &mut a.desk.decision;
    if state.current.as_ref().is_some_and(|case| {
        case.thesis.as_ref().is_some_and(|source| source.id == id)
            || case.evidence.iter().any(|link| link.reference.id == id)
    }) {
        state.check_sources = true;
    }
}

pub(crate) fn models_changed(a: &mut Atlas, stock_id: &str) {
    if a.desk
        .decision
        .current
        .as_ref()
        .is_some_and(|case| case.stock_id == stock_id)
    {
        a.desk.decision.check_sources = true;
    }
    crate::decision_routes::changed(a);
}

pub(crate) fn policy_changed(a: &Atlas) {
    read_policy(a);
}

fn read_policy(a: &Atlas) {
    let generation = a.desk.decision.generation;
    job(
        a,
        |db| Ok(engine::policy(db)),
        move |a, result| {
            let state = &mut a.desk.decision;
            if state.generation == generation {
                match result {
                    Ok(policy) => {
                        state.policy = policy;
                        state.shown_issues = None;
                    }
                    Err(error) => state.error = format!("투자 원칙을 읽지 못했습니다. {error}"),
                }
            }
        },
    );
}

fn save(a: &mut Atlas) {
    let state = &mut a.desk.decision;
    let Some(mut copy) = state.current.clone() else {
        return;
    };
    state.activity = Some(Activity::Save);
    state.dirty = None;
    state.save_error = false;
    let generation = state.generation;
    job(
        a,
        move |db| {
            let result = engine::save(db, &mut copy);
            Ok((copy, result))
        },
        move |a, (saved, result)| {
            let state = &mut a.desk.decision;
            if state.generation != generation {
                return;
            }
            state.activity = None;
            match result {
                Ok(()) => {
                    if let Some(current) = &mut state.current {
                        debug_assert_eq!(saved.id, current.id);
                        if state.dirty.is_some() {
                            current.revision = saved.revision;
                            current.updated = saved.updated.clone();
                        } else {
                            *current = saved.clone();
                        }
                    }
                    a.prefs.layout.decision_case = Some(saved.id);
                    state.catalog = None;
                    state.error.clear();
                    a.persist();
                    crate::decision_routes::changed(a);
                }
                Err(error) => {
                    state.save_error = true;
                    state.dirty = Some(Instant::now());
                    state.error = format!("검토를 저장하지 못했습니다. {error}");
                }
            }
        },
    );
}

pub(crate) fn backup(a: &mut Atlas) {
    crate::library::view::flush(a, "백업 전 저장");
    a.flush("백업 전 저장");
    if has_unsaved(a) || failed(a) {
        a.desk.decision.backup_requested = true;
        a.status = "열린 투자 검토가 저장되면 백업합니다.".into();
    } else {
        a.send(Command::Backup);
    }
}

pub(crate) fn tick(a: &mut Atlas, ctx: &egui::Context) {
    if a.prefs.page != PAGE || a.desk.decision.legacy {
        hard_close_fullscreen(a, ctx);
    }
    let current_workspace = a.prefs.page == PAGE && a.editor.is_none() && !a.desk.decision.legacy;
    let close = ctx.input(|input| input.viewport().close_requested()) || a.closing;
    let retry = current_workspace
        && ctx.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::S));
    let state = &mut a.desk.decision;
    if state.activity.is_some() {
        return;
    }
    let pending_link = state
        .report_link
        .as_ref()
        .is_some_and(|draft| draft.submitted);
    if state.dirty.is_some_and(|start| {
        start.elapsed() >= Duration::from_millis(400)
            || !current_workspace
            || close
            || retry
            || state.queue.is_some()
            || pending_link
            || state.backup_requested
    }) && (!state.save_error || retry)
        && !a.desk.ime_preedit
    {
        save(a);
        ctx.request_repaint();
        return;
    }
    if pending_link && !busy_saving(state) && !state.save_error {
        report_link::save(a);
        return;
    }
    if state.backup_requested && !busy_saving(state) && !state.save_error {
        state.backup_requested = false;
        a.send(Command::Backup);
        return;
    }
    if current_workspace && state.check_sources && !busy_saving(state) {
        state.check_sources = false;
        refresh_sources(a);
        return;
    }
    if current_workspace && !busy_saving(state) {
        if let Some(request) = state.queue.take() {
            select(a, request);
            ctx.request_repaint();
        }
    }
}

fn refresh_sources(a: &Atlas) {
    let state = &a.desk.decision;
    let Some(case) = state.current.clone() else {
        return;
    };
    let generation = state.generation;
    job(
        a,
        move |db| {
            Ok((
                case.id.clone(),
                case.reference_issues(db),
                engine::policy(db),
            ))
        },
        move |a, (id, result, policy)| {
            let state = &mut a.desk.decision;
            if state.generation != generation
                || !state.current.as_ref().is_some_and(|case| case.id == id)
            {
                return;
            }
            match result {
                Ok(issues) => {
                    state.live_issues = issues;
                    state.shown_issues = None;
                }
                Err(error) => {
                    state.error = format!("연결한 자료를 다시 확인할 수 없습니다. {error}")
                }
            }
            if let Ok(policy) = policy {
                state.policy = policy;
            }
        },
    );
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    theme::page(ui, theme::WORKSPACE_WIDTH, |ui| review_workspace(a, ui));
}

fn review_workspace(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut state = std::mem::take(&mut a.desk.decision);
    if state.catalog.is_none() && state.activity.is_none() {
        load_catalog(a, &mut state);
    }
    if state.catalog_open || state.current.is_none() {
        header(a, ui, &mut state);
        ui.add_space(14.);
        catalog(a, ui, &mut state);
    } else if let Some(mut case) = state.current.take() {
        let before = case.clone();
        let colors = theme::palette(a.prefs.layout.theme);
        let policy = state.policy.as_ref().map(|version| &version.policy);
        let issues = state
            .shown_issues
            .get_or_insert_with(|| {
                engine::unique_issues(
                    case.issues(policy)
                        .into_iter()
                        .chain(state.live_issues.iter().cloned()),
                )
            })
            .clone();
        if state.diagram.fullscreen.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::headline(&case.title, 24.));
                if button(ui, "전체 화면 종료 · Esc").clicked()
                    || ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    })
                {
                    if let Some(prior) = state.diagram.leave_fullscreen() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(prior));
                    }
                }
                if button(ui, "간결 보기").clicked() {
                    state.diagram.branches = false;
                    state.diagram.select_detail(false);
                }
                if button(ui, "상세 프로세스").clicked() {
                    state.diagram.branches = false;
                    state.diagram.select_detail(true);
                }
                if button(ui, "조건 분기 지도").clicked() {
                    state.diagram.branches = true;
                }
            });
            if state.diagram.branches {
                if let Some(target) = diagram::show_routes(ui, colors, &case, &issues) {
                    if target.advance {
                        case.move_next();
                    } else {
                        case.stage = target.stage;
                    }
                    if let Some(prior) = state.diagram.leave_fullscreen() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(prior));
                    }
                }
            } else if let Some(stage) =
                diagram::show(ui, colors, &case, &mut state.diagram, &issues)
            {
                case.stage = stage;
            }
        } else if state.view == CaseView::Compass {
            compass_content(a, ui, &mut state, &mut case);
        } else {
            content(a, ui, &mut state, &mut case, &issues);
        }
        if before.stage != case.stage {
            if case.stage == Stage::Decision {
                state.diagram.select_detail(false);
                state.list_mode = false;
            }
            if matches!(case.stage, Stage::Decision | Stage::Portfolio) {
                state.check_sources = true;
            }
        }
        if before != case {
            state.dirty = Some(Instant::now());
            state.shown_issues = None;
        }
        state.current = Some(case);
        // Restore whichever view was in use the next time the app starts.
        let detail = state.view == CaseView::Detail;
        if a.prefs.layout.decision_detail != detail {
            a.prefs.layout.decision_detail = detail;
            a.persist();
        }
    }
    let confirm = state.confirm;
    state.source_return |= a.desk.decision.source_return;
    a.desk.decision = state;
    if confirm {
        approve_dialog(a, ui.ctx());
    }
}

fn header(a: &Atlas, ui: &mut egui::Ui, state: &mut State) {
    let locked = disabled_for_switch(state);
    page_kit::header(
        ui,
        "의사결정",
        "투자 의사결정",
        "질문에 하나씩 답하며 감정이 아닌 근거로 매수·보유·매도를 정합니다.",
        |ui| {
            if ui
                .add_enabled_ui(!locked, |ui| theme::primary(ui, "새 투자 검토"))
                .inner
                .clicked()
            {
                state.scope = Scope::Active;
                state.catalog_query.clear();
                state.queue = Some(Request::New(a.active_stock.clone()));
            }
            if button(ui, "질문지 편집").clicked() {
                crate::questionnaire_editor::open(a, ui.ctx(), None);
            }
            if button(ui, "기존 판단 기록").clicked() {
                state.legacy = true;
            }
            if busy_saving(state) && !state.save_error {
                ui.small("초안 저장 중");
            } else if state.current.is_some() && !state.save_error {
                ui.small("저장됨");
            }
        },
    );
    ui.add_space(page_kit::GAP);
    process(ui, theme::palette(a.prefs.layout.theme));
    if !state.error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &state.error);
        if state.save_error && button(ui, "저장 다시 시도").clicked() {
            state.save_error = false;
            state.dirty = Some(Instant::now() - Duration::from_secs(1));
        }
    }
}

/// The four steps of a decision, shown above the review list.
fn process(ui: &mut egui::Ui, colors: Palette) {
    const STEPS: [(&str, &str); 4] = [
        (
            "종목과 보유 여부",
            "검토할 종목을 고르고 지금 보유 중인지 정합니다.",
        ),
        (
            "8가지 변수 질문",
            "감정·거시·유동성·정책·산업·기업·가격·위험을 5단계로 답합니다.",
        ),
        (
            "나침반 판정",
            "답을 모아 매도 ← 보유 → 매수 중 어디인지 바늘로 보여 줍니다.",
        ),
        (
            "최종 판단과 재검토",
            "판정과 근거를 최종 판단으로 옮기고 재검토일을 정합니다.",
        ),
    ];
    let accent = ui.visuals().hyperlink_color;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let per_row = if ui.available_width() >= 760. { 4 } else { 2 };
            for row in STEPS.chunks(per_row).enumerate() {
                let (row_index, steps) = row;
                ui.columns(per_row, |columns| {
                    for (offset, (title, body)) in steps.iter().enumerate() {
                        let ui = &mut columns[offset];
                        let number = row_index * per_row + offset + 1;
                        ui.horizontal_top(|ui| {
                            let (circle, _) =
                                ui.allocate_exact_size(egui::vec2(24., 24.), egui::Sense::hover());
                            ui.painter().circle_stroke(
                                circle.center(),
                                11.,
                                egui::Stroke::new(1.3_f32, accent),
                            );
                            ui.painter().text(
                                circle.center(),
                                egui::Align2::CENTER_CENTER,
                                number.to_string(),
                                theme::title_font(12.),
                                accent,
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.label(theme::headline(*title, 14.));
                                ui.label(egui::RichText::new(*body).small().color(colors.muted));
                            });
                        });
                    }
                });
                if row_index == 0 && per_row == 2 {
                    ui.add_space(6.);
                }
            }
        });
}

fn catalog(a: &Atlas, ui: &mut egui::Ui, state: &mut State) {
    let Some(rows) = &state.catalog else {
        ui.spinner();
        return;
    };
    let colors = theme::palette(a.prefs.layout.theme);
    let selected = state.current.as_ref().map(|case| case.id.as_str());
    let disabled = disabled_for_switch(state) || state.save_error;
    let query = state.catalog_query.trim().to_lowercase();
    let rows: Vec<_> = rows
        .iter()
        .filter(|case| state.scope.includes(case.status))
        .filter(|case| {
            if query.is_empty() {
                return true;
            }
            let stock = a.stocks.iter().find(|stock| stock.id == case.stock_id);
            let searchable = format!(
                "{} {} {}",
                case.title,
                stock.map_or("", |s| s.name.as_str()),
                stock.map_or("", |s| s.ticker.as_str())
            )
            .to_lowercase();
            query
                .split_whitespace()
                .all(|word| searchable.contains(word))
        })
        .collect();
    let count = page_kit::count(rows.len(), false, false);
    page_kit::list(
        ui,
        "투자 검토",
        Some(&count),
        |_| {},
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let search = page_kit::search(
                    ui,
                    &mut state.catalog_query,
                    "제목 · 종목명 · 종목코드 검색",
                    egui::Id::new("review-catalog-search"),
                    220.,
                );
                crate::ui_audit::mark(ui, &search, "검토 검색", "textbox");
                selector(
                    ui,
                    "검토 목록 필터",
                    &mut state.scope,
                    &Scope::ALL,
                    Scope::label,
                );
            });
            ui.add_space(6.);
            egui::ScrollArea::vertical()
                .id_salt("review-catalog")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for case in &rows {
                        let stock = a.stocks.iter().find(|stock| stock.id == case.stock_id);
                        let name = if case.title.trim().is_empty() {
                            "제목 없는 검토"
                        } else {
                            &case.title
                        };
                        let is_selected = selected == Some(&case.id);
                        let visuals = ui.visuals().clone();
                        // One card per review: title and status line share a single
                        // clickable surface instead of a button with loose text below.
                        let card = egui::Frame::new()
                            .fill(if is_selected {
                                visuals.selection.bg_fill
                            } else {
                                visuals.faint_bg_color
                            })
                            .corner_radius(8)
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(theme::headline(name, 15.)).truncate());
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.;
                                    let dot = |ui: &mut egui::Ui| {
                                        ui.weak("·");
                                    };
                                    ui.small(stock.map_or("종목 미선택", |s| s.name.as_str()));
                                    dot(ui);
                                    ui.small(case.status.label());
                                    dot(ui);
                                    ui.small(format!("예정 {}", case.planned.label()));
                                    if let Some(action) = case.final_action {
                                        dot(ui);
                                        ui.strong(format!("최종 {}", action.label()));
                                    }
                                    if case.important_issues > 0 {
                                        dot(ui);
                                        ui.colored_label(
                                            visuals.error_fg_color,
                                            format!("중요 위험 {}건", case.important_issues),
                                        );
                                    }
                                    if case.open_issues > 0 {
                                        dot(ui);
                                        ui.colored_label(
                                            visuals.warn_fg_color,
                                            format!("미해결 {}개 범주", case.open_issues),
                                        );
                                    }
                                    if !case.next_review.trim().is_empty() {
                                        dot(ui);
                                        ui.small(format!("다음 검토 {}", case.next_review));
                                    }
                                });
                                if let Some(badge) = case.compass {
                                    ui.horizontal(|ui| {
                                        crate::decision_compass_view::spectrum(
                                            ui,
                                            colors,
                                            Some(badge),
                                            120.,
                                            10.,
                                        );
                                        ui.label(egui::RichText::new(badge.text()).small().color(
                                            if badge.pending {
                                                colors.muted
                                            } else {
                                                visuals.text_color()
                                            },
                                        ));
                                    });
                                }
                                ui.weak(format!(
                                    "수정 {}",
                                    crate::domain::local_time(&case.updated)
                                ));
                            });
                        let sense = if disabled {
                            egui::Sense::hover()
                        } else {
                            egui::Sense::click()
                        };
                        let response = ui
                            .interact(
                                card.response.rect,
                                ui.id().with(("review-card", &case.id)),
                                sense,
                            )
                            .on_hover_text(name);
                        if response.hovered() && !disabled {
                            ui.painter().rect_stroke(
                                card.response.rect,
                                8.,
                                visuals.widgets.hovered.bg_stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                !disabled,
                                is_selected,
                                name,
                            )
                        });
                        crate::ui_audit::mark_scrolled(ui, &response, name, "button");
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.queue =
                                Some(Request::Load(case.id.clone(), None, CaseView::Compass));
                            state.catalog_open = false;
                        }
                        ui.add_space(5.);
                    }
                    if rows.is_empty() {
                        if query.is_empty() {
                            page_kit::list_empty(
                                ui,
                                "이 상태에 해당하는 검토가 없습니다.",
                                "오른쪽 위 새 투자 검토로 시작하거나 상태 필터를 바꿔 보세요.",
                            );
                        } else {
                            page_kit::list_empty(
                                ui,
                                "검색 조건에 맞는 검토가 없습니다.",
                                "검색어나 상태 필터를 바꿔 보세요.",
                            );
                        }
                    }
                });
        },
    );
}

fn content(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    state: &mut State,
    case: &mut DecisionCase,
    issues: &[GateIssue],
) {
    let colors = theme::palette(a.prefs.layout.theme);
    let width = ui.available_width();
    let dock_available = width >= 1100.;
    let title = if case.title.trim().is_empty() {
        "제목 없는 검토"
    } else {
        &case.title
    };
    ui.horizontal_wrapped(|ui| {
        back_to_catalog(ui, state, case.status);
        view_tabs(ui, state);
        let inspector = ui.add(
            egui::Button::new("검토 자료")
                .selected(state.inspector_open.unwrap_or(dock_available))
                .corner_radius(crate::theme::RADIUS_CONTROL),
        );
        crate::ui_audit::mark(ui, &inspector, "검토 자료", "button");
        if inspector.clicked() {
            state.inspector_open = Some(!state.inspector_open.unwrap_or(dock_available));
        }
        save_status(ui, state);
        if case.stage == Stage::Retrospective
            && !state.history.is_empty()
            && button(ui, "후속 검토 시작").clicked()
        {
            state.queue = Some(Request::New(Some(case.stock_id.clone())));
        }
        let has_history = !state.history.is_empty();
        if brief::is_finalized(case.status) && button(ui, "다시 검토").clicked() {
            case.status = ReviewStatus::Review;
        }
        ui.menu_button("⋯", |ui| {
            if ui.button("질문지 편집").clicked() {
                crate::questionnaire_editor::open(a, ui.ctx(), None);
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    case.status != ReviewStatus::Closed,
                    egui::Button::new("검토 종료"),
                )
                .clicked()
            {
                case.status = ReviewStatus::Closed;
                ui.close_menu();
            }
            if has_history && ui.button("저장된 판단 열기").clicked() {
                case.stage = Stage::Decision;
                ui.close_menu();
            }
        })
        .response
        .on_hover_text("투자 검토 더보기");
    });
    ui.label(theme::headline(title, 26.));
    ui.horizontal_wrapped(|ui| {
        if let Some(stock) = a
            .stocks
            .iter()
            .find(|s| s.id == case.stock_id && !s.deleted)
        {
            ui.strong(&stock.name);
        }
        ui.weak(case.planned.label());
        ui.weak(case.status.label());
    });
    if !state.error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &state.error);
    }
    brief::show(ui, case, issues, state.history.first(), colors);
    ui.horizontal_wrapped(|ui| {
        if button(ui, "간결 보기").clicked() {
            state.list_mode = false;
            state.diagram.select_detail(false);
        }
        if button(ui, "상세 프로세스").clicked() {
            state.list_mode = false;
            state.diagram.select_detail(true);
        }
        if button(ui, "단계 목록").clicked() {
            state.list_mode = true;
        }
        if button(ui, "전체 다이어그램").clicked() {
            open_map(ui, &mut state.diagram, false);
        }
        if button(ui, "조건 분기 지도").clicked() {
            open_map(ui, &mut state.diagram, true);
        }
        if case.stage != Stage::Decision
            && matches!(
                case.status,
                ReviewStatus::Draft
                    | ReviewStatus::Review
                    | ReviewStatus::Research
                    | ReviewStatus::Blocked
                    | ReviewStatus::Ready
            )
            && button(ui, "보류·투자하지 않음").clicked()
        {
            case.approval_draft.action = FinalAction::Defer;
            case.stage = Stage::Decision;
        }
    });
    ui.add_space(5.);
    if state.list_mode {
        egui::CollapsingHeader::new("전체 검토 단계")
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("stage-list")
                    .max_height(150.)
                    .show(ui, |ui| {
                        for stage in case.ordered_stages() {
                            let (icon, color) =
                                appearance(colors, status(case, stage), ui.visuals().dark_mode);
                            let label = format!(
                                "{icon}  {} · {}",
                                stage.label(),
                                status(case, stage).label()
                            );
                            let response = ui.selectable_label(
                                case.stage == stage,
                                egui::RichText::new(label).color(color),
                            );
                            crate::ui_audit::mark_scrolled(
                                ui,
                                &response,
                                &format!("단계: {}", stage.label()),
                                "button",
                            );
                            if response.clicked() {
                                case.stage = stage;
                            }
                        }
                    });
            });
    } else if let Some(stage) = diagram::show(ui, colors, case, &mut state.diagram, issues) {
        case.stage = stage;
    }
    ui.separator();
    let inspector_open = state.inspector_open.unwrap_or(dock_available);
    let wide_inspector = dock_available && inspector_open;
    if !dock_available && inspector_open {
        egui::CollapsingHeader::new("중요 위험과 연결 자료")
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("inline-review-inspector")
                    .max_height(132.)
                    .show(ui, |ui| {
                        review_inspector(a, ui, state, case, issues, colors)
                    });
            });
    }
    if width < 750. {
        phase_stages(ui, case, false);
        stage_form(a, ui, state, case);
        return;
    }
    let stage_width = if width >= 1000. { 204. } else { 165. };
    let inspector_width = if wide_inspector { 286. } else { 0. };
    let gap = ui.spacing().item_spacing.x;
    let form_width = width
        - stage_width
        - gap
        - if wide_inspector {
            inspector_width + gap
        } else {
            0.
        };
    let height = ui.available_height().max(40.);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(stage_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(stage_width);
                phase_stages(ui, case, true);
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(form_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(form_width);
                stage_form(a, ui, state, case);
            },
        );
        if wide_inspector {
            ui.allocate_ui_with_layout(
                egui::vec2(inspector_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(inspector_width);
                    egui::ScrollArea::vertical()
                        .id_salt("docked-review-inspector")
                        .max_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            review_inspector(a, ui, state, case, issues, colors)
                        });
                },
            );
        }
    });
}

fn back_to_catalog(ui: &mut egui::Ui, state: &mut State, status: ReviewStatus) {
    if button(ui, "‹ 검토 목록").clicked() {
        if !state.scope.includes(status) {
            state.scope = Scope::All;
        }
        state.catalog_open = true;
    }
}

fn view_tabs(ui: &mut egui::Ui, state: &mut State) {
    ui.add_space(4.);
    for (view, label) in [
        (CaseView::Compass, "판단 나침반"),
        (CaseView::Detail, "상세 검토"),
    ] {
        let response = theme::tab(ui, label, state.view == view);
        crate::ui_audit::mark(ui, &response, label, "tab");
        if response.clicked() {
            state.view = view;
        }
    }
    ui.add_space(4.);
}

fn save_status(ui: &mut egui::Ui, state: &mut State) {
    if !updates_allowed(state) || busy_saving(state) {
        ui.weak(if state.save_error {
            "저장 실패"
        } else if state.activity.is_some() {
            "저장 중"
        } else {
            "수정 중"
        });
    } else {
        ui.weak("저장됨");
    }
    if state.save_error && button(ui, "저장 다시 시도").clicked() {
        state.save_error = false;
        state.dirty = Some(Instant::now() - Duration::from_secs(1));
    }
}

/// The guided view: company and holding, then one variable at a time with a live verdict.
fn compass_content(a: &mut Atlas, ui: &mut egui::Ui, state: &mut State, case: &mut DecisionCase) {
    let colors = theme::palette(a.prefs.layout.theme);
    ui.horizontal_wrapped(|ui| {
        back_to_catalog(ui, state, case.status);
        view_tabs(ui, state);
        save_status(ui, state);
        if brief::is_finalized(case.status) && button(ui, "다시 검토").clicked() {
            case.status = ReviewStatus::Review;
        }
    });
    let editable = state.activity != Some(Activity::Approval)
        && case.status != ReviewStatus::Closed
        && !brief::is_finalized(case.status);
    let title = if case.title.trim().is_empty() {
        "제목 없는 검토"
    } else {
        &case.title
    };
    ui.label(theme::headline(title, 26.));
    ui.add_enabled_ui(editable, |ui| {
        ui.horizontal_wrapped(|ui| {
            stock_picker(a, ui, case);
            ui.add_space(6.);
            for (value, label) in [(true, "보유 중"), (false, "미보유")] {
                let response = ui.add(
                    egui::Button::new(label)
                        .selected(case.holding == Some(value))
                        .corner_radius(crate::theme::RADIUS_CONTROL)
                        .min_size(egui::vec2(0., 30.)),
                );
                crate::ui_audit::mark(ui, &response, label, "radio");
                if response.clicked() {
                    case.holding = Some(value);
                }
            }
            if case.holding.is_none() {
                ui.label(
                    egui::RichText::new("보유 여부를 고르면 판정이 보유·미보유에 맞춰집니다.")
                        .small()
                        .color(colors.muted),
                );
            }
        });
    });
    if !editable {
        ui.weak("판단을 마친 검토입니다. 답을 바꾸려면 상단의 다시 검토를 선택하세요.");
    }
    if !state.error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &state.error);
    }
    ui.add_space(8.);
    let request = crate::decision_compass_view::show(
        ui,
        colors,
        case,
        &mut state.compass_step,
        editable,
        state.history.first(),
    );
    match request {
        Some(crate::decision_compass_view::Request::Apply(action, reason)) => {
            case.approval_draft.action = action;
            if case.approval_draft.reason.trim().is_empty() {
                case.approval_draft.reason = reason;
            }
            case.stage = Stage::Decision;
            state.view = CaseView::Detail;
        }
        Some(crate::decision_compass_view::Request::OpenDetail) => {
            state.view = CaseView::Detail;
        }
        None => {}
    }
}

fn open_map(ui: &egui::Ui, map: &mut Diagram, branches: bool) {
    map.enter_fullscreen(
        ui.input(|i| i.viewport().fullscreen.unwrap_or(false)),
        branches,
    );
    ui.ctx()
        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
}

fn phase_stages(ui: &mut egui::Ui, case: &mut DecisionCase, vertical: bool) {
    let selected = diagram::phase(case.stage);
    let mut stages = |ui: &mut egui::Ui| {
        for &stage in selected.stages {
            if stage_button(ui, case, stage, vertical).clicked() {
                case.stage = stage;
            }
        }
    };
    if vertical {
        theme::panel(ui).show(ui, |ui| {
            ui.label(theme::headline(selected.title, 16.));
            ui.add_space(4.);
            stages(ui);
        });
    } else {
        ui.horizontal_wrapped(stages);
    }
}

fn review_inspector(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    state: &State,
    case: &mut DecisionCase,
    issues: &[GateIssue],
    colors: Palette,
) {
    ui.label(theme::headline("중요 위험", 16.));
    if let Some(issue) = issues.iter().find(|issue| issue.state == GateState::Unmet) {
        if ui
            .link(egui::RichText::new(&issue.reason).color(colors.negative))
            .on_hover_text(issue.target().label())
            .clicked()
        {
            case.stage = issue.target();
        }
    } else {
        ui.weak("확인된 중요 위험 없음");
    }
    if let Some(stage) = risk_summary(ui, issues, colors) {
        case.stage = stage;
    }
    ui.add_space(8.);
    inspector(a, ui, case, &state.history);
}

fn stage_form(a: &mut Atlas, ui: &mut egui::Ui, state: &mut State, case: &mut DecisionCase) {
    let stage = case.stage;
    let editable = state.activity != Some(Activity::Approval)
        && case.status != ReviewStatus::Closed
        && (!brief::is_finalized(case.status)
            || matches!(stage, Stage::Execution | Stage::Retrospective));
    flow(ui, case, editable);
    let stage = case.stage;
    let remaining = ui.available_height().max(30.);
    egui::ScrollArea::vertical()
        .id_salt(("review-stage-body", &case.id, stage))
        .max_height(remaining)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.label(theme::headline(stage.label(), 20.));
            if !editable {
                ui.weak("이 검토를 수정하려면 상단의 다시 검토를 선택하세요.");
            }
            if stage == Stage::Decision && brief::is_finalized(case.status) {
                if state.history.is_empty() {
                    ui.weak("저장된 최종 판단이 없습니다.");
                }
                history(ui, &state.history);
                return;
            }
            ui.add_enabled_ui(editable, |ui| match stage {
                Stage::Start => start_details(a, ui, case),
                Stage::Decision => decision_details(a, ui, state, case),
                _ => crate::decision_stages::stage_body(
                    a,
                    ui,
                    case,
                    stage,
                    &state.history,
                    state.policy.as_ref().map(|version| &version.policy),
                ),
            });
            if stage == Stage::Decision {
                history(ui, &state.history);
            }
            ui.add_space(9.);
            if editable
                && matches!(
                    status(case, stage),
                    StageStatus::Research | StageStatus::Blocked | StageStatus::NotApplicable
                )
            {
                input(
                    ui,
                    "단계 상태 사유",
                    &mut case.stage_mut(stage).reason,
                    "다시 확인할 자료 또는 해당 없는 이유",
                    true,
                );
            }
            ui.add_space(15.);
        });
}

fn stage_button(ui: &mut egui::Ui, case: &DecisionCase, stage: Stage, vertical: bool) -> Response {
    let label = format!("{} · {}", stage.label(), diagram::state_label(case, stage));
    let mut button = egui::Button::new(&label)
        .selected(case.stage == stage)
        .corner_radius(crate::theme::RADIUS_CONTROL);
    if vertical {
        button = button
            .min_size(egui::vec2(ui.available_width(), 32.))
            .wrap();
    }
    let response = ui.add(button);
    crate::ui_audit::mark_scrolled(ui, &response, &format!("단계: {}", stage.label()), "button");
    response
}

fn risk_summary(ui: &mut egui::Ui, issues: &[GateIssue], colors: Palette) -> Option<Stage> {
    if issues.is_empty() {
        return None;
    }
    let mut target = None;
    let groups = Gate::ALL
        .iter()
        .filter(|&&gate| issues.iter().any(|issue| issue.gate == gate))
        .count();
    ui.collapsing(
        format!("미해결 위험 · {groups}개 범주 · {}건", issues.len()),
        |ui| {
            for &gate in Gate::ALL {
                let entries = issues
                    .iter()
                    .filter(|issue| issue.gate == gate)
                    .collect::<Vec<_>>();
                if entries.is_empty() {
                    continue;
                }
                ui.strong(gate.label());
                for issue in entries {
                    if ui
                        .link(
                            egui::RichText::new(format!(
                                "{} · {}",
                                issue.state.label(),
                                issue.reason
                            ))
                            .color(diagram::issue_color(
                                ui,
                                colors,
                                issue.state,
                            )),
                        )
                        .clicked()
                    {
                        target = Some(issue.target());
                    }
                }
            }
        },
    );
    target
}

fn appearance(colors: Palette, status: StageStatus, dark: bool) -> (&'static str, Color32) {
    match status {
        StageStatus::Unreviewed => ("○", colors.muted),
        StageStatus::Active => ("◑", colors.accent),
        StageStatus::Done => ("✓", colors.positive),
        StageStatus::Research => (
            "?",
            if dark {
                Color32::from_rgb(214, 175, 108)
            } else {
                Color32::from_rgb(121, 77, 16)
            },
        ),
        StageStatus::Blocked => ("!", colors.negative),
        StageStatus::NotApplicable => ("–", colors.muted),
    }
}

fn flow(ui: &mut egui::Ui, case: &mut DecisionCase, editable: bool) {
    let stage = case.stage;
    let mut selected = status(case, stage);
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(editable, |ui| {
            ui.label("이 단계 상태");
            selector(
                ui,
                "이 단계 상태",
                &mut selected,
                StageStatus::ALL,
                StageStatus::label,
            );
        });
        if selected != status(case, stage) {
            case.stage_mut(stage).status = selected;
            if matches!(
                case.status,
                ReviewStatus::Draft
                    | ReviewStatus::Review
                    | ReviewStatus::Ready
                    | ReviewStatus::Research
                    | ReviewStatus::Blocked
            ) {
                case.status = match selected {
                    StageStatus::Research => ReviewStatus::Research,
                    StageStatus::Blocked => ReviewStatus::Blocked,
                    _ if case
                        .stages
                        .values()
                        .any(|row| row.status == StageStatus::Blocked) =>
                    {
                        ReviewStatus::Blocked
                    }
                    _ if case
                        .stages
                        .values()
                        .any(|row| row.status == StageStatus::Research) =>
                    {
                        ReviewStatus::Research
                    }
                    _ => ReviewStatus::Review,
                };
            }
        }
        let route = case.transition();
        if let Some(previous) = case.adjacent(stage, -1) {
            if button(ui, "이전 단계").clicked() {
                case.stage = previous;
            }
        }
        let caption = match (selected, route.target) {
            (StageStatus::Research, _) => "추가 조사로 이동",
            (StageStatus::Blocked, Stage::Thesis) => "가설로 돌아가기",
            _ => "다음 검토 단계",
        };
        let next = ui.add_enabled(
            editable && route.target != stage,
            theme::primary_button(ui, caption),
        );
        crate::ui_audit::mark(ui, &next, caption, "button");
        if next.on_hover_text(route.reason).clicked() {
            case.move_next();
        }
        if route.target != stage {
            ui.small(route.target.label());
        }
    });
}

fn start_details(a: &Atlas, ui: &mut egui::Ui, case: &mut DecisionCase) {
    input(
        ui,
        "검토 제목",
        &mut case.title,
        "회사와 핵심 질문이 드러나는 제목",
        false,
    );
    if !case.evidence.is_empty() {
        let label = format!("연결된 근거 {}건", case.evidence.len());
        let response = ui.link(&label);
        crate::ui_audit::mark_scrolled(ui, &response, &label, "link");
        if response.clicked() {
            case.stage = Stage::Evidence;
        }
    }
    stock_picker(a, ui, case);
    ui.horizontal_wrapped(|ui| {
        ui.label("예정 행동");
        choices(
            ui,
            "예정 행동",
            &mut case.planned,
            PlannedAction::ALL,
            PlannedAction::label,
        );
        ui.separator();
        selector(
            ui,
            "검토 깊이",
            &mut case.mode,
            ReviewMode::ALL,
            ReviewMode::label,
        );
    });
    start_rest(ui, case);
    egui::CollapsingHeader::new("기존 매수·매도·보유 질문지").show(ui, |ui| {
        crate::decision_stages::answer_template(a, ui, case)
    });
}

/// Company selector shared by the start stage and the compass.
fn stock_picker(a: &Atlas, ui: &mut egui::Ui, case: &mut DecisionCase) {
    let stock_id = case.stock_id.clone();
    let shown = a
        .stocks
        .iter()
        .find(|s| s.id == case.stock_id)
        .map(|s| s.name.as_str())
        .unwrap_or("종목 선택");
    let search_id = ui.make_persistent_id("review-stock-query");
    let mut search = ui
        .data(|data| data.get_temp::<String>(search_id))
        .unwrap_or_default();
    let selection = egui::ComboBox::from_id_salt("review-stock")
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.label("종목명 또는 종목코드");
            let field = ui.add(crate::theme::field(&mut search));
            crate::ui_audit::mark(ui, &field, "종목 찾기", "textbox");
            let query = search.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(218.)
                .show(ui, |ui| {
                    for stock in a
                        .stocks
                        .iter()
                        .filter(|s| {
                            !s.deleted
                                && (s.name.to_lowercase().contains(&query)
                                    || s.ticker.to_lowercase().contains(&query))
                        })
                        .take(80)
                    {
                        let label = format!("{} · {}", stock.name, stock.ticker);
                        let row = ui.selectable_value(&mut case.stock_id, stock.id.clone(), &label);
                        crate::ui_audit::mark_scrolled(ui, &row, &label, "option");
                        if row.clicked() {
                            case.holding = Some(stock.holding);
                            if case.title.trim().is_empty() {
                                case.title = format!("{} 투자 검토", stock.name);
                            }
                            search.clear();
                            ui.close_menu();
                        }
                    }
                });
        });
    crate::ui_audit::mark_scrolled(ui, &selection.response, "관련 종목", "combobox");
    ui.data_mut(|data| data.insert_temp(search_id, search));
    if stock_id != case.stock_id {
        case.finance = Default::default();
        case.quote = None;
    }
}

fn start_rest(ui: &mut egui::Ui, case: &mut DecisionCase) {
    if case.mode == ReviewMode::Quick {
        ui.weak("핵심 질문을 먼저 봅니다. 최종 판단에는 같은 위험 검증 조건을 적용합니다.");
    }
    input(
        ui,
        "검토 계기",
        &mut case.trigger,
        "새 정보, 가격 변화 또는 정기 검토",
        true,
    );
    input(ui, "작성일", &mut case.date, "YYYY-MM-DD", false);
    input(
        ui,
        "예상 투자 기간",
        &mut case.horizon,
        "예상 기간과 조건",
        false,
    );
    input(
        ui,
        "투자 전략",
        &mut case.strategy,
        "예: 산업 사이클, 장기 성장, 배당",
        false,
    );
    ui.collapsing("연구 단계 순서 조정", |ui| {
        let stages = case.ordered_stages();
        let custom = &stages[1..11];
        let mut swap = None;
        for (index, &stage) in custom.iter().enumerate() {
            ui.push_id(stage, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(index > 0, egui::Button::new("↑"))
                        .on_hover_text("한 단계 위로")
                        .clicked()
                    {
                        swap = Some((index, index - 1));
                    }
                    if ui
                        .add_enabled(index + 1 < custom.len(), egui::Button::new("↓"))
                        .on_hover_text("한 단계 아래로")
                        .clicked()
                    {
                        swap = Some((index, index + 1));
                    }
                    ui.label(stage.label());
                });
            });
        }
        if let Some((left, right)) = swap {
            case.research_order = custom.to_vec();
            case.research_order.swap(left, right);
        }
        if ui.button("기본 순서 복원").clicked() {
            case.research_order.clear();
        }
    });
}

fn updates_allowed(state: &State) -> bool {
    !state.save_error && !matches!(state.activity, Some(Activity::Load | Activity::Approval))
}

fn decision_details(a: &mut Atlas, ui: &mut egui::Ui, state: &mut State, case: &mut DecisionCase) {
    ui.horizontal_wrapped(|ui| {
        ui.label("예정 행동");
        ui.strong(case.planned.label());
        ui.separator();
        ui.label("최종 행동");
    });
    choices(
        ui,
        "최종 행동",
        &mut case.approval_draft.action,
        FinalAction::ALL,
        FinalAction::label,
    );
    input(
        ui,
        "판단 이유",
        &mut case.approval_draft.reason,
        "확인한 근거와 최종 행동을 선택한 이유",
        true,
    );
    input(
        ui,
        "다음 검토일",
        &mut case.approval_draft.next_review,
        "YYYY-MM-DD",
        false,
    );
    egui::CollapsingHeader::new("판단에 사용한 근거와 수치").show(ui, |ui| case_summary(ui, case));
    egui::CollapsingHeader::new("투자 평가 점수")
        .show(ui, |ui| crate::decision_stages::evaluation(a, ui, case));
    let policy = state.policy.as_ref().map(|version| &version.policy);
    if button(ui, "연결 자료 상태 새로 확인").clicked() {
        state.check_sources = true;
    }
    let open_gates = show_gates(
        ui,
        case,
        policy,
        &state.live_issues,
        theme::palette(a.prefs.layout.theme),
    );
    let applicable = open_gates
        .into_iter()
        .filter(|(gate, _, _)| case.requires_exception(*gate, case.approval_draft.action))
        .collect::<Vec<_>>();
    if !applicable.is_empty() {
        ui.weak("남아 있는 조건을 점검하거나 각 조건의 예외 승인 사유를 기록하세요.");
        egui::CollapsingHeader::new("예외 승인 사유").show(ui, |ui| {
            for (gate, _, _) in &applicable {
                input(
                    ui,
                    gate.label(),
                    case.approval_draft.exceptions.entry(*gate).or_default(),
                    "이 위험을 인지하고 판단을 계속하는 이유",
                    true,
                );
            }
        });
    }
    let ready = updates_allowed(state)
        && !case.stock_id.trim().is_empty()
        && !case.title.trim().is_empty()
        && !case.approval_draft.reason.trim().is_empty()
        && applicable.iter().all(|(gate, _, _)| {
            case.approval_draft
                .exceptions
                .get(gate)
                .is_some_and(|reason| !reason.trim().is_empty())
        });
    if case.stock_id.trim().is_empty()
        || case.title.trim().is_empty()
        || case.approval_draft.reason.trim().is_empty()
    {
        ui.weak("검토 제목과 종목, 판단 이유를 기록하세요.");
    }
    let response = ui.add_enabled(ready, theme::primary_button(ui, "최종 판단 검토"));
    crate::ui_audit::mark_scrolled(ui, &response, "최종 판단 검토", "button");
    if response.clicked() {
        state.confirm = true;
    }
}

fn case_summary(ui: &mut egui::Ui, case: &DecisionCase) {
    if let Some(thesis) = &case.thesis {
        ui.label(format!("투자 가설  {}", thesis.title));
    } else {
        ui.weak("연결한 투자 가설 없음");
    }
    if let Some(conditions) = brief::invalidation(case) {
        ui.label(format!("무효화 조건  {conditions}"));
    }
    let buys = case
        .evidence
        .iter()
        .filter(|e| e.direction == engine::Direction::Supporting)
        .count();
    let counter = case.evidence.len() - buys;
    let unknown = case.evidence.iter().filter(|e| !e.confirmed).count();
    ui.small(format!(
        "찬성 근거 {buys} · 반대 근거 {counter} · 확인 대기 {unknown}"
    ));
    if !case.evidence.is_empty() {
        ui.collapsing("근거와 미확인 사항", |ui| {
            for entry in &case.evidence {
                let title = if entry.reference.title.trim().is_empty() {
                    "제목 미기록"
                } else {
                    &entry.reference.title
                };
                ui.label(format!(
                    "{} · {title} · {}",
                    entry.direction.label(),
                    if entry.confirmed {
                        "확인됨"
                    } else {
                        "미확인"
                    }
                ));
                if !entry.reference.source.is_empty() {
                    ui.small(&entry.reference.source);
                }
            }
            for (&stage, review) in &case.stages {
                if !review.unresolved.trim().is_empty() {
                    ui.weak(format!("{} · {}", stage.label(), review.unresolved));
                }
            }
        });
    }
    let finance = &case.finance;
    if let Some(value) = finance
        .valuation
        .as_ref()
        .and_then(|view| view.result.as_ref())
    {
        ui.label(format!(
            "PER 목표 가격 {:.2} · 총 기대수익률 {:+.1}%",
            value.target_price,
            value.upside * 100.
        ));
    }
    if let Some(scenario) = finance
        .scenario
        .as_ref()
        .and_then(|view| view.result.as_ref())
    {
        ui.label(format!(
            "시나리오 기대수익률 {:+.1}% · 가정상 손실 확률 {:.1}% · 최저 {:+.1}%",
            scenario.expected_pct, scenario.loss_probability_pct, scenario.worst_pct
        ));
    }
    let calculated;
    let risk = if let Some(result) = &finance.risk.result {
        result
    } else {
        calculated = finance.risk.calculate();
        &calculated
    };
    if risk.current.is_some() || finance.risk.proposed.is_some() {
        ui.label(format!(
            "종목 비중  {} → {}",
            percent(risk.current),
            percent(finance.risk.proposed)
        ));
    }
}

fn percent(value: Option<f64>) -> String {
    value.map_or_else(|| "미확인".into(), |value| format!("{value:.1}%"))
}

const MANUAL_STATES: [GateState; 4] = [
    GateState::Unknown,
    GateState::Met,
    GateState::Unmet,
    GateState::NotApplicable,
];

fn gate_check(ui: &mut egui::Ui, name: &str, check: &mut engine::GateCheck) {
    ui.push_id(name, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(name);
            selector(ui, name, &mut check.state, &MANUAL_STATES, GateState::label);
        });
        if matches!(check.state, GateState::NotApplicable | GateState::Unmet)
            || !check.reason.is_empty()
        {
            input(
                ui,
                "검증 사유",
                &mut check.reason,
                "확인한 자료 또는 판단 근거",
                false,
            );
        }
        ui.add_space(5.);
    });
}

type OpenGates = Vec<(Gate, GateState, String)>;

fn show_gates(
    ui: &mut egui::Ui,
    case: &mut DecisionCase,
    policy: Option<&engine::Policy>,
    live: &[GateIssue],
    colors: Palette,
) -> OpenGates {
    egui::CollapsingHeader::new("필수 위험 검증")
        .default_open(false)
        .show(ui, |ui| {
            for &gate in Gate::ALL {
                let empty = engine::GateCheck::default();
                let mut check = case.gates.get(&gate).cloned().unwrap_or_default();
                gate_check(ui, gate.label(), &mut check);
                if check != empty || case.gates.contains_key(&gate) {
                    case.gates.insert(gate, check);
                }
            }
            if let Some(policy) = policy {
                for text in &policy.required {
                    let mut check = case.policy_checks.get(text).cloned().unwrap_or_default();
                    gate_check(ui, text, &mut check);
                    if check != engine::GateCheck::default()
                        || case.policy_checks.contains_key(text)
                    {
                        case.policy_checks.insert(text.clone(), check);
                    }
                }
            }
        });
    let mut open = BTreeMap::new();
    let all_issues =
        engine::unique_issues(case.issues(policy).into_iter().chain(live.iter().cloned()));
    if let Some(stage) = risk_summary(ui, &all_issues, colors) {
        case.stage = stage;
    }
    for issue in all_issues {
        open.entry(issue.gate)
            .or_insert((issue.state, issue.reason));
    }
    open.into_iter()
        .map(|(gate, (state, reason))| (gate, state, reason))
        .collect()
}

fn issue_label(ui: &mut egui::Ui, issue: &GateIssue) {
    let text = format!(
        "{} · {} · {}",
        issue.gate.label(),
        issue.state.label(),
        issue.reason
    );
    let color = if issue.state == GateState::Unmet {
        ui.visuals().error_fg_color
    } else {
        ui.visuals().warn_fg_color
    };
    ui.colored_label(color, text);
}

fn inspector(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    case: &DecisionCase,
    snapshots: &[DecisionSnapshot],
) {
    theme::panel(ui).show(ui, |ui| {
        ui.set_max_width(ui.available_width());
        ui.label(theme::headline("검토 자료", 17.));
        egui::ScrollArea::vertical()
            .id_salt("review-inspector-data")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if let Some(thesis) = &case.thesis {
                    ui.label(theme::headline("투자 가설", 14.));
                    source_record(a, ui, thesis);
                    ui.separator();
                }
                if !case.evidence.is_empty() {
                    for direction in [engine::Direction::Opposing, engine::Direction::Supporting] {
                        ui.label(theme::headline(format!("{} 근거", direction.label()), 14.));
                        for evidence in case.evidence.iter().filter(|e| e.direction == direction) {
                            source_record(a, ui, &evidence.reference);
                            ui.small(if evidence.confirmed {
                                "확인 완료"
                            } else {
                                "확인 대기"
                            });
                        }
                    }
                    ui.separator();
                }
                let unresolved = case
                    .stages
                    .iter()
                    .filter(|(_, row)| !row.unresolved.trim().is_empty())
                    .collect::<Vec<_>>();
                if !unresolved.is_empty() {
                    ui.label(theme::headline("미확인 사항", 14.));
                    for (stage, row) in unresolved {
                        ui.strong(stage.label());
                        ui.label(&row.unresolved);
                    }
                }
                if let Some(snapshot) = snapshots.first() {
                    ui.label(theme::headline("저장된 판단", 14.));
                    ui.strong(snapshot.approval.action.label());
                    ui.small(crate::domain::local_time(&snapshot.approved_at));
                }
                if case.thesis.is_none() && case.evidence.is_empty() && snapshots.is_empty() {
                    ui.weak("가설이나 근거를 추가하면 여기에서 바로 열 수 있습니다.");
                }
            });
    });
}

fn source_record(a: &mut Atlas, ui: &mut egui::Ui, source: &SourceRef) {
    let title = if source.title.trim().is_empty() {
        "연결한 자료"
    } else {
        &source.title
    };
    if ui.link(title).clicked() {
        open_source(a, ui.ctx(), source);
    }
    let time = if source.as_of.is_empty() {
        &source.date
    } else {
        &source.as_of
    };
    if !time.is_empty() || !source.version.is_empty() {
        ui.small(format!("{} · {}", source.kind.label(), time));
        if !source.version.is_empty() {
            ui.small(format!("자료 버전 {}", source.version));
        }
    }
}

fn history(ui: &mut egui::Ui, history: &[DecisionSnapshot]) {
    if history.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!("저장된 판단 {}건", history.len()))
        .default_open(true)
        .show(ui, |ui| {
            for snapshot in history {
                let header = format!(
                    "{} · {}",
                    snapshot.approval.action.label(),
                    crate::domain::local_time(&snapshot.approved_at)
                );
                egui::CollapsingHeader::new(header)
                    .id_salt(&snapshot.id)
                    .show(ui, |ui| {
                        ui.label(&snapshot.approval.reason);
                        if let Some(quote) = &snapshot.quote {
                            ui.small(format!(
                                "당시 가격 {:.2} · {} · {}",
                                quote.price, quote.date, quote.source
                            ));
                        }
                        if let Some(policy) = &snapshot.policy {
                            ui.small(format!("투자 원칙 버전 {}", policy.version));
                        }
                        case_summary(ui, &snapshot.case);
                        if !snapshot.approval.next_review.is_empty() {
                            ui.small(format!("다음 검토일 {}", snapshot.approval.next_review));
                        }
                        for issue in &snapshot.issues {
                            issue_label(ui, issue);
                        }
                        for (gate, explanation) in &snapshot.approval.exceptions {
                            ui.small(format!("예외 승인 · {} · {}", gate.label(), explanation));
                        }
                    });
            }
        });
}

fn approve_dialog(a: &mut Atlas, ctx: &egui::Context) {
    let state = &mut a.desk.decision;
    let Some(case) = &state.current else {
        state.confirm = false;
        return;
    };
    let check_id = egui::Id::new(("decision-approval-confirm", &case.id));
    let mut checked = ctx
        .data(|data| data.get_temp::<bool>(check_id))
        .unwrap_or(false);
    let result = egui::Modal::new(egui::Id::new("investment-review-approval")).show(ctx, |ui| {
        ui.set_width(ui.ctx().screen_rect().width().min(540.) - 28.);
        ui.label(theme::headline("사용자 최종 판단", 22.));
        ui.strong(case.approval_draft.action.label());
        ui.label(&case.approval_draft.reason);
        ui.weak("승인 시 지금의 판단, 가정, 자료 버전을 별도 기록으로 보존합니다.");
        let check = crate::theme::check(ui, &mut checked, "사용자 최종 판단 확인");
        crate::ui_audit::mark(ui, &check, "사용자 최종 판단 확인", "checkbox");
        let ready = checked && !busy_saving(state);
        ui.horizontal(|ui| {
            let button = ui.add_enabled(ready, theme::primary_button(ui, "판단 승인"));
            crate::ui_audit::mark(ui, &button, "판단 승인", "button");
            (button.clicked(), ui.button("취소").clicked())
        })
        .inner
    });
    let approved = result.inner.0;
    if approved || result.inner.1 || result.should_close() {
        state.confirm = false;
        ctx.data_mut(|d| d.remove::<bool>(check_id));
    } else {
        ctx.data_mut(|d| d.insert_temp(check_id, checked));
    }
    if approved {
        approve(a);
    }
}

fn approve(a: &mut Atlas) {
    let state = &mut a.desk.decision;
    let Some(mut case) = state.current.clone() else {
        return;
    };
    if let Some(stock) = a
        .stocks
        .iter()
        .find(|stock| stock.id == case.stock_id && !stock.deleted)
    {
        let quote = a.quotes.snapshot(stock);
        if let (Some(price), Some(date), Some(fetched)) = (quote.price, quote.day, quote.fetched) {
            case.quote = Some(engine::MarketQuote {
                price: price as f64,
                date: date.to_string(),
                as_of: fetched.to_rfc3339(),
                source: "NAVER 증권".into(),
            });
        }
    }
    state.error.clear();
    state.activity = Some(Activity::Approval);
    let mut approval = case.approval_draft.clone();
    let expected_policy = state.policy.as_ref().map(|version| version.version);
    let policy = state.policy.as_ref().map(|version| &version.policy);
    let issues = case.issues(policy);
    approval.exceptions.retain(|gate, reason| {
        !reason.trim().is_empty()
            && issues
                .iter()
                .chain(&state.live_issues)
                .any(|issue| &issue.gate == gate)
    });
    let generation = state.generation;
    job(
        a,
        move |db| {
            let result = engine::approve_checked(db, &mut case, approval, Some(expected_policy));
            Ok((case, result))
        },
        move |a, (case, result)| {
            let state = &mut a.desk.decision;
            if state.generation != generation {
                return;
            }
            state.activity = None;
            match result {
                Ok(snapshot) => {
                    state.history.insert(0, snapshot);
                    state.current = Some(case);
                    state.shown_issues = None;
                    state.catalog = None;
                    state.error.clear();
                    crate::decision_routes::changed(a);
                }
                Err(error) => {
                    state.error = format!("판단을 승인하지 못했습니다. {error}");
                    state.check_sources = true;
                }
            }
        },
    );
}

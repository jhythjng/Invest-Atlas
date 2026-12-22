//! Progress and route map for the existing decision stages.
use crate::{
    decision_engine::{DecisionCase, Gate, GateIssue, GateState, ReviewStatus, Stage, StageStatus},
    theme::{self, Palette},
};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy)]
pub(crate) struct Phase {
    pub title: &'static str,
    pub stages: &'static [Stage],
    checks: &'static [Gate],
    checkpoint: &'static str,
}

const PHASES: [Phase; 6] = [
    Phase {
        title: "투자 검토 시작",
        stages: &[Stage::Start, Stage::Bias],
        checks: &[],
        checkpoint: "",
    },
    Phase {
        title: "투자 대상 분석",
        stages: &[Stage::Macro, Stage::Industry, Stage::Company],
        checks: &[Gate::Accounting, Gate::Freshness],
        checkpoint: "정보 검증",
    },
    Phase {
        title: "투자 가설 검증",
        stages: &[Stage::Thesis, Stage::Evidence],
        checks: &[Gate::Thesis, Gate::Evidence, Gate::UnknownFacts],
        checkpoint: "가설 검증",
    },
    Phase {
        title: "투자 매력도 평가",
        stages: &[Stage::Valuation, Stage::Alternatives],
        checks: &[Gate::Valuation],
        checkpoint: "가치 평가 검증",
    },
    Phase {
        title: "위험 검증",
        stages: &[Stage::Portfolio, Stage::RedTeam],
        checks: &[Gate::Portfolio, Gate::Downside, Gate::Principles],
        checkpoint: "위험 관문",
    },
    Phase {
        title: "판단 및 사후관리",
        stages: &[Stage::Decision, Stage::Execution, Stage::Retrospective],
        checks: &[],
        checkpoint: "최종 판단 검증",
    },
];

pub(crate) fn phase(stage: Stage) -> &'static Phase {
    &PHASES[index(stage)]
}

fn index(stage: Stage) -> usize {
    PHASES
        .iter()
        .position(|phase| phase.stages.contains(&stage))
        .expect("all review stages have a phase")
}

pub(crate) fn status(case: &DecisionCase, stage: Stage) -> StageStatus {
    case.stages
        .get(&stage)
        .map_or(StageStatus::Unreviewed, |review| review.status)
}

fn completed(case: &DecisionCase, stage: Stage) -> bool {
    matches!(
        status(case, stage),
        StageStatus::Done | StageStatus::NotApplicable
    )
}

pub(crate) fn readiness(case: &DecisionCase, stage: Stage) -> bool {
    if stage == Stage::Valuation {
        return case.finance.valuation.is_some() || case.finance.scenario.is_some();
    }
    if stage == Stage::Thesis && case.thesis.is_some() {
        return true;
    }
    case.evidence.iter().any(|item| {
        use crate::decision_engine::SourceKind;
        match item.reference.kind {
            SourceKind::Macro => stage == Stage::Macro,
            SourceKind::Industry => stage == Stage::Industry,
            SourceKind::Company => stage == Stage::Company,
            SourceKind::Thesis => stage == Stage::Thesis,
            _ => stage == Stage::Evidence,
        }
    })
}

pub(crate) fn state_label(case: &DecisionCase, stage: Stage) -> &'static str {
    if status(case, stage) == StageStatus::Unreviewed && readiness(case, stage) {
        "자료 준비"
    } else {
        status(case, stage).label()
    }
}

pub(crate) fn issue_color(ui: &egui::Ui, colors: Palette, state: GateState) -> Color32 {
    match state {
        GateState::Unmet => colors.negative,
        GateState::Met => colors.positive,
        _ if ui.visuals().dark_mode => Color32::from_rgb(214, 175, 108),
        _ => Color32::from_rgb(121, 77, 16),
    }
}

#[derive(Clone, Copy)]
struct Layout {
    width: f32,
    horizontal: bool,
    detailed: bool,
    bounds: Vec2,
    phase: [Rect; 6],
    gate: [Option<Rect>; 6],
    stage: [Option<Rect>; 14],
}

impl Layout {
    fn build(width: f32, horizontal: bool, detailed: bool) -> Self {
        let mut layout = Self {
            width,
            horizontal,
            detailed,
            bounds: Vec2::ZERO,
            phase: [Rect::NOTHING; 6],
            gate: [None; 6],
            stage: [None; 14],
        };
        let node_width = if horizontal {
            180.
        } else {
            (width - 20.).min(550.)
        };
        let mut y = 12.;
        for (group, phase) in PHASES.iter().enumerate() {
            let x = if horizontal {
                10. + group as f32 * (node_width + 24.)
            } else {
                10.
            };
            if horizontal {
                y = 12.;
            }
            layout.phase[group] =
                Rect::from_min_size(egui::pos2(x, y), egui::vec2(node_width, 76.));
            y += 76.;
            if detailed {
                for stage in phase.stages {
                    layout.stage[stage.index()] = Some(Rect::from_min_size(
                        egui::pos2(x + 10., y + 10.),
                        egui::vec2(node_width - 20., 52.),
                    ));
                    y += 62.;
                }
                if horizontal {
                    y = 274.;
                }
                if !phase.checkpoint.is_empty() {
                    layout.gate[group] = Some(Rect::from_min_size(
                        egui::pos2(x + 10., y + 8.),
                        egui::vec2(node_width - 20., 43.),
                    ));
                    y += 51.;
                }
            }
            y += if horizontal { 8. } else { 22. };
        }
        layout.bounds = egui::vec2(
            if horizontal {
                6. * (node_width + 24.) - 4.
            } else {
                node_width + 20.
            },
            y,
        );
        layout
    }
}

#[derive(Default)]
pub(crate) struct Diagram {
    zoom: f32,
    offset: Vec2,
    layout: Option<Layout>,
    scroll_to: Option<Stage>,
    last_stage: Option<Stage>,
    pub(crate) detailed: bool,
    pub(crate) branches: bool,
    pub(crate) fullscreen: Option<bool>,
    detail_before_fullscreen: bool,
}

impl Diagram {
    pub(crate) fn enter_fullscreen(&mut self, viewport_was_fullscreen: bool, branches: bool) {
        self.fullscreen = Some(viewport_was_fullscreen);
        self.branches = branches;
        self.detail_before_fullscreen = self.detailed;
        if !branches {
            self.select_detail(true);
        }
    }

    pub(crate) fn leave_fullscreen(&mut self) -> Option<bool> {
        let prior = self.fullscreen.take()?;
        self.select_detail(self.detail_before_fullscreen);
        Some(prior)
    }

    pub(crate) fn select_detail(&mut self, detailed: bool) {
        if self.detailed != detailed {
            self.last_stage = None;
        }
        self.detailed = detailed;
    }
}

fn label(
    painter: &egui::Painter,
    pos: Pos2,
    width: f32,
    text: &str,
    size: f32,
    color: Color32,
    title: bool,
) {
    let font = if title {
        theme::title_font(size)
    } else {
        egui::FontId::proportional(size)
    };
    let galley = painter.layout(text.into(), font, color, width);
    painter.galley(pos, galley, color);
}

fn checkpoint(
    case: &DecisionCase,
    group: usize,
    issues: &[GateIssue],
) -> (GateState, &'static str) {
    let checks = PHASES[group].checks;
    if group == 5 {
        return if matches!(
            case.status,
            ReviewStatus::Decided
                | ReviewStatus::Deferred
                | ReviewStatus::Scheduled
                | ReviewStatus::Reviewed
        ) {
            (GateState::Met, "판단 기록 완료")
        } else if issues.is_empty() && !case.approval_draft.reason.trim().is_empty() {
            (GateState::Met, "조건 검토 완료")
        } else {
            (GateState::Unknown, "판단 검토 대기")
        };
    }
    if issues
        .iter()
        .any(|issue| checks.contains(&issue.gate) && issue.state == GateState::Unmet)
    {
        (GateState::Unmet, "조건 미충족")
    } else if issues.iter().any(|issue| checks.contains(&issue.gate)) {
        (GateState::Unknown, "확인 필요")
    } else if checks.iter().all(|gate| {
        case.gates
            .get(gate)
            .is_some_and(|check| check.state == GateState::NotApplicable)
    }) {
        (GateState::NotApplicable, "해당 없음")
    } else if checks.iter().all(|gate| {
        case.gates
            .get(gate)
            .is_some_and(|check| matches!(check.state, GateState::Met | GateState::NotApplicable))
    }) {
        (GateState::Met, "조건 충족")
    } else {
        (GateState::Unknown, "확인 필요")
    }
}

struct Map<'a> {
    case: &'a DecisionCase,
    layout: &'a Layout,
    issues: &'a [GateIssue],
    colors: Palette,
    origin: Pos2,
    scale: f32,
}

impl Map<'_> {
    fn rect(&self, logical: Rect) -> Rect {
        Rect::from_min_size(
            self.origin + logical.min.to_vec2() * self.scale,
            logical.size() * self.scale,
        )
    }

    fn arrow(
        &self,
        painter: &egui::Painter,
        from: Rect,
        to: Rect,
        horizontal: bool,
        current: bool,
    ) {
        let (from, to) = if horizontal {
            (from.right_center(), to.left_center())
        } else {
            (from.center_bottom(), to.center_top())
        };
        painter.arrow(
            from,
            (to - from) * 0.83,
            Stroke::new(
                1.5_f32,
                if current {
                    self.colors.accent
                } else {
                    self.colors.muted
                },
            ),
        );
    }

    fn node(
        &self,
        ui: &egui::Ui,
        name: &str,
        rect: Rect,
        active: bool,
        kind: &'static str,
    ) -> egui::Response {
        let response = ui.interact(rect, ui.id().with((kind, name)), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, name)
        });
        crate::ui_audit::mark_scrolled(ui, &response, name, "button");
        ui.painter().rect(
            rect,
            8.,
            if active {
                self.colors.selection
            } else if response.hovered() {
                self.colors.hover
            } else {
                self.colors.control
            },
            Stroke::new(
                if active || response.has_focus() {
                    1.8_f32
                } else {
                    1_f32
                },
                if active || response.has_focus() {
                    self.colors.accent
                } else {
                    self.colors.line
                },
            ),
            egui::StrokeKind::Inside,
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn paint(&self, ui: &egui::Ui) -> Option<Stage> {
        let mut target = None;
        let selected = index(self.case.stage);
        let painter = ui.painter();
        for group in 1..PHASES.len() {
            let from = if self.layout.horizontal || !self.layout.detailed {
                self.layout.phase[group - 1]
            } else {
                self.layout.gate[group - 1]
                    .or_else(|| {
                        PHASES[group - 1]
                            .stages
                            .last()
                            .and_then(|stage| self.layout.stage[stage.index()])
                    })
                    .unwrap_or(self.layout.phase[group - 1])
            };
            self.arrow(
                painter,
                self.rect(from),
                self.rect(self.layout.phase[group]),
                self.layout.horizontal,
                group <= selected,
            );
        }
        for (group, phase) in PHASES.iter().enumerate() {
            let rect = self.rect(self.layout.phase[group]);
            let name = format!("구간: {}", phase.title);
            if self
                .node(ui, &name, rect, selected == group, "phase")
                .clicked()
            {
                target = Some(if selected == group {
                    self.case.stage
                } else {
                    phase
                        .stages
                        .iter()
                        .copied()
                        .find(|&stage| !completed(self.case, stage))
                        .unwrap_or(phase.stages[0])
                });
            }
            let pad = 10. * self.scale;
            let width = rect.width() - 2. * pad;
            label(
                painter,
                rect.min + egui::vec2(pad, pad),
                width,
                &format!("{:02}  {}", group + 1, phase.title),
                (16. * self.scale).max(13.),
                self.colors.ink,
                true,
            );
            let done = phase
                .stages
                .iter()
                .filter(|&&stage| completed(self.case, stage))
                .count();
            let important = self
                .issues
                .iter()
                .filter(|issue| issue.state == GateState::Unmet && index(issue.target()) == group)
                .count();
            let info = if important > 0 {
                format!("! 중요 위험 {important} · {done}/{}", phase.stages.len())
            } else {
                format!("검토 {done}/{}", phase.stages.len())
            };
            label(
                painter,
                rect.min + egui::vec2(pad, 47. * self.scale),
                width,
                &info,
                (13. * self.scale).max(11.),
                if important > 0 {
                    self.colors.negative
                } else {
                    self.colors.muted
                },
                false,
            );
            let mut prior = self.layout.phase[group];
            for &stage in phase.stages {
                let Some(logical) = self.layout.stage[stage.index()] else {
                    continue;
                };
                let rect = self.rect(logical);
                self.arrow(
                    painter,
                    self.rect(prior),
                    rect,
                    false,
                    self.case.stage == stage,
                );
                prior = logical;
                let name = format!("단계: {}", stage.label());
                if self
                    .node(ui, &name, rect, self.case.stage == stage, "stage")
                    .clicked()
                {
                    target = Some(stage);
                }
                label(
                    painter,
                    rect.min + egui::vec2(pad, 5. * self.scale),
                    rect.width() - 2. * pad,
                    stage.label(),
                    (14. * self.scale).max(12.),
                    self.colors.ink,
                    true,
                );
                let state = status(self.case, stage);
                label(
                    painter,
                    rect.min + egui::vec2(pad, 30. * self.scale),
                    rect.width() - 2. * pad,
                    state_label(self.case, stage),
                    (12. * self.scale).max(10.),
                    if matches!(state, StageStatus::Done) {
                        self.colors.positive
                    } else {
                        self.colors.muted
                    },
                    false,
                );
            }
            if let Some(logical) = self.layout.gate[group] {
                let rect = self.rect(logical);
                self.arrow(painter, self.rect(prior), rect, false, false);
                let (state, note) = checkpoint(self.case, group, self.issues);
                let ink = issue_color(ui, self.colors, state);
                let name = format!("{} · {note}", phase.checkpoint);
                if self.node(ui, &name, rect, false, "checkpoint").clicked() {
                    target = Some(
                        self.issues
                            .iter()
                            .find(|issue| phase.checks.contains(&issue.gate))
                            .map_or(phase.stages[0], GateIssue::target),
                    );
                }
                painter.text(
                    rect.left_center() + egui::vec2(pad, 0.),
                    Align2::LEFT_CENTER,
                    "◇",
                    theme::title_font((17. * self.scale).max(15.)),
                    ink,
                );
                label(
                    painter,
                    rect.min + egui::vec2(27. * self.scale, 7. * self.scale),
                    rect.width() - 32. * self.scale,
                    &format!("{}\n{note}", phase.checkpoint),
                    (12. * self.scale).max(10.),
                    ink,
                    false,
                );
            }
        }
        target
    }
}

fn phase_strip(
    ui: &mut egui::Ui,
    colors: Palette,
    case: &DecisionCase,
    issues: &[GateIssue],
) -> Option<Stage> {
    let width = ui.available_width();
    let columns = if width >= 768. {
        6
    } else if width >= 410. {
        3
    } else {
        2
    };
    let gap = ui.spacing().item_spacing.x;
    let cell = (width - (columns - 1) as f32 * gap) / columns as f32;
    let selected = index(case.stage);
    let mut target = None;
    for (row, phases) in PHASES.chunks(columns).enumerate() {
        ui.horizontal_top(|ui| {
            for (column, phase) in phases.iter().enumerate() {
                let group = row * columns + column;
                let important = issues
                    .iter()
                    .filter(|issue| {
                        issue.state == GateState::Unmet && index(issue.target()) == group
                    })
                    .count();
                let complete = phase
                    .stages
                    .iter()
                    .filter(|&&stage| completed(case, stage))
                    .count();
                let active = group == selected;
                let name = format!("구간: {}", phase.title);
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(cell.max(40.), 62.), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, &name)
                });
                crate::ui_audit::mark(ui, &response, &name, "button");
                let edge = if active || response.has_focus() {
                    colors.accent
                } else if important > 0 {
                    colors.negative
                } else {
                    colors.line
                };
                ui.painter().rect(
                    rect,
                    7.,
                    if active {
                        colors.selection
                    } else if response.hovered() {
                        colors.hover
                    } else {
                        colors.surface
                    },
                    Stroke::new(1_f32, edge),
                    egui::StrokeKind::Inside,
                );
                let x = rect.left() + 9.;
                label(
                    ui.painter(),
                    egui::pos2(x, rect.top() + 6.),
                    rect.width() - 18.,
                    &format!("{:02}", group + 1),
                    11.,
                    colors.muted,
                    false,
                );
                label(
                    ui.painter(),
                    egui::pos2(x, rect.top() + 21.),
                    rect.width() - 18.,
                    phase.title,
                    14.,
                    colors.ink,
                    true,
                );
                let summary = if important > 0 {
                    format!("! 위험 {important} · {complete}/{}", phase.stages.len())
                } else {
                    format!("검토 {complete}/{}", phase.stages.len())
                };
                label(
                    ui.painter(),
                    egui::pos2(x, rect.top() + 43.),
                    rect.width() - 18.,
                    &summary,
                    11.,
                    if important > 0 {
                        colors.negative
                    } else {
                        colors.muted
                    },
                    false,
                );
                if response.on_hover_text(phase.title).clicked() && !active {
                    target = Some(
                        phase
                            .stages
                            .iter()
                            .copied()
                            .find(|&stage| !completed(case, stage))
                            .unwrap_or(phase.stages[0]),
                    );
                }
                if column + 1 < phases.len() {
                    let from = rect.right_center() + egui::vec2(1., 0.);
                    ui.painter().arrow(
                        from,
                        egui::vec2((gap - 2.).max(2.), 0.),
                        Stroke::new(1_f32, colors.muted),
                    );
                }
            }
        });
    }
    target
}

pub(crate) struct RouteTarget {
    pub(crate) stage: Stage,
    pub(crate) advance: bool,
}

pub(crate) fn show_routes(
    ui: &mut egui::Ui,
    colors: Palette,
    case: &DecisionCase,
    issues: &[GateIssue],
) -> Option<RouteTarget> {
    theme::constrain(ui, theme::WORKSPACE_WIDTH);
    let current_route = case.transition();
    let status = status(case, case.stage);
    let approval = case.approval_draft.action;
    let pending_approval = issues
        .iter()
        .filter(|issue| case.requires_exception(issue.gate, approval))
        .count();
    let mut target = None;
    ui.add_space(8.);
    ui.label(theme::headline("투자 판단 흐름 · 조건 분기 지도", 24.));
    if let Some(stage) = phase_strip(ui, colors, case, issues) {
        target = Some(RouteTarget {
            stage,
            advance: false,
        });
    }
    ui.add_space(8.);
    ui.strong(format!(
        "현재 단계 · {} · {}",
        case.stage.label(),
        status.label()
    ));
    ui.label(&current_route.reason);
    let width = ui.available_width();
    let three = width >= 840.;
    if three {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 39.), egui::Sense::hover());
        let center = rect.center_top();
        let gap = ui.spacing().item_spacing.x;
        let cell = (width - gap * 2.) / 3.;
        let y = rect.center().y;
        ui.painter().line_segment(
            [center, egui::pos2(center.x, y)],
            Stroke::new(1_f32, colors.muted),
        );
        for (index, color) in [colors.accent, ui.visuals().warn_fg_color, colors.muted]
            .into_iter()
            .enumerate()
        {
            let x = rect.left() + cell / 2. + index as f32 * (cell + gap);
            ui.painter().extend(egui::Shape::dashed_line(
                &[egui::pos2(center.x, y), egui::pos2(x, y)],
                Stroke::new(1_f32, color),
                5.,
                3.,
            ));
            ui.painter().arrow(
                egui::pos2(x, y),
                egui::vec2(0., rect.bottom() - y - 2.),
                Stroke::new(1_f32, color),
            );
        }
    }
    egui::ScrollArea::vertical().id_salt("review-condition-paths").show(ui, |ui| {
        let mut routes = |column: usize, ui: &mut egui::Ui| {
            theme::panel(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match column {
                    0 => {
                        ui.label(theme::headline("단계 상태에 따른 이동", 17.));
                        if current_route.target == case.stage {
                            ui.weak("현재 단계에서 검토를 계속합니다.");
                        } else {
                            let verb = match status {
                                StageStatus::Research => "추가 조사",
                                StageStatus::Blocked => "조건 재검토",
                                _ => "다음 검토",
                            };
                            if super::decision_workspace::button(
                                ui, &format!("{verb} → {}", current_route.target.label()),
                            ).clicked() {
                                target = Some(RouteTarget { stage: current_route.target, advance: true });
                            }
                        }
                        if let Some(stage) = case.adjacent(case.stage, -1) {
                            if super::decision_workspace::button(
                                ui, &format!("이전 단계 → {}", stage.label()),
                            ).clicked() {
                                target = Some(RouteTarget { stage, advance: false });
                            }
                        }
                    }
                    1 => {
                        ui.label(theme::headline("검증 결과 · 추가 조사와 재검토", 17.));
                        if issues.is_empty() {
                            ui.weak("현재 열린 검증 항목 없음");
                        }
                        for &gate in Gate::ALL {
                            for issue in issues.iter().filter(|issue| issue.gate == gate) {
                                let response = ui.link(egui::RichText::new(format!(
                                    "{} · {} → {}", issue.state.label(), gate.label(), issue.target().label(),
                                )).color(issue_color(ui, colors, issue.state)));
                                crate::ui_audit::mark_scrolled(ui, &response, &format!("조건 확인: {}", gate.label()), "button");
                                if response.on_hover_text(&issue.reason).clicked() {
                                    target = Some(RouteTarget { stage: issue.target(), advance: false });
                                }
                                ui.small(&issue.reason);
                            }
                        }
                    }
                    _ => {
                        ui.label(theme::headline("최종 판단과 사후 검증", 17.));
                        ui.strong(format!("선택된 행동 · {}", approval.label()));
                        if pending_approval > 0 {
                            ui.colored_label(colors.negative, format!("적용 조건 미해결 {pending_approval}건"));
                            ui.small("조건을 다시 확인하거나 최종 판단에서 예외 사유를 검토할 수 있습니다.");
                        } else {
                            ui.small("선택한 행동에 적용되는 미해결 승인 조건이 없습니다.");
                        }
                        for stage in [Stage::Decision, Stage::Execution, Stage::Retrospective] {
                            if super::decision_workspace::button(ui, stage.label()).clicked() {
                                target = Some(RouteTarget { stage, advance: false });
                            }
                        }
                    }
                }
            });
        };
        if three {
            let cell = (ui.available_width() - ui.spacing().item_spacing.x * 2.) / 3.;
            ui.horizontal_top(|ui| {
                for column in 0..3 {
                    ui.allocate_ui_with_layout(egui::vec2(cell, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(cell);
                        routes(column, ui);
                    });
                }
            });
        } else {
            for column in 0..3 {
                routes(column, ui);
            }
        }
    });
    target
}

pub(crate) fn show(
    ui: &mut egui::Ui,
    colors: Palette,
    case: &DecisionCase,
    view: &mut Diagram,
    issues: &[GateIssue],
) -> Option<Stage> {
    let full = view.fullscreen.is_some();
    if !view.detailed && !full {
        return phase_strip(ui, colors, case, issues);
    }
    theme::constrain(ui, theme::WORKSPACE_WIDTH);
    let width = ui.available_width().max(300.);
    let horizontal = width >= 1080.;
    let height_limit = if full {
        ui.available_height().max(120.)
    } else if view.detailed {
        if horizontal {
            306.
        } else {
            // The step being worked on keeps the larger part of a short window.
            (ui.available_height() - 240.).clamp(112., 222.)
        }
    } else if horizontal {
        111.
    } else {
        144.
    };
    if view.last_stage != Some(case.stage) {
        if !horizontal && view.last_stage.is_some() {
            view.scroll_to = Some(case.stage);
        }
        view.last_stage = Some(case.stage);
    }
    if view.layout.is_none_or(|old| {
        old.width.round() != width.round()
            || old.detailed != view.detailed
            || old.horizontal != horizontal
    }) {
        view.layout = Some(Layout::build(width, horizontal, view.detailed));
        view.offset = Vec2::ZERO;
        if !horizontal {
            view.scroll_to = Some(case.stage);
        }
    }
    let layout = view.layout.as_ref().unwrap();
    let mut jump = None;
    let next = case.transition();
    ui.horizontal_wrapped(|ui| {
        if full || view.detailed {
            if super::decision_workspace::button(ui, "−")
                .on_hover_text("다이어그램 축소")
                .clicked()
            {
                view.zoom = (view.zoom - 0.18).max(-0.08);
            }
            if super::decision_workspace::button(ui, "+")
                .on_hover_text("다이어그램 확대")
                .clicked()
            {
                view.zoom = (view.zoom + 0.18).min(1.4);
            }
            if super::decision_workspace::button(ui, "화면 맞춤").clicked() {
                view.zoom = 0.;
                view.offset = Vec2::ZERO;
            }
            if super::decision_workspace::button(ui, "현재 단계로 이동").clicked() {
                view.scroll_to = Some(case.stage);
                view.offset = Vec2::ZERO;
            }
        }
        if let Some(issue) = issues.iter().find(|issue| issue.state == GateState::Unmet) {
            if super::decision_workspace::button(ui, "! 중요 위험으로 이동").clicked() {
                jump = Some(issue.target());
                view.scroll_to = jump;
            }
        }
        if view.detailed
            && next.target != case.stage
            && case.adjacent(case.stage, 1) != Some(next.target)
        {
            let p = ui.cursor().min + egui::vec2(0., 12.);
            ui.painter().extend(egui::Shape::dashed_line(
                &[p, p + egui::vec2(24., 0.)],
                Stroke::new(1.2_f32, colors.accent),
                3.,
                2.,
            ));
            ui.add_space(27.);
            if ui
                .link(format!(
                    "{} → {}",
                    if status(case, case.stage) == StageStatus::Research {
                        "추가 조사"
                    } else {
                        "재검토"
                    },
                    next.target.label()
                ))
                .on_hover_text(&next.reason)
                .clicked()
            {
                jump = Some(next.target);
            }
        }
    });
    let map_target = if horizontal {
        let height = height_limit.min(
            if view.detailed {
                layout.bounds.y + 28.
            } else {
                108.
            } + if full { 150. } else { 0. },
        );
        let (rect, surface) =
            ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::drag());
        let scale = ((rect.width() - 10.) / layout.bounds.x)
            .min((rect.height() - 9.) / layout.bounds.y)
            .clamp(0.86, 1.2)
            * (1. + view.zoom);
        if surface.dragged() {
            view.offset += surface.drag_motion();
        }
        if let Some(stage) = view.scroll_to.take() {
            let node = layout.stage[stage.index()].unwrap_or(layout.phase[index(stage)]);
            if layout.bounds.x * scale > width {
                view.offset.x = width / 2. - node.center().x * scale;
            }
        }
        let origin = egui::pos2(rect.left() + 2., rect.top() + 3.) + view.offset;
        ui.painter().rect_filled(rect, 8., colors.surface);
        let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        canvas.set_clip_rect(rect.intersect(ui.clip_rect()));
        Map {
            case,
            layout,
            issues,
            colors,
            origin,
            scale,
        }
        .paint(&canvas)
    } else {
        egui::ScrollArea::both()
            .id_salt("decision-map-vertical")
            .max_height(height_limit.min(ui.available_height().max(92.)))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let scale = 1. + view.zoom;
                let (rect, _) = ui.allocate_exact_size(layout.bounds * scale, egui::Sense::hover());
                let map = Map {
                    case,
                    layout,
                    issues,
                    colors,
                    origin: rect.min,
                    scale,
                };
                if let Some(stage) = view.scroll_to.take() {
                    ui.scroll_to_rect(
                        map.rect(layout.stage[stage.index()].unwrap_or(layout.phase[index(stage)])),
                        Some(egui::Align::Center),
                    );
                }
                map.paint(ui)
            })
            .inner
    };
    map_target.or(jump)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marking_the_stage_complete_does_not_create_an_approved_judgment() {
        let mut case = DecisionCase::default();
        case.stage_mut(Stage::Decision).status = StageStatus::Done;
        assert_eq!(checkpoint(&case, 5, &[]).1, "판단 검토 대기");
        case.status = ReviewStatus::Deferred;
        assert_eq!(checkpoint(&case, 5, &[]).1, "판단 기록 완료");
    }

    #[test]
    fn phases_cover_each_persisted_stage_and_nodes_do_not_overlap() {
        let covered = PHASES
            .iter()
            .flat_map(|phase| phase.stages)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(covered, Stage::ALL);
        for horizontal in [false, true] {
            let layout = Layout::build(1200., horizontal, true);
            let rects = layout
                .phase
                .into_iter()
                .chain(layout.stage.into_iter().flatten())
                .chain(layout.gate.into_iter().flatten())
                .collect::<Vec<_>>();
            for (i, rect) in rects.iter().enumerate() {
                for other in &rects[..i] {
                    assert!(!rect.intersect(*other).is_positive());
                }
            }
        }
    }
}

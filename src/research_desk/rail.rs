//! The desk uses the same decision cases, documents and report links as their detail pages.
use super::{action, card, GAP};
use crate::{
    app::{Atlas, Page},
    database::Database,
    decision_engine::{CaseSummary, ReviewStatus, Stage},
    decision_workspace as decisions,
    domain::{Document, Kind, Summary},
    theme, workspace,
};
use anyhow::Result;
use chrono::NaiveDate;
use eframe::egui;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Destination {
    Document(String, Kind),
    Case(String, Option<Stage>),
}

impl Destination {
    fn open(self, a: &mut Atlas) {
        match self {
            Self::Document(id, kind) => workspace::open_doc(a, id, kind),
            Self::Case(id, stage) => decisions::focus_at(a, id, stage),
        }
    }

    fn key(&self) -> (bool, &str) {
        (matches!(self, Self::Case(..)), self.id())
    }

    fn id(&self) -> &str {
        match self {
            Self::Document(id, _) | Self::Case(id, _) => id,
        }
    }
}

#[derive(Clone)]
pub(super) struct Appointment {
    target: Destination,
    date: NaiveDate,
    title: String,
}

pub(super) fn appointments(
    upcoming: &[Summary],
    due: &[Document],
    cases: &[CaseSummary],
    today: NaiveDate,
) -> Vec<Appointment> {
    let documents = upcoming.iter().filter_map(|row| {
        Some(Appointment {
            target: Destination::Document(row.id.clone(), row.kind),
            date: row.date.parse().ok()?,
            title: row.title.clone(),
        })
    });
    let due = due.iter().filter_map(|row| {
        let date = if row.kind == Kind::Thesis {
            std::iter::once(row.review_due.as_str())
                .chain(
                    row.sections
                        .iter()
                        .map(|section| section.next_review.as_str()),
                )
                .filter_map(|date| date.parse::<NaiveDate>().ok())
                .filter(|date| *date <= today)
                .min()?
        } else {
            row.date.parse().ok()?
        };
        Some(Appointment {
            target: Destination::Document(row.id.clone(), row.kind),
            date,
            title: row.display_title().to_owned(),
        })
    });
    let reviews = cases
        .iter()
        .filter(|case| !matches!(case.status, ReviewStatus::Reviewed | ReviewStatus::Closed))
        .filter_map(|case| {
            Some(Appointment {
                target: Destination::Case(case.id.clone(), None),
                date: case.next_review.parse().ok()?,
                title: case.title.clone(),
            })
        });
    let mut rows = documents.chain(due).chain(reviews).collect::<Vec<_>>();
    rows.sort_by(|a, b| (a.date, a.target.key()).cmp(&(b.date, b.target.key())));
    let mut seen = BTreeSet::new();
    rows.retain(|row| seen.insert((row.target.key().0, row.target.id().to_owned())));
    rows
}

pub(super) struct Related {
    id: String,
    title: String,
    date: String,
    source: String,
}

pub(super) fn related(db: &Database) -> Result<Vec<Related>> {
    let mut query = db.conn.prepare(
        "SELECT r.id, coalesce(nullif(trim(json_extract(r.meta,'$.title')),''),'제목 없는 리포트'),
                 coalesce(nullif(json_extract(r.meta,'$.published_date'),''),''),
                 coalesce(nullif(json_extract(r.meta,'$.institution'),''),nullif(json_extract(r.meta,'$.source_url'),''),'')
         FROM research_reports r
         WHERE r.deleted=0 AND r.archived=0 AND EXISTS (
             SELECT 1 FROM research_companies c JOIN stocks s ON s.id=c.stock
             WHERE c.report=r.id AND s.deleted=0
         )
         ORDER BY coalesce(nullif(json_extract(r.meta,'$.published_date'),''),r.created) DESC,
             r.created DESC,r.id LIMIT 2",
    )?;
    let rows = query.query_map([], |row| {
        Ok(Related {
            id: row.get(0)?,
            title: row.get(1)?,
            date: row.get(2)?,
            source: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

struct Focus<'a> {
    target: Destination,
    title: &'a str,
    detail: String,
    warning: bool,
}

fn focus<'a>(
    ongoing: &[&'a CaseSummary],
    agenda: &'a [Appointment],
    today: NaiveDate,
) -> Option<Focus<'a>> {
    if let Some(case) = ongoing
        .iter()
        .filter(|case| case.priority_issue.is_some())
        .min_by(|a, b| (&a.date, &a.id).cmp(&(&b.date, &b.id)))
    {
        let issue = case.priority_issue.as_ref()?;
        return Some(Focus {
            target: Destination::Case(case.id.clone(), Some(issue.target())),
            title: &case.title,
            detail: format!("중요 위험 · {}", issue.reason),
            warning: true,
        });
    }
    if let Some(row) = agenda.first().filter(|row| row.date <= today) {
        return Some(Focus {
            target: row.target.clone(),
            title: &row.title,
            detail: format!("{} · {}", row.date, when(row.date, today)),
            warning: row.date < today,
        });
    }
    ongoing
        .iter()
        .find(|case| case.status == ReviewStatus::Research)
        .or_else(|| ongoing.first())
        .map(|case| Focus {
            target: Destination::Case(case.id.clone(), None),
            title: &case.title,
            detail: if case.open_issues == 0 {
                case.status.label().to_owned()
            } else {
                format!(
                    "{} · 확인할 위험 {}개 범주",
                    case.status.label(),
                    case.open_issues
                )
            },
            warning: case.status == ReviewStatus::Research,
        })
}

fn when(date: NaiveDate, today: NaiveDate) -> &'static str {
    match date.cmp(&today) {
        std::cmp::Ordering::Less => "기한 경과",
        std::cmp::Ordering::Equal => "오늘 예정",
        std::cmp::Ordering::Greater => "예정",
    }
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(theme::headline(
            if text.trim().is_empty() {
                "제목 없는 기록"
            } else {
                text
            },
            16.,
        ))
        .wrap(),
    );
}

pub(super) fn show(a: &mut Atlas, ui: &mut egui::Ui, today: NaiveDate) {
    use crate::decision_engine::GateState;
    ui.spacing_mut().item_spacing.y = GAP;
    let research = &a.desk.research;
    let display_unavailable = research.loaded_on.is_none();
    let pending_message = if research.error {
        "자료 확인 불가"
    } else {
        "자료 불러오는 중…"
    };
    let ongoing = research
        .decision_cases
        .iter()
        .filter(|case| decisions::is_ongoing(case.status))
        .collect::<Vec<_>>();
    let agenda = if a.prefs.cards[3] {
        research.agenda.as_slice()
    } else {
        &[]
    };
    let focus = focus(&ongoing, agenda, today);
    let focus_id = focus.as_ref().map(|item| item.target.id());
    let mut target = None;
    let mut open_reviews = false;
    let mut open_holdings = false;
    let mut open_calendar = false;
    let mut open_related = None;
    let mut shelf = false;

    card(ui, "진행 중 투자 검토", |ui| {
        if display_unavailable {
            ui.weak(pending_message);
        } else if ongoing.is_empty() {
            ui.weak("진행 중인 검토가 없습니다.");
        } else {
            let inquiry = ongoing
                .iter()
                .filter(|c| matches!(c.status, ReviewStatus::Research | ReviewStatus::Blocked))
                .count();
            let scheduled = ongoing
                .iter()
                .filter(|c| c.status == ReviewStatus::Scheduled)
                .count();
            ui.strong(format!(
                "진행 {} · 추가 조사·중요 문제 {inquiry} · 재검토 예정 {scheduled}",
                ongoing.len() - inquiry - scheduled
            ));
            for case in ongoing
                .iter()
                .filter(|case| {
                    Some(case.id.as_str()) != focus_id
                        && !agenda
                            .iter()
                            .any(|appointment| appointment.target.key() == (true, case.id.as_str()))
                })
                .take(3)
            {
                if row_action(ui, &case.title, "다른 진행 검토 열기").clicked() {
                    target = Some(Destination::Case(case.id.clone(), None));
                }
                ui.weak(case.status.label());
            }
        }
        open_reviews = action(ui, "진행 검토 목록", false).clicked();
    });

    let risk = ongoing
        .iter()
        .max_by_key(|case| (case.portfolio_unmet > 0, case.portfolio_unknown > 0));
    card(ui, "포트폴리오 위험", |ui| {
        if display_unavailable {
            ui.weak(pending_message);
        } else if let Some(case) = risk {
            if case.portfolio_known {
                ui.weak("이 검토의 비중 기준 확인됨");
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "전체 위험 평가 불완전 · 비중 및 기준일 확인",
                );
            }
            if case.portfolio_unmet != 0 {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("미충족 위험 {}건", case.portfolio_unmet),
                );
            }
            if case.portfolio_unknown != 0 {
                ui.weak(format!("확인할 조건 {}건", case.portfolio_unknown));
            }
            if let Some(issue) = &case.portfolio_issue {
                let color = if issue.state == GateState::Unmet {
                    ui.visuals().error_fg_color
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.colored_label(color, &issue.reason);
            }
            if action(ui, "위험 상세로 이동", false).clicked() {
                target = Some(Destination::Case(case.id.clone(), Some(Stage::Portfolio)));
            }
        } else {
            ui.weak("검토 중인 비중·위험 평가가 없습니다.");
            open_holdings = action(ui, "보유 종목 비중 확인", false).clicked();
        }
    });

    card(ui, "보유·관심 종목 관련 연구", |ui| {
        if research.related.is_empty() {
            ui.weak(if display_unavailable {
                pending_message
            } else {
                "연결된 리포트가 없습니다."
            });
        }
        for entry in &research.related {
            if row_action(ui, &entry.title, "관련 리포트 열기").clicked() {
                open_related = Some(entry.id.clone());
            }
            let date = if entry.date.is_empty() {
                "작성일 미기록"
            } else {
                &entry.date
            };
            let source = if entry.source.is_empty() {
                "출처 미기록"
            } else {
                &entry.source
            };
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("{date} · {source}"))
                        .small()
                        .weak(),
                )
                .truncate(),
            );
        }
        shelf = action(ui, "보유 종목 리포트", false).clicked();
    });

    if a.prefs.cards[3] {
        card(ui, "다가오는 일정", |ui| {
            let rows = agenda.iter().filter(|item| {
                focus
                    .as_ref()
                    .is_none_or(|focus| focus.target.key() != item.target.key())
            });
            let mut any = false;
            for item in rows.take(3) {
                any = true;
                if row_action(ui, &item.title, &format!("일정 열기: {}", item.title)).clicked()
                {
                    target = Some(item.target.clone());
                }
                ui.weak(format!("{} · {}", item.date, when(item.date, today)));
            }
            if !any {
                ui.weak(if display_unavailable {
                    pending_message
                } else if agenda.is_empty() {
                    "등록된 일정이 없습니다."
                } else {
                    "오늘의 집중에 표시한 일정이 있습니다."
                });
            }
            open_calendar = action(ui, "캘린더 열기", false).clicked();
        });
    }

    let (sample, errors) = &research.decision_failures;
    if *sample > 0 {
        ui.collapsing(
            format!("사후 검증에서 기록한 오류 · {sample}건"),
            |ui| {
                if *sample < 20 {
                    ui.weak("아직 표본이 적습니다. 같은 검증에 원인이 여러 개 포함될 수 있습니다.");
                }
                for (label, count) in errors {
                    ui.label(format!("{label} · {count}건"));
                }
            },
        );
    }

    if let Some(target) = target {
        target.open(a);
    } else if let Some(id) = open_related {
        a.navigate(Page::Library);
        crate::library::view::open(a, id, None);
    } else if open_reviews {
        decisions::ongoing(a);
    } else if open_calendar {
        a.navigate(Page::Documents(Kind::Event));
    } else if open_holdings {
        a.navigate(Page::Stocks(true));
    } else if shelf {
        crate::library::view::open_shelf(a, "보유 종목 관련 리포트");
    }
}

/// Today's focus sits at the top of the desk, above the reports and the
/// review panel, so the next step is the first thing on the page.
pub(super) fn focus_banner(a: &mut Atlas, ui: &mut egui::Ui, today: NaiveDate) {
    let research = &a.desk.research;
    let ongoing = research
        .decision_cases
        .iter()
        .filter(|case| decisions::is_ongoing(case.status))
        .collect::<Vec<_>>();
    let agenda = if a.prefs.cards[3] {
        research.agenda.as_slice()
    } else {
        &[]
    };
    let focus = focus(&ongoing, agenda, today);
    let visuals = ui.visuals().clone();
    let stripe = match &focus {
        Some(item) if item.warning => visuals.warn_fg_color,
        _ => visuals.hyperlink_color,
    };
    let mut target = None;
    let frame = theme::panel(ui)
        .fill(theme::tint(visuals.window_fill, stripe, 0.045))
        .inner_margin(egui::Margin {
            left: 26,
            right: 18,
            top: 16,
            bottom: 16,
        });
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let button = focus.as_ref().map(|item| {
                if matches!(item.target, Destination::Case(_, _)) {
                    "검토 이어서 하기"
                } else {
                    "집중 일정 열기"
                }
            });
            let text_width = ui.available_width() - if button.is_some() { 180. } else { 0. };
            ui.allocate_ui_with_layout(
                egui::vec2(text_width.max(160.), 0.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui.label(theme::overline(ui, "오늘의 집중").color(stripe));
                    match &focus {
                        Some(item) => {
                            title(ui, item.title);
                            if item.warning {
                                ui.colored_label(visuals.warn_fg_color, &item.detail);
                            } else {
                                ui.weak(&item.detail);
                            }
                        }
                        None if research.loaded_on.is_none() => {
                            ui.weak(if research.error {
                                "자료 확인 불가"
                            } else {
                                "자료 불러오는 중…"
                            });
                        }
                        None => {
                            ui.label(theme::headline("지금 급한 일은 없습니다", 16.));
                            ui.weak("새 자료를 가져오거나 오늘의 일기로 생각을 정리해 보세요.");
                        }
                    }
                },
            );
            if let (Some(label), Some(item)) = (button, &focus) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = ui.add(theme::primary_button(ui, label));
                    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        target = Some(item.target.clone());
                    }
                });
            }
        });
    });
    let rect = shown.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + 12., rect.top() + 16.),
            egui::pos2(rect.left() + 15., rect.bottom() - 16.),
        ),
        2.,
        stripe,
    );
    if let Some(target) = target {
        target.open(a);
    }
}

fn row_action(ui: &mut egui::Ui, title: &str, label: &str) -> egui::Response {
    let text = if title.trim().is_empty() {
        "제목 없는 기록"
    } else {
        title
    };
    let response = ui
        .add(
            egui::Button::new(theme::headline(text, 15.))
                .frame(false)
                .truncate(),
        )
        .on_hover_text(text);
    crate::ui_audit::mark_scrolled(ui, &response, label, "button");
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision_engine::{Gate, GateIssue, GateState, PlannedAction};

    fn case(id: &str, status: ReviewStatus) -> CaseSummary {
        CaseSummary {
            id: id.into(),
            title: id.into(),
            stock_id: String::new(),
            date: "2026-12-04".into(),
            updated: String::new(),
            stage: Stage::Start,
            status,
            open_issues: 9,
            important_issues: 0,
            priority_issue: None,
            portfolio_issue: None,
            portfolio_known: false,
            portfolio_unmet: 0,
            portfolio_unknown: 1,
            planned: PlannedAction::Watch,
            final_action: None,
            approved_at: None,
            counter_evidence: 0,
            next_review: String::new(),
            compass: None,
        }
    }

    #[test]
    fn appointments_deduplicate_by_id_and_keep_distinct_same_title_events() {
        let root = tempfile::tempdir().unwrap();
        let db = Database::open(root.path()).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let due = Document {
            id: "same".into(),
            date: today.to_string(),
            kind: Kind::Event,
            title: "검토 일정".into(),
            ..Document::new(Kind::Event)
        };
        let event = |id: &str| Summary {
            decision: None,
            has_indicator: false,
            state: String::new(),
            done: false,
            id: id.into(),
            kind: Kind::Event,
            title: due.title.clone(),
            date: due.date.clone(),
            updated: String::new(),
            deleted: false,
            tags: String::new(),
            topics: Vec::new(),
            excerpt: String::new(),
            stock_names: String::new(),
        };
        let rows = appointments(&[event("same"), event("other")], &[due], &[], today);
        assert_eq!(
            rows.iter().map(|a| a.target.id()).collect::<Vec<_>>(),
            ["other", "same"]
        );
        assert!(related(&db).unwrap().is_empty());
    }

    #[test]
    fn verified_risk_takes_precedence_and_unconfirmed_conditions_do_not() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let mut review = case("review", ReviewStatus::Research);
        let agenda = [Appointment {
            target: Destination::Document("event".into(), Kind::Event),
            date: today,
            title: "일정".into(),
        }];
        assert_eq!(
            focus(&[&review], &agenda, today).unwrap().target.id(),
            "event"
        );
        review.priority_issue = Some(GateIssue {
            gate: Gate::Portfolio,
            state: GateState::Unmet,
            reason: "한도 초과".into(),
            stage: None,
            origin: String::new(),
        });
        assert_eq!(
            focus(&[&review], &agenda, today).unwrap().target,
            Destination::Case("review".into(), Some(Stage::Portfolio))
        );
    }
}

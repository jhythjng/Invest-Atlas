use super::{engine, Activity, Atlas, CaseSummary, ReviewStatus, SourceKind, Stage};
use crate::{database::Database, decision_engine::Direction, domain::Stock, theme};
use anyhow::{ensure, Result};
use eframe::egui;
use rusqlite::OptionalExtension;

pub(crate) struct Origin<'a> {
    pub kind: SourceKind,
    pub id: &'a str,
    pub title: &'a str,
    pub stock: Option<&'a str>,
}

#[derive(Clone)]
struct Link {
    kind: SourceKind,
    id: String,
    stock: Option<String>,
    case: Option<String>,
    direction: Direction,
}

pub(super) struct Draft {
    link: Link,
    title: String,
    cases: Option<Vec<CaseSummary>>,
    pub(super) submitted: bool,
    error: String,
}

pub(crate) fn button(a: &mut Atlas, ui: &mut egui::Ui, origin: Origin<'_>) {
    let label = a.t("검토에 연결", "Link to review");
    let response = ui.button(label).on_hover_text(a.t(
        "이 리포트를 투자 판단의 근거로 연결",
        "Use this report as evidence",
    ));
    crate::ui_audit::mark(ui, &response, label, "button");
    if response.clicked() {
        start(a, origin);
    }
}

/// Opens the dialog that links the report to a review.
pub(crate) fn start(a: &mut Atlas, origin: Origin<'_>) {
    {
        a.desk.decision.report_link = Some(Draft {
            link: Link {
                kind: origin.kind,
                id: origin.id.into(),
                stock: origin.stock.map(str::to_owned),
                case: None,
                direction: Direction::Supporting,
            },
            title: origin.title.into(),
            cases: None,
            submitted: false,
            error: String::new(),
        });
        let id = origin.id.to_owned();
        let kind = origin.kind;
        super::job(
            a,
            |db| Ok(engine::list(db, None)),
            move |a, result| {
                let Some(draft) = a
                    .desk
                    .decision
                    .report_link
                    .as_mut()
                    .filter(|draft| draft.link.kind == kind && draft.link.id == id)
                else {
                    return;
                };
                draft.cases = Some(match result {
                    Ok(rows) => rows
                        .into_iter()
                        .filter(|case| editable(case.status))
                        .collect(),
                    Err(error) => {
                        draft.error = format!("검토 목록을 읽지 못했습니다. {error}");
                        Vec::new()
                    }
                });
            },
        );
    }
}

fn editable(status: ReviewStatus) -> bool {
    matches!(
        status,
        ReviewStatus::Draft
            | ReviewStatus::Review
            | ReviewStatus::Ready
            | ReviewStatus::Research
            | ReviewStatus::Blocked
    )
}

fn case_title<'a>(case: &'a CaseSummary, untitled: &'static str) -> &'a str {
    if case.title.trim().is_empty() {
        untitled
    } else {
        &case.title
    }
}

pub(crate) fn show(a: &mut Atlas, ctx: &egui::Context) {
    let state = &mut a.desk.decision;
    let Some(mut draft) = state.report_link.take() else {
        return;
    };
    if state.save_error && draft.submitted {
        draft.submitted = false;
        draft.error = state.error.clone();
    }
    let blocked = state.save_error;
    let new = a.t("새 투자 검토", "New review");
    let untitled = a.t("제목 없는 검토", "Untitled review");
    let cases = draft.cases.as_deref().unwrap_or_default();
    let selected = draft
        .link
        .case
        .as_deref()
        .and_then(|id| cases.iter().find(|c| c.id == id));
    let available = draft.link.case.is_none() || selected.is_some();
    let selected_label = selected.map_or(new, |case| case_title(case, untitled));
    let modal = egui::Modal::new(egui::Id::new("connect-report-to-review")).show(ctx, |ui| {
        ui.set_width(440_f32.min(ctx.screen_rect().width() - 48.));
        ui.label(theme::headline(
            a.t("투자 검토에 연결", "Link to an investment review"),
            22.,
        ));
        ui.label(&draft.title);
        ui.add_space(8.);
        ui.add_enabled_ui(!draft.submitted, |ui| {
            let destination = ui
                .add_enabled_ui(draft.cases.is_some(), |ui| {
                    egui::ComboBox::from_id_salt("evidence-destination")
                        .width(ui.available_width())
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            let row = ui.selectable_label(draft.link.case.is_none(), new);
                            if row.clicked() {
                                draft.link.case = None;
                                ui.close_menu();
                            }
                            egui::ScrollArea::vertical()
                                .max_height(210.)
                                .show(ui, |ui| {
                                    for case in cases {
                                        let title = case_title(case, untitled);
                                        let row = ui.selectable_label(
                                            draft.link.case.as_deref() == Some(&case.id),
                                            format!("{title} · {}", case.date),
                                        );
                                        crate::ui_audit::mark_scrolled(ui, &row, title, "option");
                                        if row.clicked() {
                                            draft.link.case = Some(case.id.clone());
                                            ui.close_menu();
                                        }
                                    }
                                });
                        })
                })
                .inner;
            crate::ui_audit::mark(ui, &destination.response, "대상 투자 검토", "combobox");
            ui.horizontal_wrapped(|ui| {
                ui.label(a.t("근거 방향", "Evidence direction"));
                ui.selectable_value(
                    &mut draft.link.direction,
                    Direction::Supporting,
                    a.t("찬성", "Supports"),
                );
                let against = ui.selectable_value(
                    &mut draft.link.direction,
                    Direction::Opposing,
                    a.t("반대", "Challenges"),
                );
                crate::ui_audit::mark(ui, &against, "반대 근거", "button");
            });
        });
        if !draft.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &draft.error);
        } else if blocked {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "열린 검토를 저장한 뒤 다시 시도하세요.",
            );
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let label = a.t("연결하고 열기", "Link and open");
            let confirm = ui.add_enabled(
                !draft.submitted && !blocked && available,
                theme::primary_button(ui, label),
            );
            crate::ui_audit::mark(ui, &confirm, label, "button");
            if confirm.clicked() {
                draft.submitted = true;
                draft.error.clear();
                ctx.request_repaint();
            }
            if draft.submitted {
                ui.spinner();
            }
            ui.add_enabled(!draft.submitted, egui::Button::new(a.t("취소", "Cancel")))
                .clicked()
        })
        .inner
    });
    if !modal.inner && (draft.submitted || !modal.should_close()) {
        a.desk.decision.report_link = Some(draft);
    }
}

pub(super) fn save(a: &mut Atlas) {
    let state = &mut a.desk.decision;
    let Some(draft) = state.report_link.as_ref() else {
        return;
    };
    let link = draft.link.clone();
    state.activity = Some(Activity::Load);
    let generation = state.generation;
    super::job(
        a,
        move |db| Ok(store(db, link)),
        move |a, result| {
            let state = &mut a.desk.decision;
            if state.generation != generation {
                return;
            }
            state.activity = None;
            match result {
                Ok((id, added)) => {
                    state.report_link = None;
                    state.source_return = false;
                    state.catalog = None;
                    if state.current.as_ref().is_some_and(|case| case.id == id) {
                        state.current = None;
                    }
                    a.status = if added {
                        "리포트 근거 연결 완료"
                    } else {
                        "이미 연결된 리포트입니다"
                    }
                    .into();
                    crate::decision_routes::changed(a);
                    super::focus_detail(a, id);
                }
                Err(error) => {
                    if let Some(draft) = state.report_link.as_mut() {
                        draft.submitted = false;
                        draft.error = error.to_string();
                    }
                }
            }
        },
    );
}

fn store(db: &mut Database, link: Link) -> Result<(String, bool)> {
    let reference = engine::source_reference(db, link.kind, &link.id)?;
    let mut case = if let Some(id) = &link.case {
        let mut case = engine::load(db, id)?;
        ensure!(editable(case.status), "편집 가능한 투자 검토를 선택하세요.");
        case.stage = Stage::Evidence;
        case
    } else {
        let stock: Option<Stock> = if let Some(id) = link.stock {
            let raw: Option<String> = db
                .conn
                .query_row(
                    "SELECT json FROM stocks WHERE id=?1 AND deleted=0",
                    [id],
                    |row| row.get(0),
                )
                .optional()?;
            raw.map(|raw| serde_json::from_str(&raw)).transpose()?
        } else {
            None
        };
        let mut case = super::new_case(stock.as_ref());
        if case.title.is_empty() {
            case.title = reference.title.clone();
        }
        case
    };
    let added = case.link_source(reference, link.direction)?;
    if added {
        engine::save(db, &mut case)?;
    }
    Ok((case.id, added))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{intelligence::store as daily, library::store as library, telegram};

    #[test]
    fn saved_reports_reopen_as_versioned_evidence_without_duplicates() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock = Stock {
            name: "가온소재".into(),
            holding: true,
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let mut pdf = library::Report::new();
        pdf.meta.insert("title".into(), "공급망 리포트".into());
        pdf.stocks.push(stock.id.clone());
        library::save(&mut db, &pdf, "등록")?;
        let link = Link {
            kind: SourceKind::Research,
            id: pdf.id,
            stock: Some(stock.id.clone()),
            case: None,
            direction: Direction::Supporting,
        };
        let (case, added) = store(&mut db, link.clone())?;
        assert!(added);
        let initial = engine::load(&db, &case)?;
        assert_eq!(initial.stock_id, stock.id);
        assert_eq!(initial.holding, Some(true));
        assert_eq!(initial.stage, Stage::Start);

        let duplicate = Link {
            case: Some(case.clone()),
            direction: Direction::Opposing,
            ..link
        };
        assert_eq!(store(&mut db, duplicate)?, (case.clone(), false));
        assert_eq!(engine::load(&db, &case)?, initial);

        let batch = daily::stage_daily(
            &mut db,
            vec![daily::Input {
                name: "일간 대시보드".into(),
                text: "# 일간 리서치\n\n## 시장\n합성 시장 데이터".into(),
                json_only: false,
            }],
        )?;
        daily::save_reading(&mut db, &batch)?;
        let telegram = telegram::store::Entry::new("# 채널 리서치\n\n합성 근거".into());
        let telegram::Reply::Saved(entry) =
            telegram::work(&db.conn, telegram::Job::Save(telegram))?
        else {
            panic!("텔레그램 리포트 저장 실패");
        };
        let mut latest = vec![initial.evidence[0].reference.clone()];
        for (kind, id) in [
            (SourceKind::Daily, batch[0].clone()),
            (SourceKind::Telegram, entry.id),
        ] {
            latest.push(engine::source_reference(&db, kind, &id)?);
            assert!(
                store(
                    &mut db,
                    Link {
                        kind,
                        id,
                        stock: None,
                        case: Some(case.clone()),
                        direction: Direction::Opposing
                    }
                )?
                .1
            );
        }
        drop(db);
        let db = Database::open(root.path())?;
        let opened = engine::load(&db, &case)?;
        assert_eq!(opened.stage, Stage::Evidence);
        assert_eq!(opened.status, ReviewStatus::Draft);
        assert!(engine::snapshots(&db, &case)?.is_empty());
        assert_eq!(opened.evidence.len(), 3);
        for (index, (entry, expected)) in opened.evidence.iter().zip(latest).enumerate() {
            assert_eq!(entry.reference, expected);
            assert!(!entry.confirmed);
            assert!(entry.confidence.is_none() && entry.importance.is_none());
            assert_eq!(
                entry.direction,
                if index == 0 {
                    Direction::Supporting
                } else {
                    Direction::Opposing
                }
            );
        }
        Ok(())
    }

    #[test]
    fn missing_sources_and_finalized_destinations_are_rejected_without_writes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let link = Link {
            kind: SourceKind::Research,
            id: crate::domain::id(),
            stock: None,
            case: None,
            direction: Direction::Supporting,
        };
        assert!(store(&mut db, link.clone()).is_err());
        assert!(engine::list(&db, None)?.is_empty());
        let pdf = library::Report::new();
        library::save(&mut db, &pdf, "등록")?;
        let mut case = super::super::new_case(None);
        case.status = ReviewStatus::Decided;
        engine::save(&mut db, &mut case)?;
        assert!(store(
            &mut db,
            Link {
                case: Some(case.id.clone()),
                id: pdf.id,
                ..link
            }
        )
        .is_err());
        assert_eq!(engine::load(&db, &case.id)?, case);
        Ok(())
    }
}

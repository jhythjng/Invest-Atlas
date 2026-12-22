//! Deletion requests capture record identities before showing confirmation.
use crate::{
    app::{Atlas, Command, Page},
    database::Database,
    domain::Stock,
};
use anyhow::{ensure, Result};
use eframe::egui;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub enum Stored {
    Documents(Vec<String>),
    ResearchReports(Vec<String>),
    IntelligenceReports(Vec<String>),
    Telegram(Vec<String>),
    Stocks(Vec<String>),
    Attachment { document: String, id: String },
    Template(String),
    Backup(PathBuf),
}

#[derive(Clone)]
pub enum Target {
    Stored(Stored),
    Collection(String),
    Valuation(Option<String>),
    Scenario(Option<String>, usize),
}

#[derive(Clone)]
pub struct Request {
    pub target: Target,
    pub title: String,
    pub restore: bool,
}

impl Stored {
    fn undo_target(&self) -> Option<Self> {
        if let Self::Backup(path) = self {
            let mut name = std::ffi::OsString::from("removed-");
            name.push(path.file_name()?);
            return Some(Self::Backup(path.with_file_name(name)));
        }
        Some(self.clone())
    }

    pub(crate) fn apply(
        &self,
        db: &mut Database,
        root: &Path,
        restore: bool,
        failed: &HashSet<String>,
    ) -> Result<()> {
        let deleted = !restore;
        match self {
            Self::Documents(ids) => {
                ensure!(
                    !ids.iter().any(|id| failed.contains(id)),
                    "저장에 실패한 기록이 있습니다. 초안을 복구한 뒤 다시 시도하세요."
                );
                db.set_documents_deleted(ids, deleted)
            }
            Self::ResearchReports(ids) => crate::library::store::set_deleted(db, ids, deleted),
            Self::IntelligenceReports(ids) => {
                crate::intelligence::store::set_saved_deleted(db, ids, deleted)
            }
            Self::Telegram(ids) => crate::telegram::store::set_deleted(&mut db.conn, ids, deleted),
            Self::Stocks(ids) => {
                for id in ids {
                    let raw: String =
                        db.conn
                            .query_row("SELECT json FROM stocks WHERE id=?1", [id], |r| r.get(0))?;
                    let mut stock: Stock = serde_json::from_str(&raw)?;
                    stock.deleted = deleted;
                    db.save_stock(&stock)?;
                }
                Ok(())
            }
            Self::Attachment { document, id } => {
                let count = db.conn.execute("UPDATE attachments SET json=json_set(json,'$.deleted',json(?3)) WHERE id=?1 AND document_id=?2",
                    rusqlite::params![id, document, if deleted {"true"} else {"false"}])?;
                ensure!(count == 1, "첨부 파일을 찾을 수 없습니다.");
                Ok(())
            }
            Self::Template(id) => {
                let count = db.conn.execute("UPDATE question_templates SET json=json_set(json,'$.deleted',json(?2)) WHERE id=?1",rusqlite::params![id,if deleted {"true"} else {"false"}])?;
                ensure!(count == 1, "질문지를 찾을 수 없습니다.");
                Ok(())
            }
            Self::Backup(path) => crate::backup::move_to_or_from_trash(root, path, restore),
        }
    }
}

pub fn ask(a: &mut Atlas, target: Target, title: impl Into<String>, restore: bool) {
    if a.removal.is_none() && !a.removal_pending {
        a.removal = Some(Request {
            target,
            title: title.into(),
            restore,
        });
    }
}

pub fn doc(a: &mut Atlas, id: &str, title: &str, restore: bool) {
    let title = if title.trim().is_empty() {
        a.t("제목 없는 기록", "Untitled")
    } else {
        title
    };
    ask(
        a,
        Target::Stored(Stored::Documents(vec![id.to_owned()])),
        title,
        restore,
    );
}

pub fn stock(a: &mut Atlas, s: &Stock) {
    ask(
        a,
        Target::Stored(Stored::Stocks(vec![s.id.clone()])),
        &s.name,
        s.deleted,
    );
}

/// Asks once before moving several companies to the trash.
pub(crate) fn stocks(a: &mut Atlas, ids: Vec<String>) {
    let names: Vec<_> = ids
        .iter()
        .filter_map(|id| a.stocks.iter().find(|s| &s.id == id))
        .map(|s| s.name.clone())
        .collect();
    let title = match names.as_slice() {
        [] => return,
        [one] => one.clone(),
        [first, ..] => {
            if a.prefs.english {
                format!("{first} and {} more", names.len() - 1)
            } else {
                format!("{first} 외 {}개", names.len() - 1)
            }
        }
    };
    ask(a, Target::Stored(Stored::Stocks(ids)), title, false);
}

/// Moves companies to the trash without asking, like removing a symbol
/// from a watchlist; the status bar offers the undo for ten seconds.
pub(crate) fn stocks_now(a: &mut Atlas, ids: Vec<String>) -> bool {
    if ids.is_empty() || a.removal.is_some() || a.removal_pending {
        return false;
    }
    submit(a, Stored::Stocks(ids), false);
    true
}

pub fn button(ui: &mut egui::Ui, english: bool, restore: bool) -> egui::Response {
    if restore {
        text_button(ui, english, true)
    } else {
        icon(ui, if english { "Delete" } else { "삭제" })
    }
}

pub(crate) fn text_button(ui: &mut egui::Ui, english: bool, restore: bool) -> egui::Response {
    let label = match (english, restore) {
        (true, true) => "Restore",
        (false, true) => "복구",
        (true, false) => "Delete",
        (false, false) => "삭제",
    };
    let color = if restore {
        ui.visuals().hyperlink_color
    } else {
        ui.visuals().error_fg_color
    };
    ui.button(egui::RichText::new(label).color(color))
}

/// The × beside an item: quiet until the pointer or the keyboard is on it, so
/// a long list is not a column of red marks.
fn icon_control(ui: &mut egui::Ui, slot: Option<egui::Rect>) -> egui::Response {
    let button = egui::Button::new("")
        .frame(false)
        .min_size(egui::vec2(28., 24.));
    let response = match slot {
        Some(rect) => ui.put(rect, button),
        None => ui.add(button),
    };
    if ui.is_rect_visible(response.rect) {
        let visuals = ui.visuals();
        let danger = visuals.error_fg_color;
        let lit = response.enabled() && (response.hovered() || response.has_focus());
        let ink = if lit {
            danger
        } else {
            visuals.weak_text_color()
        };
        if lit {
            ui.painter().rect(
                response.rect,
                crate::theme::RADIUS_CONTROL,
                crate::theme::tint(visuals.window_fill, danger, 0.12),
                egui::Stroke::new(
                    1_f32,
                    crate::theme::tint(visuals.window_stroke.color, danger, 0.4),
                ),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            response.rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            egui::FontId::proportional(17.),
            ink,
        );
    }
    response
}

fn describe_icon(response: egui::Response, label: &str) -> egui::Response {
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    response.on_hover_text(label).on_disabled_hover_text(label)
}

pub(crate) fn icon(ui: &mut egui::Ui, label: &str) -> egui::Response {
    describe_icon(icon_control(ui, None), label)
}

pub(crate) fn post_label(english: bool, title: Option<&str>) -> String {
    match (english, title.filter(|title| !title.trim().is_empty())) {
        (true, Some(title)) => format!("Delete {title}"),
        (false, Some(title)) => format!("{title} 삭제"),
        (true, None) => "Delete this entry".into(),
        (false, None) => "이 기록 삭제".into(),
    }
}

pub(crate) fn post_button(ui: &mut egui::Ui, english: bool, title: Option<&str>) -> egui::Response {
    let label = post_label(english, title);
    let button = icon(ui, &label);
    crate::ui_audit::mark_scrolled(ui, &button, &label, "button");
    button
}

pub(crate) fn icon_at(ui: &mut egui::Ui, rect: egui::Rect, label: &str) -> egui::Response {
    describe_icon(icon_control(ui, Some(rect)), label)
}

fn submit(a: &mut Atlas, item: Stored, restore: bool) {
    a.finish_interrupted_composition();
    a.flush("삭제·복구 전 저장");
    if matches!(item, Stored::ResearchReports(_)) {
        crate::library::view::flush(a, "리포트 삭제·복구 전 저장");
    }
    a.removal_pending = true;
    a.send(Command::RecordChange(item, restore));
}

pub fn undo_button(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some((item, time)) = &a.desk.undo_delete else {
        return;
    };
    let Some(remaining) = std::time::Duration::from_secs(10).checked_sub(time.elapsed()) else {
        a.desk.undo_delete = None;
        return;
    };
    ui.ctx().request_repaint_after(remaining);
    if ui
        .add_enabled(
            a.removal.is_none() && !a.removal_pending,
            egui::Button::new(a.t("삭제 취소", "Undo delete")).small(),
        )
        .clicked()
    {
        submit(a, item.clone(), true);
    }
}

pub fn modal(a: &mut Atlas, ctx: &egui::Context) {
    let Some(request) = a.removal.as_ref() else {
        return;
    };
    let (ko, en) = match (&request.target, request.restore) {
        (_, true) => ("선택한 항목을 다시 표시합니다.", "Return the selected item to its list."),
        (Target::Stored(Stored::Stocks(_)), _) => ("종목 목록에서 삭제합니다. 연결한 일기와 리뷰는 유지됩니다.", "Remove the company from its list. Linked journals and reviews are kept."),
        (Target::Stored(Stored::Template(_)), _) => ("질문지를 삭제합니다. 작성한 리뷰는 유지됩니다.", "Delete the template. Existing reviews keep their content."),
        (Target::Stored(_), _) => ("선택한 항목을 목록에서 삭제합니다. 방금 한 삭제는 하단에서 취소할 수 있습니다.", "Remove the selected items from their list. You can undo the deletion in the status bar."),
        (Target::Collection(_), _) => ("컬렉션과 그 구성을 삭제합니다. 포함된 종목과 문서는 유지됩니다.", "Delete the collection and its membership. Companies and documents are kept."),
        (Target::Valuation(_), _) => ("계산기에 입력한 가정을 초기화합니다. 저장한 연구 노트는 유지됩니다.", "Reset the calculator inputs. Saved research notes are kept."),
        (Target::Scenario(..), _) => ("선택한 시나리오 행을 삭제합니다. 저장한 연구 노트는 유지됩니다.", "Delete the selected scenario row. Saved research notes are kept."),
    };
    let modal = egui::Modal::new(egui::Id::new("confirm-record-action")).show(ctx, |ui| {
        ui.set_width(360_f32.min(ctx.screen_rect().width() - 48.));
        ui.label(crate::theme::headline(
            if request.restore {
                a.t("복구 확인", "Confirm restore")
            } else {
                a.t("삭제 확인", "Confirm deletion")
            },
            19.,
        ));
        ui.strong(&request.title);
        ui.label(a.t(ko, en));
        ui.separator();
        if a.removal_pending {
            ui.spinner();
            return (false, false);
        }
        ui.horizontal(|ui| {
            let cancel = ui.button(a.t("취소", "Cancel")).clicked();
            let apply = text_button(ui, a.prefs.english, request.restore);
            if !request.restore {
                crate::ui_audit::mark(ui, &apply, "삭제 확정", "button");
            }
            (cancel, apply.clicked())
        })
        .inner
    });
    if a.removal_pending {
        return;
    }
    if modal.inner.0 || modal.should_close() {
        a.removal = None;
    } else if modal.inner.1 {
        let request = request.clone();
        match request.target {
            Target::Stored(item) => {
                if matches!(item, Stored::ResearchReports(_))
                    && crate::library::view::finish_embedded_edit(a)
                {
                    return;
                }
                submit(a, item, request.restore);
            }
            Target::Collection(ref name) => {
                a.prefs.layout.folders.retain(|f| &f.name != name);
                a.persist();
                a.removal = None;
            }
            Target::Valuation(stock) => {
                if let Some(id) = stock {
                    a.prefs.layout.company_valuations.remove(&id);
                    a.persist();
                } else {
                    a.valuation = Default::default();
                    a.send(Command::Setting(
                        "valuation".into(),
                        serde_json::to_string(&a.valuation).unwrap(),
                    ));
                }
                a.removal = None;
            }
            Target::Scenario(stock, index) => {
                if let Some(id) = stock {
                    if let Some(form) = a.prefs.layout.company_scenarios.get_mut(&id) {
                        form.remove_row(index);
                        a.persist();
                    }
                } else {
                    a.scenario_form.remove_row(index);
                    a.send(Command::Setting(
                        "scenario_form".into(),
                        serde_json::to_string(&a.scenario_form).unwrap(),
                    ));
                }
                a.removal = None;
            }
        }
    }
}

pub(crate) fn finished(a: &mut Atlas, item: Stored, restore: bool, result: Result<(), String>) {
    a.removal = None;
    a.removal_pending = false;
    if let Err(msg) = result {
        a.error = Some(msg);
        a.closing = false;
        return;
    }
    a.desk.undo_delete = if restore {
        None
    } else {
        item.undo_target()
            .map(|target| (target, std::time::Instant::now()))
    };
    match item {
        Stored::Documents(ids) => {
            let ids: HashSet<_> = ids.into_iter().collect();
            if a.selected.as_ref().is_some_and(|id| ids.contains(id)) {
                let kind = a.editor.as_ref().map(|d| d.kind);
                a.editor = None;
                a.selected = None;
                a.desk.reader = None;
                a.attachments.clear();
                a.focus = false;
                a.versions.clear();
                a.comparison = None;
                if a.prefs.page == Page::Compare {
                    a.navigate(kind.map(Page::Documents).unwrap_or(Page::Search));
                }
            }
            if !restore {
                a.prefs
                    .layout
                    .document_tabs
                    .retain(|t| !ids.contains(&t.id));
                a.prefs.layout.recent.retain(|x| !ids.contains(&x.0));
                a.desk.deleted_documents.extend(ids.iter().cloned());
                a.desk.closed_tabs.retain(|t| !ids.contains(&t.id));
                a.desk.split_document = a
                    .desk
                    .split_document
                    .take()
                    .filter(|d| !ids.contains(&d.id));
                a.desk.hits.retain(|d| !ids.contains(&d.id));
                a.desk.related_key = None;
            } else {
                a.desk.deleted_documents.retain(|id| !ids.contains(id));
            }
            a.desk.multi = false;
            a.desk.chosen.clear();
            a.documents.retain(|d| !ids.contains(&d.id));
            crate::md_board::documents_changed(a, &ids.iter().cloned().collect::<Vec<_>>());
            a.filter.offset = 0;
            if !a.picker.stock.is_empty() {
                a.picker.selected = [None, None];
                a.picker.pair = [None, None];
                a.refresh_picker();
            }
        }
        Stored::ResearchReports(ids) => {
            crate::library::view::reports_changed(a, &ids, restore);
            crate::stock_reports::changed(a, &ids);
        }
        Stored::IntelligenceReports(ids) => crate::intelligence::reports_changed(a, &ids, restore),
        Stored::Telegram(ids) => crate::telegram::changed(a, &ids, restore),
        Stored::Stocks(ids) => {
            for s in a.stocks.iter_mut().filter(|s| ids.contains(&s.id)) {
                s.deleted = !restore;
            }
            if !restore {
                a.prefs.tabs.retain(|x| !ids.contains(x));
                if a.active_stock.as_ref().is_some_and(|id| ids.contains(id)) {
                    a.navigate(a.prefs.page);
                }
                if ids.contains(&a.picker.stock) {
                    a.switch_comparison_company(String::new());
                }
                a.stock_editor = None;
            }
        }
        Stored::Attachment { document, id } => {
            if let Some(f) = a
                .attachments
                .iter_mut()
                .find(|f| f.document_id == document && f.id == id)
            {
                f.deleted = !restore;
            }
        }
        Stored::Template(_) => a.template_editor = None,
        Stored::Backup(_) => a.send(Command::Backups),
    }
    a.status = if restore {
        a.t("복구했습니다.", "Restored.")
    } else {
        a.t("삭제했습니다.", "Deleted.")
    }
    .into();
    a.refresh();
    a.persist();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Document, Kind};

    #[test]
    fn latest_report_falls_back_and_undo_restores_the_same_markdown_and_id() -> Result<()> {
        use crate::{
            intelligence::store as intel,
            telegram::{self, store as tg},
        };
        for count in [1, 2] {
            let root = tempfile::tempdir()?;
            let mut db = Database::open(root.path())?;
            let mut daily_ids = Vec::new();
            let mut telegram_ids = Vec::new();
            for index in 1..=count {
                let date = format!("2026-12-0{index}");
                let text = format!(
                    "# 시장 점검 {index}\n\n분석 기준일: {date}\n\n| 종목 | 수익 |\n|---|---|\n| 소재 | {index} |\n\n```echarts\n{{\"series\":[{{\"type\":\"bar\",\"data\":[{index}]}}]}}\n```"
                );
                let batches = intel::stage_daily(
                    &mut db,
                    vec![intel::Input {
                        name: "합성 검사".into(),
                        text: text.clone(),
                        json_only: false,
                    }],
                )?;
                let saved = intel::save_reading(&mut db, &batches)?;
                daily_ids.push((batches[0].clone(), saved.saved[0].clone()));
                let mut entry = tg::Entry::new(text);
                entry.date = date;
                let telegram::Reply::Saved(entry) =
                    telegram::work(&db.conn, telegram::Job::Save(entry))?
                else {
                    anyhow::bail!("Telegram sample was not saved");
                };
                telegram_ids.push(entry.id);
            }
            let (source, daily_id) = &daily_ids[count - 1];
            let telegram_id = &telegram_ids[count - 1];
            let body = intel::detail(&db.conn, daily_id)?.research.body;
            let telegram::Reply::Opened(entry) =
                telegram::work(&db.conn, telegram::Job::Open(telegram_id.clone()))?
            else {
                anyhow::bail!("Telegram sample was not opened");
            };
            let actions = [
                Stored::IntelligenceReports(vec![daily_id.clone()]),
                Stored::Telegram(vec![telegram_id.clone()]),
            ];
            for action in &actions {
                action.apply(&mut db, root.path(), false, &HashSet::new())?;
            }
            assert_eq!(
                crate::intelligence::load_briefing(&db.conn)?.batch,
                if count == 2 {
                    daily_ids[0].0.as_str()
                } else {
                    ""
                }
            );
            assert_eq!(
                tg::listing(&db.conn, &Default::default())?
                    .latest
                    .as_ref()
                    .map(|row| &row.id),
                (count == 2).then(|| &telegram_ids[0])
            );
            for action in &actions {
                action.apply(&mut db, root.path(), true, &HashSet::new())?;
            }
            drop(db);
            let db = Database::open(root.path())?;
            let saved = intel::saved_sources(&db.conn, &Default::default())?;
            assert_eq!(saved.len(), count);
            assert_eq!(&saved[0].batch, source);
            assert_eq!(saved[0].items.as_slice(), std::slice::from_ref(daily_id));
            assert_eq!(intel::detail(&db.conn, daily_id)?.research.body, body);
            let tg = tg::listing(&db.conn, &Default::default())?;
            assert_eq!(tg.rows.len(), count);
            assert_eq!(&tg.latest.unwrap().id, telegram_id);
            let telegram::Reply::Opened(restored) =
                telegram::work(&db.conn, telegram::Job::Open(telegram_id.clone()))?
            else {
                anyhow::bail!("Telegram sample was not reopened");
            };
            assert_eq!(restored.markdown, entry.markdown);
        }
        Ok(())
    }

    #[test]
    fn backup_can_be_undone_from_the_delete_target() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let folder = root.path().join("backups");
        let backup = crate::backup::create(&db, &folder, 10)?;
        let original = backup.path.clone();
        let action = Stored::Backup(backup.path);
        action.apply(&mut db, &folder, false, &HashSet::new())?;
        assert!(!original.exists());
        action
            .undo_target()
            .unwrap()
            .apply(&mut db, &folder, true, &HashSet::new())?;
        crate::backup::verify(&original)?;
        Ok(())
    }

    #[test]
    fn research_batch_trash_is_recoverable_and_draft_cancellation_keeps_saved_reports() -> Result<()>
    {
        use crate::{
            intelligence::store::{self as intel, Filter, Input},
            library::store as library,
        };
        let dir = tempfile::tempdir()?;
        let mut db = Database::open(dir.path())?;
        let original = "# First\n\nMarket note.\n\nEND_REPORT\n\n# Second\n\nPending note.";
        let batches = intel::stage(
            &mut db,
            vec![Input {
                name: "clipboard".into(),
                text: original.into(),
                json_only: false,
            }],
        )?;
        let pending = intel::batch_drafts(&db.conn, &batches[0])?;
        let approval = intel::approve(&mut db, vec![(pending[0].clone(), None)])?;
        let item = &approval.saved[0];
        let before = intel::detail(&db.conn, item)?.research.body;
        let independent = library::Report::new();
        library::save(&mut db, &independent, "별도 라이브러리 리포트")?;
        let action = Stored::IntelligenceReports(vec![item.clone()]);
        action.apply(&mut db, dir.path(), false, &HashSet::new())?;
        assert!(intel::listing(&db.conn, "saved", &Filter::default())?.is_empty());
        assert!(!library::load(&db.conn, &independent.id)?.deleted);
        assert_eq!(intel::original(&db.conn, &pending[0])?, original);
        action.apply(&mut db, dir.path(), false, &HashSet::new())?;
        assert_eq!(intel::detail(&db.conn, item)?.history.len(), 3);
        action.apply(&mut db, dir.path(), true, &HashSet::new())?;
        assert_eq!(
            intel::reading(&db.conn, &batches, None, true)?.rows.len(),
            1
        );
        assert_eq!(intel::detail(&db.conn, item)?.research.body, before);
        assert_eq!(intel::discard_reading(&mut db, &batches)?, 1);
        assert_eq!(intel::discard_reading(&mut db, &batches)?, 0);
        assert_eq!(
            intel::listing(&db.conn, "saved", &Filter::default())?.len(),
            1
        );
        assert_eq!(
            intel::detail(&db.conn, &pending[1])?.row.status,
            "discarded"
        );
        intel::draft_action(&mut db, &pending[1], true)?;
        assert_eq!(
            intel::batch_drafts(&db.conn, &batches[0])?,
            vec![pending[1].clone()]
        );
        db.integrity()?;
        Ok(())
    }

    #[test]
    fn stock_and_attachment_restore_independently_without_losing_history_or_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(dir.path()).unwrap();
        let stock = Stock {
            name: "종목 A".into(),
            ..Stock::default()
        };
        db.save_stock(&stock).unwrap();
        // A second company in a category goes out and back with the first.
        let other = Stock {
            name: "종목 B".into(),
            category: "반도체".into(),
            ..Stock::default()
        };
        db.save_stock(&other).unwrap();
        let mut doc = Document::new(Kind::Review);
        doc.stock_ids.push(stock.id.clone());
        db.save_document(&doc, "원본").unwrap();
        let file = dir.path().join("source.txt");
        std::fs::write(&file, "첨부 내용").unwrap();
        let attachment = db.attach(&doc.id, &file).unwrap();
        let stock_change = Stored::Stocks(vec![stock.id.clone(), other.id.clone()]);
        let attachment_change = Stored::Attachment {
            document: doc.id.clone(),
            id: attachment.id,
        };
        for restore in [false, true] {
            for action in [&stock_change, &attachment_change] {
                action
                    .apply(&mut db, dir.path(), restore, &HashSet::new())
                    .unwrap();
            }
            let stocks = db.stocks().unwrap();
            assert!(stocks.iter().all(|s| s.deleted == !restore));
            assert_eq!(
                stocks.iter().find(|s| s.id == other.id).unwrap().category,
                "반도체"
            );
            let files = db.attachments(&doc.id).unwrap();
            assert_eq!(files[0].deleted, !restore);
            assert_eq!(
                std::fs::read_to_string(dir.path().join("attachments").join(&files[0].stored_name))
                    .unwrap(),
                "첨부 내용"
            );
            let stored = db.document(&doc.id).unwrap();
            assert!(!stored.deleted);
            assert_eq!(stored.stock_ids, doc.stock_ids);
            assert_eq!(db.versions(&doc.id).unwrap().len(), 1);
        }
    }

    #[test]
    fn deleted_templates_stay_deleted_across_restart_and_can_be_restored() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(dir.path()).unwrap();
        let templates = db.templates().unwrap();
        for t in &templates {
            Stored::Template(t.id.clone())
                .apply(&mut db, dir.path(), false, &HashSet::new())
                .unwrap();
        }
        drop(db);
        let mut db = Database::open(dir.path()).unwrap();
        assert!(db.templates().unwrap().is_empty());
        Stored::Template(templates[0].id.clone())
            .apply(&mut db, dir.path(), true, &HashSet::new())
            .unwrap();
        assert_eq!(db.templates().unwrap()[0].body, templates[0].body);
    }
}

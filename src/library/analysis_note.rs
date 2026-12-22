use super::{
    add_note_image_from_dialog, embedded_report, export_note_pdf, flush, job, mark, open_history,
    reset_rich_report, start_review, Atlas,
};
use crate::{document_viewer as viewer, theme};
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Change {
    Edit,
    Append,
    Replace,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Editor {
    report: String,
    original: String,
    text: String,
    change: Change,
    preview: bool,
    #[serde(default)]
    split: bool,
    #[serde(skip)]
    focus_input: bool,
    #[serde(skip)]
    stale: bool,
    #[serde(default = "half")]
    ratio: f32,
    #[serde(skip)]
    confirm_discard: bool,
    #[serde(skip)]
    find: bool,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    replacement: String,
    #[serde(skip)]
    notice: String,
    #[serde(skip)]
    rendered: Option<String>,
}

fn half() -> f32 {
    0.5
}

pub(super) fn start(a: &mut Atlas, paste: bool) {
    let Some(report) = &a.library.report else {
        return;
    };
    if !paste {
        if let Some(mut saved) = viewer::draft_read::<Editor>(&draft_path(&a.root))
            .filter(|saved| saved.report == report.id)
        {
            saved.focus_input = true;
            a.library.analysis_editor = Some(saved);
            return;
        }
    }
    let original = report.analysis.clone();
    let (text, change) = if paste {
        let text = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .unwrap_or_default();
        let change = if original.trim().is_empty() {
            Change::Replace
        } else {
            Change::Append
        };
        (text, change)
    } else {
        (original.clone(), Change::Edit)
    };
    a.library.review = None;
    a.library.analysis_editor = Some(Editor {
        report: report.id.clone(),
        original,
        text,
        change,
        preview: false,
        split: false,
        focus_input: true,
        stale: false,
        ratio: half(),
        confirm_discard: false,
        find: false,
        query: String::new(),
        replacement: String::new(),
        notice: String::new(),
        rendered: None,
    });
}

fn draft_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join("drafts").join("library-reader.draft")
}

pub(super) fn start_split(a: &mut Atlas) {
    start(a, false);
    if let Some(editor) = &mut a.library.analysis_editor {
        editor.split = true;
        editor.preview = false;
    }
}

pub(super) fn toolbar(a: &mut Atlas, ui: &mut egui::Ui) {
    let has_body = !a
        .library
        .report
        .as_ref()
        .unwrap()
        .analysis
        .trim()
        .is_empty();
    let embedded = embedded_report::available() && a.library.embedded.error.is_none();
    let mut menu = None;
    ui.horizontal_wrapped(|ui| {
        if theme::primary(ui, "Markdown 붙여넣기").clicked() {
            start(a, true);
        }
        let edit = if has_body { "편집" } else { "분석 작성" };
        if !embedded && ui.button(edit).clicked() {
            start(a, false);
        }
        if ui.button("버전 기록").clicked() {
            open_history(a, true);
        }
        menu = viewer::reader_actions_button(ui, "분석 도구").inner;
        if !a.library.message.is_empty() {
            ui.weak(&a.library.message);
        }
    });
    if let Some(menu) = menu {
        let _ = viewer::reader_actions_panel(ui, menu, |ui| actions(a, ui));
    }
    ui.add_space(4.);
}

pub(super) fn actions(a: &mut Atlas, ui: &mut egui::Ui) {
    let has_body = a
        .library
        .report
        .as_ref()
        .is_some_and(|report| !report.analysis.trim().is_empty());
    let embedded = embedded_report::available() && a.library.embedded.error.is_none();
    if ui
        .add_enabled(has_body, egui::Button::new("본문 찾기"))
        .clicked()
    {
        if super::premium_reading(a) {
            crate::document_viewer::request_find(ui.ctx());
        } else if embedded {
            a.library.embedded.find();
        } else {
            a.library.view_find = true;
        }
        viewer::close_reader_menu(ui);
    }
    if ui
        .add_enabled(has_body, egui::Button::new("Markdown 복사"))
        .clicked()
    {
        ui.ctx()
            .copy_text(a.library.report.as_ref().unwrap().analysis.clone());
        a.library.message = "Markdown을 복사했습니다.".into();
        viewer::close_reader_menu(ui);
    }
    if ui
        .add_enabled(has_body, egui::Button::new("Markdown 파일 저장"))
        .clicked()
    {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("analysis.md")
            .add_filter("Markdown", &["md"])
            .save_file()
        {
            let body = a.library.report.as_ref().unwrap().analysis.clone();
            job(
                a,
                move |_| Ok(std::fs::write(path, body)?),
                |a, _| a.library.message = "Markdown 파일을 저장했습니다.".into(),
            );
        }
        viewer::close_reader_menu(ui);
    }
    if ui
        .add_enabled(has_body, egui::Button::new("분석 PDF 저장"))
        .clicked()
    {
        if embedded {
            a.library.tab = 1;
            a.library.embedded.mode = embedded_report::Mode::Read;
            a.library.embedded.print_requested = true;
        } else {
            export_note_pdf(a, false);
        }
        viewer::close_reader_menu(ui);
    }
    if ui.button("이미지 추가").clicked() {
        add_note_image_from_dialog(a, false);
        viewer::close_reader_menu(ui);
    }
    ui.separator();
    if ui.button("구조화된 분석 가져오기").clicked() {
        start_review(a);
        viewer::close_reader_menu(ui);
    }
}

fn combined(original: &str, text: &str, change: Change) -> String {
    if change == Change::Append && !original.trim().is_empty() {
        format!("{original}\n\n---\n\n{text}")
    } else {
        text.to_owned()
    }
}

pub(super) fn save_body(a: &mut Atlas, body: String, reason: &str) {
    let Some(report) = &mut a.library.report else {
        return;
    };
    if report.analysis == body {
        return;
    }
    report.analysis = body;
    reset_rich_report(a);
    a.library.embedded.mode = embedded_report::Mode::Read;
    a.library.tab = 1;
    a.library.edit = false;
    a.library.find.clear();
    a.library.view_find = false;
    a.library.section_target = None;
    a.library.message = "분석 저장 중…".into();
    mark(a);
    flush(a, reason);
}

pub(super) fn show_editor(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(mut editor) = a.library.analysis_editor.take() else {
        return;
    };
    let Some(report) = a.library.report.as_ref().filter(|r| r.id == editor.report) else {
        return;
    };
    let id = egui::Id::new(("report-draft", &editor.report));
    let ctx = ui.ctx().clone();
    let size = viewer::Options::from_atlas(a).size;
    let current = report.analysis.clone();
    let paste = editor.change != Change::Edit;
    let mut can_save = false;
    let mut save = false;
    let mut read = false;
    let mut discard = false;
    let mut changed = false;
    let label = if paste {
        "Markdown 붙여넣기"
    } else {
        "Markdown 편집"
    };
    let heading = ui.add(
        egui::Label::new(theme::headline(
            format!("{label} · {}", report.title()),
            22.,
        ))
        .truncate(),
    );
    crate::ui_audit::mark(ui, &heading, label, "heading");
    ui.horizontal_wrapped(|ui| {
        read = ui
            .button("읽기")
            .on_hover_text("초안을 보관하고 저장된 본문 보기")
            .clicked();
        if ui
            .selectable_label(!editor.split && !editor.preview, "편집")
            .clicked()
        {
            editor.preview = false;
            editor.split = false;
            editor.focus_input = true;
        }
        if ui
            .selectable_label(editor.split && !editor.preview, "분할 화면")
            .clicked()
        {
            editor.split = true;
            editor.preview = false;
        }
        if ui.selectable_label(editor.preview, "변경 비교").clicked() {
            editor.preview = !editor.preview;
        }
        viewer::display_control(a, ui);
        ui.separator();
        can_save = !a.desk.ime_preedit
            && if paste {
                !editor.text.trim().is_empty()
            } else {
                editor.text != editor.original
            };
        save = ui
            .add_enabled(can_save, theme::primary_button(ui, "저장"))
            .on_hover_text("Ctrl+S")
            .clicked();
        if ui.button("취소").clicked() {
            if can_save {
                editor.confirm_discard = true;
            } else {
                discard = true;
            }
        }
    });
    if editor.confirm_discard {
        ui.horizontal_wrapped(|ui| {
            ui.label("편집 초안을 삭제하시겠습니까?");
            discard |= ui.button("초안 삭제").clicked();
            if ui.button("계속 편집").clicked() {
                editor.confirm_discard = false;
            }
        });
    }
    if paste && !current.trim().is_empty() {
        ui.horizontal(|ui| {
            changed |= ui
                .selectable_value(&mut editor.change, Change::Append, "뒤에 추가")
                .changed();
            changed |= ui
                .selectable_value(&mut editor.change, Change::Replace, "본문 바꾸기")
                .changed();
        });
    }
    if editor.split && !editor.preview && ui.available_width() >= 660. {
        changed |= ui
            .add(
                egui::Slider::new(&mut editor.ratio, 0.30..=0.70)
                    .step_by(0.02)
                    .text("편집 영역 비율")
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.)),
            )
            .changed();
    }
    let shortcuts = !a.desk.reading_settings && !viewer::overlay_has_keyboard(&ctx);
    let toggle_find =
        shortcuts && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F));
    editor.find |= toggle_find;
    if editor.find && !editor.preview {
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(
                crate::theme::field(&mut editor.query)
                    .hint_text("찾을 문구")
                    .desired_width(140.),
            );
            if toggle_find {
                field.request_focus();
            }
            ui.add(
                crate::theme::field(&mut editor.replacement)
                    .hint_text("바꿀 문구")
                    .desired_width(140.),
            );
            let hits = if editor.query.is_empty() {
                0
            } else {
                editor.text.matches(&editor.query).count()
            };
            ui.weak(format!("{hits}건"));
            if ui
                .add_enabled(hits > 0, egui::Button::new("모두 바꾸기"))
                .clicked()
            {
                let mut cursor =
                    egui::TextEdit::load_state(ui.ctx(), id.with("source")).unwrap_or_default();
                cursor.cursor.set_char_range(None);
                egui::TextEdit::store_state(ui.ctx(), id.with("source"), cursor);
                editor.text = editor.text.replace(&editor.query, &editor.replacement);
                changed = true;
            }
            if viewer::quiet(ui, "닫기").clicked() {
                editor.find = false;
            }
        });
    }
    if editor.stale {
        ui.colored_label(
            ui.visuals().error_fg_color,
            "저장된 본문이 바뀌었습니다. 이 초안을 복사한 뒤 편집기를 다시 여세요.",
        );
    }
    if !editor.notice.is_empty() {
        ui.weak(&editor.notice);
    }
    ui.separator();
    if shortcuts && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        if editor.confirm_discard {
            editor.confirm_discard = false;
        } else if editor.find {
            editor.find = false;
        } else {
            read = true;
        }
    }
    save |= shortcuts
        && can_save
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
    if discard {
        remove_draft(a);
        close_editor(a);
        return;
    }
    if save {
        if editor.change != Change::Append && current != editor.original {
            editor.stale = true;
        } else {
            let body = combined(&current, &editor.text, editor.change);
            let reason = match editor.change {
                Change::Append => "Markdown 추가",
                Change::Replace => "Markdown 붙여넣기",
                Change::Edit => "Markdown 편집",
            };
            save_body(a, body, reason);
            remove_draft(a);
            close_editor(a);
            return;
        }
    }
    if read {
        if can_save {
            if let Err(error) = viewer::draft_write(&draft_path(&a.root), &editor) {
                editor.notice = format!("초안을 저장할 수 없습니다. {error}");
            } else {
                close_editor(a);
                return;
            }
        } else {
            close_editor(a);
            return;
        }
    }
    let width = ui.available_width().max(1.);
    let height = ui.available_height().max(80.);
    if editor.preview {
        egui::ScrollArea::both()
            .id_salt(id.with("changes"))
            .show(ui, |ui| {
                let next = combined(&current, &editor.text, editor.change);
                let changes = similar::TextDiff::from_lines(&current, &next);
                for line in changes
                    .iter_all_changes()
                    .filter(|line| line.tag() != similar::ChangeTag::Equal)
                {
                    let color = match line.tag() {
                        similar::ChangeTag::Insert => ui.visuals().hyperlink_color,
                        _ => ui.visuals().error_fg_color,
                    };
                    ui.monospace(egui::RichText::new(format!("{line}")).color(color));
                }
            });
    } else if editor.split && width >= 660. {
        let left = (width - 13.) * editor.ratio;
        let right = (width - left - 13.).max(1.);
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(left, height), layout, |ui| {
                ui.set_width(left);
                changed |= edit_source(ui, id, &mut editor, size, height);
            });
            ui.separator();
            ui.allocate_ui_with_layout(egui::vec2(right, height), layout, |ui| {
                ui.set_width(right);
                preview(a, ui, id, &current, &mut editor);
            });
        });
    } else {
        let source_height = if editor.split { height * 0.49 } else { height };
        changed |= edit_source(ui, id, &mut editor, size, source_height);
        if editor.split {
            preview(a, ui, id, &current, &mut editor);
        }
    }
    if changed {
        editor.notice = match viewer::draft_write(&draft_path(&a.root), &editor) {
            Ok(()) => "초안을 이 기기에 보관했습니다.".into(),
            Err(error) => format!("초안을 저장할 수 없습니다. {error}"),
        };
    }
    a.library.analysis_editor = Some(editor);
}

fn close_editor(a: &mut Atlas) {
    a.library.tab = 1;
    reset_rich_report(a);
    a.library.embedded.mode = embedded_report::Mode::Read;
}

fn remove_draft(a: &Atlas) {
    if let Err(error) = std::fs::remove_file(draft_path(&a.root)) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(%error, "could not remove completed draft");
        }
    }
}

fn edit_source(
    ui: &mut egui::Ui,
    id: egui::Id,
    editor: &mut Editor,
    size: f32,
    height: f32,
) -> bool {
    egui::ScrollArea::vertical()
        .id_salt(id.with("source-scroll"))
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut layout = |ui: &egui::Ui, text: &str, wrap: f32| {
                let mut job = egui::text::LayoutJob::default();
                let value = text;
                let font_id = egui::FontId::monospace(size);
                let normal = ui.visuals().text_color();
                let accent = ui.visuals().hyperlink_color;
                let muted = ui.visuals().weak_text_color();
                let mut fenced = false;
                let lines = if value.len() > 512 * 1024 {
                    None
                } else {
                    Some(value.split_inclusive('\n'))
                };
                if let Some(lines) = lines {
                    for line in lines {
                        let trimmed = line.trim_start();
                        let fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
                        let color = if fence || trimmed.starts_with('#') {
                            accent
                        } else if fenced || trimmed.starts_with('>') {
                            muted
                        } else {
                            normal
                        };
                        job.append(
                            line,
                            0.,
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color,
                                ..Default::default()
                            },
                        );
                        if fence {
                            fenced = !fenced;
                        }
                    }
                } else {
                    job.append(
                        value,
                        0.,
                        egui::TextFormat {
                            font_id,
                            color: normal,
                            ..Default::default()
                        },
                    );
                }
                job.wrap.max_width = wrap;
                ui.fonts(|fonts| fonts.layout_job(job))
            };
            let response = ui.add(
                egui::TextEdit::multiline(&mut editor.text)
                    .id(id.with("source"))
                    .margin(egui::vec2(12., 8.))
                    .desired_width(f32::INFINITY)
                    .desired_rows(((height - 16.) / (size * 1.25)).max(3.) as usize)
                    .font(egui::FontId::monospace(size))
                    .layouter(&mut layout),
            );
            crate::ui_audit::mark_scrolled(ui, &response, "Markdown 원문", "textbox");
            if std::mem::take(&mut editor.focus_input) {
                response.request_focus();
            }
            response.changed()
        })
        .inner
}

fn preview(a: &mut Atlas, ui: &mut egui::Ui, id: egui::Id, current: &str, editor: &mut Editor) {
    ui.weak("미리보기");
    let body = combined(current, &editor.text, editor.change);
    if embedded_report::available() && a.library.embedded.error.is_none() {
        super::prepare_rich_report(a, ui.ctx());
        a.library.embedded.mode = embedded_report::Mode::Read;
        if editor.rendered.as_deref() != Some(body.as_str()) {
            a.library.embedded.draft(body.clone());
            editor.rendered = Some(body);
        }
        a.library.embedded.reserve(ui);
    } else {
        let options = viewer::Options::from_atlas(a);
        viewer::native_preview(
            ui,
            id.with("preview"),
            &mut a.markdown_cache,
            options,
            &viewer::presentation(&body, true),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        database::Database,
        library::{store, Report},
    };
    use eframe::App;

    #[test]
    fn split_editor_recovers_a_draft_and_control_s_creates_a_revision() {
        let home = tempfile::tempdir().unwrap();
        let mut db = Database::open(home.path()).unwrap();
        let mut report = Report::new();
        let id = report.id.clone();
        let original = "# 원본 분석\n\n기존 기록";
        let updated = "# 원본 분석\n\n수정된 기록";
        report.analysis = original.into();
        store::save(&mut db, &report, "초기").unwrap();
        let report = store::load(&db.conn, &id).unwrap();
        let ctx = egui::Context::default();
        let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
        app.prefs.page = crate::app::Page::Library;
        app.library.tab = 1;
        app.library.report = Some(report);
        start_split(&mut app);
        let editor = app.library.analysis_editor.as_mut().unwrap();
        editor.text = updated.into();
        editor.ratio = 0.62;
        viewer::draft_write(&draft_path(&app.root), editor).unwrap();
        app.library.analysis_editor = None;
        start(&mut app, false);
        let recovered = app.library.analysis_editor.as_ref().unwrap();
        assert_eq!(recovered.text, updated);
        assert!(recovered.split);
        assert_eq!(recovered.ratio, 0.62);
        assert_eq!(app.library.report.as_ref().unwrap().analysis, original);

        let draw = |app: &mut Atlas, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1300., 840.),
                )),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_editor(app, ui));
            });
        };
        draw(&mut app, Vec::new());
        draw(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::S,
                physical_key: Some(egui::Key::S),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert!(app.library.analysis_editor.is_none());
        app.on_exit(None);

        let db = Database::open(home.path()).unwrap();
        assert_eq!(store::load(&db.conn, &id).unwrap().analysis, updated);
        assert_eq!(store::analysis_versions(&db.conn, &id).unwrap().len(), 2);
        assert!(!draft_path(home.path()).exists());
    }

    #[test]
    fn markdown_changes_preserve_report_fields_and_create_reviewable_versions() {
        let home = tempfile::tempdir().unwrap();
        let mut db = Database::open(home.path()).unwrap();
        let mut report = Report::new();
        let id = report.id.clone();
        let original = "# 기존 분석\n\n첫 해석\n";
        report.analysis = original.into();
        store::save(&mut db, &report, "초기").unwrap();
        report.revision = 1;
        report.personal = "계속 유지할 개인 노트".into();
        report
            .meta
            .insert("title".into(), serde_json::json!("최신 리포트 제목"));
        store::save(&mut db, &report, "개인 노트와 제목 수정").unwrap();

        let mut app = Atlas::new(
            &eframe::CreationContext::_new_kittest(egui::Context::default()),
            db,
        );
        app.library.report =
            Some(store::load(&Database::open(home.path()).unwrap().conn, &id).unwrap());
        let markdown = "## 다음 검토\n\n| 지표 | 관찰 |\n|---|---|\n| 매출 | 증가 |\n";
        let appended = combined(original, markdown, Change::Append);
        assert_eq!(appended, format!("{original}\n\n---\n\n{markdown}"));
        save_body(&mut app, appended.clone(), "Markdown 추가");
        save_body(
            &mut app,
            combined(&appended, markdown, Change::Replace),
            "Markdown 붙여넣기",
        );
        save_body(&mut app, original.into(), "분석 본문 복원");
        app.on_exit(None);

        let db = Database::open(home.path()).unwrap();
        let restored = store::load(&db.conn, &id).unwrap();
        assert_eq!(restored.analysis, original);
        assert_eq!(restored.title(), "최신 리포트 제목");
        assert_eq!(restored.personal, "계속 유지할 개인 노트");
        let versions = store::analysis_versions(&db.conn, &id).unwrap();
        let reasons: Vec<_> = versions
            .iter()
            .map(|(_, _, reason)| reason.as_str())
            .collect();
        assert_eq!(
            reasons,
            [
                "분석 본문 복원",
                "Markdown 붙여넣기",
                "Markdown 추가",
                "초기"
            ]
        );
        assert_eq!(
            store::old(&db.conn, &id, versions[1].0).unwrap().analysis,
            markdown
        );
        assert_eq!(
            store::old(&db.conn, &id, versions[2].0).unwrap().analysis,
            appended
        );
    }
}

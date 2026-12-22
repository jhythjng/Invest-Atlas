pub(crate) mod clipboard;
pub(crate) mod outline;
pub(crate) mod reading_size;
pub(crate) mod report_list;
use crate::{
    app::{Atlas, Command},
    domain::{Attachment, Document, Kind},
    knowledge_links,
};
use eframe::egui::{self, RichText};

mod blocks;
pub fn cloned_review(source: &Document) -> Document {
    let mut d = source.clone();
    let new = Document::new(Kind::Review);
    d.id = new.id;
    d.created = new.created;
    d.updated = new.updated;
    d.date = new.date;
    d.deleted = false;
    d.archived = false;
    d.title = format!("{} · 후속 리뷰", source.display_title());
    d
}
const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PREVIEW_PIXELS: u64 = 8_000_000;

pub(crate) fn attachment_image_uri(attachment: &Attachment) -> Option<String> {
    crate::database::validate_id(&attachment.id).ok()?;
    crate::database::validate_id(&attachment.stored_name).ok()?;
    if attachment.bytes > MAX_PREVIEW_BYTES {
        return None;
    }
    let extension = std::path::Path::new(&attachment.name)
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" => Some(format!(
            "bytes://atlas-attachment-{}.{}",
            attachment.id, extension
        )),
        _ => None,
    }
}

pub(crate) fn preview_images(a: &Atlas, d: &Document) -> Vec<(String, Vec<u8>)> {
    use std::io::Read as _;
    a.attachments
        .iter()
        .filter(|file| file.document_id == d.id && !file.deleted)
        .filter_map(|file| attachment_image_uri(file).map(|uri| (file, uri)))
        .filter(|(_, uri)| d.body.contains(uri.as_str()))
        .take(8)
        .filter_map(|(file, uri)| {
            let path = a.root.join("attachments").join(&file.stored_name);
            let mut bytes = Vec::new();
            let source = std::fs::File::open(path).ok()?;
            source
                .take(MAX_PREVIEW_BYTES + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() as u64 > MAX_PREVIEW_BYTES {
                return None;
            }
            let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format()
                .ok()?;
            if !matches!(
                reader.format(),
                Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Bmp)
            ) {
                return None;
            }
            let (width, height) = reader.into_dimensions().ok()?;
            (u64::from(width) * u64::from(height) <= MAX_PREVIEW_PIXELS).then_some((uri, bytes))
        })
        .collect()
}

pub(crate) fn markdown_preview(a: &mut Atlas, ui: &mut egui::Ui, d: &Document) {
    let ctx = ui.ctx();
    let key = egui::Id::new(("attachment-previews", &a.root));
    let existing = ctx
        .data(|data| data.get_temp::<Vec<String>>(key))
        .unwrap_or_default();
    let mut uris = Vec::new();
    if a.attachments.iter().any(|file| {
        file.document_id == d.id
            && !file.deleted
            && attachment_image_uri(file)
                .is_some_and(|uri| d.body.contains(&uri) && !existing.contains(&uri))
    }) {
        for (uri, bytes) in preview_images(a, d) {
            ctx.include_bytes(uri.clone(), bytes);
            uris.push(uri);
        }
    } else {
        uris.extend(
            existing
                .iter()
                .filter(|uri| d.body.contains(uri.as_str()))
                .cloned(),
        );
    }
    for uri in existing.iter().filter(|uri| !uris.contains(uri)) {
        ctx.forget_image(uri);
    }
    ctx.data_mut(|data| data.insert_temp(key, uris));
    ui.scope(|ui| {
        reading_size::apply(ui, a.prefs.layout.size);
        if let Some(target) = knowledge_links::render(ui, &mut a.markdown_cache, &d.body, Some(760))
        {
            knowledge_links::queue_open(ui.ctx(), target);
        }
    });
}

const BLOCKS: &[(&str, &str)] = &[
    ("제목", "## "), ("문단", ""), ("체크리스트", "- [ ] "),
    ("표", "| 항목 | 값 |\n| --- | --- |\n|  |  |"),
    ("인용문", "> "), ("링크", "[제목](https://)"), ("구분선", "---"),
    ("객관적 사실", "### 객관적 사실\n"), ("개인적 해석", "### 개인적 해석\n"),
    ("미래 예측", "### 미래 예측\n"), ("투자 가설", "### 투자 가설\n"),
    ("반대 증거", "### 반대 증거\n"), ("위험 요인", "### 위험 요인\n"),
    ("실적 추정", "### 실적 추정\n| 연도 | 매출 | 순이익 | 단위 | 근거 |\n| --- | --- | --- | --- | --- |\n|  |  |  |  |  |"),
    ("밸류에이션", "### 밸류에이션\n| 기준일 | 평가 방법 | 적정 가치 | 단위 | 근거 |\n| --- | --- | --- | --- | --- |\n|  |  |  |  |  |"), ("시나리오 분석", "### 시나리오 분석\n| 시나리오 | 확률 (%) | 예상 수익률 (%) | 전제 |\n| --- | --- | --- | --- |\n| 기준 |  |  |  |"),
    ("추적 지표", "### 추적 지표\n| 날짜 | 지표 | 값 | 단위 | 출처 |\n| --- | --- | --- | --- | --- |\n|  |  |  |  |  |"), ("다음 확인 사항", "### 다음 확인 사항\n"),
    ("최종 투자 판단", "### 최종 투자 판단\n"),
];

fn byte_index(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(index, _)| index)
}

fn replace_selection(
    ctx: &egui::Context,
    id: egui::Id,
    body: &mut String,
    range: std::ops::Range<usize>,
    replacement: &str,
) {
    use egui::text::{CCursor, CCursorRange};
    let cursor = range.start + replacement.chars().count();
    let bytes = byte_index(body, range.start)..byte_index(body, range.end);
    body.replace_range(bytes, replacement);
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
    state.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}

#[cfg(windows)]
pub(crate) fn clipboard_bitmap() -> Option<Vec<u8>> {
    clipboard_win::get_clipboard::<Vec<u8>, _>(clipboard_win::formats::Bitmap)
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

#[cfg(windows)]
pub(crate) fn image_paste_shortcut(ctx: &egui::Context) -> bool {
    let released = ctx.input(|input| {
        input.events.iter().any(|event| matches!(
            event,
            egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. } if modifiers.ctrl
        ))
    });
    released
        && clipboard_win::get_clipboard_string()
            .unwrap_or_default()
            .is_empty()
}

pub fn body(a: &mut Atlas, ui: &mut egui::Ui, d: &mut Document) {
    if a.desk.block_edit && !a.focus {
        blocks::edit(a, ui, d);
        knowledge_links::outgoing(a, ui, d);
        return;
    }
    let id = egui::Id::new(("writing-body", &d.id));
    let popup_id = id.with("block-menu");
    let popup_selection = popup_id.with("selected");
    let (mut index, mut confirm, mut moved) = (0_usize, false, false);
    if !a.desk.ime_preedit && ui.memory(|memory| memory.is_popup_open(popup_id)) {
        index = ui.data(|data| data.get_temp(popup_selection)).unwrap_or(0);
        ui.input_mut(|input| {
            let plain = egui::Modifiers::NONE;
            if input.consume_key(plain, egui::Key::ArrowDown) {
                index = (index + 1) % BLOCKS.len();
                moved = true;
            }
            if input.consume_key(plain, egui::Key::ArrowUp) {
                index = (index + BLOCKS.len() - 1) % BLOCKS.len();
                moved = true;
            }
            confirm = input.consume_key(plain, egui::Key::Enter);
        });
        ui.data_mut(|data| data.insert_temp(popup_selection, index));
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            confirm = false;
            ui.memory_mut(|memory| memory.close_popup());
        }
    }
    let font = egui::FontId::proportional(a.prefs.layout.size);
    let line_height = font.size * a.prefs.layout.line_spacing;
    let mut layout = |ui: &egui::Ui, text: &str, width: f32| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            font.clone(),
            ui.visuals().text_color(),
            width,
        );
        job.sections[0].format.line_height = Some(line_height);
        ui.fonts(|fonts| fonts.layout_job(job))
    };
    let output = egui::TextEdit::multiline(&mut d.body)
        .id(id)
        .font(font.clone())
        .layouter(&mut layout)
        .frame(false)
        .desired_width(f32::INFINITY)
        .desired_rows(if ui.ctx().screen_rect().height() < 500. {
            4
        } else if a.focus {
            22
        } else if d.kind == Kind::Review {
            7
        } else {
            12
        })
        .hint_text("기록을 시작하세요…")
        .show(ui);
    crate::ui_audit::mark_scrolled(ui, &output.response, "기록 본문 입력", "textbox");
    if a.desk.focus_body {
        output.response.request_focus();
        a.desk.focus_body = false;
    }
    if a.desk.ime_preedit {
        knowledge_links::picker(a, ui.ctx(), d);
        return;
    }
    if let Some(selection) = output.cursor_range {
        let start = selection
            .primary
            .ccursor
            .index
            .min(selection.secondary.ccursor.index);
        let end = selection
            .primary
            .ccursor
            .index
            .max(selection.secondary.ccursor.index);
        let caret_byte = byte_index(&d.body, end);
        if start == end && output.response.has_focus() && output.response.changed() {
            if let Some(range) = knowledge_links::typed_trigger(&d.body, end) {
                knowledge_links::start_picker(ui.ctx(), d, range);
            }
        }
        let slash_only = start == end
            && d.body[..caret_byte].rsplit('\n').next() == Some("/")
            && d.body[caret_byte..].split('\n').next() == Some("");
        if output.response.has_focus() && output.response.changed() && slash_only {
            index = 0;
            ui.data_mut(|data| data.insert_temp(popup_selection, 0_usize));
            ui.memory_mut(|memory| memory.open_popup(popup_id));
        } else if !slash_only && ui.memory(|memory| memory.is_popup_open(popup_id)) {
            ui.memory_mut(|memory| memory.close_popup());
        }
        if start < end && output.response.has_focus() {
            let anchor = output.galley_pos
                + output
                    .galley
                    .pos_from_cursor(&selection.primary)
                    .left_top()
                    .to_vec2();
            egui::Area::new(id.with("selection-tools"))
                .order(egui::Order::Foreground)
                .fixed_pos(anchor + egui::vec2(0., -35.))
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (label, marker) in [("굵게", "**"), ("기울임", "_"), ("코드", "`")]
                            {
                                if ui.small_button(label).clicked() {
                                    let selected = &d.body
                                        [byte_index(&d.body, start)..byte_index(&d.body, end)];
                                    let replacement = format!("{marker}{selected}{marker}");
                                    replace_selection(
                                        ui.ctx(),
                                        id,
                                        &mut d.body,
                                        start..end,
                                        &replacement,
                                    );
                                    break;
                                }
                            }
                            if ui.small_button(a.t("연결", "Link")).clicked() {
                                knowledge_links::start_picker(ui.ctx(), d, start..end);
                            }
                        });
                    });
                });
        }
        let mut anchor = output.response.clone();
        let caret = output.galley.pos_from_cursor(&selection.primary);
        anchor.rect = caret.translate(output.galley_pos.to_vec2());
        let mut picked = confirm.then_some(index);
        egui::popup::popup_below_widget(
            ui,
            popup_id,
            &anchor,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(210.);
                egui::ScrollArea::vertical()
                    .max_height(340.)
                    .show(ui, |ui| {
                        for (row, (label, _)) in BLOCKS.iter().enumerate() {
                            let response = ui.selectable_label(row == index, *label);
                            if row == index && moved {
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                            if response.clicked() {
                                picked = Some(row);
                            }
                        }
                    });
            },
        );
        if let Some(row) = picked {
            if slash_only {
                replace_selection(ui.ctx(), id, &mut d.body, end - 1..end, BLOCKS[row].1);
            }
            ui.memory_mut(|memory| memory.close_popup());
        }
    }
    if let Some((range, link)) = knowledge_links::picker(a, ui.ctx(), d) {
        replace_selection(ui.ctx(), id, &mut d.body, range, &link);
    }
    knowledge_links::outgoing(a, ui, d);
}
pub fn find(a: &mut Atlas, ui: &mut egui::Ui, d: &Document) {
    if !a.desk.find {
        return;
    }
    ui.horizontal(|ui| {
        ui.add(
            crate::theme::field(&mut a.editor_find)
                .id(egui::Id::new("find-text"))
                .hint_text("본문 검색"),
        );
        if a.editor_find.is_empty() {
            return;
        }
        let count = d.body.matches(&a.editor_find).count();
        ui.small(format!("{count}개"));
        if ui.button("다음 일치").clicked() && count > 0 {
            let id = egui::Id::new(("writing-body", &d.id));
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let start = state.cursor.char_range().map_or(0, |r| r.primary.index);
            let matches: Vec<_> = d
                .body
                .match_indices(&a.editor_find)
                .map(|(pos, _)| d.body[..pos].chars().count())
                .collect();
            let pos = matches
                .iter()
                .copied()
                .find(|n| *n >= start)
                .unwrap_or(matches[0]);
            use egui::text::{CCursor, CCursorRange};
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(pos),
                CCursor::new(pos + a.editor_find.chars().count()),
            )));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            a.desk.read = false;
            a.desk.block_edit = false;
        }
    });
}
pub fn toolbar(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    d: &mut Document,
) -> (bool, bool, bool, bool, bool) {
    if d.kind == Kind::Decision {
        return decision_toolbar(a, ui, d);
    }
    let compact = ui.available_width() < 740.;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 30.;
        let close = ui.button(a.t("‹ 목록", "‹ Back to list")).clicked();
        let save_label = a.t("저장", "Save");
        let save = ui
            .add_enabled(
                !d.deleted && !a.desk.read && !a.desk.ime_preedit && (a.dirty || a.save_failed),
                crate::theme::primary_button(ui, save_label),
            )
            .on_hover_text(a.prefs.layout.shortcuts.get(2).map_or("", String::as_str));
        crate::ui_audit::mark(ui, &save, save_label, "button");
        let save = save.clicked();
        let remove = if d.deleted {
            crate::deletion::text_button(ui, a.prefs.english, true)
        } else {
            ui.add_enabled_ui(!a.is_journal_draft(&d.id), |ui| {
                crate::deletion::post_button(ui, a.prefs.english, None)
            })
            .inner
        };
        if remove.clicked() {
            crate::deletion::doc(a, &d.id, d.display_title(), d.deleted);
        }
        if ui.available_width() < 440. {
            ui.menu_button(
                if a.desk.read {
                    a.t("읽기", "Read")
                } else if a.desk.block_edit {
                    a.t("블록 편집", "Blocks")
                } else {
                    a.t("본문 편집", "Text")
                },
                |ui| document_modes(a, ui),
            );
        } else {
            document_modes(a, ui);
        }
        if !a.desk.read
            && !a.desk.block_edit
            && ui
                .selectable_label(a.preview, a.t("미리보기", "Preview"))
                .on_hover_text(a.t(
                    "본문 옆에 Markdown 미리보기 표시",
                    "Show rendered Markdown beside the editor",
                ))
                .clicked()
        {
            a.preview = !a.preview;
        }
        if d.kind == Kind::Review {
            let options = [
                a.t("빠른 리뷰", "Quick review"),
                a.t("정기 리뷰", "Routine review"),
                a.t("심층 리뷰", "In-depth review"),
            ];
            egui::ComboBox::from_id_salt(("review-mode", &d.id))
                .selected_text(
                    options
                        .get(a.desk.review_mode)
                        .copied()
                        .unwrap_or(options[0]),
                )
                .show_ui(ui, |ui| {
                    for (index, mode) in options.into_iter().enumerate() {
                        ui.selectable_value(&mut a.desk.review_mode, index, mode);
                    }
                })
                .response
                .on_hover_text(a.t("리뷰에 표시할 항목 선택", "Choose a review layout"));
        }
        ui.separator();
        let mut attach = false;
        if !compact {
            document_find_button(a, ui);
            attach = attachment_menu(a, ui);
        }
        let menu_label = a.t("더보기 ▼", "More ▼");
        let (_, history, duplicate) = ui
            .menu_button(menu_label, |ui| {
                if compact {
                    if document_find_button(a, ui) {
                        ui.close_menu();
                    }
                    attach = attachment_menu(a, ui);
                    ui.separator();
                }
                document_menu(a, ui, d)
            })
            .inner
            .unwrap_or_default();
        (close, save, history, attach, duplicate)
    })
    .inner
}

fn document_find_button(a: &mut Atlas, ui: &mut egui::Ui) -> bool {
    let shortcut = a.prefs.layout.shortcuts.get(3).map_or("", String::as_str);
    let clicked = ui
        .selectable_label(a.desk.find, a.t("본문 찾기", "Find in document"))
        .on_hover_text(shortcut)
        .clicked();
    if clicked {
        a.desk.find = !a.desk.find;
        if a.desk.find {
            ui.memory_mut(|memory| memory.request_focus(egui::Id::new("find-text")));
        }
    }
    clicked
}

fn decision_toolbar(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    document: &mut Document,
) -> (bool, bool, bool, bool, bool) {
    ui.horizontal_wrapped(|ui| {
        let close = ui.button(a.t("‹ 판단 목록", "‹ Decisions")).clicked();
        if ui
            .button(a.t("질문지 편집", "Edit questionnaire"))
            .clicked()
        {
            let action = document
                .decision_process
                .as_ref()
                .and_then(|process| process.action);
            crate::questionnaire_editor::open(a, ui.ctx(), action);
        }
        let mut attach = false;
        let (save, history, duplicate) = ui
            .menu_button(a.t("더보기", "More"), |ui| {
                let read = if a.desk.read {
                    a.t("판단 편집", "Edit decision")
                } else {
                    a.t("읽기", "Read")
                };
                if ui.button(read).clicked() {
                    a.desk.read = !a.desk.read;
                    ui.close_menu();
                }
                if ui.button(a.t("관련 자료", "Related research")).clicked() {
                    a.desk.compact_inspector = true;
                    ui.close_menu();
                }
                attach = attachment_menu(a, ui);
                ui.menu_button(a.t("메모 도구", "Note tools"), |ui| {
                    let blocks = a.t("블록 메모", "Block notes");
                    let preview = a.t("미리보기", "Preview");
                    crate::theme::check(ui, &mut a.desk.block_edit, blocks);
                    crate::theme::check(ui, &mut a.preview, preview);
                    if ui.button(a.t("본문 찾기", "Find in notes")).clicked() {
                        a.desk.find = true;
                        ui.memory_mut(|memory| memory.request_focus(egui::Id::new("find-text")));
                        ui.close_menu();
                    }
                });
                let result = document_menu(a, ui, document);
                if crate::deletion::button(ui, a.prefs.english, document.deleted).clicked() {
                    crate::deletion::doc(
                        a,
                        &document.id,
                        document.display_title(),
                        document.deleted,
                    );
                    ui.close_menu();
                }
                result
            })
            .inner
            .unwrap_or_default();
        (close, save, history, attach, duplicate)
    })
    .inner
}

fn document_modes(a: &mut Atlas, ui: &mut egui::Ui) {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(7.)
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for (read, blocks, name) in [
                    (false, false, a.t("본문 편집", "Text")),
                    (false, true, a.t("블록 편집", "Blocks")),
                    (true, false, a.t("읽기", "Read")),
                ] {
                    let selected = a.desk.read == read && (read || a.desk.block_edit == blocks);
                    if ui.selectable_label(selected, name).clicked() {
                        a.desk.read = read;
                        if !read {
                            a.desk.block_edit = blocks;
                        }
                    }
                }
            });
        });
}

fn attachment_menu(a: &mut Atlas, ui: &mut egui::Ui) -> bool {
    ui.menu_button(a.t("첨부 ▼", "Attach ▼"), |ui| {
        ui.set_min_width(210.);
        let file = ui.button(a.t("파일 첨부", "Attach a file")).clicked();
        let image = ui
            .add_enabled(
                cfg!(windows),
                egui::Button::new(a.t("클립보드 이미지 첨부", "Paste an image")),
            )
            .on_disabled_hover_text(a.t("Windows에서 사용할 수 있습니다.", "Available on Windows."))
            .clicked();
        if a.attachments.iter().any(|attachment| !attachment.deleted) {
            ui.separator();
            ui.menu_button(a.t("첨부 관리", "Manage attachments"), |ui| {
                for attachment in a
                    .attachments
                    .clone()
                    .into_iter()
                    .filter(|attachment| !attachment.deleted)
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&attachment.name);
                        if crate::deletion::button(ui, a.prefs.english, false).clicked() {
                            crate::deletion::ask(
                                a,
                                crate::deletion::Target::Stored(
                                    crate::deletion::Stored::Attachment {
                                        document: attachment.document_id,
                                        id: attachment.id,
                                    },
                                ),
                                attachment.name,
                                false,
                            );
                            ui.close_menu();
                        }
                    });
                }
            });
        }
        if image {
            a.desk.paste_image = true;
        }
        if file || image {
            ui.close_menu();
        }
        file
    })
    .inner
    .unwrap_or(false)
}

fn menu_section(ui: &mut egui::Ui, title: &str) {
    ui.label(crate::theme::headline(title, 12.).weak());
}

fn document_menu(a: &mut Atlas, ui: &mut egui::Ui, d: &mut Document) -> (bool, bool, bool) {
    ui.set_min_width(246.);
    menu_section(ui, a.t("문서 작업", "Document"));
    if ui
        .add_enabled(
            !d.deleted,
            egui::Button::new(a.t("내부 링크 삽입", "Insert internal link")),
        )
        .on_hover_text(a.t(
            "본문에 [[ 를 입력해도 열립니다.",
            "Type [[ in the editor to open the picker.",
        ))
        .clicked()
    {
        let end = d.body.chars().count();
        let mut range = end..end;
        if !a.desk.read && !a.desk.block_edit {
            let id = egui::Id::new(("writing-body", &d.id));
            if let Some(selection) =
                egui::TextEdit::load_state(ui.ctx(), id).and_then(|state| state.cursor.char_range())
            {
                range = selection.primary.index.min(selection.secondary.index)
                    ..selection.primary.index.max(selection.secondary.index);
            }
        }
        knowledge_links::start_picker(ui.ctx(), d, range);
        a.desk.read = false;
        a.desk.block_edit = false;
        ui.close_menu();
    }
    let save_shortcut = a.prefs.layout.shortcuts.get(2).map_or("", String::as_str);
    let save = d.kind == Kind::Decision
        && ui
            .add(egui::Button::new(a.t("지금 저장", "Save now")).shortcut_text(save_shortcut))
            .clicked();
    let history = ui.button(a.t("버전 및 비교", "Version history")).clicked();
    let other_documents = a
        .prefs
        .layout
        .document_tabs
        .iter()
        .filter(|tab| tab.id != d.id && !a.desk.deleted_documents.contains(&tab.id))
        .map(|tab| (tab.id.clone(), tab.title.clone()))
        .collect::<Vec<_>>();
    if !other_documents.is_empty() {
        ui.menu_button(
            a.t("오른쪽에 다른 기록 열기", "Read another document alongside"),
            |ui| {
                for (id, title) in other_documents {
                    if ui.button(title).clicked() {
                        a.flush("분할 보기 전 저장");
                        a.send(Command::LoadSplit(id));
                        ui.close_menu();
                    }
                }
            },
        );
    }
    let duplicate = d.kind == Kind::Review
        && ui
            .button(a.t("복제하여 새 리뷰 작성", "Duplicate as a new review"))
            .clicked();
    if ui
        .add(egui::Button::new(a.t("집중 작성", "Focus mode")).shortcut_text("Ctrl+Shift+Enter"))
        .clicked()
    {
        a.focus = true;
        ui.close_menu();
    }

    ui.separator();
    menu_section(ui, a.t("정리", "Organize"));
    let favorite = a
        .prefs
        .layout
        .doc_favorites
        .iter()
        .any(|entry| entry.0 == d.id);
    let stored = !a.is_journal_draft(&d.id);
    if ui
        .add_enabled(
            stored,
            egui::Button::new(if favorite {
                a.t("즐겨찾기에서 제거", "Remove from favorites")
            } else {
                a.t("즐겨찾기에 추가", "Add to favorites")
            }),
        )
        .clicked()
    {
        a.prefs.layout.doc_favorites.retain(|entry| entry.0 != d.id);
        if !favorite {
            a.prefs
                .layout
                .doc_favorites
                .push((d.id.clone(), d.kind, d.display_title().into()));
        }
        a.persist();
        ui.close_menu();
    }
    if stored && !a.prefs.layout.folders.is_empty() {
        ui.menu_button(
            a.t("컬렉션에 추가 / 제거", "Add to or remove from collections"),
            |ui| {
                let mut changed = false;
                for folder in &mut a.prefs.layout.folders {
                    let mut present = folder.docs.iter().any(|entry| entry.0 == d.id);
                    if crate::theme::check(ui, &mut present, &folder.name).changed() {
                        folder.docs.retain(|entry| entry.0 != d.id);
                        if present {
                            folder
                                .docs
                                .push((d.id.clone(), d.kind, d.display_title().into()));
                        }
                        changed = true;
                    }
                }
                if changed {
                    a.persist();
                }
            },
        );
    }
    if !d.deleted
        && ui
            .button(if d.archived {
                a.t("보관 해제", "Unarchive")
            } else {
                a.t("문서 보관", "Archive document")
            })
            .clicked()
    {
        d.archived = !d.archived;
        ui.close_menu();
    }

    ui.separator();
    menu_section(ui, a.t("내보내기", "Export"));
    if ui
        .button(a.t("Markdown 문서 내보내기", "Export Markdown document"))
        .clicked()
    {
        ui.close_menu();
        export_markdown(a, "research.md", &d.markdown());
    }
    if ui
        .button(a.t("Markdown 본문만 내보내기", "Export Markdown body"))
        .clicked()
    {
        ui.close_menu();
        export_markdown(a, "research-body.md", &d.body);
    }
    if ui
        .button(a.t("AI 검토용 복사", "Copy for AI review"))
        .clicked()
    {
        ui.ctx().copy_text(crate::integrations::review_packet(d));
        ui.close_menu();
    }

    if save || history || duplicate {
        ui.close_menu();
    }
    (save, history, duplicate)
}

fn export_markdown(a: &mut Atlas, file_name: &str, contents: &str) {
    if let Some(path) = rfd::FileDialog::new().set_file_name(file_name).save_file() {
        if let Err(error) = std::fs::write(path, contents) {
            a.error = Some(error.to_string());
        }
    }
}

pub fn questions(a: &Atlas, ui: &mut egui::Ui, d: &mut Document) {
    ui.menu_button(
        a.t("질문·서식 삽입 ▼", "Insert template or formatting ▼"),
        |ui| {
            ui.set_min_width(215.);
            menu_section(ui, a.t("서식", "Formatting"));
            for (name, body) in [
                (a.t("체크리스트", "Checklist"), "- [ ] "),
                (a.t("표", "Table"), "| 항목 | 값 |\n| --- | --- |\n|  |  |"),
                (a.t("소제목", "Subheading"), "## "),
                (a.t("강조", "Emphasis"), "**강조**"),
            ] {
                if ui.button(name).clicked() {
                    d.body.push_str("\n\n");
                    d.body.push_str(body);
                    ui.close_menu();
                }
            }
            if !a.templates.is_empty() {
                ui.separator();
                menu_section(ui, a.t("질문지", "Templates"));
            }
            for t in &a.templates {
                ui.menu_button(&t.name, |ui| {
                    if ui.button(a.t("전체 삽입", "Insert all")).clicked() {
                        d.body.push_str("\n\n");
                        d.body.push_str(&t.body);
                        ui.close_menu();
                    }
                    for q in t.body.lines().filter_map(|line| line.strip_prefix("- ")) {
                        if ui.button(q).clicked() {
                            d.body.push_str(&format!("\n\n### {q}\n"));
                            ui.close_menu();
                        }
                    }
                });
            }
        },
    );
}
pub fn decision(ui: &mut egui::Ui, d: &mut Document) -> bool {
    for (label, value) in [
        ("기존 투자 가설", &mut d.thesis_at_review),
        ("새롭게 확인된 사실", &mut d.facts),
        ("이전 판단 대비 변화", &mut d.interpretation),
        ("미래 기업가치 변화", &mut d.decision_at_review),
        ("반대 논거", &mut d.counter),
        ("포트폴리오 위험", &mut d.next),
        ("감정 상태", &mut d.mood),
    ] {
        ui.add_space(12.);
        ui.label(RichText::new(label).size(17.));
        ui.add(
            egui::TextEdit::multiline(value)
                .frame(false)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text("내용 추가"),
        );
    }
    ui.add_space(12.);
    ui.label(RichText::new("최종 투자 결정").size(17.));
    egui::ComboBox::from_id_salt("final-decision")
        .selected_text(if d.status.is_empty() {
            "선택"
        } else {
            &d.status
        })
        .show_ui(ui, |ui| {
            for status in [
                "매수",
                "추가 매수",
                "보유",
                "일부 매도",
                "전량 매도",
                "판단 보류",
            ] {
                ui.selectable_value(&mut d.status, status.into(), status);
            }
        });
    let valid_date = chrono::NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").is_ok();
    if d.status.trim().is_empty() || !valid_date {
        ui.weak("최종 결정과 유효한 작성일을 입력하면 확정할 수 있습니다.");
    }
    ui.add_enabled(
        !d.status.trim().is_empty() && valid_date,
        egui::Button::new("판단 확정"),
    )
    .on_hover_text("현재 내용과 수치를 수정 이력에 스냅샷으로 저장합니다.")
    .clicked()
}
pub fn attach_inputs(a: &mut Atlas, ctx: &egui::Context) {
    if a.removal.is_some() {
        return;
    }
    if a.desk.quick {
        return;
    }
    if a.selected.is_none() {
        return;
    }
    for path in ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect::<Vec<_>>()
    }) {
        a.attach_file(path);
    }
    #[cfg(windows)]
    {
        let id = a.selected.clone().unwrap();
        if a.desk.paste_image || image_paste_shortcut(ctx) {
            if let Some(bytes) = clipboard_bitmap() {
                a.flush("이미지 첨부 전 저장");
                let draft = a.attachment_draft(&id);
                a.send(Command::Image(id, bytes, draft));
            } else if a.desk.paste_image {
                a.error = Some("클립보드에 이미지가 없습니다.".into());
            }
        }
    }
    a.desk.paste_image = false;
}

pub fn section_summary(s: &crate::domain::Section, related: &[Document], updated: &str) -> String {
    let prior = related
        .iter()
        .find(|d| d.kind == Kind::Review)
        .and_then(|d| d.sections.iter().find(|item| item.name == s.name))
        .and_then(|item| item.score);
    let rating = |v: Option<f64>| v.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
    let delta = s
        .score
        .zip(prior)
        .map(|(new, old)| format!(" · Δ {:+.1}", new - old))
        .unwrap_or_default();
    format!(
        "{}    {} / 10    이전 {}{}    ·    {}",
        s.name,
        rating(s.score),
        rating(prior),
        delta,
        if s.modified.is_empty() {
            crate::domain::local_day(updated)
        } else {
            crate::domain::local_day(&s.modified)
        }
    )
}

#[cfg(test)]
mod tests {
    use super::attachment_image_uri;
    use crate::domain::Attachment;

    #[test]
    fn inline_attachment_rejects_paths_and_unsupported_files() {
        let mut file = Attachment {
            deleted: false,
            id: "id-1".into(),
            document_id: "doc-1".into(),
            name: "차트.PNG".into(),
            stored_name: "stored-1".into(),
            bytes: 1000,
        };
        assert_eq!(
            attachment_image_uri(&file).as_deref(),
            Some("bytes://atlas-attachment-id-1.png")
        );
        file.name = "보고서.pdf".into();
        assert!(attachment_image_uri(&file).is_none());
        file.name = "차트.png".into();
        file.stored_name = "../other-file".into();
        assert!(attachment_image_uri(&file).is_none());
    }
}

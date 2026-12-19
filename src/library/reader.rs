use super::{pdf, store::file_path, view::job};
use crate::app::Atlas;
use eframe::egui;
use rusqlite::params;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::mpsc,
};
type Key = (String, i32, u32);
type RenderResult = (Key, Result<egui::ColorImage, String>);
#[derive(Default)]
pub struct Reader {
    pub(super) annotations: super::annotations::Panel,
    pub page: i32,
    zoom: f32,
    scroll_page: i32,
    fit: bool,
    single_page: bool,
    tools: bool,
    search_visible: bool,
    search_focus: bool,
    scroll_width: f32,
    scroll_offset: f32,
    text: String,
    page_loaded: i32,
    search: String,
    searched: bool,
    hits: Vec<i32>,
    cache: VecDeque<(Key, egui::TextureHandle)>,
    waiting: Option<mpsc::Receiver<RenderResult>>,
    errors: BTreeMap<Key, String>,
}
fn image(a: &mut Atlas, ui: &mut egui::Ui, n: i32, width: f32) {
    let Some(hash) = a.library.report.as_ref().and_then(|r| r.hash.clone()) else {
        return;
    };
    let reader = &mut a.library.reader;
    if let Some(result) = reader.waiting.as_ref().and_then(|rx| rx.try_recv().ok()) {
        reader.waiting = None;
        let (key, img) = result;
        match img {
            Ok(im) => {
                let texture = ui.ctx().load_texture(
                    format!("pdf-{}-{}-{}", key.0, key.1, key.2),
                    im,
                    egui::TextureOptions::LINEAR,
                );
                reader.cache.push_back((key, texture));
                if reader.cache.len() > 16 {
                    reader.cache.pop_front();
                }
            }
            Err(e) => {
                reader.errors.insert(key, e);
            }
        }
    }
    let px = ((width * ui.ctx().pixels_per_point() / 32.)
        .round()
        .clamp(3., 75.) as u32)
        * 32;
    let key = (hash.clone(), n, px);
    if let Some((_, t)) = reader.cache.iter().find(|(k, _)| k == &key) {
        let ratio = t.size()[1] as f32 / t.size()[0] as f32;
        ui.image((t.id(), egui::vec2(width, width * ratio)));
    } else if let Some(err) = reader.errors.get(&key) {
        ui.label(err);
    } else {
        if reader.waiting.is_none() {
            let Ok(path) = file_path(&a.root, &hash) else {
                return;
            };
            let (tx, rx) = mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = pdf::render(&path, n, px).map_err(|e| e.to_string());
                let _ = tx.send((key, result));
                ctx.request_repaint();
            });
            reader.waiting = Some(rx);
        }
        ui.spinner();
    }
}
impl Reader {
    #[cfg(feature = "ui-audit")]
    pub(super) fn audit_rendered(&self) -> bool {
        !self.cache.is_empty() && self.errors.is_empty()
    }

    pub(super) fn open_search(&mut self) {
        self.search_visible = true;
        self.search_focus = true;
    }
}

pub fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(report) = a.library.report.as_ref() else {
        return;
    };
    let Some(hash) = report.hash.clone() else {
        ui.label("연결된 PDF가 없습니다.");
        return;
    };
    let id = report.id.clone();
    let pages = a.library.file.pages;
    if pages <= 0 {
        ui.weak("표시할 PDF 페이지가 없습니다.");
        return;
    }
    let read = &mut a.library.reader;
    read.page = read.page.clamp(1, pages);
    if read.zoom == 0. {
        read.zoom = 1.;
    }
    let can_navigate = !ui.ctx().wants_keyboard_input();
    if can_navigate {
        ui.input_mut(|i| {
            use egui::{Key, Modifiers};
            if i.consume_key(Modifiers::NONE, Key::PageUp) {
                read.page = (read.page - 1).max(1);
            }
            if i.consume_key(Modifiers::NONE, Key::PageDown) {
                read.page = (read.page + 1).min(pages);
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(read.page > 1, egui::Button::new("‹").small())
            .on_hover_text("이전 페이지 · PgUp")
            .clicked()
        {
            read.page -= 1;
        }
        ui.add(egui::DragValue::new(&mut read.page).range(1..=pages));
        ui.weak(format!("/ {pages}"));
        if ui
            .add_enabled(read.page < pages, egui::Button::new("›").small())
            .on_hover_text("다음 페이지 · PgDn")
            .clicked()
        {
            read.page += 1;
        }
        ui.separator();
        for (label, delta) in [("−", -0.2), ("＋", 0.2)] {
            if ui.small_button(label).clicked() {
                read.fit = false;
                read.zoom = (read.zoom + delta).clamp(0.2, 4.);
            }
        }
        let mode = if read.fit {
            "전체 페이지".into()
        } else if (read.zoom - 1.).abs() < f32::EPSILON {
            "폭 맞춤".into()
        } else {
            format!("폭의 {:.0}%", 100. * read.zoom)
        };
        ui.menu_button(mode, |ui| {
            if ui.button("폭 맞춤").clicked() {
                read.zoom = 1.;
                read.fit = false;
                ui.close_menu();
            }
            if ui.button("전체 페이지").clicked() {
                read.fit = true;
                read.single_page = true;
                ui.close_menu();
            }
            ui.separator();
            ui.selectable_value(&mut read.single_page, false, "연속 스크롤");
            ui.selectable_value(&mut read.single_page, true, "한 페이지");
            if !read.single_page {
                read.fit = false;
            }
        });
        if ui
            .selectable_label(read.search_visible, "검색")
            .on_hover_text("PDF 본문 검색 · Ctrl+F")
            .clicked()
        {
            if read.search_visible {
                read.search_visible = false;
            } else {
                read.open_search();
            }
        }
        ui.toggle_value(&mut read.tools, "페이지 도구");
    });
    if a.library.reader.search_visible {
        pdf_search(a, ui, &id, &hash);
    }
    let page = a.library.reader.page.clamp(1, pages);
    if page != a.library.reader.page_loaded {
        a.library.reader.page_loaded = page;
        a.library.reader.text.clear();
        a.library.quote.clear();
        let h = hash.clone();
        let source = id.clone();
        let expected = id.clone();
        job(
            a,
            move |db| {
                db.conn.execute(
                    "UPDATE research_reports SET last_page=? WHERE id=?",
                    params![page, source],
                )?;
                use rusqlite::OptionalExtension;
                Ok(db
                    .conn
                    .query_row(
                        "SELECT text FROM research_pages WHERE hash=? AND page=?",
                        params![h, page],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?
                    .unwrap_or_default())
            },
            move |a, value| {
                if a.prefs.library.selected == expected && a.library.reader.page_loaded == page {
                    a.library.reader.text = value;
                }
            },
        );
    }
    if a.library.reader.tools {
        if ui.available_width() >= 900. {
            egui::SidePanel::right("pdf-page-tools")
                .exact_width(280.)
                .show_inside(ui, |ui| page_tools(a, ui, &id, page));
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show_inside(ui, |ui| canvas(a, ui, page, pages));
            return;
        }
        let mut show_tools = true;
        egui::Window::new("페이지 도구")
            .id(egui::Id::new(("pdf-page-tools-window", &id)))
            .default_width(300.)
            .default_height(370.)
            .open(&mut show_tools)
            .show(ui.ctx(), |ui| page_tools(a, ui, &id, page));
        a.library.reader.tools = show_tools;
    }
    canvas(a, ui, page, pages);
}

fn pdf_search(a: &mut Atlas, ui: &mut egui::Ui, report: &str, hash: &str) {
    let reader = &mut a.library.reader;
    let submit = ui
        .horizontal_wrapped(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut reader.search)
                    .desired_width(205.)
                    .hint_text("PDF 본문 검색"),
            );
            if std::mem::take(&mut reader.search_focus) {
                edit.request_focus();
            }
            if edit.changed() {
                reader.hits.clear();
                reader.searched = false;
            }
            let submit = ui.button("찾기").clicked()
                || (edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if reader.searched {
                ui.menu_button(format!("{}쪽 일치", reader.hits.len()), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            for &page in &reader.hits {
                                if ui.button(format!("{page}쪽")).clicked() {
                                    reader.page = page;
                                    ui.close_menu();
                                }
                            }
                        });
                });
            }
            submit
        })
        .inner;
    if submit && !reader.search.trim().is_empty() {
        let query = reader.search.trim().to_owned();
        let expected = query.clone();
        let hash = hash.to_owned();
        let report = report.to_owned();
        job(
            a,
            move |db| {
                let mut st = db.conn.prepare("SELECT page FROM research_pages WHERE hash=?1 AND instr(lower(text),lower(?2))>0 ORDER BY page")?;
                let matches = st.query_map(params![hash, query], |row| row.get(0))?;
                Ok(matches.collect::<rusqlite::Result<Vec<i32>>>()?)
            },
            move |a, hits| {
                let reader = &mut a.library.reader;
                if a.prefs.library.selected == report && reader.search.trim() == expected {
                    if let Some(&page) = hits.first() {
                        reader.page = page;
                    }
                    reader.searched = true;
                    reader.hits = hits;
                }
            },
        );
    }
}

fn page_tools(a: &mut Atlas, ui: &mut egui::Ui, id: &str, page: i32) {
    egui::ScrollArea::vertical()
        .id_salt(("pdf-tools-scroll", id))
        .show(ui, |ui| {
            if let Some(hash) = a.library.report.as_ref().and_then(|r| r.hash.clone()) {
                if ui.button("기본 PDF 앱에서 열기").clicked() {
                    job(a, move |db| external(&db.root, &hash), |_, _| {});
                }
            }
            if !a.library.file.outline.is_empty() {
                ui.collapsing("목차", |ui| {
                    for (name, target) in &a.library.file.outline {
                        if ui.link(name).clicked() {
                            a.library.reader.page = *target;
                        }
                    }
                });
            }
            if a.library.file.pages > 1 {
                ui.collapsing("주변 페이지", |ui| {
                    let last = a.library.file.pages;
                    ui.horizontal_top(|ui| {
                        for target in (page - 1).max(1)..=(page + 1).min(last) {
                            ui.vertical(|ui| {
                                image(a, ui, target, 64.);
                                if ui
                                    .selectable_label(target == page, format!("{target}쪽"))
                                    .clicked()
                                {
                                    a.library.reader.page = target;
                                }
                            });
                        }
                    });
                });
            }
            super::annotations::show(a, ui, id, page);
            ui.collapsing("텍스트 선택 · 인용", |ui| {
                let read = &mut a.library.reader;
                if read.text.trim().is_empty() {
                    ui.weak("추출된 텍스트 없음");
                } else {
                    if ui.small_button("페이지 텍스트 복사").clicked() {
                        ui.ctx().copy_text(read.text.clone());
                    }
                    let mut text = read.text.as_str();
                    let selection = egui::TextEdit::multiline(&mut text)
                        .desired_width(ui.available_width())
                        .desired_rows(6)
                        .show(ui);
                    if let Some(range) = selection.cursor_range {
                        let chars = range.as_sorted_char_range();
                        if !chars.is_empty() {
                            a.library.quote =
                                text.chars().skip(chars.start).take(chars.len()).collect();
                        }
                    }
                }
                ui.text_edit_multiline(&mut a.library.quote);
                if ui.small_button("이 페이지를 연구 노트에 인용").clicked() {
                    a.library.tab = 7;
                }
            });
        });
}

fn page_size(sizes: &[(f32, f32)], index: usize) -> (f32, f32) {
    sizes
        .get(index)
        .copied()
        .filter(|(w, h)| w.is_finite() && *w > 0. && h.is_finite() && *h > 0.)
        .unwrap_or((595., 842.))
}

fn canvas(a: &mut Atlas, ui: &mut egui::Ui, page: i32, pages: i32) {
    let layout_width = ui.available_width();
    let width = (layout_width - 22.).clamp(100., 1500.);
    let read = &a.library.reader;
    let (pw, ph) = page_size(&a.library.file.sizes, (page - 1) as usize);
    let w = if read.fit {
        ((ui.available_height() - 22.) * pw / ph).clamp(24., width)
    } else {
        width * read.zoom
    };
    let left = ((layout_width - w - 12.) * 0.5).max(0.);
    if !read.single_page {
        let pages = pages as usize;
        let mut offsets = Vec::with_capacity(pages + 1);
        offsets.push(0.);
        for index in 0..pages {
            let (pw, ph) = page_size(&a.library.file.sizes, index);
            offsets.push(offsets[index] + w * ph / pw + 24.);
        }
        let mut scroll = egui::ScrollArea::both()
            .id_salt(("pdf-continuous", &a.prefs.library.selected))
            .auto_shrink([false, false]);
        if read.scroll_page != page || (read.scroll_width - w).abs() >= 1. {
            scroll = scroll.vertical_scroll_offset(offsets[(page - 1) as usize]);
        }
        let requested = read.scroll_page != page;
        let previous_offset = read.scroll_offset;
        let output = scroll.show_viewport(ui, |ui, v| {
            let top = offsets
                .partition_point(|n| *n <= v.min.y)
                .saturating_sub(1)
                .min(pages - 1);
            let end = offsets.partition_point(|n| *n < v.max.y).min(pages);
            let start = ui.min_rect().min;
            ui.set_min_size(egui::vec2(left + w, offsets[pages]));
            for i in top..end {
                let rect = egui::Rect::from_min_size(
                    start + egui::vec2(left, offsets[i]),
                    egui::vec2(w, offsets[i + 1] - offsets[i]),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    image(a, ui, i as i32 + 1, w);
                });
            }
            top as i32 + 1
        });
        // A short trailing page can share the viewport with the previous page.
        if !requested && (previous_offset - output.state.offset.y).abs() >= 0.5 {
            a.library.reader.page = output.inner;
        }
        a.library.reader.scroll_page = a.library.reader.page;
        a.library.reader.scroll_width = w;
        a.library.reader.scroll_offset = output.state.offset.y;
    } else {
        a.library.reader.scroll_page = 0;
        egui::ScrollArea::both()
            .id_salt(("pdf-view", page))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(left);
                    image(a, ui, page, w);
                });
            });
    }
}

pub(crate) fn external(root: &std::path::Path, hash: &str) -> anyhow::Result<()> {
    let src = file_path(root, hash)?;
    let dir = root.join("cache").join("pdf-open");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{hash}.pdf"));
    if !path.exists() || crate::backup::digest(&path)? != hash {
        let tmp = tempfile::NamedTempFile::new_in(&dir)?;
        std::fs::copy(src, tmp.path())?;
        tmp.persist(&path)?;
    }
    open_with_system(&path).map_err(|_| anyhow::anyhow!("기본 PDF 앱을 열 수 없습니다."))
}

/// Opens a file in its default app, or a folder in the file manager.
pub(crate) fn open_with_system(path: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: usize,
                op: *const u16,
                file: *const u16,
                args: *const u16,
                dir: *const u16,
                show: i32,
            ) -> isize;
        }
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let n = std::ptr::null();
        let status = unsafe { ShellExecuteW(0, n, path.as_ptr(), n, n, 1) };
        anyhow::ensure!(status > 32, "기본 앱으로 열 수 없습니다.");
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

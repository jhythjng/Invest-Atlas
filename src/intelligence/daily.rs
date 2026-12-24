use super::{
    briefing::{self, Briefing},
    model::MAX_SOURCE,
    store::{self, Filter, Input, Reading, SavedSource},
};
use crate::document_viewer as viewer;
use crate::telegram::store::Field;
use crate::{
    app::{Atlas, Page},
    database::Database,
    deletion,
    library::{
        embedded_report::{self, Host, Message},
        rich_report::{self, ReportSource, Session},
        view as library,
    },
    page_kit, theme,
    writing::{
        clipboard::{Paste, PasteShortcut},
        outline::Outline,
        report_list::{self, cell},
    },
};
use anyhow::{ensure, Result};
use eframe::egui;
use egui_commonmark::CommonMarkCache;
use std::{collections::BTreeSet, path::PathBuf};

const SEARCH_IDS: [&str; 2] = ["daily-research-query", "daily-research-company"];

#[derive(Default)]
pub(super) struct Daily {
    filter: Filter,
    last_filter: Option<Filter>,
    rows: Vec<SavedSource>,
    briefing: Option<Briefing>,
    checked: BTreeSet<String>,
    industries: Vec<String>,
    related: Vec<store::Related>,
    busy: bool,
    info: String,
    paste_shortcut: PasteShortcut,
    pending_paste: Option<String>,
    web_paste: bool,
    reader: Option<Reader>,
    host: Host,
    cache: CommonMarkCache,
    prompt_open: bool,
    initialized: bool,
    edit: Option<Edit>,
    history: Option<viewer::History>,
    edit_focus: bool,
    edit_preview: viewer::DraftPreview,
    origin_edit: Option<(String, crate::hub::store::Origin)>,
    /// 미리보기 초안 한 건의 연결 제안(초안 ID, 체크 상태와 함께). 읽는 중이면 `None`.
    suggest: Option<(String, Option<crate::hub::suggest::Checked>)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Edit {
    item: String,
    batch: String,
    revision: String,
    text: String,
    split: bool,
}

fn draft_path(root: &std::path::Path) -> PathBuf {
    root.join("drafts").join("daily-reader.draft")
}

fn clear_draft(root: &std::path::Path) {
    if let Err(error) = std::fs::remove_file(draft_path(root)) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(%error, "could not remove daily research editing draft");
        }
    }
}

struct Reader {
    batches: Vec<String>,
    reading: Reading,
    importing: bool,
    selected: Option<String>,
    source: Option<String>,
    session: Option<Session>,
    native: Option<Outline>,
}
impl Daily {
    pub(super) fn reading(&self) -> bool {
        self.reader.is_some()
    }
    pub(super) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub(super) fn premium_reading(&self) -> bool {
        self.edit.is_none()
            && self
                .reader
                .as_ref()
                .is_some_and(|r| !r.importing && r.source.is_none())
    }
    pub(super) fn return_home(&mut self) {
        self.reader = None;
        self.edit = None;
        self.edit_preview = Default::default();
        self.host.reset();
    }
    pub(super) fn invalidate(&mut self) {
        self.last_filter = None;
        self.briefing = None;
        self.checked.clear();
    }
    pub(super) fn reports_changed(&mut self, ids: &[String], restored: bool) -> bool {
        self.invalidate();
        if restored {
            self.info = "리포트 삭제를 취소했습니다.".into();
            return false;
        }
        self.rows
            .retain(|row| !row.items.iter().any(|id| ids.contains(id)));
        let closed = self.reader.as_ref().is_some_and(|reader| {
            reader
                .reading
                .rows
                .iter()
                .any(|(row, _)| ids.contains(&row.id))
        });
        if closed {
            self.return_home();
        }
        self.info = "리포트를 삭제했습니다.".into();
        closed
    }

    pub(super) fn sync(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        visible: bool,
        options: viewer::Options,
    ) {
        let url = self
            .reader
            .as_ref()
            .and_then(|r| {
                if self.edit.as_ref().is_some_and(|edit| edit.split) {
                    self.edit_preview.session()
                } else {
                    r.session.as_ref()
                }
            })
            .map(Session::embedded_url);
        self.host
            .sync(ctx, frame, url.as_deref(), !visible, options);
    }

    pub(super) fn export(&self) -> Option<rich_report::Export> {
        self.reader
            .as_ref()?
            .session
            .as_ref()?
            .exports
            .try_recv()
            .ok()
    }

    pub(super) fn poll(
        &mut self,
        ctx: &egui::Context,
        active: bool,
        layout: &mut crate::workspace::Layout,
    ) -> (bool, bool) {
        let crate::workspace::Layout {
            reader: prefs,
            size,
            ..
        } = layout;
        let mut exit_fullscreen = false;
        let mut changed = false;
        self.web_paste = false;
        for message in self.host.poll(ctx) {
            match message {
                Message::Follow { url } => library::follow_report_link(ctx, &url),
                Message::Error { message } => self.host.error = Some(message),
                Message::Search => self.host.find(),
                Message::Outline { visible } => changed |= prefs.set_outline(visible),
                Message::Scroll { y } => {
                    if let Some(reader) = self.reader.as_ref().filter(|reader| !reader.importing) {
                        changed |= prefs.remember(&reader.key(), y);
                    }
                }
                Message::Paste if active => self.web_paste = true,
                Message::ExitFullscreen if active => exit_fullscreen = true,
                Message::Zoom { step } if active && self.premium_reading() => {
                    changed |= viewer::adjust_size(size, f32::from(step))
                }
                _ => {}
            }
        }
        (exit_fullscreen, changed)
    }
}

impl Reader {
    fn key(&self) -> String {
        format!(
            "daily:{}:{}",
            self.batches.join(","),
            self.selected.as_deref().unwrap_or_default()
        )
    }

    fn current(&self) -> Option<&(store::Item, super::model::Research)> {
        self.reading
            .rows
            .iter()
            .find(|(row, _)| self.selected.as_ref() == Some(&row.id))
            .or(match self.reading.rows.as_slice() {
                [one] => Some(one),
                _ => None,
            })
    }

    fn byline(&self) -> (&str, &str, &str) {
        self.current().map_or(("", "", ""), |(row, data)| {
            (
                &row.date,
                data.extra
                    .get("author")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(&data.provider),
                data.extra
                    .get("source")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
            )
        })
    }

    fn title(&self) -> &str {
        if self.selected.is_some() {
            self.current()
                .map_or("리서치", |(row, _)| row.title.as_str())
        } else if self.batches.len() == 1 {
            self.reading
                .rows
                .first()
                .map_or("리서치", |(row, _)| row.title.as_str())
        } else if self.importing {
            "리서치 미리보기"
        } else {
            "일간 리서치"
        }
    }
}
fn request<T: Send + 'static>(
    a: &Atlas,
    d: &mut Daily,
    work: impl FnOnce(&mut Database) -> Result<T> + Send + 'static,
    apply: impl FnOnce(&mut Atlas, T) + Send + 'static,
) {
    if d.busy {
        return;
    }
    d.busy = true;
    library::job(
        a,
        move |db| Ok(work(db).map_err(|e| format!("{e:#}"))),
        move |a, result| {
            a.intelligence.daily.busy = false;
            match result {
                Ok(value) => apply(a, value),
                Err(error) => a.intelligence.daily.info = error,
            }
        },
    );
}

pub(super) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut d = std::mem::take(&mut a.intelligence.daily);
    if !d.initialized {
        d.initialized = true;
        d.filter.clone_from(&a.prefs.layout.reader.daily_filter);
        d.edit = viewer::draft_read(&draft_path(&a.root));
        if let Some(edit) = &d.edit {
            let batch = edit.batch.clone();
            let item = edit.item.clone();
            open_saved(a, &mut d, batch, Some(item));
        } else if let Some(batch) = a.prefs.layout.reader.last_daily.clone() {
            open_saved(a, &mut d, batch, None);
        }
    }
    if a.material_import.is_none()
        && d.edit.is_none()
        && d.reader.as_ref().is_none_or(|reader| reader.importing)
    {
        handle_paste(a, &mut d, ui.ctx());
    }
    let mut switch = None;
    if d.reader.is_some() {
        read(a, &mut d, ui);
    } else {
        theme::constrain(ui, report_list::MAX_WIDTH);
        switch = home_header(a, &mut d, ui);
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
        egui::ScrollArea::vertical()
            .id_salt("daily-home")
            .auto_shrink([false, false])
            .show(ui, |ui| home(a, &mut d, ui));
    }
    if d.history.as_mut().is_some_and(|history| history.show(ui)) {
        d.history = None;
    }
    a.intelligence.daily = d;
    if let Some(page) = switch {
        a.navigate(page);
    }
}

fn clipboard_text(d: &mut Daily) -> Option<String> {
    match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
        Ok(text) => Some(text),
        Err(_) => {
            d.info =
                "클립보드에서 텍스트를 읽을 수 없습니다. 리서치를 다시 복사하거나 파일을 여세요."
                    .into();
            None
        }
    }
}

fn handle_paste(a: &Atlas, d: &mut Daily, ctx: &egui::Context) {
    let web_paste = std::mem::take(&mut d.web_paste);
    if a.removal.is_some()
        || a.error.is_some()
        || a.palette
        || a.desk.quick
        || a.desk.reading_settings
        || viewer::overlay_has_keyboard(ctx)
    {
        d.paste_shortcut.delivered = false;
        return;
    }
    let paste = ctx.input_mut(|input| d.paste_shortcut.take(input));
    if let Some(paste) = paste.or(web_paste.then_some(Paste::Clipboard)) {
        if d.reader.as_ref().is_some_and(|r| r.importing) {
            d.info = "현재 리서치를 저장하거나 가져오기 취소한 뒤 새 리서치를 붙여넣으세요.".into();
            return;
        }
        let text = match paste {
            Paste::Text(text) => Some(text),
            Paste::Clipboard => clipboard_text(d),
        };
        if let Some(text) = text {
            let search_focused = d.reader.is_none()
                && ctx.memory(|m| SEARCH_IDS.iter().any(|id| m.has_focus(egui::Id::new(id))));
            if search_focused && !is_report_paste(&text) {
                ctx.input_mut(|input| input.events.push(egui::Event::Paste(text)));
            } else {
                d.pending_paste = Some(text);
            }
        }
    }
    if !d.busy {
        if let Some(text) = d.pending_paste.take() {
            stage_text(a, d, text);
        }
    }
}

fn is_report_paste(text: &str) -> bool {
    let text = text.trim();
    text.contains(['\n', '\r']) || text.starts_with("# ") || text.starts_with("```")
}

/// Page heading with the one upload button and the less used tools. Returns
/// the page a menu entry asks for.
fn home_header(a: &mut Atlas, d: &mut Daily, ui: &mut egui::Ui) -> Option<Page> {
    let english = a.prefs.english;
    let mut page = None;
    page_kit::header(
        ui,
        if english {
            "INBOX · GLOBAL RESEARCH"
        } else {
            "수집함 · 해외 리서치"
        },
        if english {
            "Global Intelligence"
        } else {
            "글로벌 인텔리전스"
        },
        if english {
            "Add research, press Ctrl+V or drop Markdown, JSON or text files here to review it and file it by date, industry and company."
        } else {
            "＋ 글 올리기, Ctrl+V 붙여넣기나 파일 끌어다 놓기로 리서치를 올리면 검토 후 날짜·산업·기업별로 정리합니다."
        },
        |ui| {
            ui.menu_button("더보기", |ui| {
                if ui
                    .button(if d.prompt_open {
                        "AI 프롬프트 닫기"
                    } else {
                        "AI 프롬프트"
                    })
                    .clicked()
                {
                    d.prompt_open = !d.prompt_open;
                    ui.close_menu();
                }
                if ui.button("승인 대기 자료").clicked() {
                    page = Some(Page::ResearchInbox);
                    ui.close_menu();
                }
                if ui.button("연구 도구").clicked() {
                    a.intelligence.advanced = true;
                    ui.close_menu();
                }
            });
            let label = if english {
                "＋ Add research"
            } else {
                "＋ 글 올리기"
            };
            let add = theme::new_record(ui, label, !d.busy);
            crate::ui_audit::mark(ui, &add, label, "button");
            if add.clicked() {
                crate::import_material::open_upload(a);
            }
            if d.busy {
                ui.spinner();
            }
        },
    );
    page
}

fn home(a: &mut Atlas, d: &mut Daily, ui: &mut egui::Ui) {
    if !d.busy && a.material_import.is_none() {
        let dropped = ui
            .ctx()
            .input(|i| i.raw.dropped_files.clone())
            .into_iter()
            .filter_map(|f| f.path)
            .collect::<Vec<_>>();
        if !dropped.is_empty() {
            stage_files(a, d, dropped);
        }
    }
    if d.prompt_open {
        prompt_panel(d, ui);
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    }
    notice(d, ui);
    let mut chosen = dashboard(a.prefs.english, d, ui);
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    let count = (d.filter.offset == 0 && !d.rows.is_empty()).then(|| {
        if d.rows.len() > 100 {
            "100건 이상".to_owned()
        } else {
            format!("{}건", d.rows.len())
        }
    });
    let (checked, busy) = (d.checked.len(), d.busy);
    let mut delete = false;
    page_kit::list(
        ui,
        "저장된 리서치",
        count.as_deref(),
        |ui| {
            delete = checked > 0
                && ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(
                            egui::RichText::new(format!("선택 삭제 · {checked}"))
                                .color(ui.visuals().error_fg_color),
                        ),
                    )
                    .clicked();
        },
        |ui| saved_list(a, d, ui, &mut chosen),
    );
    if delete {
        let ids = d
            .rows
            .iter()
            .filter(|row| d.checked.contains(&row.batch))
            .flat_map(|row| row.items.iter().cloned())
            .collect();
        ask_delete(a, ids, format!("선택한 리서치 {}건", d.checked.len()));
    }
    if let Some(batch) = chosen {
        open_saved(a, d, batch, None);
    }
    if !d.busy && d.last_filter.as_ref() != Some(&d.filter) {
        let filter = d.filter.clone();
        let needs_briefing = d.briefing.is_none();
        let order = a.prefs.layout.reader.daily_order;
        d.last_filter = Some(filter.clone());
        request(
            a,
            d,
            move |db| {
                Ok((
                    store::saved_sources_ordered(&db.conn, &filter, order)?,
                    store::industries(&db.conn)?
                        .into_iter()
                        .map(|(p, _)| p)
                        .collect(),
                    store::unified(&db.conn, &filter.query)?,
                    needs_briefing
                        .then(|| briefing::load(&db.conn))
                        .transpose()?,
                ))
            },
            |a, (rows, industries, related, briefing)| {
                let d = &mut a.intelligence.daily;
                d.rows = rows;
                d.industries = industries;
                d.related = related;
                if let Some(briefing) = briefing {
                    d.briefing = Some(briefing);
                }
            },
        );
    }
}

/// Filters, column captions and rows of the saved research list.
fn saved_list(a: &mut Atlas, d: &mut Daily, ui: &mut egui::Ui, chosen: &mut Option<String>) {
    let old = d.filter.clone();
    ui.horizontal_wrapped(|ui| {
        // Leave room for the two menus and the company field so the
        // filters stay on one line in a 900-wide window.
        page_kit::search(
            ui,
            &mut d.filter.query,
            "제목 · 본문 · 기업 검색",
            egui::Id::new(SEARCH_IDS[0]),
            440.,
        );
        egui::ComboBox::from_id_salt("daily-period")
            .selected_text(match d.filter.days {
                7 => "최근 7일",
                30 => "최근 30일",
                90 => "최근 90일",
                _ => "전체 기간",
            })
            .show_ui(ui, |ui| {
                for (days, label) in [
                    (0, "전체 기간"),
                    (7, "최근 7일"),
                    (30, "최근 30일"),
                    (90, "최근 90일"),
                ] {
                    ui.selectable_value(&mut d.filter.days, days, label);
                }
            });
        egui::ComboBox::from_id_salt("daily-industry")
            .selected_text(if d.filter.industry.is_empty() {
                "모든 산업"
            } else {
                &d.filter.industry
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut d.filter.industry, String::new(), "모든 산업");
                for path in &d.industries {
                    ui.selectable_value(&mut d.filter.industry, path.clone(), path);
                }
            });
        ui.add(
            crate::theme::field(&mut d.filter.company)
                .id(egui::Id::new(SEARCH_IDS[1]))
                .hint_text("기업명·종목코드")
                .desired_width(150.),
        );
    });
    if old != d.filter {
        d.filter.offset = 0;
        d.checked.clear();
        a.prefs.layout.reader.daily_filter.clone_from(&d.filter);
        a.persist();
    }
    ui.add_space(4.);
    let previous_order = a.prefs.layout.reader.daily_order;
    let spacing = ui.spacing().item_spacing.x;
    let widths = report_list::widths(
        ui.available_width() - 93. - spacing * 6.,
        a.prefs.layout.reader.list_title_width,
    );
    page_kit::columns(ui, |ui| {
        ui.add_space(25. + spacing);
        let order = &mut a.prefs.layout.reader.daily_order;
        for (index, (width, label)) in widths.into_iter().zip(report_list::LABELS).enumerate() {
            cell(ui, width, |ui| {
                if let Some(field) = [Field::Date, Field::Title, Field::Channel].get(index) {
                    if report_list::sort_header(ui, label, order.field == *field, order.descending)
                        .clicked()
                    {
                        order.descending = order.field != *field && *field == Field::Date
                            || order.field == *field && !order.descending;
                        order.field = *field;
                        d.filter.offset = 0;
                        d.last_filter = None;
                        d.checked.clear();
                    }
                } else {
                    report_list::plain_header(ui, label);
                }
            });
        }
    });
    if previous_order != a.prefs.layout.reader.daily_order {
        a.persist();
    }
    ui.add_space(2.);
    if d.rows.is_empty() {
        let unfiltered = Filter {
            offset: d.filter.offset,
            ..Filter::default()
        } == d.filter;
        if d.busy {
            page_kit::list_empty(ui, "리서치를 불러오는 중…", "");
        } else if unfiltered {
            page_kit::list_empty(
                ui,
                "아직 저장된 리서치가 없습니다.",
                "위쪽 ＋ 글 올리기, Ctrl+V 붙여넣기나 파일 끌어다 놓기로 올립니다.",
            );
        } else {
            page_kit::list_empty(
                ui,
                "조건에 맞는 리서치가 없습니다.",
                "검색어나 기간 · 산업 필터를 바꿔 보세요.",
            );
        }
    }
    for (index, item) in d.rows.iter().take(100).enumerate() {
        if index > 0 {
            page_kit::rule(ui);
        }
        page_kit::row(ui, |ui| {
            cell(ui, 25., |ui| {
                let mut checked = d.checked.contains(&item.batch);
                if ui
                    .push_id(&item.batch, |ui| {
                        ui.add_enabled(!d.busy, crate::theme::Check::new(&mut checked, ""))
                            .on_hover_text("리서치 선택")
                            .changed()
                    })
                    .inner
                {
                    if checked {
                        d.checked.insert(item.batch.clone());
                    } else {
                        d.checked.remove(&item.batch);
                    }
                }
            });
            cell(ui, widths[0], |ui| report_list::text(ui, &item.date));
            cell(ui, widths[1], |ui| {
                let response = ui
                    .add(
                        egui::Button::new(egui::RichText::new(&item.title).strong())
                            .frame(false)
                            .truncate(),
                    )
                    .on_hover_text(&item.title)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                crate::ui_audit::mark_scrolled(ui, &response, &item.title, "link");
                if response.clicked() {
                    *chosen = Some(item.batch.clone());
                }
            });
            cell(ui, widths[2], |ui| report_list::text(ui, &item.author));
            cell(ui, widths[3], |ui| report_list::text(ui, &item.source));
            // From the right edge, so the buttons end where the list does.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .push_id(("delete", &item.batch), |ui| {
                        ui.add_enabled_ui(!d.busy && !a.removal_pending, |ui| {
                            deletion::post_button(ui, a.prefs.english, Some(&item.title)).clicked()
                        })
                        .inner
                    })
                    .inner
                {
                    ask_delete(a, item.items.clone(), item.title.clone());
                }
                ui.push_id(&item.batch, |ui| {
                    viewer::favorite(a, ui, &format!("daily:{}", item.batch))
                });
            });
        });
    }
    if !d.related.is_empty() {
        ui.add_space(6.);
        ui.collapsing("관련 자료", |ui| {
            for r in &d.related {
                if ui.link(format!("{} · {}", r.kind, r.title)).clicked() {
                    match r.kind.as_str() {
                        "종목" => crate::workspace::open_stock(a, &r.id),
                        "산업" => d.filter.industry.clone_from(&r.id),
                        "기업" => d.filter.company.clone_from(&r.title),
                        _ => {
                            a.navigate(Page::Search);
                            a.open(r.id.clone());
                        }
                    }
                }
            }
        });
    }
    if d.filter.offset > 0 || d.rows.len() > 100 {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(d.filter.offset > 0, egui::Button::new("‹ 이전"))
                .clicked()
            {
                d.filter.offset = d.filter.offset.saturating_sub(100);
                d.checked.clear();
            }
            if ui
                .add_enabled(d.rows.len() > 100, egui::Button::new("다음 ›"))
                .clicked()
            {
                d.filter.offset += 100;
                d.checked.clear();
            }
        });
    }
}

/// The newest saved research as a card, or the first-run hint when nothing
/// is saved yet. Returns the batch to open when its title was clicked.
fn dashboard(english: bool, d: &Daily, ui: &mut egui::Ui) -> Option<String> {
    let Some(briefing) = d.briefing.as_ref() else {
        ui.weak("최신 리서치를 불러오는 중…");
        return None;
    };
    if briefing.date.is_empty() {
        page_kit::empty(
            ui,
            "아직 정리된 리서치가 없습니다",
            "해외 리서치 Markdown·JSON·TXT를 Ctrl+V로 붙여넣거나 파일을 이 화면에 끌어다 놓으세요. 검토 화면에서 확인한 뒤 저장하면 여기에 최신 리서치가 표시됩니다.",
        );
        return None;
    }
    let byline = [&briefing.date, &briefing.author]
        .into_iter()
        .filter(|text| !text.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("  ·  ");
    // In a short window the saved list matters more than the excerpts: show
    // only the latest title so the first saved rows stay on screen.
    let screen = ui.ctx().screen_rect().height();
    let topics = if screen < 700. {
        0
    } else if ui.available_height() < 520. {
        2
    } else {
        4
    };
    let open = page_kit::latest(
        ui,
        "최신 리서치",
        &briefing.title,
        &byline,
        english,
        |ui| {
            if topics > 0 {
                viewer::summary(
                    ui,
                    briefing
                        .topics
                        .iter()
                        .flatten()
                        .filter(|excerpt| excerpt.batch == briefing.batch)
                        .take(topics)
                        .map(|excerpt| (excerpt.heading.clone(), excerpt.text.clone())),
                );
            }
        },
    );
    open.then(|| briefing.batch.clone())
}

pub(crate) fn import_text(a: &mut Atlas, text: String) {
    a.navigate(Page::Intelligence);
    a.intelligence.advanced = false;
    let mut daily = std::mem::take(&mut a.intelligence.daily);
    daily.initialized = true;
    stage_text(a, &mut daily, text);
    a.intelligence.daily = daily;
}

/// Opens daily research and stages files for review, as dropping them does.
pub(crate) fn import_files(a: &mut Atlas, paths: Vec<PathBuf>) {
    a.navigate(Page::Intelligence);
    a.intelligence.advanced = false;
    let mut daily = std::mem::take(&mut a.intelligence.daily);
    daily.initialized = true;
    stage_files(a, &mut daily, paths);
    a.intelligence.daily = daily;
}

fn stage_text(a: &Atlas, d: &mut Daily, text: String) {
    if text.trim().is_empty() || text.len() > MAX_SOURCE {
        d.info = "비어 있지 않은 리서치 텍스트를 12 MiB 이내로 가져오세요.".into();
        return;
    }
    request(
        a,
        d,
        move |db| {
            stage(
                db,
                vec![Input {
                    name: "클립보드 리서치".into(),
                    text,
                    json_only: false,
                }],
            )
        },
        staged,
    );
}
fn stage_files(a: &Atlas, d: &mut Daily, paths: Vec<PathBuf>) {
    request(
        a,
        d,
        move |db| stage(db, super::view::read_inputs(paths)?),
        staged,
    );
}
fn stage(db: &mut Database, inputs: Vec<Input>) -> Result<(Vec<String>, Reading)> {
    let mut batches = store::stage_daily(db, inputs)?;
    let mut seen = std::collections::BTreeSet::new();
    batches.retain(|key| seen.insert(key.clone()));
    let reading = store::reading(&db.conn, &batches, None, false)?;
    ensure!(
        !reading.rows.is_empty(),
        "같은 원문으로 가져온 리포트가 삭제된 상태입니다."
    );
    Ok((batches, reading))
}
fn staged(a: &mut Atlas, (batches, reading): (Vec<String>, Reading)) {
    let d = &mut a.intelligence.daily;
    d.pending_paste = None;
    let importing = reading.rows.iter().any(|(row, _)| row.status == "draft");
    d.info = if importing {
        String::new()
    } else {
        "이미 저장됨 · 같은 리서치를 다시 만들지 않고 저장된 글을 열었습니다.".into()
    };
    d.reader = Some(Reader {
        batches,
        reading,
        importing,
        selected: None,
        source: None,
        session: None,
        native: None,
    });
    d.host.reset();
}
pub(super) fn open_saved(a: &Atlas, d: &mut Daily, batch: String, item: Option<String>) {
    request(
        a,
        d,
        move |db| {
            let batches = vec![batch];
            let reading = store::reading(&db.conn, &batches, None, true)?;
            Ok((batches, reading, item))
        },
        |a, (batches, reading, selected)| {
            if reading.rows.is_empty() {
                a.prefs
                    .layout
                    .reader
                    .open_reports
                    .retain(|t| t.page != Page::Intelligence || !batches.contains(&t.id));
                a.prefs.layout.reader.last_daily = None;
                a.persist();
                return;
            }
            a.prefs.layout.reader.last_daily = batches.first().cloned();
            if let (Some(batch), Some((row, _))) = (batches.first(), reading.rows.first()) {
                a.prefs
                    .layout
                    .reader
                    .visit(Page::Intelligence, batch, &row.title);
            }
            a.persist();
            let d = &mut a.intelligence.daily;
            d.info.clear();
            d.reader = Some(Reader {
                batches,
                reading,
                importing: false,
                selected,
                source: None,
                session: None,
                native: None,
            });
            d.host.reset();
        },
    );
}
fn notice(d: &mut Daily, ui: &mut egui::Ui) {
    if !d.info.is_empty() {
        let tone = ui.visuals().hyperlink_color;
        if page_kit::banner(ui, &d.info, tone, "닫기") {
            d.info.clear();
        }
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    }
}

/// 가져오기 미리보기의 출처 줄: 종류, 계정 또는 이름, AI 모델과 프롬프트, 게시일.
fn origin_bar(a: &Atlas, d: &mut Daily, r: &Reader, ui: &mut egui::Ui) {
    use crate::hub::store::{origin_of, source_label, SOURCE_KINDS};
    let Some((row, data)) = r.current() else {
        if r.reading.rows.len() > 1 {
            ui.weak("출처를 확인하거나 고치려면 목록에서 글 하나를 고르세요.");
        }
        return;
    };
    if row.status != "draft" || !row.error.is_empty() {
        return;
    }
    let fresh = origin_of(data).unwrap_or_default();
    if d.origin_edit.as_ref().is_none_or(|(id, _)| id != &row.id) {
        d.origin_edit = Some((row.id.clone(), fresh.clone()));
    }
    let estimate = data
        .extra
        .get("posted_estimate")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let busy = d.busy;
    let Some((_, edit)) = d.origin_edit.as_mut() else {
        return;
    };
    let mut apply = false;
    let mut reset = false;
    ui.horizontal_wrapped(|ui| {
        ui.strong("출처");
        egui::ComboBox::from_id_salt("hub-origin-kind")
            .selected_text(if edit.kind.is_empty() {
                "없음"
            } else {
                source_label(&edit.kind)
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut edit.kind, String::new(), "없음");
                for (kind, label) in SOURCE_KINDS {
                    ui.selectable_value(&mut edit.kind, kind.to_owned(), label);
                }
            });
        ui.label(if edit.kind == "x" { "계정" } else { "이름" });
        ui.add(
            crate::theme::field(&mut edit.handle)
                .desired_width(150.0)
                .hint_text(if edit.kind == "x" {
                    "@계정"
                } else {
                    "예: Claude"
                }),
        );
        if edit.kind == "ai" {
            ui.label("모델");
            ui.add(crate::theme::field(&mut edit.model).desired_width(130.0));
            ui.label("프롬프트");
            ui.add(crate::theme::field(&mut edit.prompt).desired_width(150.0));
            ui.menu_button("목록", |ui| {
                for (name, _) in super::view::PROMPTS {
                    if ui.button(name).clicked() {
                        edit.prompt = name.to_owned();
                        ui.close_menu();
                    }
                }
            });
        }
        ui.label("게시일");
        ui.add(
            crate::theme::field(&mut edit.posted)
                .desired_width(96.0)
                .hint_text("YYYY-MM-DD"),
        );
        if !estimate.is_empty() && edit.posted.trim() == estimate {
            ui.label(
                egui::RichText::new("추정")
                    .color(ui.visuals().warn_fg_color)
                    .strong(),
            )
            .on_hover_text("게시물 번호로 계산한 날짜입니다. 실제와 다르면 고치세요.");
        }
        let changed = *edit != fresh;
        apply = ui
            .add_enabled(!busy && changed, egui::Button::new("출처 적용"))
            .clicked();
        reset = changed
            && ui
                .add_enabled(!busy, egui::Button::new("되돌리기"))
                .clicked();
    });
    let row_id = row.id.clone();
    link_suggestions(a, d, &row_id, ui);
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    if reset {
        d.origin_edit = Some((row.id.clone(), fresh));
    }
    if apply {
        let (id, origin) = d.origin_edit.clone().unwrap_or_default();
        let batches = r.batches.clone();
        request(
            a,
            d,
            move |db| {
                store::update_draft_origin(db, &id, &origin)?;
                store::reading(&db.conn, &batches, None, false)
            },
            |a, reading| {
                let d = &mut a.intelligence.daily;
                d.origin_edit = None;
                if let Some(r) = d.reader.as_mut() {
                    r.reading = reading;
                }
                d.info = "출처를 고쳤습니다. 저장하면 함께 기록됩니다.".into();
            },
        );
    }
}

/// 가져오기 미리보기의 연결 제안. 글에서 찾은 종목 · 기업 중 체크한 것만 자료 허브에 연결한다.
fn link_suggestions(a: &Atlas, d: &mut Daily, id: &str, ui: &mut egui::Ui) {
    use crate::hub::{items::ItemKind, suggest, tools};
    if d.suggest.as_ref().is_none_or(|(current, _)| current != id) {
        d.suggest = Some((id.to_owned(), None));
        let id = id.to_owned();
        let wanted = id.clone();
        library::job(
            a,
            move |db| Ok(suggest::for_item(&db.conn, ItemKind::Intel, &id).unwrap_or_default()),
            move |a, list| {
                if let Some((current, slot)) = a.intelligence.daily.suggest.as_mut() {
                    if *current == wanted {
                        *slot = Some(list.into_iter().map(|s| (s, false)).collect());
                    }
                }
            },
        );
    }
    let busy = d.busy;
    let Some((_, Some(list))) = d.suggest.as_mut() else {
        return;
    };
    if list.is_empty() {
        return;
    }
    let mut connect = false;
    egui::CollapsingHeader::new(format!("연결 제안 {}건", list.len()))
        .id_salt("daily-link-suggestions")
        .show(ui, |ui| {
            ui.weak("글에서 찾은 종목 · 기업입니다. 자동으로 연결하지 않고, 체크한 것만 자료 허브에 연결합니다.");
            connect = tools::suggestion_rows(ui, list, busy);
        });
    if connect {
        let chosen = list
            .iter()
            .filter(|(_, c)| *c)
            .map(|(s, _)| s.target.clone())
            .collect::<Vec<_>>();
        list.retain(|(_, c)| !*c);
        tools::link_chosen(a, ItemKind::Intel, id.to_owned(), chosen, |a, count| {
            a.hub.invalidate();
            a.intelligence.daily.info =
                format!("{count}건을 연결했습니다. 저장하면 자료 허브에 함께 보입니다.");
        });
    }
}

fn ask_delete(a: &mut Atlas, ids: Vec<String>, title: String) {
    deletion::ask(
        a,
        deletion::Target::Stored(deletion::Stored::IntelligenceReports(ids)),
        title,
        false,
    );
}

fn read(a: &mut Atlas, d: &mut Daily, ui: &mut egui::Ui) {
    let mut r = d.reader.take().unwrap();
    let options = viewer::Options::from_atlas(a);
    let key = r.key();
    if let Some(edit) = d.edit.take() {
        if r.current()
            .is_some_and(|(row, _)| row.id == edit.item && row.status == "saved")
        {
            edit_body(a, d, ui, edit, r.title(), options, &r.reading.images);
            d.reader = Some(r);
            return;
        }
        d.info = "수정할 리서치를 열 수 없습니다. 편집 초안 파일은 보관했습니다.".into();
    }
    let valid = r
        .reading
        .rows
        .iter()
        .filter(|(row, _)| row.status == "draft" && row.error.is_empty() && !row.duplicate)
        .count();
    let mut save = false;
    let mut original = false;
    let mut discard = false;
    let mut edit_mode = None;
    let mut version_history = false;
    let mut read_mode = r.source.is_none();
    let mut save_pdf = false;
    let more = |a: &mut Atlas, ui: &mut egui::Ui| {
        if !r.importing {
            if !read_mode && ui.button("읽기").clicked() {
                read_mode = true;
                viewer::close_reader_menu(ui);
            }
            if r.current().is_some_and(|(row, _)| row.status == "saved")
                && ui.button("분할 화면").clicked()
            {
                edit_mode = Some(true);
                viewer::close_reader_menu(ui);
            }
            if ui
                .add_enabled(
                    !d.busy && r.source.is_none(),
                    egui::Button::new("원본 Markdown"),
                )
                .clicked()
            {
                original = true;
                viewer::close_reader_menu(ui);
            }
            let body = store::reading_markdown(&r.reading, r.selected.as_deref());
            viewer::copy_body(ui, &body);
            if ui.button("Markdown 복사").clicked() {
                ui.ctx().copy_text(body);
                viewer::close_reader_menu(ui);
            }
        }
        if r.current().is_some_and(|(row, _)| row.has_pdf)
            && ui
                .add_enabled(!d.busy, egui::Button::new("PDF 사본 저장"))
                .clicked()
        {
            save_pdf = true;
            viewer::close_reader_menu(ui);
        }
        if !r.importing {
            if let Some((_, entry)) = r.current() {
                ui.collapsing("문서 정보", |ui| {
                    for industry in &entry.industries {
                        ui.label(industry);
                    }
                    for company in &entry.companies {
                        ui.label(&company.name);
                    }
                    for keyword in &entry.keywords {
                        ui.label(keyword);
                    }
                });
            }
        }
        if r.importing {
            let drafts = r.reading.rows.iter().any(|(row, _)| row.status == "draft");
            discard = ui
                .add_enabled(!d.busy && drafts, egui::Button::new("가져오기 취소"))
                .clicked();
        } else {
            if let Some(batch) = r.batches.first() {
                viewer::favorite(a, ui, &format!("daily:{batch}"));
            }
            if r.current().is_some()
                && ui
                    .add_enabled(!d.busy, egui::Button::new("버전 기록"))
                    .clicked()
            {
                version_history = true;
                viewer::close_reader_menu(ui);
            }
            if let Some((_, data)) = r.current() {
                if !data.sources.is_empty() {
                    ui.collapsing("관련 출처", |ui| {
                        for source in data.sources.iter().take(16) {
                            let label = if source.title.is_empty() {
                                &source.url
                            } else {
                                &source.title
                            };
                            if ui.button(label).clicked() {
                                library::follow_report_link(ui.ctx(), &source.url);
                                viewer::close_reader_menu(ui);
                            }
                        }
                    });
                }
            }
        }
    };
    let close = if r.importing {
        viewer::toolbar(
            a,
            ui,
            None,
            |_, ui| {
                save = ui
                    .add_enabled(!d.busy && valid > 0, theme::primary_button(ui, "전체 저장"))
                    .clicked();
                ui.weak(format!("{valid}건 저장 가능"));
            },
            more,
        )
        .close
    } else {
        let enabled = !d.busy && !a.removal_pending;
        let result = viewer::premium_toolbar(
            a,
            ui,
            viewer::PostActions {
                edit: r
                    .current()
                    .filter(|(row, _)| row.status == "saved")
                    .map(|_| enabled),
                delete: Some(enabled),
                review: r
                    .current()
                    .filter(|(row, _)| enabled && row.status == "saved")
                    .map(|(row, _)| crate::decision_workspace::Origin {
                        kind: crate::decision_engine::SourceKind::Daily,
                        id: &row.batch,
                        title: r.title(),
                        stock: None,
                    })
                    .or_else(|| {
                        let [batch] = r.batches.as_slice() else {
                            return None;
                        };
                        (enabled && r.reading.rows.iter().any(|(row, _)| row.status == "saved"))
                            .then(|| crate::decision_workspace::Origin {
                                kind: crate::decision_engine::SourceKind::Daily,
                                id: batch,
                                title: r.title(),
                                stock: None,
                            })
                    }),
                full_window: false,
            },
            more,
        );
        if result.edit {
            edit_mode = Some(false);
        }
        if result.delete {
            let ids = r
                .reading
                .rows
                .iter()
                .filter(|(row, _)| r.selected.as_ref().is_none_or(|id| id == &row.id))
                .map(|(row, _)| row.id.clone())
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                ask_delete(a, ids, r.title().to_owned());
            }
        }
        result.close
    };
    if r.source.is_some() {
        viewer::heading(ui, r.title(), "");
    }
    if r.importing || !d.info.is_empty() {
        notice(d, ui);
    }
    if r.importing {
        origin_bar(a, d, &r, ui);
    }
    if close {
        if !r.importing {
            if let Some(body) = &r.native {
                a.prefs.layout.reader.remember(&key, body.position());
            }
            a.prefs.layout.reader.last_daily = None;
            a.persist();
        }
        d.host.reset();
        return;
    }
    if read_mode {
        r.source = None;
    }
    if let Some((row, data)) = r.current() {
        if let Some(split) = edit_mode {
            d.edit = Some(Edit {
                item: row.id.clone(),
                batch: row.batch.clone(),
                revision: store::body_revision(&data.body),
                text: data.body.clone(),
                split,
            });
            d.edit_focus = true;
        }
        if version_history {
            let id = row.id.clone();
            request(
                a,
                d,
                move |db| crate::report_revisions::read(&db.conn, "daily", &id),
                |a, versions| {
                    a.intelligence.daily.history = Some(viewer::History::new(versions));
                },
            );
        }
    }
    if discard {
        let batches = r.batches.clone();
        request(
            a,
            d,
            move |db| store::discard_reading(db, &batches),
            |a, count| {
                let daily = &mut a.intelligence.daily;
                daily.return_home();
                daily.info = format!("저장 전 리서치 {count}건의 가져오기를 취소했습니다.");
                a.intelligence.invalidate();
            },
        );
    }
    if save {
        let batches = r.batches.clone();
        request(
            a,
            d,
            move |db| {
                let output = store::save_reading(db, &batches)?;
                let result = store::reading(&db.conn, &batches, None, true)?;
                Ok((output, result))
            },
            |a, (result, reading)| {
                a.desk_hub_stale = true;
                a.hub.invalidate();
                let d = &mut a.intelligence.daily;
                d.invalidate();
                d.info = format!(
                    "{}건 저장했습니다.{}",
                    result.saved.len(),
                    if result.skipped.is_empty() {
                        String::new()
                    } else {
                        format!(
                            " {}건은 기존 리서치와 중복되거나 원본 확인이 필요합니다.",
                            result.skipped.len()
                        )
                    }
                );
                if let Some(r) = d.reader.as_mut() {
                    r.importing = false;
                    if let (Some(batch), Some((row, _))) = (r.batches.first(), reading.rows.first())
                    {
                        a.prefs.layout.reader.last_daily = Some(batch.clone());
                        a.prefs
                            .layout
                            .reader
                            .visit(Page::Intelligence, batch, &row.title);
                    }
                    r.reading = reading;
                    r.selected = None;
                    r.session = None;
                    r.native = None;
                }
                d.host.reset();
                a.persist();
                a.refresh();
            },
        );
    }
    if original {
        if let Some((row, _)) = r.current().or_else(|| r.reading.rows.first()) {
            let id = row.id.clone();
            request(
                a,
                d,
                move |db| store::original(&db.conn, &id),
                |a, source| {
                    if let Some(r) = a.intelligence.daily.reader.as_mut() {
                        r.source = Some(source);
                    }
                },
            );
        }
    }
    if let Some((row, _)) = r.current().filter(|_| save_pdf) {
        let id = row.id.clone();
        request(
            a,
            d,
            move |db| {
                let (hash, name) = store::saved_attachment(&db.conn, &id)?
                    .ok_or_else(|| anyhow::anyhow!("첨부 PDF를 찾을 수 없습니다."))?;
                Ok((crate::library::store::file_path(&db.root, &hash)?, name))
            },
            |a, (path, name)| {
                if let Some(dest) = rfd::FileDialog::new().set_file_name(name).save_file() {
                    a.intelligence.daily.info = match std::fs::copy(path, dest) {
                        Ok(_) => "PDF 사본을 저장했습니다.".into(),
                        Err(error) => error.to_string(),
                    };
                }
            },
        );
    }
    if r.source.is_some() {
        reader_body(a, d, &mut r, ui, options, &key);
        d.reader = Some(r);
        return;
    }
    body(a, d, &mut r, ui, options, &key);
    d.reader = Some(r);
}
fn edit_body(
    a: &mut Atlas,
    d: &mut Daily,
    ui: &mut egui::Ui,
    mut edit: Edit,
    title: &str,
    options: viewer::Options,
    images: &[(String, Vec<u8>)],
) {
    let mut save = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        save = ui
            .add_enabled(
                !d.busy && !edit.text.trim().is_empty(),
                theme::primary_button(ui, "저장"),
            )
            .clicked();
        cancel = ui.add_enabled(!d.busy, egui::Button::new("취소")).clicked();
        ui.toggle_value(&mut edit.split, "분할 화면");
        viewer::display_control(a, ui);
        ui.weak(if d.busy {
            "저장 중…"
        } else {
            "편집 중 · 초안은 이 기기에 저장"
        });
    });
    viewer::heading(ui, title, "");
    notice(d, ui);
    let changed = ui
        .add_enabled_ui(!d.busy, |ui| {
            viewer::editor_panes(
                ui,
                egui::Id::new(("daily-edit", &edit.item)),
                &mut edit.text,
                &mut d.edit_focus,
                edit.split,
                options.size,
                |ui, text| {
                    ui.weak("미리보기");
                    if !d
                        .edit_preview
                        .show(&mut d.host, ui, &a.root, title, text, || images.to_vec())
                    {
                        viewer::native_preview(
                            ui,
                            "daily-edit-preview",
                            &mut d.cache,
                            options,
                            &plain_preview(text),
                        );
                    }
                },
            )
        })
        .inner;
    save |= !d.busy
        && !a.desk.reading_settings
        && !edit.text.trim().is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
    if cancel {
        d.edit_preview = Default::default();
        d.host.reset();
        clear_draft(&a.root);
        return;
    }
    if (changed || !draft_path(&a.root).is_file()) && edit.text.len() <= MAX_SOURCE {
        if let Err(error) = viewer::draft_write(&draft_path(&a.root), &edit) {
            d.info = format!("편집 초안을 저장할 수 없습니다. {error}");
        }
    }
    if save {
        let item = edit.item.clone();
        let batch = edit.batch.clone();
        let revision = edit.revision.clone();
        let text = edit.text.clone();
        let batches = vec![batch];
        request(
            a,
            d,
            move |db| {
                store::edit_saved_body(db, &item, &revision, &text)?;
                let reading = store::reading(&db.conn, &batches, None, true)?;
                Ok(reading)
            },
            |a, reading| {
                let daily = &mut a.intelligence.daily;
                if let Some(reader) = daily.reader.as_mut() {
                    reader.reading = reading;
                    reader.source = None;
                    reader.session = None;
                    reader.native = None;
                }
                daily.host.reset();
                daily.edit_preview = Default::default();
                daily.edit = None;
                daily.invalidate();
                daily.info = "수정한 리포트를 저장했습니다.".into();
                clear_draft(&a.root);
            },
        );
    }
    d.edit = Some(edit);
}

fn reader_body(
    a: &mut Atlas,
    d: &mut Daily,
    r: &mut Reader,
    ui: &mut egui::Ui,
    options: viewer::Options,
    key: &str,
) {
    if let Some(source) = &r.source {
        egui::ScrollArea::both()
            .id_salt("daily-original")
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(source).monospace().size(options.size))
                        .selectable(true),
                );
            });
    } else {
        body(a, d, r, ui, options, key);
    }
}

fn body(
    a: &mut Atlas,
    d: &mut Daily,
    r: &mut Reader,
    ui: &mut egui::Ui,
    options: viewer::Options,
    key: &str,
) {
    if r.session.is_none() && d.host.error.is_none() {
        let title = r.title().to_owned();
        let text = store::reading_markdown(&r.reading, r.selected.as_deref());
        let ctx = ui.ctx().clone();
        let (date, author, attribution) = r.byline();
        let src = ReportSource {
            title,
            byline: [date.into(), author.into(), attribution.into()],
            text,
            dark: ui.visuals().dark_mode,
            summary: String::new(),
            scroll: a.prefs.layout.reader.position(key),
        };
        match rich_report::read_only(src, r.reading.images.clone(), move || ctx.request_repaint()) {
            Ok(session) => {
                r.session = Some(if r.importing {
                    session.with_visuals(&a.root)
                } else {
                    session.with_document(&a.root, key)
                });
            }
            Err(e) => d.host.error = Some(e.to_string()),
        }
    }
    if embedded_report::available() && d.host.error.is_none() {
        d.host.reserve(ui);
    } else {
        if let Some(session) = &r.session {
            if viewer::browser_view(ui) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(
                    session.url_with_options("view", options),
                ));
            }
        }
        if let Some(error) = &d.host.error {
            ui.weak(error);
        }
        let title = r.title().to_owned();
        let (date, author, attribution) = r.byline();
        // A post whose record names no author may name one on its first
        // lines; it joins the line under the title, found once per post.
        let lead = egui::Id::new(("daily-reader-author", key));
        let markdown = r
            .native
            .is_none()
            .then(|| store::reading_markdown(&r.reading, r.selected.as_deref()));
        if let Some(markdown) = &markdown {
            let found = viewer::leading_author(viewer::without_duplicate_title(markdown, &title));
            ui.ctx()
                .data_mut(|data| data.insert_temp(lead, found.to_owned()));
        }
        let found: String = ui
            .ctx()
            .data(|data| data.get_temp(lead))
            .unwrap_or_default();
        let author = if author.is_empty() {
            found.as_str()
        } else {
            author
        };
        let byline = viewer::byline([date, author, attribution]);
        let (date, author) = (date.to_owned(), author.to_owned());
        let outline = r.native.get_or_insert_with(|| {
            let markdown = markdown.unwrap_or_default();
            let body = viewer::without_duplicate_title(&markdown, &title);
            let body = viewer::without_duplicate_byline(body, &date, &author);
            let mut outline = Outline::new(plain_preview(body));
            outline.restore(a.prefs.layout.reader.position(key));
            outline
        });
        outline.set_overline(if a.prefs.page == crate::app::Page::ResearchInbox {
            "받은 리서치"
        } else {
            "글로벌 인텔리전스"
        });
        if let Some(y) = outline.show(
            ui,
            &mut d.cache,
            egui::Id::new(("daily-reader-fallback", key)),
            options,
            (&title, &byline),
        ) {
            if !r.importing && a.prefs.layout.reader.remember(key, y) {
                a.persist();
            }
        }
    }
}
fn plain_preview(text: &str) -> String {
    viewer::presentation(text, false)
}
fn prompt_panel(d: &mut Daily, ui: &mut egui::Ui) {
    let tasks = [
        (
            "일간 종합 투자 리서치",
            "오늘 확인된 시장·산업·기업 변화와 중요 위험을 정리하세요.",
        ),
        (
            "산업 심층 분석",
            "산업의 수요·공급, 핵심 지표와 확인할 반증을 비교하세요.",
        ),
        (
            "개별 기업 심층 분석",
            "기업의 경쟁력, 실적 전망과 불확실성을 출처별로 검토하세요.",
        ),
        (
            "증권사 리포트 분석",
            "전달한 PDF의 발행일·쪽 번호·주장과 근거를 구분하세요.",
        ),
        (
            "신규 투자 발굴",
            "아직 보유 목록에 없는 검토 후보와 투자 실패 조건을 정리하세요.",
        ),
        (
            "예약 작업용 일간 프롬프트",
            "예약 실행일 기준 신규 정보와 최근 실행 이후 바뀐 점을 매회 정리하세요.",
        ),
    ];
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::overline(ui, "AI 리서치 프롬프트"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("닫기").clicked() {
                    d.prompt_open = false;
                }
            });
        });
        ui.weak("목적에 맞는 프롬프트를 눌러 복사한 뒤 AI에 전달하세요. 받은 결과를 이 화면에 붙여넣으면 바로 가져옵니다.");
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            for (label, task) in tasks {
                if ui.button(label).on_hover_text(task).clicked() {
                    ui.ctx().copy_text(super::import::formatted_prompt(task));
                    d.info = format!("{label} 프롬프트를 복사했습니다.");
                }
            }
        });
    });
}

impl Daily {
    #[cfg(feature = "ui-audit")]
    pub(super) fn audit_ready(&self) -> bool {
        !self.busy && (self.briefing.is_some() || self.reader.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_saved_body_retains_source_and_recovers_prior_revision() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut db = Database::open(temp.path())?;
        let source = "# 기업 분석\n\n원래 전망을 검토했습니다.\n";
        let batches = store::stage_daily(
            &mut db,
            vec![Input {
                name: "검증 리포트".into(),
                text: source.into(),
                json_only: false,
            }],
        )?;
        let saved = store::save_reading(&mut db, &batches)?;
        let id = &saved.saved[0];
        let initial = store::detail(&db.conn, id)?.research.body;
        let revision = store::body_revision(&initial);
        let edited = "# 기업 분석\n\n수정된 고유 검색어와 전망을 검토했습니다.\n";
        store::edit_saved_body(&mut db, id, &revision, edited)?;
        assert!(store::edit_saved_body(&mut db, id, &revision, "오래된 편집").is_err());
        assert_eq!(store::original(&db.conn, id)?, source);
        assert_eq!(store::detail(&db.conn, id)?.research.body, edited);
        assert_eq!(
            crate::report_revisions::read(&db.conn, "daily", id)?[0].body,
            initial
        );
        assert_eq!(
            store::saved_sources_ordered(
                &db.conn,
                &Filter {
                    query: "고유 검색어".into(),
                    ..Filter::default()
                },
                crate::telegram::store::Order {
                    field: Field::Channel,
                    descending: false
                }
            )?
            .len(),
            1
        );
        Ok(())
    }

    #[test]
    fn pasting_a_cancelled_daily_batch_reopens_the_same_drafts() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let raw = "# 일간 리서치\n\n시장 요약\n\n---\n\nformat: investmentatlas-research-v1\ntitle: 반도체 전망\nauthor: 박리서치\nsources:\n  - title: 반도체 협회\nindustry: 반도체\n\n---\n\n# 업황\n\n시장 본문\n";
        let input = Input {
            name: "clipboard".into(),
            text: raw.into(),
            json_only: false,
        };
        // Older releases stored a separate row for every Markdown section.
        let batches = store::stage(&mut db, vec![input.clone()])?;
        let first = store::reading(&db.conn, &batches, None, false)?;
        assert_eq!(first.rows.len(), 2);
        let second_id = &first.rows[1].0.id;
        assert_eq!(first.rows[1].0.title, "반도체 전망");
        assert_eq!(first.rows[1].1.industries, ["반도체"]);
        assert!(first.rows[1].1.body.contains("시장 본문"));
        assert!(!first.rows[1].1.body.contains("investmentatlas-research-v1"));
        let approved = store::approve(&mut db, vec![(first.rows[0].0.id.clone(), None)])?;
        assert_eq!(approved.saved.len(), 1);
        assert_eq!(store::discard_reading(&mut db, &batches)?, 1);
        store::stage(&mut db, vec![input.clone()])?;
        assert!(store::batch_drafts(&db.conn, &batches[0])?.is_empty());

        let (retry, reopened) = stage(&mut db, vec![input.clone()])?;
        assert_eq!(retry, batches);
        assert_eq!(
            store::batch_drafts(&db.conn, &retry[0])?,
            [second_id.as_str()]
        );
        assert_eq!(store::original(&db.conn, second_id)?, raw);
        assert_eq!(Some(&reopened.rows[0].0.id), approved.saved.first());
        assert_eq!(store::save_reading(&mut db, &retry)?.saved.len(), 1);
        let (_, saved) = stage(&mut db, vec![input])?;
        assert_eq!(saved.rows.len(), 2);
        assert!(saved.rows.iter().all(|(row, _)| row.status == "saved"));
        let results = store::saved_sources(
            &db.conn,
            &Filter {
                query: "시장 본문".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].batch, retry[0]);
        assert_eq!(results[0].items.len(), 2);
        assert_eq!(results[0].author, "박리서치");
        assert_eq!(results[0].source, "반도체 협회");
        Ok(())
    }

    #[test]
    fn dashboard_and_list_use_saved_markdown_sources_as_documents() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let markdown = "# 일간 종합 투자 리서치\n\n작성일 2026-11-30\n\n## 시장 동향\n\n금리와 환율 변화를 함께 확인합니다.\n\nEND_REPORT\n\n---\nindustries: [반도체]\n---\n\n# 반도체 산업\n\n반도체 수요 지표는 산업 동향을 보여 줍니다.\n\n## 기업 실적\n\n기업 실적은 가정과 실측치를 나눠 확인합니다.\n\n## 투자 위험\n\n투자 위험은 다음 실적 발표 뒤에 점검합니다.\n\n```echarts\n{}\n```\n";
        let (new, preview) = stage(
            &mut db,
            vec![Input {
                name: "clipboard".into(),
                text: markdown.into(),
                json_only: false,
            }],
        )?;
        assert_eq!(preview.rows.len(), 1);
        assert_eq!(store::original(&db.conn, &preview.rows[0].0.id)?, markdown);
        assert!(preview.rows[0].1.body.contains("기업 실적"));
        assert!(preview.rows[0].1.body.contains("```echarts"));
        assert!(!preview.rows[0].1.body.contains("industries:"));
        assert_eq!(store::save_reading(&mut db, &new)?.saved.len(), 1);
        let (old, _) = stage(&mut db, vec![Input {
            name: "clipboard".into(),
            text: "# 지난 시장 동향\n\n분석 기준일: 2026-11-25\n\n오래된 시장 수치의 요약과 전망입니다.".into(),
            json_only: false,
        }])?;
        store::save_reading(&mut db, &old)?;
        let list = store::saved_sources(&db.conn, &Filter::default())?;
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].date, "2026-11-30");
        assert_eq!(list[0].items.len(), 1);
        let summary = briefing::load(&db.conn)?;
        assert_eq!(summary.date, "2026-11-30");
        assert!(summary.topics[..4]
            .iter()
            .all(|group| group.as_ref().is_some_and(|item| item.batch == new[0])));
        store::set_saved_deleted(&mut db, &list[0].items, true)?;
        assert_eq!(briefing::load(&db.conn)?.date, "2026-11-25");
        Ok(())
    }

    #[test]
    fn ctrl_v_retries_missing_clipboard_event_without_importing_twice() {
        let mut shortcut = PasteShortcut::default();
        let mut input = egui::InputState::default();
        let release = egui::Event::Key {
            key: egui::Key::V,
            physical_key: Some(egui::Key::V),
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        };
        let markdown = "# 시장 전망\n\n본문";
        input.events = vec![egui::Event::Paste(markdown.into())];
        assert!(matches!(shortcut.take(&mut input), Some(Paste::Text(text)) if text == markdown));
        assert!(input.events.is_empty());
        input.events = vec![release.clone()];
        assert!(shortcut.take(&mut input).is_none());
        input.events = vec![release.clone()];
        assert!(matches!(shortcut.take(&mut input), Some(Paste::Clipboard)));
        input.events = vec![egui::Event::Paste(markdown.into()), release];
        assert!(matches!(shortcut.take(&mut input), Some(Paste::Text(text)) if text == markdown));
        assert!(!shortcut.delivered);
    }

    #[test]
    fn search_paste_keeps_keywords_but_recognizes_markdown() {
        assert!(!is_report_paste("삼성전자\r\n"));
        assert!(!is_report_paste("005930"));
        assert!(is_report_paste(" # 투자 가설"));
        assert!(is_report_paste("제목\r\n본문"));
        assert!(is_report_paste("```echarts\n{}\n```"));
    }
}

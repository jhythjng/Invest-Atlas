use crate::{
    app::{Atlas, Page},
    domain::Kind,
    telegram::store,
    theme,
};
use eframe::egui;
use std::{io::Read, path::PathBuf};

const LIMIT: usize = 12 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Destination {
    Daily,
    Telegram,
    Library,
    Record(Kind),
}

impl Destination {
    fn here(a: &Atlas) -> Self {
        match a.prefs.page {
            Page::Intelligence | Page::ResearchInbox => Self::Daily,
            Page::Telegram => Self::Telegram,
            Page::Dashboard | Page::Library => Self::Library,
            Page::Documents(kind) => Self::Record(kind),
            _ => Self::Record(a.filter.kind.unwrap_or(Kind::Note)),
        }
    }

    /// Window title for an upload started from this destination's own page.
    fn upload_title(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Library, false) => "리포트 올리기",
            (Self::Library, true) => "Add report",
            (_, false) => "글 올리기",
            (_, true) => "Add article",
        }
    }

    fn title(self, english: bool) -> &'static str {
        let names = match self {
            Self::Daily => ("글로벌 인텔리전스", "Global Intelligence"),
            Self::Telegram => ("텔레그램", "Telegram"),
            Self::Library => ("리포트 보관함", "Report archive"),
            Self::Record(kind) => return kind.label(english),
        };
        if english {
            names.1
        } else {
            names.0
        }
    }
}

pub(crate) struct Draft {
    target: Destination,
    /// Opened from a page's own upload button: the page is the destination,
    /// so the window shows it instead of a destination picker.
    fixed: bool,
    text: String,
    pdf: Option<PathBuf>,
    name: String,
    stock: String,
    preview: bool,
    focus: bool,
    error: String,
    token: String,
    checking: bool,
    duplicate: Option<Duplicate>,
    verified: bool,
    /// Ctrl+V while the text box is not focused (after a file preview).
    paste: crate::writing::clipboard::PasteShortcut,
}

struct Duplicate {
    exact: bool,
    title: String,
    similar: bool,
    id: String,
    revision: i64,
}

#[derive(Clone, Copy)]
enum SaveChoice {
    Open,
    Revision,
    Separate,
}

/// Opens the window with a destination picker (home desk, research notes).
pub(crate) fn open(a: &mut Atlas) {
    start(a, false);
}

/// Opens the window from a page's upload button, saving to that page.
pub(crate) fn open_upload(a: &mut Atlas) {
    start(a, true);
}

/// Opens the dialog with text already in it, such as a post from a followed channel,
/// aimed at the Telegram reports or the research library.
pub(crate) fn open_text(a: &mut Atlas, text: String, telegram: bool) {
    start(a, false);
    if let Some(draft) = &mut a.material_import {
        draft.target = if telegram {
            Destination::Telegram
        } else {
            Destination::Library
        };
        draft.text = text;
        draft.preview = true;
        draft.focus = false;
    }
}

fn start(a: &mut Atlas, fixed: bool) {
    a.material_import = Some(Draft {
        target: Destination::here(a),
        fixed,
        text: String::new(),
        pdf: None,
        name: String::new(),
        stock: a.active_stock.clone().unwrap_or_default(),
        preview: false,
        focus: true,
        error: String::new(),
        token: crate::domain::id(),
        checking: false,
        duplicate: None,
        verified: false,
        paste: Default::default(),
    });
}

impl Draft {
    fn load(&mut self, path: PathBuf) -> anyhow::Result<()> {
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if crate::library::view::is_pdf(&path) {
            self.pdf = Some(path);
            self.target = Destination::Library;
            self.text.clear();
        } else {
            let mut bytes = vec![];
            std::fs::File::open(&path)?
                .take((LIMIT + 1) as u64)
                .read_to_end(&mut bytes)?;
            anyhow::ensure!(
                bytes.len() <= LIMIT,
                "텍스트는 12 MiB 이하로 가져올 수 있습니다."
            );
            self.text = String::from_utf8(bytes)?;
            self.pdf = None;
        }
        self.name = name;
        self.preview = true;
        Ok(())
    }
}

pub(crate) fn show(a: &mut Atlas, ctx: &egui::Context) {
    let Some(mut draft) = a.material_import.take() else {
        return;
    };
    if draft.verified && draft.duplicate.is_none() {
        deliver(a, draft, SaveChoice::Separate);
        return;
    }
    if draft.checking || draft.duplicate.is_some() {
        match resolve_duplicate(a, ctx, &draft) {
            Some(Some(choice)) => deliver(a, draft, choice),
            Some(None) => {
                draft.verified = false;
                draft.checking = false;
                draft.duplicate = None;
                draft.token = crate::domain::id();
                a.material_import = Some(draft);
            }
            None => a.material_import = Some(draft),
        }
        return;
    }
    let dropped = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect::<Vec<_>>()
    });
    if dropped.len() > 1 && draft.target == Destination::Daily {
        // Daily research reviews many files at once; hand them over directly.
        crate::intelligence::import_files(a, dropped);
        return;
    }
    if let Some(path) = dropped.into_iter().next() {
        draft.error = draft
            .load(path)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
    }
    if draft.pdf.is_none() && !crate::writing::clipboard::typing(ctx) {
        if let Some(paste) = ctx.input_mut(|input| draft.paste.take(input)) {
            let text = match paste {
                crate::writing::clipboard::Paste::Text(text) => Ok(text),
                crate::writing::clipboard::Paste::Clipboard => {
                    arboard::Clipboard::new().and_then(|mut board| board.get_text())
                }
            };
            match text {
                Ok(text) if text.len() <= LIMIT => {
                    draft.text = text;
                    draft.name.clear();
                    draft.error.clear();
                    draft.preview = true;
                }
                Ok(_) => draft.error = "텍스트는 12 MiB 이하로 가져올 수 있습니다.".into(),
                Err(_) => draft.error = "클립보드에서 텍스트를 읽을 수 없습니다.".into(),
            }
        }
    }
    let mut files = None;
    let mut commit = false;
    let mut cancel = false;
    let width = (ctx.screen_rect().width() - 64.).clamp(280., 760.);
    let modal = egui::Modal::new(egui::Id::new("common-material-import")).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(theme::headline(
            if draft.fixed {
                draft.target.upload_title(a.prefs.english)
            } else {
                a.t("자료 가져오기", "Import research")
            },
            24.,
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button(a.t("파일 열기", "Open file")).clicked() {
                let dialog = rfd::FileDialog::new().add_filter(
                    "Markdown, text, PDF",
                    &["md", "markdown", "txt", "pdf", "json"],
                );
                files = if draft.target == Destination::Daily {
                    dialog.pick_files()
                } else {
                    dialog.pick_file().map(|path| vec![path])
                };
            }
            ui.weak(a.t(
                "Ctrl+V로 붙여 넣거나 파일을 이 창에 끌어다 놓아도 됩니다.",
                "Paste with Ctrl+V or drop a file here.",
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(a.t("저장 위치", "Destination"));
            if draft.fixed {
                ui.strong(draft.target.title(a.prefs.english));
            } else {
                egui::ComboBox::from_id_salt("import-destination")
                    .selected_text(draft.target.title(a.prefs.english))
                    .show_ui(ui, |ui| {
                        for dest in [
                            Destination::Daily,
                            Destination::Telegram,
                            Destination::Library,
                        ]
                        .into_iter()
                        .chain(
                            [
                                Kind::Note,
                                Kind::Macro,
                                Kind::Industry,
                                Kind::Thesis,
                                Kind::Journal,
                                Kind::Review,
                                Kind::Decision,
                                Kind::Event,
                            ]
                            .map(Destination::Record),
                        ) {
                            if draft.pdf.is_none() || dest == Destination::Library {
                                ui.selectable_value(
                                    &mut draft.target,
                                    dest,
                                    dest.title(a.prefs.english),
                                );
                            }
                        }
                    });
            }
            if draft.pdf.is_none()
                && matches!(draft.target, Destination::Library | Destination::Record(_))
            {
                let label = a
                    .stocks
                    .iter()
                    .find(|s| s.id == draft.stock && !s.deleted)
                    .map_or(a.t("관련 종목 없음", "No linked company"), |s| {
                        s.name.as_str()
                    });
                egui::ComboBox::from_id_salt("import-company")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut draft.stock,
                            String::new(),
                            a.t("관련 종목 없음", "No linked company"),
                        );
                        for stock in a.stocks.iter().filter(|s| !s.deleted) {
                            ui.selectable_value(
                                &mut draft.stock,
                                stock.id.clone(),
                                format!("{} · {}", stock.name, stock.ticker),
                            );
                        }
                    });
            }
        });
        if draft.pdf.is_some() {
            ui.strong(&draft.name);
            ui.weak(a.t(
                "원본 PDF를 보존하고 라이브러리에 등록합니다.",
                "The original PDF is kept in your library.",
            ));
        } else {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut draft.preview, false, a.t("글", "Text"));
                ui.selectable_value(&mut draft.preview, true, a.t("미리보기", "Preview"));
            });
            let height = (ctx.screen_rect().height() - 330.).clamp(105., 420.);
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| {
                    ui.set_min_height(height);
                    if draft.preview {
                        let fields = store::metadata(&draft.text);
                        if !fields.title.is_empty() {
                            ui.strong(&fields.title);
                        }
                        if !fields.date.is_empty()
                            || !fields.channel.is_empty()
                            || !fields.source.is_empty()
                        {
                            ui.weak(
                                [fields.date, fields.channel, fields.source]
                                    .into_iter()
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · "),
                            );
                        }
                        if draft.text.trim().is_empty() {
                            ui.weak(a.t("가져올 내용을 입력하세요.", "Enter text to import."));
                        } else {
                            // Bound the preview; the entire original is sent to the destination.
                            let end = draft
                                .text
                                .char_indices()
                                .nth(32_000)
                                .map_or(draft.text.len(), |(i, _)| i);
                            crate::knowledge_links::render(
                                ui,
                                &mut a.markdown_cache,
                                &draft.text[..end],
                                None,
                            );
                            if end < draft.text.len() {
                                ui.weak(a.t(
                                    "미리보기는 문서 앞부분을 표시합니다.",
                                    "Showing the beginning of this document.",
                                ));
                            }
                        }
                    } else {
                        let input = ui.add(
                            crate::theme::area(&mut draft.text)
                                .id_salt("import-material-text")
                                .desired_width(f32::INFINITY)
                                .desired_rows(5)
                                .hint_text(a.t("Markdown을 붙여넣으세요", "Paste Markdown")),
                        );
                        if std::mem::take(&mut draft.focus) {
                            input.request_focus();
                        }
                        crate::ui_audit::mark(ui, &input, "자료 원문 입력", "textbox");
                    }
                });
        }
        if !draft.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &draft.error);
        }
        ui.horizontal(|ui| {
            let valid =
                draft.pdf.is_some() || (!draft.text.trim().is_empty() && draft.text.len() <= LIMIT);
            let title = if draft.fixed {
                a.t("올리기", "Add")
            } else {
                a.t("가져오기", "Import")
            };
            let response = ui.add_enabled(valid, theme::primary_button(ui, title));
            crate::ui_audit::mark(ui, &response, title, "button");
            commit = response.clicked();
            cancel = ui.button(a.t("취소", "Cancel")).clicked();
        });
    });
    if let Some(files) = files {
        if files.len() > 1 {
            crate::intelligence::import_files(a, files);
            return;
        }
        if let Some(path) = files.into_iter().next() {
            draft.error = draft
                .load(path)
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
        }
    }
    if commit {
        if draft.target == Destination::Library && draft.pdf.is_none() {
            check_library(a, draft);
        } else {
            deliver(a, draft, SaveChoice::Separate);
        }
    } else if !cancel && !modal.should_close() {
        a.material_import = Some(draft);
    }
}

fn check_library(a: &mut Atlas, mut draft: Draft) {
    let name = title(
        store::metadata(&draft.text).title,
        draft.name.clone(),
        "가져온 리서치",
    );
    let body = draft.text.clone();
    let token = draft.token.clone();
    draft.checking = true;
    a.material_import = Some(draft);
    crate::library::view::job(
        a,
        move |db| {
            let duplicate =
                library_candidate(&db.conn, &name, &body).map_err(|error| error.to_string());
            Ok(duplicate)
        },
        move |a, duplicate| {
            if let Some(draft) = a
                .material_import
                .as_mut()
                .filter(|draft| draft.token == token)
            {
                draft.checking = false;
                match duplicate {
                    Ok(duplicate) => {
                        draft.duplicate = duplicate;
                        draft.verified = true;
                    }
                    Err(error) => draft.error = error,
                }
            }
        },
    );
}

fn library_candidate(
    conn: &rusqlite::Connection,
    name: &str,
    body: &str,
) -> rusqlite::Result<Option<Duplicate>> {
    use crate::intelligence::store::{similar_title, title_tokens};
    use rusqlite::OptionalExtension;
    let exact=conn.query_row("SELECT id, revision, analysis=?2 AS exact, coalesce(json_extract(meta,'$.title'),'') FROM research_reports
        WHERE deleted=0 AND (analysis=?2 OR json_extract(meta,'$.title')=?1) ORDER BY exact DESC, updated DESC, id LIMIT 1",
        rusqlite::params![name,body], |r|Ok(Duplicate{id:r.get(0)?,revision:r.get(1)?,exact:r.get(2)?,title:r.get(3)?,similar:false})).optional()?;
    if exact.is_some() {
        return Ok(exact);
    }
    let title = title_tokens(name);
    if title.len() < 4 {
        return Ok(None);
    }
    let mut stmt=conn.prepare("SELECT id, revision, coalesce(json_extract(meta,'$.title'),'') FROM research_reports WHERE deleted=0 ORDER BY updated DESC, id")?;
    let rows = stmt.query_map([], |r| {
        Ok(Duplicate {
            id: r.get(0)?,
            revision: r.get(1)?,
            title: r.get(2)?,
            exact: false,
            similar: true,
        })
    })?;
    for candidate in rows {
        let candidate = candidate?;
        if similar_title(&title, &title_tokens(&candidate.title)) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn resolve_duplicate(a: &Atlas, ctx: &egui::Context, draft: &Draft) -> Option<Option<SaveChoice>> {
    let modal = egui::Modal::new(egui::Id::new("import-duplicate-check")).show(ctx, |ui| {
        ui.set_width(455.);
        ui.label(crate::theme::headline(a.t("리서치 확인", "Review import"), 19.));
        if draft.checking {
            ui.spinner();
            ui.label(a.t("같거나 비슷한 자료를 찾고 있습니다.", "Checking existing reports."));
        } else {
            if draft.duplicate.as_ref().is_some_and(|d|d.exact) {ui.label(a.t("라이브러리에 본문이 동일한 리포트가 있습니다.","The library contains an identical report body."));}
            else if let Some(found)=draft.duplicate.as_ref().filter(|d|d.similar) {ui.label(a.t("비슷한 제목의 기존 리포트가 있습니다.","A saved report has a similar title."));ui.strong(&found.title);}
            else {ui.label(a.t("제목이 같은 리포트가 있습니다. 본문은 다릅니다.","A report with this title has different content."));}
            ui.weak(a.t("새 버전은 원본 PDF와 기존 연결을 보존하고 분석 본문을 업데이트합니다.", "A new revision updates the analysis and keeps the original PDF and existing links."));
            let choice = ui.horizontal_wrapped(|ui| {
                for (label, option) in [
                    (a.t("기존 리포트 열기", "Open existing"), SaveChoice::Open),
                    (a.t("새 버전 등록", "Save new revision"), SaveChoice::Revision),
                    (a.t("별도 리포트로 저장", "Save separately"), SaveChoice::Separate),
                ] {
                    if matches!(option,SaveChoice::Revision) && draft.duplicate.as_ref().is_some_and(|d|d.similar) {continue;}
                    if ui.button(label).clicked() { return Some(Some(option)); }
                }
                None
            }).inner;
            if choice.is_some() { return choice; }
        }
        ui.button(a.t("취소", "Cancel")).clicked().then_some(None)
    });
    modal.inner.or_else(|| modal.should_close().then_some(None))
}

fn explicit_stock(a: &Atlas, text: &str) -> String {
    text.lines()
        .take(24)
        .map(str::trim)
        .take_while(|line| !line.starts_with("## ") && !line.starts_with("```"))
        .filter_map(|line| line.trim_start_matches(['-', ' ']).split_once([':', '：']))
        .find_map(|(key, symbol)| {
            let key = key.trim().trim_matches('*').to_lowercase();
            if !["종목", "종목코드", "기업", "company", "ticker", "symbol"].contains(&key.as_str())
            {
                return None;
            }
            let symbol = symbol.trim().trim_matches(['"', '\'', '*', '`']);
            crate::library::store::resolve(&a.stocks, symbol).map(|s| s.id.clone())
        })
        .unwrap_or_default()
}

fn deliver(a: &mut Atlas, draft: Draft, choice: SaveChoice) {
    let Draft {
        target,
        text,
        pdf,
        name,
        stock,
        duplicate,
        ..
    } = draft;
    let stock = if stock.is_empty() {
        explicit_stock(a, &text)
    } else {
        stock
    };
    match target {
        Destination::Daily => crate::intelligence::import_text(a, text),
        Destination::Telegram => crate::telegram::import_text(a, text),
        Destination::Library => {
            a.navigate(Page::Library);
            if let (SaveChoice::Open, Some(found)) = (choice, &duplicate) {
                crate::library::view::open(a, found.id.clone(), None);
                return;
            }
            if let (SaveChoice::Revision, Some(found)) = (choice, duplicate) {
                crate::library::view::job(
                    a,
                    move |db| {
                        let mut report = crate::library::store::load(&db.conn, &found.id)?;
                        anyhow::ensure!(
                            !report.deleted && report.revision == found.revision,
                            "다른 변경 사항이 있습니다. 리포트를 다시 연 뒤 가져오세요."
                        );
                        report.analysis = text;
                        if !stock.is_empty() && !report.stocks.contains(&stock) {
                            report.stocks.push(stock);
                        }
                        crate::library::store::save(
                            db,
                            &report,
                            "가져온 Markdown으로 분석 업데이트",
                        )?;
                        Ok(report.id)
                    },
                    |a, id| {
                        if a.prefs.page == Page::Library {
                            crate::library::view::open(a, id, None);
                        }
                    },
                );
                return;
            }
            if let Some(path) = pdf {
                crate::library::view::enqueue(a, vec![path], None);
            } else {
                let fields = store::metadata(&text);
                let mut report = crate::library::store::Report::new();
                for (key, value) in [
                    ("title", title(fields.title, name, "가져온 리서치")),
                    ("published_date", fields.date),
                    ("analysts", fields.channel),
                    ("source_url", fields.source),
                ] {
                    if !value.is_empty() {
                        report.meta.insert(key.into(), serde_json::json!(value));
                    }
                }
                report
                    .meta
                    .insert("status".into(), serde_json::json!("분석 완료"));
                report.analysis = text;
                report.stocks.extend((!stock.is_empty()).then_some(stock));
                crate::library::view::job(
                    a,
                    move |db| {
                        crate::library::store::save(db, &report, "Markdown 가져오기")?;
                        Ok(report.id)
                    },
                    |a, id| {
                        if a.prefs.page == Page::Library {
                            crate::library::view::open(a, id, None);
                        }
                    },
                );
            }
        }
        Destination::Record(kind) => {
            let fields = store::metadata(&text);
            a.navigate(Page::Documents(kind));
            a.new_document(kind);
            if let Some(document) = &mut a.editor {
                document.title = title(fields.title, name, "가져온 기록");
                if !fields.date.is_empty() {
                    document.date = fields.date;
                }
                document.body = text;
                document
                    .stock_ids
                    .extend((!stock.is_empty()).then_some(stock));
            }
            a.flush("Markdown 가져오기");
        }
    }
}

fn title(extracted: String, file: String, fallback: &str) -> String {
    if !extracted.is_empty() {
        extracted
    } else if !file.is_empty() {
        file
    } else {
        fallback.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching_prefers_exact_body_and_labels_related_title() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = crate::database::Database::open(root.path())?;
        for (title, body) in [
            ("반도체 공급망 하반기 투자 분석 전망", "첫째 본문"),
            ("다른 기업 보고서", "둘째 본문"),
        ] {
            let mut report = crate::library::store::Report::new();
            report.meta.insert("title".into(), title.into());
            report.analysis = body.into();
            crate::library::store::save(&mut db, &report, "test")?;
        }
        let exact = library_candidate(&db.conn, "다른 기업 보고서", "첫째 본문")?.unwrap();
        assert!(exact.exact && !exact.similar);
        assert_eq!(exact.title, "반도체 공급망 하반기 투자 분석 전망");
        let near = library_candidate(
            &db.conn,
            "반도체 공급망 하반기 투자 분석 전망 2",
            "세 번째 본문",
        )?
        .unwrap();
        assert!(near.similar && !near.exact);
        assert!(library_candidate(&db.conn, "전혀 무관한 주제", "세 번째 본문")?.is_none());
        Ok(())
    }
}

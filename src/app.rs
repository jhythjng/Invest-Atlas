use crate::{
    backup::{self, BackupInfo},
    database::Database,
    domain::*,
};
use anyhow::{Context, Result};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Page {
    Library,
    /// 매크로 · 산업 분석글 Markdown 관리.
    Research,
    Intelligence,
    ResearchInbox,
    Collections,
    Telegram,
    Feeds,
    /// 테마·업종별 등락률.
    Themes,
    /// 투자 서한: 서고와 원문·번역 읽기.
    Letters,
    /// 투자 서한에 남긴 메모 모음.
    LetterNotes,
    Dashboard,
    Documents(Kind),
    Stocks(bool),
    Compare,
    Valuation,
    Scenarios,
    Search,
    Settings,
}
impl Page {
    pub fn label(self, en: bool) -> &'static str {
        match self {
            Self::Intelligence => {
                if en {
                    "Global intelligence"
                } else {
                    "글로벌 인텔리전스"
                }
            }
            Self::ResearchInbox => {
                if en {
                    "Pending research"
                } else {
                    "승인 대기 자료"
                }
            }
            Self::Collections => {
                if en {
                    "Collections"
                } else {
                    "연구 컬렉션"
                }
            }
            Self::Telegram => {
                if en {
                    "Telegram"
                } else {
                    "텔레그램"
                }
            }
            Self::Feeds => {
                if en {
                    "Telegram & blogs"
                } else {
                    "텔레 블로그"
                }
            }
            Self::Themes => {
                if en {
                    "Themes"
                } else {
                    "테마"
                }
            }
            Self::Letters => {
                if en {
                    "Investment letters"
                } else {
                    "투자 서한"
                }
            }
            Self::LetterNotes => {
                if en {
                    "Letter notes"
                } else {
                    "서한 메모"
                }
            }
            Self::Library => {
                if en {
                    "Report archive"
                } else {
                    "리포트 보관함"
                }
            }
            Self::Research => {
                if en {
                    "Research library"
                } else {
                    "리서치 라이브러리"
                }
            }
            Self::Dashboard => {
                if en {
                    "Dashboard"
                } else {
                    "대시보드"
                }
            }
            Self::Documents(k) => k.label(en),
            Self::Stocks(false) => {
                if en {
                    "Watchlist"
                } else {
                    "관심 종목"
                }
            }
            Self::Stocks(true) => {
                if en {
                    "Holdings"
                } else {
                    "보유 종목"
                }
            }
            Self::Compare => {
                if en {
                    "Review comparison"
                } else {
                    "과거 판단 비교"
                }
            }
            Self::Valuation => {
                if en {
                    "PER valuation"
                } else {
                    "기업가치 평가 · PER"
                }
            }
            Self::Scenarios => {
                if en {
                    "Scenario analysis"
                } else {
                    "투자 시나리오"
                }
            }
            Self::Search => {
                if en {
                    "Global search"
                } else {
                    "전체 검색"
                }
            }
            Self::Settings => {
                if en {
                    "Settings & backup"
                } else {
                    "설정 및 백업"
                }
            }
        }
    }
    pub fn menu() -> Vec<Self> {
        vec![
            Self::Dashboard,
            Self::Intelligence,
            Self::Stocks(true),
            Self::Stocks(false),
            Self::Research,
            Self::Library,
            Self::Documents(Kind::Thesis),
            Self::Documents(Kind::Journal),
            Self::Documents(Kind::Decision),
            Self::Documents(Kind::Event),
            Self::Documents(Kind::Review),
            Self::Valuation,
            Self::Scenarios,
            Self::Compare,
            Self::Search,
            Self::Settings,
        ]
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub library: crate::library::Layout,
    pub intelligence: crate::intelligence::Preferences,
    pub telegram: crate::telegram::Preferences,
    pub feeds: crate::feeds::Preferences,
    pub layout: crate::workspace::Layout,
    pub dark: bool,
    pub english: bool,
    pub font: f32,
    pub page: Page,
    pub right_panel: bool,
    pub sidebar: bool,
    pub backup_dir: PathBuf,
    pub keep: usize,
    pub tabs: Vec<String>,
    pub pinned: Vec<String>,
    pub menu: Vec<Page>,
    pub hidden: Vec<Page>,
    pub cards: [bool; 4],
    pub last_document: Option<String>,
    pub active_stock: Option<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            library: Default::default(),
            intelligence: Default::default(),
            telegram: Default::default(),
            feeds: Default::default(),
            layout: Default::default(),
            dark: false,
            english: false,
            font: 14.,
            page: Page::Dashboard,
            right_panel: true,
            sidebar: true,
            backup_dir: PathBuf::new(),
            keep: 14,
            tabs: vec![],
            pinned: vec![],
            menu: Page::menu(),
            hidden: vec![],
            cards: [true; 4],
            last_document: None,
            active_stock: None,
        }
    }
}
#[derive(Clone, Default)]
pub struct Filter {
    pub archived: bool,
    pub unclassified_only: bool,
    pub decision: DecisionFilter,
    pub chronological: bool,
    pub days: u16,
    pub kind: Option<Kind>,
    pub stock: Option<String>,
    pub query: String,
    /// Articles carrying one industry, theme or category, or none at all.
    pub topic: Option<crate::article_topics::Pick>,
    pub trash: bool,
    pub offset: usize,
    pub generation: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ListState {
    query: String,
    offset: usize,
    archived: bool,
    unclassified_only: bool,
}

impl ListState {
    fn key(page: Page) -> Option<&'static str> {
        match page {
            Page::Documents(kind) => Some(kind.key()),
            Page::Search => Some("search"),
            _ => None,
        }
    }

    fn snapshot(filter: &Filter) -> Self {
        Self {
            query: filter.query.clone(),
            offset: filter.offset,
            archived: filter.archived,
            unclassified_only: filter.unclassified_only,
        }
    }

    fn restore(&self, filter: &mut Filter) {
        filter.query.clone_from(&self.query);
        filter.offset = self.offset;
        filter.archived = self.archived;
        filter.unclassified_only = self.unclassified_only;
    }
}

pub enum Command {
    Library(crate::library::view::Job),
    Telegram(crate::telegram::Job),
    Related(String, Vec<String>, String, String),
    Image(String, Vec<u8>, Option<Box<Document>>),
    Palette(u64, String),
    CaptureTheses(u64, String, usize, Option<String>),
    ReviewEntries(u64, String, String, usize),
    ReviewSnapshot(usize, String, i64),
    Refresh(Filter),
    Load(String),
    LoadSplit(String),
    Save(Box<Document>, String),
    FinancialCell(Vec<(String, String, crate::research_view::FinancialChange)>),
    /// A company to save and the status line to show once it is saved.
    Stock(Box<Stock>, String),
    /// Companies to save together (a category change or a move between
    /// lists) and the status line to show once all are saved.
    Stocks(Vec<Stock>, String),
    Versions(String),
    Template(Template),
    RecordChange(crate::deletion::Stored, bool),
    Prefs(Box<Preferences>),
    Backup,
    Backups,
    Verify(PathBuf),
    Restore(PathBuf),
    Export(PathBuf, String),
    Import(PathBuf),
    Attach(String, PathBuf, Option<Box<Document>>),
    Demo,
    RemoveDemo,
    Integrity,
    Shutdown,
    Setting(String, String),
}
pub enum Event {
    Library(crate::library::view::Apply),
    Telegram(Result<crate::telegram::Reply, String>),
    Related(String, Vec<Document>),
    Attachments(String, Vec<Attachment>),
    Palette(u64, Vec<Summary>, Vec<crate::workspace::ReportHit>),
    CaptureTheses(u64, Result<(Vec<Summary>, Option<String>), String>),
    Desk(u64, Box<crate::workspace::Feed>),
    ReviewEntries(u64, Vec<crate::review_compare::Entry>),
    ReviewSnapshot(usize, String, Box<Version>),
    Listing(u64, Vec<Summary>, Vec<Stock>, [i64; 4], Vec<Template>),
    Loaded(Box<Document>, Vec<Attachment>),
    SplitLoaded(Box<Document>),
    Saved(String),
    FinancialCellResult(Result<(), String>),
    Versions(String, Vec<Version>),
    Backups(Vec<BackupInfo>),
    RecordChanged(crate::deletion::Stored, bool, Result<(), String>),
    Message(String),
    Error(String),
    SaveFailed(Box<Document>, String),
    Restored(Result<Box<Preferences>, String>),
    Stopped,
}
/// Pick the status text for the chosen UI language.
fn lang(english: bool, ko: &str, en: &str) -> String {
    if english { en } else { ko }.to_owned()
}

fn worker(
    mut db: Database,
    rx: Receiver<Command>,
    tx: Sender<Event>,
    mut prefs: Preferences,
    ctx: egui::Context,
) {
    let send = |e| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    let mut backup_check = Instant::now() - Duration::from_secs(61);
    let mut failed_saves = std::collections::HashSet::new();
    loop {
        if backup_check.elapsed() > Duration::from_secs(60) {
            backup_check = Instant::now();
            let day = chrono::Local::now().format("%Y-%m-%d").to_string();
            if db.setting("last_backup").ok().flatten().as_deref() != Some(&day) {
                match backup::create(&db, &prefs.backup_dir, prefs.keep)
                    .and_then(|_| db.set_setting("last_backup", &day))
                {
                    Ok(_) => send(Event::Message(
                        if prefs.english {
                            "Daily backup complete"
                        } else {
                            "오늘 자동 백업을 완료했습니다"
                        }
                        .into(),
                    )),
                    Err(e) => send(Event::Error(if prefs.english {
                        format!("Automatic backup failed: {e:#}")
                    } else {
                        format!("자동 백업 실패: {e:#}")
                    })),
                }
            }
        }
        let cmd = match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        if matches!(cmd, Command::Shutdown) {
            send(Event::Stopped);
            break;
        }
        if !failed_saves.is_empty()
            && matches!(
                cmd,
                Command::Restore(_) | Command::Backup | Command::Export(..) | Command::Import(_)
            )
        {
            let message = lang(
                prefs.english,
                "먼저 저장 실패한 초안을 복구하세요",
                "Recover failed saves first",
            );
            if matches!(cmd, Command::Restore(_)) {
                send(Event::Restored(Err(message)));
            } else {
                send(Event::Error(message));
            }
            continue;
        }
        let result = (|| -> Result<()> {
            match cmd {
                Command::Library(job) => send(Event::Library(job(&mut db)?)),
                Command::Palette(g, q) => {
                    let docs = db.list(None, None, &q, false, 0)?;
                    send(Event::Palette(
                        g,
                        docs,
                        crate::workspace::report_hits(&db, &q)?,
                    ));
                }
                Command::CaptureTheses(generation, query, offset, linked) => {
                    send(Event::CaptureTheses(
                        generation,
                        db.capture_theses(&query, offset, linked.as_deref())
                            .map_err(|error| error.to_string()),
                    ))
                }
                Command::ReviewEntries(g, stock, query, offset) => send(Event::ReviewEntries(
                    g,
                    db.review_entries(&stock, &query, offset)?,
                )),
                Command::ReviewSnapshot(side, stock, id) => {
                    let snapshot = db.review_snapshot(&stock, id)?;
                    send(Event::ReviewSnapshot(side, stock, Box::new(snapshot)));
                }
                Command::Refresh(f) => {
                    let mut feed = crate::workspace::Feed::load(&db, f.stock.as_deref())?;
                    if f.kind == Some(Kind::Event) {
                        feed.event_days = crate::workspace::Feed::event_days(&db)?;
                    }
                    if prefs.page == Page::Dashboard || f.kind == Some(Kind::Event) {
                        feed.research = Some(
                            crate::research_desk::ResearchDesk::load(&db, &feed.upcoming)
                                .unwrap_or_else(crate::research_desk::ResearchDesk::unavailable),
                        );
                    }
                    send(Event::Desk(f.generation, Box::new(feed)));
                    send(Event::Listing(
                        f.generation,
                        db.list_view(
                            &f,
                            if f.trash || f.chronological {
                                None
                            } else {
                                Some(f.archived)
                            },
                        )?,
                        db.stocks()?,
                        db.counts()?,
                        db.all_templates()?,
                    ));
                }
                Command::Related(id, stocks, date, created) => {
                    let mut related = vec![];
                    if !stocks.is_empty() {
                        let ids = serde_json::to_string(&stocks)?;
                        let mut stmt = db.conn.prepare(
                            "SELECT d.json FROM documents d
                             WHERE d.id != ?1 AND d.deleted = 0 AND d.kind = ?2
                               AND EXISTS (
                                 SELECT 1 FROM entity_links l WHERE l.document_id = d.id
                                 AND l.stock_id IN (SELECT value FROM json_each(?3))
                               )
                               AND (d.kind != 'review' OR d.date < ?4
                                 OR (d.date = ?4 AND json_extract(d.json, '$.created') < ?5))
                               AND (d.kind != 'event' OR d.date >= date('now', 'localtime'))
                               AND (?6 = 0 OR json_extract(d.json, '$.indicator.name') > '')
                             ORDER BY CASE WHEN d.kind = 'event' THEN d.date END,
                                      d.date DESC, d.updated DESC
                             LIMIT ?7",
                        )?;
                        for (kind, indicators, limit) in [
                            (Kind::Review, false, 1),
                            (Kind::Thesis, false, 1),
                            (Kind::Note, false, 1),
                            (Kind::Event, false, 1),
                            (Kind::Note, true, 3),
                        ] {
                            let mut rows = stmt.query(rusqlite::params![
                                id,
                                kind.key(),
                                ids,
                                date,
                                created,
                                indicators,
                                limit
                            ])?;
                            while let Some(row) = rows.next()? {
                                let document: Document =
                                    serde_json::from_str(&row.get::<_, String>(0)?)?;
                                if !related.iter().any(|item: &Document| item.id == document.id) {
                                    related.push(document);
                                }
                            }
                        }
                    }
                    send(Event::Related(id, related));
                }
                Command::LoadSplit(id) => send(Event::SplitLoaded(Box::new(db.document(&id)?))),
                Command::Load(id) => send(Event::Loaded(
                    Box::new(db.document(&id)?),
                    db.attachments(&id)?,
                )),
                Command::FinancialCell(updates) => {
                    let result = crate::research_view::save_financial_edits(&mut db, updates)
                        .map_err(|error| error.to_string());
                    send(Event::FinancialCellResult(result));
                }
                Command::Save(d, reason) => {
                    let saved = (|| -> Result<()> {
                        let draft_dir = db.root.join("drafts");
                        std::fs::create_dir_all(&draft_dir)?;
                        let path = draft_dir.join(format!("{}.json", d.id));
                        crate::database::validate_id(&d.id)?;
                        let temp = path.with_extension("pending");
                        let mut f = std::fs::File::create(&temp)?;
                        use std::io::Write;
                        f.write_all(&serde_json::to_vec(&d)?)?;
                        f.sync_all()?;
                        drop(f);
                        std::fs::rename(temp, &path)?;
                        db.save_document(&d, &reason)?;
                        let _ = std::fs::remove_file(path);
                        Ok(())
                    })();
                    match saved {
                        Ok(()) => {
                            failed_saves.remove(&d.id);
                            send(Event::Saved(d.id.clone()));
                        }
                        Err(e) => {
                            failed_saves.insert(d.id.clone());
                            send(Event::SaveFailed(
                                d,
                                format!(
                                    "{}: {e:#}",
                                    lang(prefs.english, "저장 실패", "Save failed")
                                ),
                            ));
                        }
                    }
                }
                Command::Stock(s, message) => {
                    db.save_stock(&s)?;
                    send(Event::Message(message.clone()));
                }
                Command::Stocks(stocks, message) => {
                    for s in &stocks {
                        db.save_stock(s)?;
                    }
                    send(Event::Message(message.clone()));
                }
                Command::Versions(id) => send(Event::Versions(id.clone(), db.versions(&id)?)),
                Command::Template(t) => {
                    db.save_template(&t)?;
                    send(Event::Message(lang(
                        prefs.english,
                        "질문지를 저장했습니다",
                        "Template saved",
                    )));
                }
                Command::RecordChange(item, restore) => {
                    let result = item.apply(&mut db, &prefs.backup_dir, restore, &failed_saves);
                    send(Event::RecordChanged(
                        item,
                        restore,
                        result.map_err(|e| format!("{e:#}")),
                    ));
                }
                Command::Telegram(job) => {
                    let result =
                        crate::telegram::work(&db.conn, job).map_err(|error| format!("{error:#}"));
                    send(Event::Telegram(result));
                }
                Command::Prefs(p) => {
                    db.set_setting("preferences", &serde_json::to_string(&p)?)?;
                    prefs = *p;
                }
                Command::Setting(key, value) => db.set_setting(&key, &value)?,
                Command::Backup => {
                    let b = backup::create(&db, &prefs.backup_dir, prefs.keep)?;
                    send(Event::Message(format!(
                        "{}: {}",
                        lang(prefs.english, "백업 완료", "Backup complete"),
                        b.path.display()
                    )));
                    send(Event::Backups(backup::list(&prefs.backup_dir)?));
                }
                Command::Backups => send(Event::Backups(backup::list(&prefs.backup_dir)?)),
                Command::Verify(p) => {
                    let b = backup::verify(&p)?;
                    send(Event::Message(format!(
                        "{}: {} · {} bytes",
                        lang(prefs.english, "백업 무결성 정상", "Backup verified"),
                        b.created,
                        b.bytes
                    )));
                }
                Command::Restore(p) => match backup::restore(&mut db, &p, &prefs.backup_dir) {
                    Ok(b) => {
                        let mut restored = load_preferences(&db);
                        restored.backup_dir.clone_from(&prefs.backup_dir);
                        prefs = restored.clone();
                        send(Event::Restored(Ok(Box::new(restored))));
                        send(Event::Message(format!(
                            "복원 완료. 복원 전 데이터: {}",
                            b.path.display()
                        )));
                    }
                    Err(error) => send(Event::Restored(Err(format!("{error:#}")))),
                },
                Command::Export(path, format) => {
                    let data = db.export()?;
                    match format.as_str() {
                        "json" => std::fs::write(&path, serde_json::to_vec_pretty(&data)?)?,
                        "csv" => {
                            let mut w = csv::Writer::from_path(&path)?;
                            w.write_record([
                                "id", "kind", "date", "title", "body", "tags", "deleted",
                            ])?;
                            for d in &data.documents {
                                w.write_record([
                                    &d.id,
                                    d.kind.key(),
                                    &d.date,
                                    &csv_safe(&d.title),
                                    &csv_safe(&d.body),
                                    &csv_safe(&d.tags),
                                    &d.deleted.to_string(),
                                ])?;
                            }
                            w.flush()?;
                        }
                        _ => {
                            let text = data
                                .documents
                                .iter()
                                .map(Document::markdown)
                                .collect::<Vec<_>>()
                                .join("\n\n---\n\n");
                            std::fs::write(&path, text)?;
                        }
                    }
                    send(Event::Message(format!(
                        "{}: {}",
                        lang(prefs.english, "내보내기 완료", "Exported"),
                        path.display()
                    )));
                }
                Command::Import(path) => {
                    let data: Export = serde_json::from_slice(&std::fs::read(path)?)?;
                    backup::create(&db, &prefs.backup_dir.join("before-import"), usize::MAX)?;
                    let n = db.import(data)?;
                    send(Event::Message(if prefs.english {
                        format!("Imported {n} records. JSON does not include attachments; use a full backup for them.")
                    } else {
                        format!("기록 {n}개를 가져왔습니다. JSON에는 첨부 파일이 포함되지 않으니 첨부까지 옮기려면 전체 백업을 사용하세요.")
                    }));
                }
                Command::Image(id, bytes, draft) => {
                    let temp = db
                        .root
                        .join(format!("clipboard-{}.bmp", crate::domain::id()));
                    std::fs::write(&temp, bytes)?;
                    let saved = db.attach_with_draft(&id, &temp, draft.as_deref());
                    let _ = std::fs::remove_file(temp);
                    saved?;
                    send(Event::Attachments(id.clone(), db.attachments(&id)?));
                }
                Command::Attach(id, path, draft) => {
                    db.attach_with_draft(&id, &path, draft.as_deref())?;
                    send(Event::Attachments(id.clone(), db.attachments(&id)?));
                    send(Event::Message(lang(
                        prefs.english,
                        "첨부 파일을 저장했습니다",
                        "Attachment saved",
                    )));
                }
                Command::Demo => {
                    if db.stocks()?.iter().any(|s| s.id == "atlas-demo-stock") {
                        anyhow::bail!("예시 자료가 이미 있습니다")
                    }
                    let s = Stock {
                        id: "atlas-demo-stock".into(),
                        name: "[예시] Atlas Semiconductor".into(),
                        ticker: "DEMO".into(),
                        industry: "반도체 / Semiconductor".into(),
                        tags: "예시 데이터".into(),
                        ..Stock::default()
                    };
                    db.save_stock(&s)?;
                    for kind in [Kind::Journal, Kind::Review, Kind::Thesis] {
                        let mut d = Document::new(kind);
                        d.id = format!("atlas-demo-{}", kind.key());
                        d.title = format!("[예시] {} · 사실과 가정 구분하기", kind.label(false));
                        d.body="# 연구를 시작하는 방법\n\n이 문서는 가상의 사용 예시입니다. 실제 기업의 실적이나 시세를 나타내지 않습니다.\n\n- [x] 객관적 사실과 해석을 구분한다\n- [ ] 반대 증거를 확인한다\n- [ ] 다음 검토일을 정한다\n\n**좋은 질문:** 가격이 아니라 기업의 미래 가치가 변했는가?".into();
                        d.stock_ids.push(s.id.clone());
                        d.tags = "예시 데이터".into();
                        db.save_document(&d, "예시 생성")?;
                    }
                    send(Event::Message(lang(
                        prefs.english,
                        "가상의 예시 자료를 만들었습니다",
                        "Fictional examples created",
                    )));
                }
                Command::RemoveDemo => {
                    for kind in [Kind::Journal, Kind::Review, Kind::Thesis] {
                        if let Ok(mut d) = db.document(&format!("atlas-demo-{}", kind.key())) {
                            d.deleted = true;
                            d.updated = now();
                            db.save_document(&d, "예시 삭제")?;
                        }
                    }
                    for mut s in db
                        .stocks()?
                        .into_iter()
                        .filter(|s| s.id == "atlas-demo-stock")
                    {
                        s.deleted = true;
                        db.save_stock(&s)?;
                    }
                    send(Event::Message(lang(
                        prefs.english,
                        "예시 자료를 삭제했습니다",
                        "Examples deleted",
                    )));
                }
                Command::Integrity => {
                    db.integrity()?;
                    crate::library::store::verify_originals(&db)?;
                    send(Event::Message(lang(
                        prefs.english,
                        "데이터베이스 무결성 정상",
                        "Database integrity verified",
                    )));
                }
                Command::Shutdown => {}
            }
            Ok(())
        })();
        if let Err(e) = result {
            tracing::error!(error=%e,"background operation failed");
            send(Event::Error(format!(
                "{}: {e:#}",
                lang(prefs.english, "작업 실패", "Operation failed")
            )));
        }
    }
}
fn csv_safe(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}

pub struct Atlas {
    pub library: crate::library::Library,
    pub(crate) intelligence: crate::intelligence::State,
    pub(crate) telegram: crate::telegram::State,
    pub desk: crate::workspace::Desk,
    pub(crate) ui_audit: crate::ui_audit::Panel,
    pub(crate) material_import: Option<crate::import_material::Draft>,
    pub prefs: Preferences,
    pub root: PathBuf,
    pub tx: Sender<Command>,
    pub rx: Receiver<Event>,
    pub thread: Option<std::thread::JoinHandle<()>>,
    pub documents: Vec<Summary>,
    pub stocks: Vec<Stock>,
    pub counts: [i64; 4],
    pub templates: Vec<Template>,
    pub filter: Filter,
    pub selected: Option<String>,
    pub editor: Option<Document>,
    pub dirty: bool,
    pub edited_at: Instant,
    pub pending: usize,
    pub status: String,
    pub error: Option<String>,
    pub versions: Vec<Version>,
    pub comparison: Option<Document>,
    pub picker: crate::review_compare::Picker,
    pub attachments: Vec<Attachment>,
    pub backups: Vec<BackupInfo>,
    pub stock_editor: Option<Stock>,
    pub(crate) quotes: crate::quotes::Book,
    pub(crate) pulse: crate::market_pulse::Pulse,
    pub(crate) feeds: crate::feeds::Feeds,
    pub(crate) feed_view: crate::feeds_view::View,
    pub(crate) improvement: crate::improvement_notes_view::State,
    pub(crate) themes: crate::themes::Book,
    pub(crate) themes_view: crate::themes_view::View,
    /// News and filings of the companies whose pages are open.
    pub(crate) news: crate::stock_news::News,
    pub(crate) news_view: crate::stock_news_view::View,
    /// 리서치 허브 목록(종목 · 기업 · 주제)의 대상, 필터, 불러온 쪽.
    pub(crate) hub: crate::hub::view::State,
    /// 연구 데스크의 검증 필요 카드를 다시 읽어야 하면 참.
    pub(crate) desk_hub_stale: bool,
    pub(crate) research: crate::broker_reports::Research,
    pub(crate) broker_saves: crate::broker_reports_save::Saver,
    pub(crate) broker_view: crate::broker_reports_view::Chapter,
    pub(crate) research_board: crate::md_board::Board,
    pub(crate) topic_index: crate::article_topics::Index,
    pub(crate) stock_board: crate::md_board::Board,
    pub(crate) stock_reports: crate::stock_reports::State,
    pub(crate) stock_comment: crate::stock_comment::State,
    pub(crate) md_reader: Option<crate::md_reader::Reading>,
    pub(crate) feed_link: crate::feeds_link::Link,
    pub(crate) market_history: crate::market_history::Book,
    pub(crate) letters: crate::letters_view::State,
    pub(crate) kind_catalog: Option<crate::kind_catalog::Catalog>,
    pub template_editor: Option<Template>,
    pub removal: Option<crate::deletion::Request>,
    pub removal_pending: bool,
    pub restore_path: Option<PathBuf>,
    pub preview: bool,
    pub focus: bool,
    pub(crate) report_fullscreen: Option<crate::report_fullscreen::Fullscreen>,
    pub palette: bool,
    pub palette_query: String,
    pub editor_find: String,
    pub active_stock: Option<String>,
    pub valuation: crate::ui::ValuationForm,
    pub scenario_form: crate::ui::ScenarioForm,
    pub closing: bool,
    pub restoring: bool,
    pub save_failed: bool,
    pub failed_documents: Vec<Document>,
    pub markdown_cache: egui_commonmark::CommonMarkCache,
    pub last_autosave: Instant,
    ime_original: Option<Document>,
    journal_draft: Option<Document>,
}
fn load_preferences(db: &Database) -> Preferences {
    let mut prefs = db
        .setting("preferences")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Preferences>(&s).ok())
        .unwrap_or_default();
    for entries in [&mut prefs.menu, &mut prefs.hidden] {
        entries.retain(|page| !matches!(page, Page::Collections | Page::Documents(Kind::Note)));
    }
    if prefs.page == Page::Collections
        || (prefs.page == Page::Documents(Kind::Note)
            && prefs.last_document.is_none()
            && prefs.active_stock.is_none())
    {
        prefs.page = Page::Telegram;
    }
    if !prefs.menu.contains(&Page::Library) {
        prefs.menu.insert(1.min(prefs.menu.len()), Page::Library)
    }
    let defaults = crate::workspace::default_keys();
    let saved = prefs.layout.shortcuts.len();
    if saved > defaults.len() {
        prefs.layout.shortcuts = defaults;
    } else if saved < defaults.len() {
        // A newer version adds actions at the end: keep the keys already
        // chosen and give the new actions their default unless it is taken.
        for key in &defaults[saved..] {
            let taken = prefs.layout.shortcuts.contains(key);
            prefs
                .layout
                .shortcuts
                .push(if taken { String::new() } else { key.clone() });
        }
    }
    if prefs.layout.theme == crate::theme::Theme::Graphite && !prefs.dark {
        prefs.layout.theme = crate::theme::Theme::Paper;
    }
    prefs.dark = prefs.layout.theme.is_dark();
    for page in Page::menu().into_iter().chain([Page::Telegram]) {
        if !prefs.menu.contains(&page) {
            prefs.menu.push(page);
        }
    }
    crate::fonts::migrate_text_size(&mut prefs.font, &mut prefs.layout.zoom);
    crate::document_viewer::migrate_reader_size(&mut prefs.layout);
    prefs.layout.zoom = crate::fonts::normalize_zoom(prefs.layout.zoom);
    prefs
        .layout
        .screen_fit
        .get_or_insert(prefs.layout.zoom == 1.);
    prefs.layout.home_order.retain(|i| *i < prefs.cards.len());
    crate::collections::normalize(&mut prefs.layout);
    prefs.library.remove_legacy_trash_views();
    if prefs.backup_dir.as_os_str().is_empty() {
        prefs.backup_dir = db.root.join("backups");
    }
    prefs
}

impl Atlas {
    pub fn new(cc: &eframe::CreationContext<'_>, db: Database) -> Self {
        let root = db.root.clone();
        let prefs = load_preferences(&db);
        let english_ui = prefs.english;
        crate::theme::install_fonts(&cc.egui_ctx);
        let valuation = db
            .setting("valuation")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let scenario_form = db
            .setting("scenario_form")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let p = prefs.clone();
        let ctx = cc.egui_ctx.clone();
        let thread = std::thread::spawn(move || worker(db, commands, events, p, ctx));
        let mut failed_documents = vec![];
        if let Ok(entries) = std::fs::read_dir(root.join("drafts")) {
            for entry in entries.flatten() {
                if entry.path().extension().is_some_and(|e| e == "json") {
                    if let Ok(bytes) = std::fs::read(entry.path()) {
                        if let Ok(d) = serde_json::from_slice::<Document>(&bytes) {
                            failed_documents.push(d);
                        }
                    }
                }
            }
        }
        let mut app = Self {
            intelligence: Default::default(),
            library: Default::default(),
            desk: Default::default(),
            ui_audit: Default::default(),
            material_import: None,
            prefs,
            quotes: crate::quotes::Book::new(&root),
            pulse: crate::market_pulse::Pulse::new(&root),
            feeds: crate::feeds::Feeds::new(&root),
            feed_view: Default::default(),
            improvement: Default::default(),
            themes: crate::themes::Book::new(&root),
            themes_view: Default::default(),
            news: crate::stock_news::News::new(&root),
            news_view: Default::default(),
            hub: Default::default(),
            desk_hub_stale: true,
            research: crate::broker_reports::Research::new(&root),
            broker_saves: Default::default(),
            broker_view: Default::default(),
            research_board: Default::default(),
            topic_index: Default::default(),
            stock_board: Default::default(),
            stock_reports: Default::default(),
            stock_comment: Default::default(),
            md_reader: None,
            feed_link: crate::feeds_link::Link::new(&root),
            market_history: crate::market_history::Book::new(&root),
            letters: Default::default(),
            root,
            tx,
            rx,
            thread: Some(thread),
            documents: vec![],
            stocks: vec![],
            counts: [0; 4],
            templates: vec![],
            filter: Filter::default(),
            selected: None,
            editor: None,
            dirty: false,
            edited_at: Instant::now(),
            pending: 0,
            status: lang(english_ui, "준비 완료", "Ready"),
            error: None,
            versions: vec![],
            comparison: None,
            picker: Default::default(),
            attachments: vec![],
            backups: vec![],
            stock_editor: None,
            kind_catalog: None,
            template_editor: None,
            removal: None,
            removal_pending: false,
            restore_path: None,
            preview: false,
            focus: false,
            report_fullscreen: None,
            palette: false,
            palette_query: String::new(),
            editor_find: String::new(),
            active_stock: None,
            valuation,
            scenario_form,
            closing: false,
            restoring: false,
            save_failed: false,
            failed_documents,
            markdown_cache: Default::default(),
            telegram: Default::default(),
            last_autosave: Instant::now(),
            ime_original: None,
            journal_draft: None,
        };
        let last_tab = app.prefs.layout.stock_tab.min(crate::hub::view::STOCK_TAB);
        app.desk.settings_tab = app.prefs.layout.settings_tab.min(9);
        let last_document = app.prefs.last_document.clone();
        let active_stock = app.prefs.active_stock.clone();
        crate::workspace::apply_layout(&app, &cc.egui_ctx);
        app.navigate(app.prefs.page);
        if let Some(id) = active_stock {
            app.active_stock = Some(id.clone());
            app.filter.stock = Some(id);
            app.desk.tab = last_tab;
            app.filter.chronological = last_tab == 6;
            app.filter.kind = match last_tab {
                1 => Some(Kind::Review),
                2 => Some(Kind::Thesis),
                5 => Some(Kind::Note),
                8 => Some(Kind::Decision),
                9 => Some(Kind::Journal),
                _ => None,
            };
            app.refresh();
        }
        if let Some(id) = last_document {
            app.open(id);
            app.persist();
        }
        app
    }
    pub fn t<'a>(&self, ko: &'a str, en: &'a str) -> &'a str {
        if self.prefs.english {
            en
        } else {
            ko
        }
    }
    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
    pub fn refresh(&mut self) {
        self.filter.generation += 1;
        self.send(Command::Refresh(self.filter.clone()));
    }
    pub fn navigate(&mut self, page: Page) {
        // 매크로 · 산업 분석글은 리서치 라이브러리에서 관리한다.
        let page = match page {
            Page::Documents(kind @ (Kind::Macro | Kind::Industry)) => {
                self.prefs.layout.research_industry = kind == Kind::Industry;
                self.prefs.layout.research_reports = false;
                Page::Research
            }
            other => other,
        };
        crate::decision_workspace::dismiss_report_link(self);
        self.desk.reading_settings = false;
        if page != self.prefs.page {
            let previous = (self.prefs.page, self.active_stock.clone(), self.desk.tab);
            self.desk.previous_pages.push(previous);
            if self.desk.previous_pages.len() > 24 {
                self.desk.previous_pages.remove(0);
            }
        }
        if page == Page::Search && self.prefs.page != Page::Search {
            self.desk.search_origin = Some(self.prefs.page);
            self.desk.search_focus = true;
        }
        self.desk.reader = None;
        self.md_reader = None;
        if let Some(key) = ListState::key(self.prefs.page).filter(|_| self.filter.generation > 0) {
            self.prefs
                .layout
                .record_lists
                .insert(key.into(), ListState::snapshot(&self.filter));
        }
        self.desk.company_origin = None;
        if page == Page::Telegram && self.prefs.page != page {
            self.telegram.enter();
        }
        if page == Page::Feeds && self.prefs.page != page {
            self.feeds.enter();
            self.feed_view.enter();
        }
        // The sidebar's 테마 on the theme screen goes back to the tiles.
        if page == Page::Themes && self.prefs.page == page && self.active_stock.is_none() {
            self.themes_view.back();
        }
        if page == Page::Research && self.prefs.page != page {
            crate::md_board::enter(self, crate::md_board::Slot::Research);
        }
        if matches!(page, Page::Intelligence | Page::ResearchInbox) {
            self.intelligence.invalidate();
        }
        // 글로벌 인텔리전스 opens at 일간 리서치; 연구 도구 is reached from there.
        if page == Page::Intelligence && self.prefs.page != page {
            crate::intelligence::leave_tools(self);
        }
        crate::library::view::flush(self, "화면 이동");
        crate::letters_view::flush(self);
        self.finish_interrupted_composition();
        self.flush("화면 이동");
        self.desk.context.clear();
        self.desk.points.clear();
        if self
            .desk
            .finance_edit
            .as_ref()
            .is_some_and(|edit| !edit.pending)
        {
            self.desk.finance_edit = None;
        }
        self.desk.multi = false;
        self.desk.chosen.clear();
        self.desk.find = false;
        self.desk.compact_inspector = false;
        self.desk.review_drawer = false;
        self.desk.read = false;
        self.desk.tab = 0;
        self.focus = false;
        if page == Page::Compare {
            self.picker.selected = [None, None];
            self.picker.pair = [None, None];
            if !self.picker.stock.is_empty() {
                self.refresh_picker();
            }
        }
        self.prefs.page = page;
        self.filter = Filter {
            unclassified_only: page == Page::Documents(Kind::Note),
            kind: match page {
                Page::Documents(k) => Some(k),
                _ => None,
            },
            generation: self.filter.generation,
            ..Filter::default()
        };
        if let Some(state) =
            ListState::key(page).and_then(|key| self.prefs.layout.record_lists.get(key))
        {
            state.restore(&mut self.filter);
        }
        self.selected = None;
        self.editor = None;
        self.journal_draft = None;
        self.active_stock = None;
        self.persist();
        self.refresh();
        if page == Page::Settings {
            self.send(Command::Backups);
        }
    }
    pub fn persist(&self) {
        let mut p = self.prefs.clone();
        p.layout.stock_tab = self.desk.tab;
        p.layout.settings_tab = self.desk.settings_tab;
        p.last_document = self
            .selected
            .clone()
            .filter(|id| !self.is_journal_draft(id));
        p.active_stock = self.active_stock.clone();
        if let Some(key) = ListState::key(p.page) {
            p.layout
                .record_lists
                .insert(key.into(), ListState::snapshot(&self.filter));
        }
        self.send(Command::Prefs(Box::new(p)));
    }
    pub fn mark_edited(&mut self) {
        self.dirty = true;
        self.edited_at = Instant::now();
        self.status = self.t("편집 중…", "Editing…").into();
        self.save_failed = false;
    }
    pub(crate) fn finish_interrupted_composition(&mut self) {
        if let Some(original) = self.ime_original.take() {
            if self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.id == original.id)
            {
                self.editor = Some(original);
            }
        }
        self.desk.ime_preedit = false;
    }

    pub fn flush(&mut self, reason: &str) {
        if self.dirty && !self.desk.ime_preedit {
            if self
                .journal_draft
                .as_ref()
                .zip(self.editor.as_ref())
                .is_some_and(|(draft, document)| {
                    if document.id != draft.id {
                        return false;
                    }
                    let mut content = document.clone();
                    if content.title.trim().is_empty() {
                        content.title.clear();
                    }
                    if content.body.trim().is_empty() {
                        content.body.clear();
                    }
                    // Timestamps are assigned by the save operation.
                    content.updated.clone_from(&draft.updated);
                    content == *draft
                })
            {
                self.dirty = false;
                self.status = self
                    .t("입력하지 않은 새 일기", "Empty journal draft")
                    .into();
                return;
            }
            if let Some(d) = &mut self.editor {
                d.updated = now();
                let d = d.clone();
                let id = d.id.clone();
                self.dirty = false;
                self.pending += 1;
                self.status = self.t("저장 중…", "Saving…").into();
                self.send(Command::Save(Box::new(d), reason.into()));
                self.finish_journal_draft(&id);
                self.last_autosave = Instant::now();
            }
        }
    }
    pub(crate) fn is_journal_draft(&self, id: &str) -> bool {
        self.journal_draft.as_ref().is_some_and(|d| d.id == id)
    }

    pub(crate) fn attach_file(&mut self, path: PathBuf) {
        if let Some(id) = self.selected.clone() {
            self.flush("첨부 전 저장");
            self.send(Command::Attach(
                id.clone(),
                path,
                self.attachment_draft(&id),
            ));
        }
    }

    pub(crate) fn attachment_draft(&self, id: &str) -> Option<Box<Document>> {
        self.journal_draft
            .as_ref()
            .filter(|draft| draft.id == id)
            .cloned()
            .map(Box::new)
    }

    fn finish_journal_draft(&mut self, id: &str) {
        if self.is_journal_draft(id) {
            self.journal_draft = None;
            if let Some(d) = self.editor.as_ref().filter(|d| d.id == id).cloned() {
                crate::workspace::remember_document(self, &d);
                self.persist();
            }
        }
    }

    pub fn open(&mut self, id: String) {
        self.desk.reader = None;
        self.finish_interrupted_composition();
        self.flush("문서 이동");
        self.attachments.clear();
        self.desk.read = false;
        self.desk.find = false;
        self.desk.related.clear();
        self.desk.related_key = None;
        self.selected = Some(id.clone());
        self.editor = None;
        self.journal_draft = None;
        self.comparison = None;
        self.send(Command::Load(id));
    }
    pub fn new_document(&mut self, kind: Kind) {
        self.new_document_for(kind, self.active_stock.clone());
    }

    pub(crate) fn new_document_for(&mut self, kind: Kind, stock: Option<String>) {
        self.desk.reader = None;
        self.finish_interrupted_composition();
        self.flush("새 기록");
        self.desk.focus_body = kind != Kind::Decision;
        self.desk.read = false;
        self.desk.find = false;
        self.desk.review_mode = 0;
        let mut d = Document::new(kind);
        if kind == Kind::Decision {
            d.decision_process = Some(crate::decision_process::DecisionProcess::from_templates(
                &self.prefs.layout.decision_templates,
            ));
            self.desk.block_edit = false;
        }
        if let Some(stock) = stock {
            d.stock_ids.push(stock);
        }
        self.selected = Some(d.id.clone());
        self.journal_draft = (kind == Kind::Journal).then(|| d.clone());
        if self.journal_draft.is_none() {
            crate::workspace::remember_document(self, &d);
        }
        self.editor = Some(d);
        self.attachments.clear();
        self.dirty = kind != Kind::Journal;
        if kind == Kind::Journal {
            self.status = self
                .t(
                    "새 일기 초안 · 입력하면 자동 저장",
                    "Journal draft · saves as you write",
                )
                .into();
        }
        self.edited_at = Instant::now();
    }
    pub fn poll(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Palette(g, h, reports) => {
                    if self.desk.generation == g {
                        self.desk.hits = h;
                        self.desk.report_hits = reports;
                    }
                }
                Event::Desk(g, data) => {
                    if self.filter.generation == g {
                        self.desk.deleted_documents = data.deleted_documents;
                        self.desk.upcoming = data.upcoming;
                        self.desk.event_days = data.event_days;
                        if let Some(research) = data.research {
                            self.desk.research = research;
                        }
                        self.desk.decisions = data.decisions;
                        self.desk.risks = data.risks;
                        self.desk.context = data.context;
                        self.desk.points = data.points;
                        self.desk.samples = data.samples;
                        self.desk.weights = data.weights;
                        if !self.desk.metrics.iter().any(|v| *v) {
                            // Every metric some review recorded.
                            self.desk.metrics.fill(true);
                        }
                    }
                }
                Event::ReviewEntries(g, entries) => {
                    if g == self.picker.generation {
                        self.picker.entries = entries;
                    }
                }
                Event::ReviewSnapshot(side, stock, snapshot) => {
                    if self.picker.stock == stock && self.picker.selected[side] == Some(snapshot.id)
                    {
                        self.picker.pair[side] = Some(*snapshot);
                    }
                }
                Event::Listing(g, d, s, c, t) => {
                    if g == self.filter.generation {
                        self.documents = d;
                        if self.stocks != s {
                            crate::library::view::refresh(self);
                        }
                        self.stocks = s;
                        self.counts = c;
                        self.templates = t.into_iter().filter(|item| !item.deleted).collect();
                    }
                }
                Event::Attachments(id, files) => {
                    if files.iter().any(|file| !file.deleted) {
                        self.finish_journal_draft(&id);
                    }
                    if self.selected.as_ref() == Some(&id) {
                        self.attachments = files;
                    }
                }
                Event::CaptureTheses(generation, result) => {
                    self.desk.thesis_lookup.accept(generation, result)
                }
                Event::Related(id, docs) => {
                    if self.selected.as_ref() == Some(&id) {
                        self.desk.related = docs;
                    }
                }
                Event::SplitLoaded(document) => self.desk.split_document = Some(*document),
                Event::Loaded(d, a) => {
                    if self.selected.as_deref() == Some(&d.id) {
                        self.attachments = a;
                        if !self.dirty {
                            self.prefs.layout.recent.retain(|x| x.0 != d.id);
                            if !d.deleted {
                                self.prefs
                                    .layout
                                    .recent
                                    .insert(0, (d.id.clone(), d.kind, d.display_title().into()));
                            }
                            self.prefs.layout.recent.truncate(10);
                            if !d.deleted {
                                crate::workspace::remember_document(self, &d);
                            }
                            self.persist();
                            self.editor = Some(*d);
                        }
                    }
                }
                Event::FinancialCellResult(result) => match result {
                    Ok(()) => {
                        self.desk.finance_edit = None;
                        self.status = "재무 기록 저장됨".into();
                        self.refresh();
                    }
                    Err(error) => {
                        if let Some(edit) = &mut self.desk.finance_edit {
                            edit.pending = false;
                            edit.error = Some(error);
                        }
                    }
                },
                Event::Saved(id) => {
                    crate::decision_workspace::source_changed(self, &id);
                    crate::decision_routes::changed(self);
                    self.pending = self.pending.saturating_sub(1);
                    self.failed_documents.retain(|d| d.id != id);
                    self.status = self.t("모든 변경 사항 저장됨", "All changes saved").into();
                    self.save_failed = !self.failed_documents.is_empty();
                    self.refresh();
                }
                Event::Versions(id, v) => {
                    if self.selected.as_deref() == Some(&id) {
                        self.versions = v;
                    }
                }
                Event::Backups(items) => self.backups = items,
                Event::RecordChanged(item, restore, result) => {
                    crate::deletion::finished(self, item, restore, result)
                }
                Event::Message(m) => {
                    self.status = m;
                    self.refresh();
                }
                Event::Error(e) => {
                    self.error = Some(e);
                }
                Event::SaveFailed(d, e) => {
                    self.pending = self.pending.saturating_sub(1);
                    self.save_failed = true;
                    self.closing = false;
                    self.failed_documents.retain(|x| x.id != d.id);
                    self.failed_documents.push(*d);
                    self.error = Some(e);
                    self.status = self
                        .t("저장 실패 · 복구 필요", "Save failed · recovery required")
                        .into();
                }
                Event::Library(apply) => apply(self),
                Event::Telegram(result) => crate::telegram::apply(self, result),
                Event::Restored(result) => {
                    self.restoring = false;
                    match result {
                        Ok(prefs) => {
                            self.prefs = *prefs;
                            self.library = Default::default();
                            self.intelligence = Default::default();
                            self.telegram = Default::default();
                            let decision = std::mem::take(&mut self.desk.decision);
                            self.desk = Default::default();
                            self.desk.decision = decision;
                            crate::decision_workspace::invalidate(self);
                            self.desk.settings_tab = 1;
                            self.switch_comparison_company(String::new());
                            self.editor = None;
                            self.selected = None;
                            self.dirty = false;
                            self.navigate(Page::Settings);
                        }
                        Err(message) => self.error = Some(message),
                    }
                }
                Event::Stopped => {}
            }
        }
    }
}
impl eframe::App for Atlas {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let was_restoring = self.restoring;
        self.poll();
        if was_restoring && !self.restoring {
            crate::workspace::apply_layout(self, ctx);
        }
        if self.restoring {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("작업 공간 복원 중…");
                });
            });
            if ctx.input(|input| input.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            return;
        }
        let mut composition_ended = false;
        ctx.input(|input| {
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit(text)) if !text.is_empty() => {
                        if !self.desk.ime_preedit {
                            self.ime_original = self.editor.clone();
                        }
                        self.desk.ime_preedit = true;
                        composition_ended = false;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Preedit(_)) => {
                        self.desk.ime_preedit = false;
                        self.ime_original = None;
                        composition_ended = true;
                    }
                    egui::Event::Ime(egui::ImeEvent::Disabled) if self.desk.ime_preedit => {
                        composition_ended = true;
                    }
                    _ => {}
                }
            }
        });
        if self
            .stock_editor
            .as_ref()
            .is_some_and(|draft| !self.stocks.iter().any(|stock| stock.id == draft.id))
        {
            self.kind_catalog
                .get_or_insert_with(|| crate::kind_catalog::Catalog::open(&self.root))
                .update(ctx);
        }
        self.quotes.poll();
        self.themes.poll();
        self.news.poll();
        self.research.poll();
        self.pulse.poll();
        if self.feeds.poll(&mut self.prefs.feeds.sources) {
            self.persist();
        }
        if let Some(found) = self.feed_link.poll() {
            // Channels unfollowed here stay out of later imports.
            let dismissed = &self.prefs.feeds.dismissed;
            let fresh: Vec<_> = found
                .iter()
                .map(crate::feeds_link::Found::source)
                .filter(|source| !dismissed.contains(&source.key()))
                .collect();
            let added = self.feeds.import(&mut self.prefs.feeds.sources, fresh);
            self.feed_link.added = Some(added);
            if added > 0 {
                self.persist();
            }
        }
        if self.feed_link.due() {
            self.feed_link.sync(ctx);
        }
        self.feeds.ensure(ctx, &self.prefs.feeds.sources);
        crate::intelligence::tick(self, ctx);
        crate::telegram::poll(self, ctx);
        crate::library::view::poll_embedded(self, ctx);
        crate::library::view::tick(self, ctx);
        crate::stock_reports::tick(self, ctx);
        crate::broker_reports_save::tick(self, ctx);
        crate::ui::render(self, ctx);
        crate::font_settings::keys(self, ctx);
        crate::font_settings::follow_screen(self, ctx);
        crate::decision_workspace::tick(self, ctx);
        crate::library::view::sync_embedded(self, ctx, frame);
        crate::intelligence::sync(self, ctx, frame);
        crate::telegram::sync(self, ctx, frame);
        crate::workspace::sync_read_record(self, ctx, frame);
        crate::md_reader::sync(self, ctx, frame);
        self.ui_audit.poll(ctx);
        if !crate::ui_audit::worker_active() {
            self.quotes.fetch_visible(ctx);
            self.themes.fetch(ctx);
            self.news.fetch(ctx);
            self.research.fetch(ctx);
        }
        if composition_ended && self.desk.ime_preedit {
            self.finish_interrupted_composition();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if crate::library::view::finish_embedded_edit(self) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.closing = true;
                return;
            }
            crate::library::view::flush(self, "종료 저장");
            if crate::decision_workspace::failed(self) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.error =
                    Some("투자 검토를 저장하지 못했습니다. 검토 화면에서 다시 저장하세요.".into());
            } else if self.save_failed {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.error = Some(
                    self.t(
                        "저장에 실패한 내용이 있습니다. 오류를 해결하고 Ctrl+S로 다시 저장하세요.",
                        "Some changes were not saved. Fix the error and press Ctrl+S to save again.",
                    )
                    .into(),
                );
            } else if self.dirty
                || self.pending > 0
                || self.removal_pending
                || self.telegram.saving
                || crate::decision_workspace::has_unsaved(self)
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.closing = true;
                self.finish_interrupted_composition();
                self.flush("종료 저장");
            }
        }
        if self.closing
            && self.pending == 0
            && !self.removal_pending
            && !self.telegram.saving
            && !self.dirty
            && !self.save_failed
            && !crate::decision_workspace::has_unsaved(self)
            && !crate::decision_workspace::failed(self)
            && !crate::library::view::finish_embedded_edit(self)
        {
            self.persist();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.dirty
            && !self.desk.ime_preedit
            && (self.edited_at.elapsed() > Duration::from_millis(800)
                || self.last_autosave.elapsed() > Duration::from_secs(5))
            && !self.save_failed
        {
            self.flush("자동 저장");
        }

        ctx.request_repaint_after(Duration::from_millis(200));
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::library::view::close_embedded(self);
        self.finish_interrupted_composition();
        self.flush("종료 저장");
        crate::library::view::flush(self, "종료 저장");
        crate::letters_view::flush(self);
        self.persist();
        self.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        crate::library::pdf::shutdown();
    }
}

pub fn data_dir() -> Result<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--data-dir") {
        return Ok(PathBuf::from(
            args.get(i + 1)
                .context("--data-dir 다음에 경로가 필요합니다")?,
        ));
    }
    let exe = std::env::current_exe()?;
    let parent = exe.parent().context("실행 파일 경로 오류")?;
    if args.iter().any(|a| a == "--portable") || parent.join("portable.txt").exists() {
        return Ok(parent.join("data"));
    }
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .context("LOCALAPPDATA가 없습니다. --portable을 사용하세요")?,
    )
    .join("InvestmentAtlas"))
}

//! 증권사 리포트 저장. NAVER의 리포트 PDF를 받아 기존 리포트 저장소(`research_reports`,
//! PDF 원본은 `attachments/<sha256>`)에 넣는다. 종목 리포트는 그 종목의 리포트 탭에,
//! 매크로 · 산업 리포트는 리포트 보관함에 들어간다. 증권사, 작성일, 투자의견, 목표주가,
//! 요약과 NAVER 주소를 함께 채우고, 그 주소로 이미 저장한 리포트를 알아본다.
//!
//! 받기와 PDF 읽기는 UI 밖에서 한 번에 하나씩 하고, 저장은 기존 DB 작업 줄을 탄다.
use crate::{
    app::{Atlas, Page},
    broker_reports::{self, Category, Detail, Report},
    database::Database,
    library::{
        store::{self, Imported, Prepared, TopicKind},
        view::job,
    },
};
use anyhow::Result;
use eframe::egui;
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    sync::mpsc::{self, TryRecvError},
};

/// Where NAVER's report pages start; saved reports keep one as their source.
const SOURCE_PREFIX: &str = "https://m.stock.naver.com/research/";
/// The summary copied into a saved report's 핵심 요약.
const SUMMARY_CHARS: usize = 4_000;

/// A report saved before, found by its NAVER address.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved {
    pub id: String,
    /// The company it is linked to, for company reports.
    pub stock: Option<String>,
}

/// Whether a report is stored, on its way, or neither.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Status {
    Unsaved,
    Saving,
    Saved(Saved),
}

/// The last save's outcome, shown on whichever report list is open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Notice {
    pub text: String,
    /// The stored report, to open from the notice.
    pub open: Option<Saved>,
    pub failed: bool,
}

#[derive(Clone)]
struct Request {
    report: Report,
    /// The company page it was saved from; company reports from elsewhere
    /// find (or make) their company by code.
    stock: Option<String>,
}

impl Request {
    fn is(&self, report: &Report) -> bool {
        self.report.category == report.category && self.report.id == report.id
    }
}

/// Why a PDF did not arrive.
#[derive(Debug, PartialEq)]
enum Failure {
    NoPdf,
    Download,
    Unreadable,
}

type Fetched = Result<(Detail, Prepared), Failure>;

#[derive(Default)]
pub(crate) struct Saver {
    queue: VecDeque<Request>,
    downloading: Option<(Request, mpsc::Receiver<Fetched>)>,
    importing: Option<Request>,
    /// Stored NAVER reports by address; read when first needed.
    saved: Option<HashMap<String, Saved>>,
    loading: bool,
    /// Bumped when reports change elsewhere, so an older read is dropped.
    generation: u64,
    pub notice: Option<Notice>,
}

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

/// NAVER reports already stored, by their NAVER address.
fn saved_reports(conn: &rusqlite::Connection) -> Result<HashMap<String, Saved>> {
    let mut statement = conn.prepare(
        "SELECT r.id, json_extract(r.meta,'$.source_url'),
            (SELECT c.stock FROM research_companies c WHERE c.report=r.id ORDER BY c.stock LIMIT 1)
         FROM research_reports r
         WHERE r.deleted=0 AND json_extract(r.meta,'$.source_url') LIKE ?",
    )?;
    let rows = statement.query_map([format!("{SOURCE_PREFIX}%")], |row| {
        Ok((
            row.get::<_, String>(1)?,
            Saved {
                id: row.get(0)?,
                stock: row.get(2)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn load_saved(a: &mut Atlas) {
    let s = &mut a.broker_saves;
    if s.saved.is_some() || s.loading {
        return;
    }
    s.loading = true;
    let generation = s.generation;
    job(
        a,
        |db| Ok(saved_reports(&db.conn).map_err(|e| format!("{e:#}"))),
        move |a, result| {
            let s = &mut a.broker_saves;
            if s.generation != generation {
                return;
            }
            s.loading = false;
            s.saved = Some(result.unwrap_or_else(|error| {
                tracing::warn!("Saved broker reports: {error}");
                HashMap::new()
            }));
        },
    );
}

/// Whether `report` is stored, being saved, or neither. The first call
/// reads which reports are stored.
pub(crate) fn status(a: &mut Atlas, report: &Report) -> Status {
    load_saved(a);
    let s = &a.broker_saves;
    if s.queue.iter().any(|r| r.is(report))
        || s.downloading.as_ref().is_some_and(|(r, _)| r.is(report))
        || s.importing.as_ref().is_some_and(|r| r.is(report))
    {
        return Status::Saving;
    }
    match s.saved.as_ref().and_then(|saved| saved.get(&report.url())) {
        Some(saved) => Status::Saved(saved.clone()),
        None => Status::Unsaved,
    }
}

/// Queues `report` to be saved; `stock` is the company page it came from.
pub(crate) fn save(a: &mut Atlas, report: Report, stock: Option<String>) {
    if status(a, &report) == Status::Unsaved {
        a.broker_saves.notice = None;
        a.broker_saves.queue.push_back(Request { report, stock });
    }
}

/// Reports were moved to or restored from the trash: read what is stored
/// again.
pub(crate) fn changed(a: &mut Atlas) {
    let s = &mut a.broker_saves;
    s.saved = None;
    s.loading = false;
    s.generation = s.generation.wrapping_add(1);
}

/// Opens a stored report: on its company's reports tab, or in the report
/// archive.
pub(crate) fn open(a: &mut Atlas, saved: &Saved) {
    match &saved.stock {
        Some(stock) if a.stocks.iter().any(|s| s.id == *stock && !s.deleted) => {
            crate::workspace::open_stock(a, stock);
            crate::research_view::select_company_tab(a, crate::stock_reports::TAB);
            crate::stock_reports::select(a, stock, saved.id.clone());
        }
        _ => {
            a.navigate(Page::Library);
            crate::library::view::open(a, saved.id.clone(), None);
        }
    }
}

/// The saved company with this KRX code, or a new one on no list.
pub(crate) fn company(a: &mut Atlas, code: &str, name: &str, message: String) -> String {
    if let Some(stock) = crate::stock_suggest::saved_listing(&a.stocks, code) {
        return stock.id.clone();
    }
    let listing = crate::themes_view::listing_for(a, code, name, "");
    crate::themes_view::unlisted_company(a, &listing, message)
}

/// A file name for the stored PDF: date, broker and title.
fn file_name(report: &Report) -> String {
    let words = format!("{} {} {}", report.date, report.broker, report.title);
    let cleaned: String = words
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let short: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = short.chars().take(120).collect();
    format!("{}.pdf", short.trim_end())
}

fn fetch(report: &Report) -> Fetched {
    let detail =
        broker_reports::read_detail(report.category, report.id, broker_reports::download_detail)
            .map_err(|error| {
                tracing::warn!("Broker report page: {error:#}");
                Failure::Download
            })?;
    let url = detail.pdf.clone().ok_or(Failure::NoPdf)?;
    let bytes = broker_reports::download_pdf(&url).map_err(|error| {
        tracing::warn!("Broker report PDF: {error:#}");
        Failure::Download
    })?;
    let prepared = Prepared::from_bytes(file_name(report), bytes).map_err(|error| {
        tracing::warn!("Broker report PDF: {error:#}");
        Failure::Unreadable
    })?;
    Ok((detail, prepared))
}

fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_owned(),
    }
}

/// Stores the PDF with the report's details, linked to `stock` if given.
/// A PDF stored before keeps what the user wrote and gains only what it
/// lacks. Returns the report id and whether the PDF was already stored.
pub(crate) fn store_report(
    db: &mut Database,
    prepared: Prepared,
    report: &Report,
    detail: &Detail,
    stock: Option<&str>,
) -> Result<(String, bool)> {
    let (id, duplicate) = match store::import(db, prepared, None, false)? {
        Imported::Created(id) => (id, false),
        Imported::Duplicate(id) => (id, true),
    };
    let mut r = store::load(&db.conn, &id)?;
    let mut values = vec![
        ("title", json!(report.title)),
        (
            "published_date",
            json!(report.date.format("%Y-%m-%d").to_string()),
        ),
        ("source_url", json!(report.url())),
    ];
    if !report.broker.is_empty() {
        values.push(("institution", json!(report.broker)));
    }
    if !detail.opinion.is_empty() {
        values.push(("investment_opinion", json!(detail.opinion)));
    }
    if let Some(target) = detail.target {
        values.push(("target_price", json!(target)));
        values.push(("currency", json!("KRW")));
    }
    if !detail.summary.is_empty() {
        values.push((
            "executive_summary",
            json!(clip(&detail.summary, SUMMARY_CHARS)),
        ));
    }
    for (key, value) in values {
        let empty = r.get(key).trim().is_empty();
        if !duplicate || empty {
            r.meta.insert(key.into(), value);
        }
    }
    if matches!(r.get("report_type").as_str(), "" | "미분류") {
        r.meta
            .insert("report_type".into(), json!(report.category.field().kind()));
    }
    if !report.sector.is_empty() && TopicKind::Industry.names(&r.meta).is_empty() {
        TopicKind::Industry.set_names(&mut r.meta, std::slice::from_ref(&report.sector));
    }
    if let Some(stock) = stock {
        if !r.stocks.iter().any(|s| s == stock) {
            r.stocks.push(stock.to_owned());
        }
    }
    r.deleted = false;
    store::save(db, &r, "NAVER 증권 리포트 저장")?;
    Ok((id, duplicate))
}

/// Moves queued reports through download (off the UI thread) and storage.
pub(crate) fn tick(a: &mut Atlas, ctx: &egui::Context) {
    let s = &mut a.broker_saves;
    if let Some((_, receiver)) = &s.downloading {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some((request, _)) = s.downloading.take() {
                    finish(a, request, result);
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                if let Some((request, _)) = s.downloading.take() {
                    finish(a, request, Err(Failure::Download));
                }
            }
        }
        return;
    }
    if s.importing.is_some() {
        return;
    }
    let Some(request) = s.queue.pop_front() else {
        return;
    };
    let report = request.report.clone();
    let (sender, receiver) = mpsc::channel();
    let repaint = ctx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(fetch(&report));
        repaint.request_repaint();
    });
    s.downloading = Some((request, receiver));
}

fn finish(a: &mut Atlas, request: Request, result: Fetched) {
    let en = a.prefs.english;
    let title = request.report.title.clone();
    let (detail, prepared) = match result {
        Ok(fetched) => fetched,
        Err(failure) => {
            let why = match failure {
                Failure::NoPdf => t(
                    en,
                    "NAVER에 이 리포트의 PDF가 없습니다.",
                    "NAVER has no PDF for this report.",
                ),
                Failure::Download => t(
                    en,
                    "PDF를 받지 못했습니다. 인터넷 연결을 확인하고 다시 저장하세요.",
                    "Could not download the PDF. Check the connection and save again.",
                ),
                Failure::Unreadable => t(
                    en,
                    "받은 PDF를 읽지 못했습니다.",
                    "The downloaded PDF could not be read.",
                ),
            };
            a.broker_saves.notice = Some(Notice {
                text: format!("{why} · {title}"),
                open: None,
                failed: true,
            });
            return;
        }
    };
    let stock = match (request.report.category, &request.stock) {
        (Category::Company, Some(id)) => Some(id.clone()),
        (Category::Company, None) => {
            let (code, name) = (request.report.code.clone(), request.report.name.clone());
            let message = if en {
                format!("Saved {name} as a company on no list")
            } else {
                format!("{name}을(를) 어느 목록에도 없는 종목으로 저장했습니다")
            };
            Some(company(a, &code, &name, message))
        }
        _ => None,
    };
    a.broker_saves.importing = Some(request.clone());
    let report = request.report;
    let linked = stock.clone();
    job(
        a,
        move |db| {
            Ok(
                store_report(db, prepared, &report, &detail, linked.as_deref())
                    .map(|(id, duplicate)| (id, duplicate, report.url()))
                    .map_err(|e| format!("{e:#}")),
            )
        },
        move |a, result| {
            let en = a.prefs.english;
            a.broker_saves.importing = None;
            match result {
                Ok((id, duplicate, url)) => {
                    let saved = Saved {
                        id,
                        stock: stock.clone(),
                    };
                    if let Some(map) = &mut a.broker_saves.saved {
                        map.insert(url, saved.clone());
                    }
                    let what = match (duplicate, stock.is_some()) {
                        (true, _) => t(
                            en,
                            "이미 저장한 PDF라 기존 리포트에 연결했습니다",
                            "Already stored; linked the existing report",
                        ),
                        (false, true) => {
                            t(en, "리포트 탭에 저장했습니다", "Saved to the Reports tab")
                        }
                        (false, false) => t(
                            en,
                            "리포트 보관함에 저장했습니다",
                            "Saved to the report archive",
                        ),
                    };
                    a.broker_saves.notice = Some(Notice {
                        text: format!("{what} · {title}"),
                        open: Some(saved),
                        failed: false,
                    });
                    if stock.is_some() {
                        crate::stock_reports::reload(a);
                    }
                    crate::library::view::refresh(a);
                }
                Err(error) => {
                    a.broker_saves.notice = Some(Notice {
                        text: format!(
                            "{} · {title} · {error}",
                            t(en, "저장하지 못했습니다", "Could not save")
                        ),
                        open: None,
                        failed: true,
                    });
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Stock;
    use chrono::NaiveDate;

    fn fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/research-sample.pdf"
        ))
        .unwrap()
    }

    fn company_report() -> Report {
        Report {
            category: Category::Company,
            id: 90_003,
            title: "가온소재, 가상 수주가 이끄는 이익 개선".into(),
            broker: "가상증권".into(),
            date: NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
            code: "900010".into(),
            name: "가온소재".into(),
            sector: String::new(),
            preview: String::new(),
        }
    }

    fn detail() -> Detail {
        Detail {
            opinion: "Buy".into(),
            target: Some(48_000),
            price: Some(36_500),
            summary: "가상 요약 첫 줄\n둘째 줄".into(),
            pdf: None,
        }
    }

    #[test]
    fn a_company_report_is_stored_with_its_details_and_found_again() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let stock = Stock {
            name: "가온소재".into(),
            ticker: "900010".into(),
            country: "KR".into(),
            ..Default::default()
        };
        db.save_stock(&stock)?;
        let report = company_report();
        let prepared = Prepared::from_bytes(file_name(&report), fixture())?;
        let (id, duplicate) = store_report(&mut db, prepared, &report, &detail(), Some(&stock.id))?;
        assert!(!duplicate);
        let stored = store::load(&db.conn, &id)?;
        assert_eq!(stored.title(), report.title);
        assert_eq!(stored.get("published_date"), "2026-12-11");
        assert_eq!(stored.get("institution"), "가상증권");
        assert_eq!(stored.get("investment_opinion"), "Buy");
        assert_eq!(stored.meta["target_price"], json!(48_000));
        assert_eq!(stored.get("report_type"), "종목");
        assert_eq!(stored.get("executive_summary"), "가상 요약 첫 줄\n둘째 줄");
        assert_eq!(stored.stocks, std::slice::from_ref(&stock.id));
        let items = crate::stock_reports::list(&db.conn, &stock.id)?;
        assert_eq!(items.len(), 1, "it shows on the company's Reports tab");
        let saved = saved_reports(&db.conn)?;
        assert_eq!(
            saved.get(&report.url()),
            Some(&Saved {
                id: id.clone(),
                stock: Some(stock.id.clone()),
            })
        );

        // The same PDF again keeps what the user changed and only fills gaps.
        let mut edited = stored.clone();
        edited.meta.insert("title".into(), json!("내가 고친 제목"));
        edited.meta.remove("investment_opinion");
        store::save(&mut db, &edited, "테스트")?;
        let prepared = Prepared::from_bytes(file_name(&report), fixture())?;
        let (again, duplicate) = store_report(&mut db, prepared, &report, &detail(), None)?;
        assert!(duplicate && again == id);
        let stored = store::load(&db.conn, &id)?;
        assert_eq!(stored.title(), "내가 고친 제목");
        assert_eq!(stored.get("investment_opinion"), "Buy");

        // A trashed report is no longer counted as saved.
        store::set_deleted(&mut db, std::slice::from_ref(&id), true)?;
        assert!(saved_reports(&db.conn)?.is_empty());
        Ok(())
    }

    #[test]
    fn an_industry_report_goes_to_the_archive_with_its_industry() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let report = Report {
            category: Category::Industry,
            id: 40_002,
            title: "가상 반도체 업황".into(),
            sector: "반도체".into(),
            code: String::new(),
            name: String::new(),
            ..company_report()
        };
        let plain = Detail {
            opinion: String::new(),
            target: None,
            price: None,
            ..detail()
        };
        let prepared = Prepared::from_bytes(file_name(&report), fixture())?;
        let (id, _) = store_report(&mut db, prepared, &report, &plain, None)?;
        let stored = store::load(&db.conn, &id)?;
        assert_eq!(stored.get("report_type"), "산업");
        assert_eq!(TopicKind::Industry.names(&stored.meta), ["반도체"]);
        assert!(stored.stocks.is_empty());
        assert!(!stored.meta.contains_key("target_price"));
        assert_eq!(
            saved_reports(&db.conn)?
                .get(&report.url())
                .map(|s| s.stock.clone()),
            Some(None)
        );
        Ok(())
    }

    #[test]
    fn file_names_drop_path_characters_and_stay_short() {
        let report = Report {
            title: "a/b\\c:d*e?f\"g<h>i|j\n".repeat(20),
            ..company_report()
        };
        let name = file_name(&report);
        assert!(name.starts_with("2026-12-11 가상증권 a b c d"));
        assert!(name.ends_with(".pdf"));
        assert!(!name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\n']));
        assert!(name.chars().count() <= 124);
    }
}

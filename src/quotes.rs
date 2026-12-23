//! Latest Korean daily prices. Only visible, supported tickers are requested.
use crate::{domain::Stock, theme};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const REFRESH: Duration = Duration::from_secs(300);
const MAX_IN_FLIGHT: usize = 3;

pub(crate) fn seoul() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

pub(crate) fn code_for(s: &Stock) -> Option<String> {
    if s.deleted {
        return None;
    }
    let country = s.country.trim().to_uppercase();
    let exchange = s.exchange.trim().to_uppercase();
    let domestic = matches!(
        country.as_str(),
        "KR" | "KOR" | "KOREA" | "대한민국" | "한국"
    );
    let local_market = matches!(
        exchange.as_str(),
        "KRX"
            | "KOSPI"
            | "KOSDAQ"
            | "KONEX"
            | "코스피"
            | "유가"
            | "유가증권"
            | "코스닥"
            | "코넥스"
            | "한국거래소"
    );
    let ticker = s.ticker.trim().to_ascii_uppercase();
    ((local_market && (domestic || country.is_empty()) || exchange.is_empty() && domestic)
        && ticker.len() == 6
        && ticker
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        && ticker.as_bytes()[0].is_ascii_digit())
    .then_some(ticker)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Quote {
    code: String,
    day: NaiveDate,
    price: u64,
    change: Option<i64>,
    percent: Option<f64>,
    fetched: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Daily {
    local_traded_at: NaiveDate,
    close_price: String,
    compare_to_previous_close_price: Option<String>,
    fluctuations_ratio: Option<String>,
}

fn parse(code: &str, bytes: &[u8], fetched: DateTime<Utc>) -> Result<Quote> {
    let rows: Vec<Daily> = serde_json::from_slice(bytes)?;
    let row = rows
        .into_iter()
        .max_by_key(|r| r.local_traded_at)
        .context("No price for this ticker")?;
    let price = row.close_price.replace(',', "").parse::<u64>()?;
    ensure!(
        price > 0 && row.local_traded_at <= fetched.with_timezone(&seoul()).date_naive(),
        "Invalid quote"
    );
    let change = row
        .compare_to_previous_close_price
        .and_then(|s| s.replace(',', "").parse().ok());
    let percent = row
        .fluctuations_ratio
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    Ok(Quote {
        code: code.into(),
        day: row.local_traded_at,
        price,
        change,
        percent,
        fetched,
    })
}

fn fetch(code: &str) -> Result<Quote> {
    let url = format!("https://m.stock.naver.com/api/stock/{code}/price?page=1&pageSize=1");
    let bytes = crate::public_data::download(&url, 32_768, 12)?;
    parse(code, &bytes, Utc::now())
}

fn load_cached(folder: &Path, code: &str) -> Option<Quote> {
    let raw = fs::read(folder.join(format!("{code}.json"))).ok()?;
    let q: Quote = serde_json::from_slice(&raw).ok()?;
    (q.code == code
        && q.price > 0
        && q.fetched <= Utc::now()
        && q.day <= q.fetched.with_timezone(&seoul()).date_naive())
    .then_some(q)
}

fn save_cached(folder: &Path, quote: &Quote) -> Result<()> {
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), quote)?;
    file.as_file().sync_all()?;
    file.persist(folder.join(format!("{}.json", quote.code)))?;
    Ok(())
}

#[derive(Default)]
struct Entry {
    quote: Option<Quote>,
    last_attempt: Option<Instant>,
    loading: bool,
    failed: bool,
}

/// Value and provenance for a single day's quote without a network request.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct QuoteSnapshot {
    pub supported: bool,
    pub price: Option<u64>,
    pub day: Option<NaiveDate>,
    pub change: Option<i64>,
    pub percent: Option<f64>,
    pub fetched: Option<DateTime<Utc>>,
    pub loading: bool,
    pub failed: bool,
}

struct Reply {
    code: String,
    result: Result<Quote>,
}

pub(crate) struct Book {
    folder: PathBuf,
    entries: HashMap<String, Entry>,
    visible: BTreeSet<String>,
    force: bool,
    busy: usize,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
}

impl Book {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            folder: root.join("cache/naver-daily-v1"),
            entries: Default::default(),
            visible: Default::default(),
            force: false,
            busy: 0,
            tx,
            rx,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(reply) = self.rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            let entry = self.entries.entry(reply.code).or_default();
            entry.loading = false;
            match reply.result {
                Ok(quote) => {
                    entry.quote = Some(quote);
                    entry.failed = false;
                }
                Err(error) => {
                    entry.failed = true;
                    tracing::warn!("Daily quote: {error:#}");
                }
            }
        }
    }

    fn cached_entry(&mut self, code: &str) -> &Entry {
        self.entries
            .entry(code.to_owned())
            .or_insert_with(|| Entry {
                quote: load_cached(&self.folder, code),
                ..Default::default()
            })
    }

    /// Register a stock in a visible price widget for this frame.
    pub(crate) fn subscribe(&mut self, stock: &Stock) {
        if let Some(code) = code_for(stock) {
            self.cached_entry(&code);
            self.visible.insert(code);
        }
    }

    pub(crate) fn snapshot(&mut self, stock: &Stock) -> QuoteSnapshot {
        let Some(code) = code_for(stock) else {
            return QuoteSnapshot::default();
        };
        let entry = self.cached_entry(&code);
        let quote = entry.quote.as_ref();
        QuoteSnapshot {
            supported: true,
            price: quote.map(|q| q.price),
            day: quote.map(|q| q.day),
            change: quote.and_then(|q| q.change),
            percent: quote.and_then(|q| q.percent),
            fetched: quote.map(|q| q.fetched),
            loading: entry.loading,
            failed: entry.failed,
        }
    }

    pub fn fetch_visible(&mut self, ctx: &egui::Context) {
        let visible = std::mem::take(&mut self.visible);
        let force = std::mem::take(&mut self.force);
        // Mark every visible ticker due even if all network slots are currently occupied.
        if force {
            for code in &visible {
                if let Some(e) = self.entries.get_mut(code) {
                    if !e.loading {
                        e.last_attempt = None;
                    }
                }
            }
        }
        for code in visible {
            if self.busy >= MAX_IN_FLIGHT {
                break;
            }
            let entry = self
                .entries
                .get_mut(&code)
                .expect("visible quote registered");
            if entry.loading || entry.last_attempt.is_some_and(|t| t.elapsed() < REFRESH) {
                continue;
            }
            entry.loading = true;
            entry.last_attempt = Some(Instant::now());
            self.busy += 1;
            let folder = self.folder.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let prior = entry.quote.as_ref().map(|q| q.day);
            std::thread::spawn(move || {
                let result = fetch(&code).and_then(|q| {
                    ensure!(
                        prior.is_none_or(|d| q.day >= d),
                        "Provider returned an older trading day"
                    );
                    if let Err(e) = save_cached(&folder, &q) {
                        tracing::warn!("Quote cache: {e:#}");
                    }
                    Ok(q)
                });
                let _ = tx.send(Reply { code, result });
                ctx.request_repaint();
            });
        }
    }

    pub fn refresh_button(&mut self, ui: &mut egui::Ui, english: bool) {
        if ui
            .button(if english {
                "Refresh prices"
            } else {
                "시세 새로고침"
            })
            .clicked()
        {
            self.force = true;
        }
    }

    /// Returns the displayed quote for an explicitly requested copy into a dated review.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Stock,
        english: bool,
        local_colors: bool,
    ) -> Option<(NaiveDate, u64)> {
        let Some(code) = code_for(s) else {
            ui.weak(if english {
                "Quote unavailable · Korean listings only"
            } else {
                "시세 미지원 · 국내 상장 종목코드 필요"
            });
            return None;
        };
        let y = ui.cursor().min.y;
        let bounds = egui::Rect::from_min_size(
            egui::pos2(ui.min_rect().left(), y),
            egui::vec2(ui.available_width().max(1.), 72.),
        );
        if ui.is_rect_visible(bounds) {
            self.cached_entry(&code);
            self.visible.insert(code.clone());
        }
        let entry = self.entries.get(&code);
        ui.vertical(|ui| {
            let Some(q) = entry.and_then(|e| e.quote.as_ref()) else {
                ui.weak(if entry.is_some_and(|e| e.failed) {
                    if english {
                        "Unable to retrieve price · refresh to retry"
                    } else {
                        "시세 조회 실패 · 새로고침으로 재시도"
                    }
                } else if english {
                    "Loading price…"
                } else {
                    "시세 조회 중…"
                });
                return None;
            };
            let today = Utc::now().with_timezone(&seoul()).date_naive();
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::headline(
                    format!(
                        "{}{}",
                        grouped(q.price),
                        if english { " KRW" } else { "원" }
                    ),
                    20.,
                ));
                if let Some(change) = q.change {
                    let pct = q
                        .percent
                        .map_or_else(String::new, |p| format!(" ({p:+.2}%)"));
                    let sign = if change > 0 {
                        "+"
                    } else if change < 0 {
                        "−"
                    } else {
                        ""
                    };
                    ui.colored_label(
                        change_color(ui, change as f64, local_colors),
                        format!("{sign}{}{pct}", grouped(change.unsigned_abs())),
                    )
                    .on_hover_text(if english {
                        "Change from previous close (KRW)"
                    } else {
                        "전일 종가 대비 (원)"
                    });
                }
            });
            let caption = match (today == q.day, english) {
                (true, true) => "Today",
                (true, false) => "오늘 시세",
                (false, true) => "Last trading day",
                (false, false) => "최근 거래일",
            };
            ui.small(format!(
                "{caption} {}  ·  NAVER 증권  ·  {} {} KST",
                q.day,
                if english { "Retrieved" } else { "조회" },
                q.fetched.with_timezone(&seoul()).format("%m-%d %H:%M")
            ))
            .on_hover_text(format!(
                "{} {} KST",
                if english {
                    "Retrieved"
                } else {
                    "조회 시각"
                },
                q.fetched.with_timezone(&seoul()).format("%Y-%m-%d %H:%M")
            ));
            if entry.is_some_and(|e| e.failed) {
                ui.weak(if english {
                    "Refresh failed · last received price"
                } else {
                    "갱신 실패 · 마지막 조회가"
                });
            } else if entry.is_some_and(|e| e.loading) {
                ui.weak(if english {
                    "Updating…"
                } else {
                    "갱신 중…"
                });
            }
            Some((q.day, q.price))
        })
        .inner
    }
}

pub(crate) fn change_color(ui: &egui::Ui, change: f64, local_colors: bool) -> egui::Color32 {
    change_ink(ui.visuals(), change, local_colors)
}

/// The same from the visuals alone, for a chart drawn outside a `Ui`.
pub(crate) fn change_ink(
    visuals: &egui::Visuals,
    change: f64,
    local_colors: bool,
) -> egui::Color32 {
    if change == 0. {
        visuals.weak_text_color()
    } else if (change > 0.) == local_colors {
        visuals.error_fg_color
    } else if local_colors {
        visuals.hyperlink_color
    } else if visuals.dark_mode {
        egui::Color32::from_rgb(124, 219, 172)
    } else {
        egui::Color32::from_rgb(25, 110, 70)
    }
}

pub(crate) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut output = String::new();
    for (i, b) in digits.bytes().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            output.push(',');
        }
        output.push(char::from(b));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    fn recorded_quote() -> Quote {
        let time = "2025-03-16T09:00:00Z".parse().unwrap(); // Sunday, after Friday's session
        parse("005930",br#"[{"localTradedAt":"2025-03-14","closePrice":"58,400","compareToPreviousClosePrice":"-1,100","fluctuationsRatio":"-1.85"}]"#,time).unwrap()
    }

    #[test]
    fn daily_row_keeps_trading_day_and_signed_move() {
        let q = recorded_quote();
        assert_eq!(q.day.to_string(), "2025-03-14");
        assert_eq!(q.price, 58400);
        assert_eq!(q.change, Some(-1100));
        assert_eq!(q.percent, Some(-1.85));
        assert_eq!(grouped(q.price), "58,400");
        for bytes in [
            b"[]".as_slice(),
            br#"[{"localTradedAt":"2025-03-17","closePrice":"100"}]"#,
            br#"[{"localTradedAt":"2025-03-14","closePrice":"0"}]"#,
        ] {
            assert!(parse("005930", bytes, q.fetched).is_err());
        }
    }

    #[test]
    fn ticker_lookup_excludes_foreign_archived_and_invalid_codes() {
        let mut stock = Stock {
            ticker: " 005930 ".into(),
            ..Default::default()
        };
        assert_eq!(code_for(&stock).as_deref(), Some("005930"));
        stock.ticker = "0126z0".into();
        assert_eq!(code_for(&stock).as_deref(), Some("0126Z0"));
        stock.deleted = true;
        assert!(code_for(&stock).is_none());
        stock.deleted = false;
        stock.country = "US".into();
        stock.exchange = "NYSE".into();
        assert!(code_for(&stock).is_none());
        stock.country = "KR".into();
        stock.exchange = "KOSPI".into();
        stock.ticker = "../123".into();
        assert!(code_for(&stock).is_none());
    }

    #[test]
    fn failed_refresh_keeps_cached_price_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new(dir.path());
        let q = recorded_quote();
        save_cached(&book.folder, &q).unwrap();
        let code = q.code.clone();
        book.entries.insert(
            code.clone(),
            Entry {
                quote: load_cached(&book.folder, &code),
                loading: true,
                ..Default::default()
            },
        );
        book.tx
            .send(Reply {
                code: code.clone(),
                result: Err(anyhow::anyhow!("offline")),
            })
            .unwrap();
        book.poll();
        assert!(book.entries[&code].failed);
        assert_eq!(book.entries[&code].quote.as_ref().unwrap().day, q.day);
        let reopened = Book::new(dir.path());
        assert_eq!(load_cached(&reopened.folder, &code).unwrap().price, q.price);
    }

    #[test]
    #[ignore = "requires the public NAVER daily-price service"]
    fn live_daily_price_and_cache() {
        let dir = tempfile::tempdir().unwrap();
        for code in ["005930", "000660", "035720"] {
            let q = fetch(code).unwrap();
            save_cached(dir.path(), &q).unwrap();
            assert_eq!(load_cached(dir.path(), code).unwrap().price, q.price);
            println!(
                "{code}  {} KRW  trade={} retrieved={}",
                q.price, q.day, q.fetched
            );
        }
    }
}

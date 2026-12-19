//! Public KRX KIND company directory. The query and the user's stocks never leave the device.
use crate::domain::Stock;
use anyhow::{anyhow, ensure, Context, Result};
use chrono::{DateTime, Local, Utc};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const URL: &str = "https://kind.krx.co.kr/corpgeneral/corpList.do?method=download";
const BUNDLE: &[u8] = include_bytes!("../assets/kind-companies.csv");
const MAX_BYTES: usize = 8_000_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Listing {
    pub name: String,
    pub ticker: String,
    pub exchange: String,
    pub industry: String,
}

impl Listing {
    pub fn fill(&self, draft: &mut Stock) {
        draft.name.clone_from(&self.name);
        draft.ticker.clone_from(&self.ticker);
        draft.exchange.clone_from(&self.exchange);
        draft.industry.clone_from(&self.industry);
        draft.country = "KR".into();
        draft.currency = "KRW".into();
    }
}

#[derive(Deserialize, Serialize)]
struct Snapshot {
    checked: DateTime<Utc>,
    listings: Vec<Listing>,
}

fn validate(rows: &[Listing]) -> Result<()> {
    let mut codes = HashSet::new();
    let mut totals = [0; 3];
    for row in rows {
        let market = match row.exchange.as_str() {
            "KOSPI" => 0,
            "KOSDAQ" => 1,
            "KONEX" => 2,
            other => anyhow::bail!("Unknown market {other}"),
        };
        ensure!(
            !row.name.trim().is_empty()
                && row.ticker.len() == 6
                && row
                    .ticker
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
                && codes.insert(&row.ticker),
            "Invalid or duplicate KIND company"
        );
        totals[market] += 1;
    }
    // KIND occasionally returns an error or partial table with HTTP 200.
    ensure!(
        totals[0] >= 500 && totals[1] >= 1000 && totals[2] >= 20,
        "Incomplete KIND directory"
    );
    Ok(())
}

fn parse(bytes: &[u8]) -> Result<Vec<Listing>> {
    ensure!(bytes.len() <= MAX_BYTES, "Oversized KIND directory");
    let (text, _, bad) = encoding_rs::EUC_KR.decode(bytes);
    ensure!(!bad, "Invalid EUC-KR directory");
    let html = Html::parse_document(&text);
    let selector = |s| Selector::parse(s).expect("constant selector");
    let cell = selector("td");
    let header = selector("th");
    let row_selector = selector("table tr");
    let mut rows = html.select(&row_selector);
    let headers = rows
        .next()
        .context("Missing KIND table")?
        .select(&header)
        .map(|h| h.text().collect::<String>().trim().to_owned())
        .collect::<Vec<_>>();
    let column = |s: &str| {
        headers
            .iter()
            .position(|name| name == s)
            .with_context(|| format!("Missing KIND column {s}"))
    };
    let name = column("회사명")?;
    let ticker = column("종목코드")?;
    let market = column("시장구분")?;
    let industry = column("업종")?;
    let mut listings = Vec::new();
    for row in rows {
        let cells: Vec<_> = row
            .select(&cell)
            .map(|c| c.text().collect::<String>().trim().to_owned())
            .collect();
        if cells.is_empty() {
            continue;
        }
        ensure!(cells.len() == headers.len(), "Incomplete KIND row");
        let exchange = match cells[market].as_str() {
            "유가" | "유가증권" | "코스피" => "KOSPI",
            "코스닥" => "KOSDAQ",
            "코넥스" => "KONEX",
            other => anyhow::bail!("Unknown KIND market {other}"),
        };
        listings.push(Listing {
            name: cells[name].clone(),
            ticker: cells[ticker].clone(),
            exchange: exchange.into(),
            industry: cells[industry].clone(),
        });
    }
    validate(&listings)?;
    Ok(listings)
}

fn refresh(path: &Path) -> Result<Snapshot> {
    let bytes = crate::public_data::download(URL, MAX_BYTES, 20)?;
    let snapshot = Snapshot {
        checked: Utc::now(),
        listings: parse(&bytes)?,
    };
    let folder = path.parent().context("Missing cache folder")?;
    fs::create_dir_all(folder)?;
    let mut tmp = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(tmp.as_file_mut(), &snapshot)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(snapshot)
}

pub(crate) struct Catalog {
    pub listings: Vec<Listing>,
    checked: Option<DateTime<Utc>>,
    cache_path: PathBuf,
    pending: Option<mpsc::Receiver<Result<Snapshot>>>,
    failed_at: Option<Instant>,
}

impl Catalog {
    pub fn open(root: &Path) -> Self {
        let cache_path = root.join("cache").join("kind-companies-v1.json");
        let cached = (|| -> Result<Snapshot> {
            let file = fs::File::open(&cache_path)?;
            ensure!(
                file.metadata()?.len() <= MAX_BYTES as u64,
                "Oversized cache"
            );
            let snapshot: Snapshot = serde_json::from_reader(io::BufReader::new(file))?;
            validate(&snapshot.listings)?;
            ensure!(snapshot.checked <= Utc::now(), "Invalid cache date");
            Ok(snapshot)
        })()
        .ok();
        let (checked, listings) = match cached {
            Some(s) => (Some(s.checked), s.listings),
            None => (
                None,
                csv::Reader::from_reader(BUNDLE)
                    .deserialize()
                    .collect::<Result<Vec<_>, _>>()
                    .expect("valid bundled KIND CSV"),
            ),
        };
        Self {
            listings,
            checked,
            cache_path,
            pending: None,
            failed_at: None,
        }
    }

    pub fn update(&mut self, ctx: &eframe::egui::Context) {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err(anyhow!("KIND refresh interrupted")),
            };
            self.pending = None;
            match result {
                Ok(snapshot) => {
                    self.checked = Some(snapshot.checked);
                    self.listings = snapshot.listings;
                    self.failed_at = None;
                }
                Err(error) => {
                    tracing::warn!("KIND directory: {error:#}");
                    self.failed_at = Some(Instant::now());
                }
            }
        }
        if self
            .checked
            .is_some_and(|t| t.with_timezone(&Local).date_naive() == Local::now().date_naive())
            || self
                .failed_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1800))
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let path = self.cache_path.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(refresh(&path));
            ctx.request_repaint();
        });
    }

    pub fn status(&self, english: bool) -> String {
        let count = self.listings.len();
        let status = if self.pending.is_some() {
            if english {
                "Updating".into()
            } else {
                "갱신 중".into()
            }
        } else if self.failed_at.is_some() {
            if english {
                "Using last available list".into()
            } else {
                "갱신 실패 · 보관된 목록 사용".into()
            }
        } else if let Some(date) = self.checked {
            date.with_timezone(&Local).date_naive().to_string()
        } else if english {
            "Bundled list".into()
        } else {
            "기본 목록".into()
        };
        if english {
            format!("KRX KIND  ·  {count} companies  ·  {status}")
        } else {
            format!("KRX KIND  ·  {count}개사  ·  {status}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_directory_is_complete_and_preserves_alphanumeric_codes() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = Catalog::open(dir.path());
        validate(&catalog.listings).unwrap();
        assert!(catalog
            .listings
            .iter()
            .any(|r| r.name == "삼성전자" && r.ticker == "005930"));
        assert!(catalog
            .listings
            .iter()
            .any(|r| r.ticker.bytes().any(|b| b.is_ascii_uppercase())));
        assert!(parse(b"<html>Maintenance</html>").is_err());
        fs::create_dir(dir.path().join("cache")).unwrap();
        fs::write(&catalog.cache_path, b"{}").unwrap();
        assert_eq!(
            Catalog::open(dir.path()).listings.len(),
            catalog.listings.len()
        );
    }
    #[test]
    #[ignore = "requires access to the live KRX KIND endpoint"]
    fn live_kind_refresh_round_trips_all_markets() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Catalog::open(dir.path());
        let fetched = refresh(&cache.cache_path).unwrap();
        let reopened = Catalog::open(dir.path());
        assert_eq!(reopened.checked, Some(fetched.checked));
        assert_eq!(reopened.listings.len(), fetched.listings.len());
        println!(
            "KRX KIND: {} companies checked at {}",
            fetched.listings.len(),
            fetched.checked
        );
    }
}

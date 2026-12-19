//! Daily prices for the selected domestic symbol using the same provider as latest quotes.
use crate::{
    app::Atlas,
    domain::Stock,
    quotes::{change_color, code_for, grouped, seoul},
    theme,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Months, NaiveDate, Utc};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const PAGE_SIZE: usize = 60;
const MAX_BARS: usize = 5 * PAGE_SIZE;
const MAX_BYTES: usize = 128 * 1024;
const REFRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
enum Period {
    #[default]
    Month,
    Quarter,
    Year,
}

impl Period {
    const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::Month, "1개월", "1M"),
        (Self::Quarter, "3개월", "3M"),
        (Self::Year, "1년", "1Y"),
    ];

    fn pages(self) -> usize {
        match self {
            Self::Month => 1,
            Self::Quarter => 2,
            Self::Year => 5,
        }
    }

    fn cutoff(self, last: NaiveDate) -> NaiveDate {
        let months = match self {
            Self::Month => 1,
            Self::Quarter => 3,
            Self::Year => 12,
        };
        last.checked_sub_months(Months::new(months))
            .unwrap_or(NaiveDate::MIN)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Bar {
    day: NaiveDate,
    close: u64,
    volume: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct History {
    code: String,
    fetched: DateTime<Utc>,
    period: Period,
    bars: Vec<Bar>,
}

impl History {
    fn visible(&self, period: Period) -> &[Bar] {
        let Some(last) = self.bars.last() else {
            return &[];
        };
        let cutoff = period.cutoff(last.day);
        &self.bars[self.bars.partition_point(|bar| bar.day < cutoff)..]
    }

    fn cache_is_valid(&self, code: &str, now: DateTime<Utc>) -> bool {
        let today = self.fetched.with_timezone(&seoul()).date_naive();
        self.code == code
            && self.fetched <= now
            && (1..=MAX_BARS).contains(&self.bars.len())
            && self.bars.iter().all(|bar| bar.valid(today))
            && self.bars.windows(2).all(|bars| bars[0].day < bars[1].day)
    }
}

impl Bar {
    fn valid(&self, today: NaiveDate) -> bool {
        self.day <= today && (1..=1_000_000_000_000_000).contains(&self.close)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Daily {
    local_traded_at: NaiveDate,
    close_price: String,
    accumulated_trading_volume: Option<u64>,
}

fn parse_page(data: &[u8], today: NaiveDate) -> Result<Vec<Bar>> {
    let rows: Vec<Daily> = serde_json::from_slice(data)?;
    ensure!(rows.len() <= PAGE_SIZE, "Oversized daily history page");
    rows.into_iter()
        .map(|row| {
            let bar = Bar {
                day: row.local_traded_at,
                close: row.close_price.replace(',', "").parse()?,
                volume: row.accumulated_trading_volume,
            };
            ensure!(bar.valid(today), "Invalid daily history price");
            Ok(bar)
        })
        .collect()
}

fn read_history(folder: &Path, code: &str) -> Option<History> {
    let file = File::open(folder.join(format!("{code}.json"))).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES as u64 {
        return None;
    }
    let history: History = serde_json::from_reader(file).ok()?;
    history.cache_is_valid(code, Utc::now()).then_some(history)
}

pub(crate) fn intelligence_prices(
    root: &Path,
    exchange: &str,
    code: &str,
) -> Vec<(NaiveDate, Option<f64>)> {
    if !matches!(exchange, "KRX" | "KOSPI" | "KOSDAQ" | "KONEX")
        || code.len() != 6
        || !code.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Vec::new();
    }
    read_history(&root.join("cache/naver-price-history-v1"), code)
        .map(|history| {
            history
                .bars
                .into_iter()
                .map(|bar| (bar.day, Some(bar.close as f64)))
                .collect()
        })
        .unwrap_or_default()
}

fn write_history(folder: &Path, history: &History) -> Result<()> {
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    serde_json::to_writer(file.as_file_mut(), history)?;
    file.as_file().sync_all()?;
    file.persist(folder.join(format!("{}.json", history.code)))?;
    Ok(())
}

fn insert_latest(bars: &mut BTreeMap<NaiveDate, Bar>, page: Vec<Bar>) {
    for bar in page {
        bars.entry(bar.day).or_insert(bar);
    }
}

fn merge_prior(
    bars: &mut BTreeMap<NaiveDate, Bar>,
    prior: Option<&History>,
    requested: Period,
) -> Option<Period> {
    let prior = prior.filter(|p| p.period >= requested)?;
    let (first, _) = bars.first_key_value()?;
    let index = prior.bars.binary_search_by_key(first, |bar| bar.day).ok()?;
    let latest = prior.bars.last()?.day;
    let prior_day = prior.fetched.with_timezone(&seoul()).date_naive();
    if bars
        .range(prior.bars[index].day..=latest)
        .filter(|(day, _)| **day != latest || **day != prior_day)
        .any(|(day, bar)| {
            prior
                .bars
                .binary_search_by_key(day, |bar| bar.day)
                .ok()
                .is_none_or(|matched| prior.bars[matched].close != bar.close)
        })
    {
        return None;
    }
    for bar in &prior.bars[..index] {
        bars.insert(bar.day, bar.clone());
    }
    Some(prior.period)
}

fn fetch(code: &str, requested: Period, prior: Option<&History>) -> Result<History> {
    let started = Instant::now();
    let fetched = Utc::now();
    let today = fetched.with_timezone(&seoul()).date_naive();
    let mut bars = BTreeMap::new();
    let mut period = requested;
    for page in 1..=requested.pages() {
        let remaining = 22_u64.saturating_sub(started.elapsed().as_secs());
        ensure!(remaining > 0, "Daily history request timed out");
        let url = format!(
            "https://m.stock.naver.com/api/stock/{code}/price?page={page}&pageSize={PAGE_SIZE}"
        );
        let response = crate::public_data::download(&url, MAX_BYTES, remaining.min(8) as u32)?;
        let rows = parse_page(&response, today)?;
        let end_of_history = rows.len() < PAGE_SIZE;
        if let Some((&previous_oldest, _)) = bars.first_key_value() {
            ensure!(
                rows.is_empty() || rows.iter().any(|row| row.day < previous_oldest),
                "Daily history pages returned no earlier trading days"
            );
        }
        insert_latest(&mut bars, rows);
        let (&latest, _) = bars.last_key_value().context("No daily prices returned")?;
        if page == 1 {
            ensure!(
                prior
                    .and_then(|old| old.bars.last())
                    .is_none_or(|old| latest >= old.day),
                "Provider returned an older trading day"
            );
            if let Some(merged) = merge_prior(&mut bars, prior, requested) {
                period = merged;
                break;
            }
        }
        if end_of_history {
            period = Period::Year;
            break;
        }
        if bars
            .first_key_value()
            .is_some_and(|(day, _)| *day <= requested.cutoff(latest))
        {
            break;
        }
    }
    let skip = bars.len().saturating_sub(MAX_BARS);
    Ok(History {
        code: code.into(),
        fetched,
        period,
        bars: bars.into_values().skip(skip).collect(),
    })
}

#[derive(Default)]
struct Entry {
    period: Period,
    data: Option<History>,
    last_attempt: Option<(Instant, Period)>,
    loading: bool,
    failed: bool,
    force: bool,
}

struct Reply {
    code: String,
    result: Result<History>,
}

pub(crate) struct Book {
    folder: PathBuf,
    entries: HashMap<String, Entry>,
    busy: bool,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
}

impl Book {
    pub(crate) fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            folder: root.join("cache/naver-price-history-v1"),
            entries: Default::default(),
            busy: false,
            tx,
            rx,
        }
    }

    fn poll(&mut self) {
        while let Ok(reply) = self.rx.try_recv() {
            self.busy = false;
            let entry = self.entries.entry(reply.code).or_default();
            entry.loading = false;
            match reply.result {
                Ok(history) => {
                    entry.data = Some(history);
                    entry.failed = false;
                }
                Err(error) => {
                    entry.failed = true;
                    tracing::warn!("Daily price history: {error:#}");
                }
            }
        }
    }

    fn entry(&mut self, code: &str) -> &mut Entry {
        self.entries
            .entry(code.to_owned())
            .or_insert_with(|| Entry {
                data: read_history(&self.folder, code),
                ..Entry::default()
            })
    }

    /// A year of invented daily closes for `code`, fresh so nothing is fetched.
    /// Lets tests and the UI audit draw a chart without the network.
    #[cfg(any(test, feature = "ui-audit"))]
    pub(crate) fn install_sample(&mut self, code: &str) {
        let last = Utc::now().with_timezone(&seoul()).date_naive();
        let mut bars = Vec::new();
        let mut day = last - chrono::Duration::days(365);
        while day <= last {
            if chrono::Datelike::weekday(&day).number_from_monday() <= 5 {
                let step = bars.len() as f64;
                let wave = (step / 17.).sin() * 4_000. + (step / 5.).cos() * 900.;
                bars.push(Bar {
                    day,
                    close: (52_000. + step * 40. + wave) as u64,
                    volume: Some(1_000_000 + (bars.len() as u64 % 7) * 90_000),
                });
            }
            day += chrono::Duration::days(1);
        }
        self.entries.insert(
            code.to_owned(),
            Entry {
                data: Some(History {
                    code: code.to_owned(),
                    fetched: Utc::now(),
                    period: Period::Year,
                    bars,
                }),
                ..Entry::default()
            },
        );
    }

    fn request(&mut self, ctx: &egui::Context, code: String) {
        if self.busy {
            return;
        }
        let entry = self
            .entries
            .get_mut(&code)
            .expect("chart symbol registered");
        let fresh = entry.data.as_ref().is_some_and(|series| {
            series.period >= entry.period
                && Utc::now()
                    .signed_duration_since(series.fetched)
                    .to_std()
                    .is_ok_and(|age| age < REFRESH)
        });
        let retry_delayed = entry
            .last_attempt
            .is_some_and(|(started, period)| period >= entry.period && started.elapsed() < RETRY);
        if !entry.force && (fresh || retry_delayed) {
            return;
        }
        let requested = entry.period;
        entry.last_attempt = Some((Instant::now(), requested));
        entry.loading = true;
        entry.force = false;
        self.busy = true;
        let prior = entry.data.clone();
        let folder = self.folder.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = fetch(&code, requested, prior.as_ref()).inspect(|history| {
                if let Err(error) = write_history(&folder, history) {
                    tracing::warn!("Daily history cache: {error:#}");
                }
            });
            let _ = tx.send(Reply { code, result });
            ctx.request_repaint();
        });
    }
}

/// Daily prices with their chart, `taller` points above its usual height.
/// Returns how much taller the chart was drawn (nothing without a chart).
pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock, taller: f32) -> f32 {
    let english = a.prefs.english;
    let language = |ko, en| if english { en } else { ko };
    let Some(code) = code_for(stock) else {
        ui.label(theme::headline(language("일별 가격", "Daily prices"), 18.));
        ui.weak(language(
            "국내 상장 종목코드가 있으면 NAVER 증권 일별 가격을 표시합니다.",
            "A Korean listing code is required for NAVER's daily prices.",
        ));
        return 0.;
    };
    a.market_history.poll();
    let visible = ui.is_rect_visible(egui::Rect::from_min_size(
        ui.next_widget_position(),
        egui::vec2(ui.available_width(), 225.),
    ));
    let entry = a.market_history.entry(&code);
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::headline(language("일별 가격", "Daily prices"), 18.));
        ui.add_space(4.);
        for (period, ko, en) in Period::ALL {
            ui.selectable_value(&mut entry.period, period, language(ko, en));
        }
        if ui
            .add_enabled(!entry.loading, egui::Button::new("↻").small())
            .on_hover_text(language("일별 가격 새로고침", "Refresh daily prices"))
            .clicked()
        {
            entry.force = true;
        }
    });
    if visible {
        a.market_history.request(ui.ctx(), code.clone());
    }
    let entry = &a.market_history.entries[&code];
    let Some(history) = &entry.data else {
        ui.horizontal(|ui| {
            if !entry.failed {
                ui.spinner();
            }
            ui.weak(if entry.failed {
                language(
                    "일별 가격을 불러오지 못했습니다. 새로고침으로 다시 시도할 수 있습니다.",
                    "Daily prices are unavailable. Refresh to retry.",
                )
            } else {
                language("NAVER 증권 자료 조회 중", "Loading NAVER prices")
            });
        });
        return 0.;
    };
    let visible = history.visible(entry.period);
    let Some((first, latest)) = visible.first().zip(visible.last()) else {
        return 0.;
    };
    let age = Utc::now().signed_duration_since(history.fetched);
    let stale = age.to_std().is_ok_and(|age| age >= REFRESH);
    ui.horizontal_wrapped(|ui| {
        let change = (latest.close as f64 / first.close as f64 - 1.) * 100.;
        let color = change_color(ui, change, a.prefs.layout.local_colors);
        if visible.len() > 1 {
            ui.colored_label(color, format!("{change:+.2}%"));
        }
        ui.weak(format!(
            "{}  ·  {} – {}",
            if english {
                format!("{} sessions", visible.len())
            } else {
                format!("{}거래일", visible.len())
            },
            first.day.format("%Y.%m.%d"),
            latest.day.format("%Y.%m.%d"),
        ));
    });
    draw_chart(ui, visible, english, a.prefs.layout.local_colors, taller);
    ui.horizontal_wrapped(|ui| {
        let fetched = history
            .fetched
            .with_timezone(&seoul())
            .format("%m-%d %H:%M");
        ui.weak(if english {
            format!("NAVER Finance  ·  Updated {fetched} KST")
        } else {
            format!("NAVER 증권  ·  조회 {fetched} KST")
        });
        if entry.loading {
            ui.spinner();
            ui.weak(language("갱신 중", "Updating"));
        } else if entry.failed {
            ui.weak(language(
                "갱신 실패 · 저장된 가격",
                "Update failed · cached prices",
            ));
        } else if stale {
            ui.weak(language("저장된 가격", "Cached prices"));
        }
        if history.period < entry.period {
            ui.weak(language("현재 불러온 기간 표시", "Showing available range"));
        }
    });
    taller
}

fn area(positions: &[Pos2], bottom: f32, color: Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let shade = color.gamma_multiply(0.22);
    for (index, point) in positions.iter().enumerate() {
        mesh.colored_vertex(*point, shade);
        mesh.colored_vertex(Pos2::new(point.x, bottom), Color32::TRANSPARENT);
        if index > 0 {
            let current = (index * 2) as u32;
            mesh.add_triangle(current - 2, current - 1, current);
            mesh.add_triangle(current, current - 1, current + 1);
        }
    }
    mesh
}

fn draw_chart(ui: &mut egui::Ui, bars: &[Bar], english: bool, local_colors: bool, taller: f32) {
    let width = ui.available_width();
    let height = if width < 400. { 125. } else { 163. } + taller;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    if rect.width() < 125. || !ui.is_rect_visible(rect) {
        return;
    }
    let chart = egui::Rect::from_min_max(
        rect.left_top() + egui::vec2(3., 8.),
        rect.right_bottom() - egui::vec2(if width < 350. { 64. } else { 82. }, 21.),
    );
    let first = &bars[0];
    let latest = &bars[bars.len() - 1];
    let min = bars
        .iter()
        .map(|bar| bar.close)
        .min()
        .unwrap_or(first.close) as f64;
    let max = bars
        .iter()
        .map(|bar| bar.close)
        .max()
        .unwrap_or(first.close) as f64;
    let padding = ((max - min) * 0.11).max(max * 0.002).max(1.);
    let bottom = (min - padding).max(0.);
    let top = max + padding;
    let y_for =
        |price: f64| chart.bottom() - ((price - bottom) / (top - bottom)) as f32 * chart.height();
    let color = if first.close == latest.close {
        ui.visuals().selection.stroke.color
    } else {
        change_color(ui, latest.close as f64 - first.close as f64, local_colors)
    };
    let axis = ui.visuals().weak_text_color();
    let grid = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let painter = ui.painter();
    let label_font = FontId::proportional(11.);
    for i in 0..=3 {
        let fraction = f64::from(i) / 3.;
        let price = bottom + (top - bottom) * fraction;
        let y = y_for(price);
        painter.hline(chart.x_range(), y, Stroke::new(1_f32, grid));
        painter.text(
            Pos2::new(chart.right() + 7., y),
            Align2::LEFT_CENTER,
            grouped(price.round() as u64),
            label_font.clone(),
            axis,
        );
    }
    let steps = bars.len().saturating_sub(1).max(1) as f32;
    let positions = bars
        .iter()
        .enumerate()
        .map(|(i, bar)| {
            let x = if bars.len() == 1 {
                chart.center().x
            } else {
                chart.left() + i as f32 / steps * chart.width()
            };
            Pos2::new(x, y_for(bar.close as f64))
        })
        .collect::<Vec<_>>();
    if positions.len() > 1 {
        painter.add(egui::Shape::mesh(area(&positions, chart.bottom(), color)));
        painter.add(egui::Shape::line(
            positions.clone(),
            Stroke::new(2_f32, color),
        ));
    }
    painter.circle_filled(positions[positions.len() - 1], 3.4, color);

    painter.text(
        chart.left_bottom() + egui::vec2(0., 7.),
        Align2::LEFT_TOP,
        first.day.format("%m/%d"),
        label_font.clone(),
        axis,
    );
    if bars.len() > 1 {
        if chart.width() > 340. {
            painter.text(
                chart.center_bottom() + egui::vec2(0., 7.),
                Align2::CENTER_TOP,
                bars[bars.len() / 2].day.format("%m/%d"),
                label_font.clone(),
                axis,
            );
        }
        painter.text(
            chart.right_bottom() + egui::vec2(0., 7.),
            Align2::RIGHT_TOP,
            latest.day.format("%m/%d"),
            label_font,
            axis,
        );
    }
    if let Some(pointer) = response.hover_pos().filter(|pos| chart.contains(*pos)) {
        let index = (((pointer.x - chart.left()) / chart.width() * steps).round() as usize)
            .min(bars.len() - 1);
        let point = positions[index];
        painter.vline(point.x, chart.y_range(), Stroke::new(1_f32, axis));
        painter.circle_filled(point, 4.6, color);
        let bar = &bars[index];
        response.on_hover_ui_at_pointer(|ui| {
            ui.strong(bar.day.to_string());
            ui.label(if english {
                format!("{} KRW", grouped(bar.close))
            } else {
                format!("{}원", grouped(bar.close))
            });
            if let Some(volume) = bar.volume {
                ui.weak(if english {
                    format!("Volume {}", grouped(volume))
                } else {
                    format!("거래량 {}주", grouped(volume))
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(string: &str) -> NaiveDate {
        string.parse().unwrap()
    }

    fn bar(string: &str, close: u64) -> Bar {
        Bar {
            day: day(string),
            close,
            volume: None,
        }
    }

    fn history(bars: Vec<Bar>) -> History {
        History {
            code: "005930".into(),
            fetched: "2026-04-01T10:00:00Z".parse().unwrap(),
            period: Period::Year,
            bars,
        }
    }

    #[test]
    fn dates_and_price_bounds_reject_invalid_history_and_keep_trading_days() {
        let today = day("2026-03-31");
        let page = br#"[{"localTradedAt":"2026-03-31","closePrice":"110,400","accumulatedTradingVolume":26780},{"localTradedAt":"2026-02-27","closePrice":"101,900"}]"#;
        let rows = parse_page(page, today).unwrap();
        assert_eq!(rows[0].close, 110400);
        assert_eq!(rows[0].volume, Some(26780));
        assert!(parse_page(page, day("2026-03-30")).is_err());
        assert!(parse_page(
            br#"[{"localTradedAt":"2026-03-30","closePrice":"0"}]"#,
            today
        )
        .is_err());
        let mut deduplicated = BTreeMap::new();
        insert_latest(&mut deduplicated, rows);
        insert_latest(&mut deduplicated, vec![bar("2026-03-31", 9)]);
        let prices = history(deduplicated.into_values().collect());
        assert_eq!(prices.visible(Period::Month), &prices.bars[1..]);
        assert_eq!(prices.visible(Period::Quarter), &prices.bars);
        assert_eq!(prices.bars[1].close, 110400);
    }

    #[test]
    fn cache_round_trip_and_refresh_keep_older_history_on_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let prices = history(vec![
            bar("2025-05-10", 100),
            bar("2026-03-27", 101),
            bar("2026-03-30", 105),
        ]);
        write_history(dir.path(), &prices).unwrap();
        assert_eq!(read_history(dir.path(), "005930"), Some(prices.clone()));
        assert_eq!(read_history(dir.path(), "000660"), None);
        let mut newest = BTreeMap::new();
        insert_latest(
            &mut newest,
            vec![bar("2026-03-30", 105), bar("2026-03-31", 103)],
        );
        assert_eq!(
            merge_prior(&mut newest, Some(&prices), Period::Month),
            Some(Period::Year)
        );
        assert_eq!(newest.len(), 4);

        let mut changed = BTreeMap::new();
        insert_latest(&mut changed, vec![bar("2026-03-30", 98)]);
        assert_eq!(
            merge_prior(&mut changed, Some(&prices), Period::Month),
            None
        );
        assert_eq!(changed.len(), 1);
    }

    #[test]
    fn failed_update_keeps_cached_history_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new(dir.path());
        let prices = history(vec![bar("2026-03-30", 105)]);
        write_history(&book.folder, &prices).unwrap();
        assert_eq!(book.entry("005930").data.as_ref(), Some(&prices));
        book.busy = true;
        book.entry("005930").loading = true;
        book.tx
            .send(Reply {
                code: "005930".into(),
                result: Err(anyhow::anyhow!("offline")),
            })
            .unwrap();
        book.poll();
        let entry = book.entry("005930");
        assert!(entry.failed && !entry.loading);
        assert_eq!(entry.data.as_ref(), Some(&prices));
        assert_eq!(read_history(&book.folder, "005930"), Some(prices));
    }

    #[test]
    #[ignore = "requires the public NAVER daily-price service"]
    fn live_history_uses_paginated_trading_sessions() {
        let history = fetch("005930", Period::Year, None).unwrap();
        let data = history.visible(Period::Year);
        let (first, last) = data.first().zip(data.last()).unwrap();
        assert!(data.len() > 200);
        assert!(data.windows(2).all(|bars| bars[0].day < bars[1].day));
        let newest = fetch("005930", Period::Month, Some(&history)).unwrap();
        assert_eq!(newest.period, Period::Year);
        println!(
            "NAVER 005930: {} sessions from {} to {}",
            data.len(),
            first.day,
            last.day
        );
    }
}

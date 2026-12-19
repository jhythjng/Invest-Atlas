//! Attribute filters for full search. The command palette keeps its fast, short result lists.
use super::{Action, PaletteGroup, PaletteItem};
use crate::{app::Atlas, database::Database, domain::Kind, intelligence, library, telegram};
use anyhow::Result;
use eframe::egui;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Criteria {
    from: String,
    until: String,
    author: String,
    source: String,
    stock: String,
    industry: String,
}

impl Criteria {
    fn dates(&self, date: &str) -> bool {
        (self.from.is_empty() || date >= self.from.as_str())
            && (self.until.is_empty() || (!date.is_empty() && date <= self.until.as_str()))
    }

    fn valid(&self) -> bool {
        [&self.from, &self.until].iter().all(|date| {
            date.is_empty()
                || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .is_ok_and(|parsed| parsed.to_string() == date.as_str())
        }) && (self.from.is_empty() || self.until.is_empty() || self.from <= self.until)
    }
}

#[derive(Default)]
pub(crate) struct Facets {
    initialized: bool,
    generation: Option<u64>,
    draft: Criteria,
    applied: Criteria,
    pub(super) rows: Vec<PaletteItem>,
    loading: bool,
    error: String,
}

fn contains(value: &str, part: &str) -> bool {
    part.is_empty() || value.to_lowercase().contains(&part.to_lowercase())
}

fn item(group: PaletteGroup, title: String, fields: &[&str], action: Action) -> PaletteItem {
    PaletteItem {
        group,
        title,
        detail: fields
            .iter()
            .copied()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        shortcut: None,
        action,
    }
}

fn collect(db: &Database, c: &Criteria, query: &str) -> Result<Vec<PaletteItem>> {
    let mut rows = Vec::new();
    let stocks = db.stocks()?;
    let selected = (!c.stock.trim().is_empty())
        .then(|| library::store::resolve(&stocks, c.stock.trim()))
        .flatten();
    let stock_id = selected.map(|s| s.id.as_str());
    if c.stock.is_empty() || selected.is_some() {
        let filter = library::store::Filter {
            query: query.into(),
            from: c.from.clone(),
            until: c.until.clone(),
            stock: stock_id.unwrap_or_default().into(),
            analyst: c.author.clone(),
            ..Default::default()
        };
        for row in library::store::listing(db, &filter)? {
            let linked: Vec<_> = stocks
                .iter()
                .filter(|s| row.stocks.contains(&s.id))
                .collect();
            let source = row.get("institution");
            if !(contains(&source, &c.source) || contains(&row.get("source"), &c.source))
                || !(contains(&row.get("industries"), &c.industry)
                    || linked.iter().any(|s| contains(&s.industry, &c.industry)))
            {
                continue;
            }
            let companies = linked
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            rows.push(item(
                PaletteGroup::Research,
                row.get("title"),
                &[
                    "리포트",
                    &row.get("published_date"),
                    &row.get("analysts"),
                    &source,
                    &companies,
                    &row.snippet,
                ],
                Action::Report(
                    row.id,
                    row.hit.strip_prefix("PDF p.").and_then(|p| p.parse().ok()),
                ),
            ));
        }
        if c.author.is_empty() {
            let mut offset = 0;
            loop {
                let docs = db.list(None, stock_id, query, false, offset)?;
                if docs.is_empty() {
                    break;
                }
                offset += docs.len();
                for row in docs {
                    if !c.dates(&row.date) {
                        continue;
                    }
                    if !c.source.is_empty() || !c.industry.is_empty() {
                        let doc = db.document(&row.id)?;
                        let capture = doc.capture.as_ref();
                        if !(contains(&doc.sources, &c.source)
                            || capture.is_some_and(|m| contains(&m.source, &c.source)))
                            || !(c.industry.is_empty()
                                || capture.is_some_and(|m| contains(&m.industry, &c.industry))
                                || stocks.iter().any(|s| {
                                    doc.stock_ids.contains(&s.id)
                                        && contains(&s.industry, &c.industry)
                                }))
                        {
                            continue;
                        }
                    }
                    let group = if row.has_indicator {
                        PaletteGroup::Indicators
                    } else {
                        match row.kind {
                            Kind::Thesis => PaletteGroup::Theses,
                            Kind::Journal => PaletteGroup::Journals,
                            Kind::Note => PaletteGroup::Research,
                            _ => PaletteGroup::Documents,
                        }
                    };
                    rows.push(item(
                        group,
                        row.title,
                        &[
                            row.kind.label(false),
                            &row.date,
                            &row.stock_names,
                            &row.excerpt,
                        ],
                        Action::Doc(row.id, row.kind),
                    ));
                }
            }
        }
    }
    let mut daily = intelligence::store::Filter {
        query: query.into(),
        company: selected
            .map(|s| s.name.clone())
            .unwrap_or_else(|| c.stock.clone()),
        industry: c.industry.clone(),
        ..Default::default()
    };
    loop {
        let page = intelligence::store::saved_sources(&db.conn, &daily)?;
        if page.is_empty() {
            break;
        }
        daily.offset += page.len();
        for row in page {
            if c.dates(&row.date)
                && contains(&row.author, &c.author)
                && contains(&row.source, &c.source)
            {
                rows.push(item(
                    PaletteGroup::Research,
                    row.title,
                    &["글로벌 리서치", &row.date, &row.author, &row.source],
                    Action::Daily(row.batch),
                ));
            }
        }
    }
    // Telegram entries have channel and source metadata; they have no stock or industry foreign key.
    if c.stock.is_empty() && c.industry.is_empty() {
        let mut key = telegram::store::ListKey {
            query: query.into(),
            ..Default::default()
        };
        loop {
            let listing = telegram::store::listing(&db.conn, &key)?;
            if listing.rows.is_empty() {
                break;
            }
            key.offset += listing.rows.len();
            for row in listing.rows {
                if c.dates(&row.date)
                    && contains(&row.channel, &c.author)
                    && contains(&row.source, &c.source)
                {
                    rows.push(item(
                        PaletteGroup::Research,
                        row.title,
                        &["텔레그램", &row.date, &row.channel, &row.source],
                        Action::Telegram(row.id),
                    ));
                }
            }
            if key.offset >= listing.total {
                break;
            }
        }
    }
    rows.sort_by_key(|r| r.group);
    Ok(rows)
}

pub(crate) fn active(a: &Atlas) -> bool {
    a.desk.facets.applied != Criteria::default()
}

pub(crate) fn run(a: &mut Atlas) {
    let generation = a.desk.generation;
    let criteria = a.desk.facets.applied.clone();
    let q = a.palette_query.clone();
    a.desk.facets.generation = Some(generation);
    a.desk.facets.rows.clear();
    a.desk.facets.loading = true;
    a.desk.facets.error.clear();
    library::view::job(
        a,
        move |db| Ok(collect(db, &criteria, q.trim()).map_err(|e| e.to_string())),
        move |app, result| {
            if app.desk.generation != generation {
                return;
            }
            let facets = &mut app.desk.facets;
            facets.loading = false;
            match result {
                Ok(rows) => facets.rows = rows,
                Err(error) => facets.error = error,
            }
        },
    );
}

pub(super) fn controls(a: &mut Atlas, ui: &mut egui::Ui) {
    let state = &mut a.desk.facets;
    if !state.initialized {
        state.applied = a.prefs.layout.search_criteria.clone();
        state.draft = state.applied.clone();
        state.initialized = true;
    }
    let mut changed = false;
    ui.collapsing(
        if state.applied == Criteria::default() {
            "상세 필터"
        } else {
            "상세 필터 · 적용 중"
        },
        |ui| {
            let d = &mut state.draft;
            egui::Grid::new("search-metadata-fields")
                .num_columns(4)
                .show(ui, |ui| {
                    for (i, (name, value, hint)) in [
                        ("시작일", &mut d.from, "YYYY-MM-DD"),
                        ("종료일", &mut d.until, "YYYY-MM-DD"),
                        ("작성자", &mut d.author, "이름 또는 채널"),
                        ("출처", &mut d.source, "기관 또는 출처"),
                        ("종목", &mut d.stock, "종목명 또는 코드"),
                        ("산업", &mut d.industry, "산업명"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        ui.label(name);
                        ui.add(
                            egui::TextEdit::singleline(value)
                                .desired_width(118.)
                                .hint_text(hint),
                        );
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui.button("필터 적용").clicked() {
                    if state.draft.valid() {
                        state.error.clear();
                        state.applied = state.draft.clone();
                        changed = true;
                    } else {
                        state.error =
                            "시작일과 종료일을 YYYY-MM-DD 형식과 날짜 순서에 맞춰 입력하세요."
                                .into();
                    }
                }
                if ui.button("초기화").clicked() {
                    *state = Facets {
                        initialized: true,
                        ..Default::default()
                    };
                    changed = true;
                }
            });
        },
    );
    if !state.error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &state.error);
    }
    if state.loading && state.applied != Criteria::default() {
        ui.spinner();
    }
    let refresh = !a.palette
        && state.applied != Criteria::default()
        && state.generation != Some(a.desk.generation);
    if changed {
        a.prefs.layout.search_criteria = state.applied.clone();
        a.persist();
    }
    if changed || refresh {
        a.desk.hit_index = 0;
        super::super::search(a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn author_and_source_search_across_channel_and_library() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut db = Database::open(root.path())?;
        let mut paper = library::store::Report::new();
        for (k, v) in [
            ("title", "반도체 A"),
            ("analysts", "연구팀"),
            ("institution", "자료센터"),
            ("published_date", "2026-12-03"),
        ] {
            paper.meta.insert(k.into(), v.into());
        }
        library::store::save(&mut db, &paper, "test")?;
        db.conn.execute("INSERT INTO telegram_entries(id,title,date,channel,markdown,updated) VALUES('sample','반도체 B','2026-12-03','연구팀','# 반도체 B'||char(10)||'출처: 자료센터','2026-12-03')",[])?;
        let c = Criteria {
            from: "2026-12-03".into(),
            until: "2026-12-03".into(),
            author: "연구팀".into(),
            source: "자료센터".into(),
            ..Default::default()
        };
        let hits = collect(&db, &c, "반도체")?;
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| matches!(h.action, Action::Telegram(_))));
        assert!(hits
            .iter()
            .any(|h| matches!(h.action, Action::Report(_, _))));
        assert!(collect(
            &db,
            &Criteria {
                source: "다른 출처".into(),
                ..c
            },
            "반도체"
        )?
        .is_empty());
        Ok(())
    }

    #[test]
    fn range_requires_recorded_date_and_valid_order() {
        let criteria = Criteria {
            until: "2026-12-04".into(),
            ..Default::default()
        };
        assert!(criteria.valid() && criteria.dates("2026-12-03"));
        assert!(!criteria.dates("") && !criteria.dates("2026-12-05"));
        assert!(!Criteria {
            from: "2026-12-05".into(),
            ..criteria
        }
        .valid());
    }
}

use crate::{
    app::{Atlas, Command},
    database::Database,
    domain::{Document, Version},
};
use anyhow::{Context, Result};
use eframe::egui;
use rusqlite::params;

pub const PAGE_SIZE: usize = 30;
#[derive(Clone)]
pub struct Entry {
    pub version: i64,
    pub title: String,
    pub date: String,
    pub saved: String,
    pub reason: String,
}
impl Entry {
    fn label(&self) -> String {
        format!("{}  {}  ·  #{}", self.date, self.title, self.version)
    }
}

impl Database {
    /// Membership is evaluated at snapshot time, including links removed from the current review.
    pub fn review_entries(&self, stock: &str, query: &str, offset: usize) -> Result<Vec<Entry>> {
        let mut statement=self.conn.prepare(
            "SELECT v.id,json_extract(v.json,'$.title'),json_extract(v.json,'$.date'),v.created,v.reason
             FROM document_versions v JOIN documents d ON d.id=v.document_id
             WHERE d.kind='review' AND d.deleted=0 AND json_extract(v.json,'$.deleted')=0
               AND EXISTS(SELECT 1 FROM json_each(v.json,'$.stock_ids') WHERE value=?1)
               AND instr(lower(json_extract(v.json,'$.title') || ' ' || json_extract(v.json,'$.date')),lower(?2))>0
             ORDER BY v.id DESC LIMIT ?3 OFFSET ?4")?;
        let rows = statement.query_map(params![stock, query, PAGE_SIZE + 1, offset], |row| {
            Ok(Entry {
                version: row.get(0)?,
                title: row.get(1)?,
                date: row.get(2)?,
                saved: row.get(3)?,
                reason: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn review_snapshot(&self, stock: &str, version: i64) -> Result<Version> {
        let (created,reason,json):(String,String,String)=self.conn.query_row(
            "SELECT v.created,v.reason,v.json FROM document_versions v JOIN documents d ON d.id=v.document_id
             WHERE v.id=?1 AND d.kind='review' AND d.deleted=0 AND json_extract(v.json,'$.deleted')=0
             AND EXISTS(SELECT 1 FROM json_each(v.json,'$.stock_ids') WHERE value=?2)",params![version,stock],
             |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).context("선택한 종목의 리뷰 버전을 찾을 수 없습니다")?;
        Ok(Version {
            id: version,
            created,
            reason,
            document: serde_json::from_str(&json)?,
        })
    }
}

#[derive(Default)]
pub struct Picker {
    pub stock: String,
    pub query: String,
    pub offset: usize,
    pub entries: Vec<Entry>,
    pub generation: u64,
    pub selected: [Option<i64>; 2],
    pub pair: [Option<Version>; 2],
}
impl Atlas {
    pub fn refresh_picker(&mut self) {
        self.picker.generation += 1;
        self.picker.entries.clear();
        self.send(Command::ReviewEntries(
            self.picker.generation,
            self.picker.stock.clone(),
            self.picker.query.clone(),
            self.picker.offset,
        ));
    }
    pub fn switch_comparison_company(&mut self, id: String) {
        self.picker.stock = id;
        self.picker.offset = 0;
        self.picker.query.clear();
        self.picker.selected = [None, None];
        self.picker.pair = [None, None];
        self.refresh_picker();
    }
}
pub fn picker_ui(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut company = a.picker.stock.clone();
    let name = a
        .stocks
        .iter()
        .find(|s| s.id == company)
        .map_or(a.t("종목 선택", "Select company"), |s| s.name.as_str());
    egui::ComboBox::from_id_salt("comparison-company")
        .selected_text(name)
        .show_ui(ui, |ui| {
            for stock in &a.stocks {
                ui.selectable_value(&mut company, stock.id.clone(), &stock.name);
            }
        });
    if company != a.picker.stock {
        a.switch_comparison_company(company);
    }
    if a.picker.stock.is_empty() {
        ui.label(a.t(
            "같은 종목에 연결된 리뷰에서 비교할 두 시점을 선택하세요.",
            "Select a company to compare its saved reviews.",
        ));
        return;
    }
    let hint = a
        .t("리뷰 제목 또는 작성일", "Review title or date")
        .to_owned();
    if ui
        .add(crate::theme::field(&mut a.picker.query).hint_text(hint))
        .changed()
    {
        a.picker.offset = 0;
        a.refresh_picker();
    }
    ui.horizontal_wrapped(|ui| {
        for (side, label) in [
            "첫 번째 선택 / First selection",
            "두 번째 선택 / Second selection",
        ]
        .iter()
        .enumerate()
        {
            ui.vertical(|ui| {
                ui.label(*label);
                let selected = a.picker.pair[side].as_ref().map_or_else(
                    || "버전 선택 / Select snapshot".into(),
                    |v| format!("{} · #{}", v.document.display_title(), v.id),
                );
                let mut choice = None;
                egui::ComboBox::from_id_salt(("review-side", side))
                    .selected_text(selected)
                    .width(240.)
                    .show_ui(ui, |ui| {
                        for item in a.picker.entries.iter().take(PAGE_SIZE) {
                            if ui
                                .add_enabled(
                                    a.picker.selected[1 - side] != Some(item.version),
                                    egui::Button::new(item.label()),
                                )
                                .on_hover_text(format!("{} · {}", item.saved, item.reason))
                                .clicked()
                            {
                                choice = Some(item.version);
                                ui.close_menu();
                            }
                        }
                    });
                if let Some(version) = &a.picker.pair[side] {
                    let id = version.document.id.clone();
                    if ui
                        .small_button(a.t("원본 리뷰 열기", "Open source review"))
                        .clicked()
                    {
                        crate::workspace::open_doc(a, id, crate::domain::Kind::Review);
                    }
                }
                if let Some(id) = choice {
                    a.picker.selected[side] = Some(id);
                    a.picker.pair[side] = None;
                    a.send(Command::ReviewSnapshot(side, a.picker.stock.clone(), id));
                }
            });
        }
    });
    if a.picker.offset > 0 || a.picker.entries.len() > PAGE_SIZE {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(a.picker.offset > 0, egui::Button::new("←"))
                .clicked()
            {
                a.picker.offset = a.picker.offset.saturating_sub(PAGE_SIZE);
                a.refresh_picker();
            }
            ui.label(format!("{} 페이지 / Page", a.picker.offset / PAGE_SIZE + 1));
            if ui
                .add_enabled(a.picker.entries.len() > PAGE_SIZE, egui::Button::new("→"))
                .clicked()
            {
                a.picker.offset += PAGE_SIZE;
                a.refresh_picker();
            }
        });
    }
    if a.picker.entries.is_empty() {
        ui.label("이 페이지에 표시할 리뷰 버전이 없습니다. / No matching snapshots.");
    }
    ui.checkbox(&mut a.desk.differences, "변경 사항만");
    if let [Some(left), Some(right)] = &a.picker.pair {
        let saved_order =
            |v: &Version| (chrono::DateTime::parse_from_rfc3339(&v.created).ok(), v.id);
        let (earlier, later) = if saved_order(left) < saved_order(right) {
            (left, right)
        } else {
            (right, left)
        };
        ui.separator();
        ui.label(format!(
            "#{}  {}   →   #{}  {}",
            earlier.id,
            earlier.created.get(..16).unwrap_or(&earlier.created),
            later.id,
            later.created.get(..16).unwrap_or(&later.created)
        ));
        crate::ui::comparison_result(
            ui,
            &earlier.document,
            &later.document,
            a.prefs.dark,
            a.desk.differences,
            a.prefs.layout.local_colors,
        );
    }
}

pub fn score_history(ui: &mut egui::Ui, old: &Document, new: &Document) {
    let scores = [old, new].map(|d| crate::analytics::score(&d.sections).ok());
    if scores
        .iter()
        .all(|s| s.is_none_or(|(score, _)| score.is_none()))
    {
        return;
    }
    for (label, item) in ["이전 매력도 / Earlier score", "이후 매력도 / Later score"]
        .into_iter()
        .zip(scores)
    {
        if let Some((Some(score), coverage)) = item {
            ui.label(format!(
                "{label} · {score:.1}/100 · 평가 범위 {:.0}%",
                coverage * 100.
            ));
            ui.add(egui::ProgressBar::new((score / 100.) as f32));
        } else {
            ui.label(format!("{label} · 미평가 / Unrated"));
        }
    }
}

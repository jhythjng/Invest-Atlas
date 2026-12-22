use crate::{
    app::Atlas,
    database::Database,
    domain::{Document, Kind},
};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub name: String,
    pub unit: String,
    pub value: Option<f64>,
}
#[derive(Clone)]
pub struct Sample {
    pub date: chrono::NaiveDate,
    pub indicator: Observation,
    pub company: String,
    pub doc: String,
}
pub fn samples(db: &Database, stock: Option<&str>) -> anyhow::Result<Vec<Sample>> {
    let mut q=db.conn.prepare("SELECT d.id,d.date,json_extract(d.json,'$.indicator'),coalesce((SELECT group_concat(s.name,' · ') FROM entity_links l JOIN stocks s ON s.id=l.stock_id WHERE l.document_id=d.id),'') FROM documents d WHERE d.deleted=0 AND json_extract(d.json,'$.indicator.name') > '' AND (?1 IS NULL OR EXISTS(SELECT 1 FROM entity_links l WHERE l.document_id=d.id AND l.stock_id=?1)) ORDER BY d.date DESC,d.updated DESC LIMIT 480")?;
    let mut rows = q.query([stock])?;
    let mut result = Vec::new();
    while let Some(r) = rows.next()? {
        result.push(Sample {
            doc: r.get(0)?,
            date: r.get::<_, String>(1)?.parse()?,
            indicator: serde_json::from_str(&r.get::<_, String>(2)?)?,
            company: r.get(3)?,
        });
    }
    Ok(result)
}
pub fn editor(ui: &mut egui::Ui, d: &mut Document) {
    if let Some(m) = &mut d.indicator {
        ui.strong("추적 지표 업데이트");
        ui.horizontal_wrapped(|ui| {
            ui.add(
                crate::theme::field(&mut m.name)
                    .hint_text("지표 이름")
                    .desired_width(150.),
            );
            ui.add(
                crate::theme::field(&mut m.unit)
                    .hint_text("단위")
                    .desired_width(75.),
            );
            let mut measured = m.value.is_some();
            if crate::theme::check(ui, &mut measured, "측정값").changed() {
                m.value = measured.then_some(0.);
            }
            if let Some(v) = &mut m.value {
                ui.add(egui::DragValue::new(v).speed(0.1));
            }
        });
    }
}
pub fn panel(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut write = false;
    let title = a.t("사용자 추적 지표", "Tracked indicators");
    crate::page_kit::list(
        ui,
        title,
        None,
        |ui| write = ui.button("업데이트 작성").clicked(),
        |ui| indicators(a, ui),
    );
    if write {
        crate::workspace::compose(a, Kind::Note);
        if let Some(d) = &mut a.editor {
            d.indicator = Some(Default::default());
        }
    }
}
fn indicators(a: &mut Atlas, ui: &mut egui::Ui) {
    let cutoff = chrono::Local::now().date_naive() - chrono::Duration::days(a.desk.days);
    let mut groups = BTreeMap::<(&str, &str), Vec<&Sample>>::new();
    for sample in a
        .desk
        .samples
        .iter()
        .rev()
        .filter(|s| a.desk.days == 0 || s.date >= cutoff)
    {
        groups
            .entry((&sample.indicator.name, &sample.indicator.unit))
            .or_default()
            .push(sample);
    }
    if groups.is_empty() {
        crate::page_kit::list_empty(
            ui,
            "선택한 기간에 입력한 지표가 없습니다.",
            "업데이트 작성으로 출하량 · 가동률처럼 직접 세는 숫자를 적으면 추이가 그려집니다.",
        );
    }
    let mut remove = None;
    for ((name, unit), items) in groups {
        ui.strong(format!("{name}  ·  {unit}"));
        let points = items
            .iter()
            .map(|s| (s.date, s.indicator.value))
            .collect::<Vec<_>>();
        crate::research_view::plot(ui, &points, unit);
        ui.push_id((name, unit), |ui| {
            ui.collapsing(a.t("측정 기록 관리", "Manage observations"), |ui| {
                for sample in items.iter().rev() {
                    let title = format!(
                        "{}  ·  {}  ·  {}",
                        sample.date,
                        name,
                        sample
                            .indicator
                            .value
                            .map_or_else(|| "—".into(), |v| format!("{v} {unit}"))
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&title);
                        if crate::deletion::icon(ui, a.t("원본 기록 삭제", "Delete source entry"))
                            .clicked()
                        {
                            remove = Some((sample.doc.clone(), title));
                        }
                    });
                }
            })
        });
    }
    if let Some((id, title)) = remove {
        crate::deletion::doc(a, &id, &title, false);
    }
}
#[derive(Clone)]
pub struct Weight {
    pub stock_id: String,
    pub name: String,
    pub industry: String,
    pub weight: Option<f64>,
    pub review_id: Option<String>,
    pub review_date: Option<String>,
}
pub fn weights(db: &Database) -> anyhow::Result<Vec<Weight>> {
    let mut stmt = db.conn.prepare(
        "SELECT s.id, s.name, coalesce(json_extract(s.json,'$.industry'),''),
                json_extract(d.json,'$.portfolio_weight_pct'), d.id, d.date
         FROM stocks s
         LEFT JOIN documents d ON d.id=(
             SELECT r.id FROM documents r JOIN entity_links l ON l.document_id=r.id
             WHERE l.stock_id=s.id AND r.kind='review' AND r.deleted=0
               AND (SELECT count(*) FROM entity_links e WHERE e.document_id=r.id)=1
             ORDER BY r.date DESC,r.updated DESC,r.id DESC LIMIT 1
         )
         WHERE s.deleted=0 AND json_extract(s.json,'$.holding')=1
         ORDER BY s.name,s.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Weight {
            stock_id: r.get(0)?,
            name: r.get(1)?,
            industry: r.get(2)?,
            weight: r.get(3)?,
            review_id: r.get(4)?,
            review_date: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}
pub fn exposure(ui: &mut egui::Ui, weights: &[Weight]) {
    if weights.is_empty() {
        return;
    }
    let mut sectors = BTreeMap::<&str, f64>::new();
    for weight in weights {
        if let Some(value) = weight.weight {
            let industry = weight.industry.trim();
            *sectors
                .entry(if industry.is_empty() {
                    "미분류"
                } else {
                    industry
                })
                .or_default() += value;
        }
    }
    crate::theme::panel(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(crate::theme::headline("포트폴리오 비중", 20.));
        ui.weak("종목별 최근 단독 리뷰의 입력 비중을 사용합니다.");
        ui.separator();
        let companies = |ui: &mut egui::Ui| {
            ui.label(crate::theme::headline("종목별", 15.));
            for item in weights {
                exposure_row(ui, &item.name, item.weight, Kind::Journal);
            }
        };
        let industries = |ui: &mut egui::Ui| {
            ui.label(crate::theme::headline("산업별", 15.));
            if sectors.is_empty() {
                ui.weak("집계할 비중이 없습니다.");
            }
            for (name, value) in sectors {
                exposure_row(ui, name, Some(value), Kind::Thesis);
            }
        };
        if ui.available_width() >= 590. {
            ui.columns(2, |columns| {
                companies(&mut columns[0]);
                industries(&mut columns[1]);
            });
        } else {
            companies(ui);
            ui.separator();
            industries(ui);
        }
    });
}

fn exposure_row(ui: &mut egui::Ui, name: &str, value: Option<f64>, kind: Kind) {
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        ui.weak(value.map_or_else(|| "미입력".into(), |v| format!("{v:.2}%")));
    });
    if let Some(value) = value {
        let (_, ink) = crate::theme::kind_colors(kind, ui.visuals().dark_mode);
        ui.add(
            egui::ProgressBar::new((value / 100.).clamp(0., 1.) as f32)
                .fill(ink)
                .desired_height(5.),
        );
    }
}

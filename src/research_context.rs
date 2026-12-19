use crate::{
    app::Atlas,
    domain::{Kind, Stock},
    library::{
        store::{self, TopicFacet, TopicKind},
        view::{self, Scope},
    },
    theme,
};
use eframe::egui;

#[derive(Clone)]
struct Preview {
    id: String,
    title: String,
    detail: String,
}

#[derive(Clone)]
struct Section {
    topics: Vec<TopicFacet>,
    recent: Vec<Preview>,
}

type Snapshot = (u64, Option<Result<Section, String>>);

fn root_scope(kind: TopicKind) -> Scope {
    match kind {
        TopicKind::Industry => Scope::Industries,
        TopicKind::Macro => Scope::Macro,
    }
}

fn topic_scope(kind: TopicKind, name: String) -> Scope {
    match kind {
        TopicKind::Industry => Scope::Industry(name),
        TopicKind::Macro => Scope::MacroTopic(name),
    }
}

fn topic_section(a: &Atlas, ui: &egui::Ui, kind: TopicKind) -> Option<Result<Section, String>> {
    let key = egui::Id::new(("research-context", &a.root, kind.field()));
    let generation = a.library.topic_generation;
    if let Some((_, value)) = ui
        .ctx()
        .data(|data| data.get_temp::<Snapshot>(key))
        .filter(|(current, _)| *current == generation)
    {
        return value;
    }
    let ctx = ui.ctx().clone();
    ctx.data_mut(|data| data.insert_temp::<Snapshot>(key, (generation, None)));
    view::job(
        a,
        move |db| {
            let result = (|| -> anyhow::Result<_> {
                let report_type = match kind {
                    TopicKind::Industry => "산업",
                    TopicKind::Macro => "매크로",
                };
                let mut topics = store::topic_catalog(&db.conn, kind)?;
                topics.retain(|topic| topic.report_count > 0);
                topics.sort_by(|left, right| {
                    right
                        .report_count
                        .cmp(&left.report_count)
                        .then(left.name.cmp(&right.name))
                });
                let mut recent = db.conn.prepare(
                    "SELECT id,coalesce(json_extract(meta,'$.title'),''),
                            coalesce(json_extract(meta,'$.institution'),''),
                            coalesce(json_extract(meta,'$.published_date'),'')
                     FROM research_reports WHERE archived=0 AND deleted=0
                       AND json_extract(meta,'$.report_type')=?
                     ORDER BY json_extract(meta,'$.published_date') DESC,created DESC,id LIMIT 2",
                )?;
                let recent = recent
                    .query_map([report_type], |row| {
                        let detail = [row.get::<_, String>(2)?, row.get::<_, String>(3)?]
                            .into_iter()
                            .filter(|value| !value.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        Ok(Preview {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            detail,
                        })
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                Ok(Section { topics, recent })
            })();
            Ok(result.map_err(|error| error.to_string()))
        },
        move |a, result| {
            if generation == a.library.topic_generation {
                ctx.data_mut(|data| data.insert_temp::<Snapshot>(key, (generation, Some(result))));
            }
        },
    );
    None
}

fn for_document(kind: Kind) -> Option<TopicKind> {
    match kind {
        Kind::Industry => Some(TopicKind::Industry),
        Kind::Macro => Some(TopicKind::Macro),
        _ => None,
    }
}

pub(crate) fn document_list(a: &mut Atlas, ui: &mut egui::Ui, kind: Kind) {
    let Some(topic_kind) = for_document(kind) else {
        return;
    };
    let section = topic_section(a, ui, topic_kind);
    theme::panel(ui).inner_margin(14).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::overline(
                ui,
                a.t("리서치 라이브러리", "Research library"),
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match topic_kind {
                    TopicKind::Industry => a.t("산업별 탐색 →", "Browse industries →"),
                    TopicKind::Macro => a.t("매크로 주제 탐색 →", "Browse macro topics →"),
                };
                if ui.link(label).clicked() {
                    view::open_scope(a, root_scope(topic_kind));
                }
            });
        });
        match section {
            Some(Ok(section)) => {
                let empty = section.topics.is_empty() && section.recent.is_empty();
                if !section.topics.is_empty() {
                    ui.add_space(2.);
                    ui.horizontal_wrapped(|ui| {
                        for topic in section.topics.into_iter().take(4) {
                            let pill =
                                egui::Button::new(egui::RichText::new(topic.name.as_str()).small())
                                    .fill(ui.visuals().faint_bg_color)
                                    .stroke(egui::Stroke::new(
                                        1_f32,
                                        ui.visuals().window_stroke.color,
                                    ))
                                    .corner_radius(9);
                            if ui.add(pill).clicked() {
                                view::open_scope(a, topic_scope(topic_kind, topic.name.clone()));
                            }
                        }
                    });
                }
                if empty {
                    ui.weak(match topic_kind {
                        TopicKind::Industry => a.t(
                            "라이브러리에 산업 리포트를 가져오면 주제와 최근 자료가 여기에 나타납니다.",
                            "Industry reports you add to the library appear here by topic.",
                        ),
                        TopicKind::Macro => a.t(
                            "라이브러리에 매크로 리포트를 가져오면 주제와 최근 자료가 여기에 나타납니다.",
                            "Macro reports you add to the library appear here by topic.",
                        ),
                    });
                } else if !section.recent.is_empty() {
                    ui.add_space(4.);
                }
                for preview in section.recent {
                    ui.horizontal_wrapped(|ui| {
                        let link = egui::RichText::new(&preview.title)
                            .color(ui.visuals().strong_text_color());
                        if ui.link(link).clicked() {
                            view::open_scope(a, root_scope(topic_kind));
                            view::open(a, preview.id, None);
                        }
                        if !preview.detail.is_empty() {
                            ui.weak(preview.detail);
                        }
                    });
                }
            }
            Some(Err(error)) => {
                ui.weak(a.t("미리보기를 불러오지 못했습니다.", "Preview unavailable."))
                    .on_hover_text(error);
            }
            None => {
                ui.spinner();
            }
        }
    });
    ui.add_space(4.);
}

pub(crate) fn document_topics(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    kind: Kind,
    tags: &str,
    industry: Option<&str>,
) {
    let Some(kind) = for_document(kind) else {
        return;
    };
    if tags.trim().is_empty() && industry.unwrap_or_default().trim().is_empty() {
        return;
    }
    let Some(Ok(section)) = topic_section(a, ui, kind) else {
        return;
    };
    let names = tags
        .split([',', ';', '\n'])
        .chain(industry.filter(|_| kind == TopicKind::Industry));
    let mut matched = Vec::new();
    for name in names {
        let topic = section.topics.iter().find(|topic| {
            kind.matches_scope(&topic.name, name) && kind.matches_scope(name, &topic.name)
        });
        if let Some(topic) = topic.filter(|topic| !matched.contains(&topic.name.as_str())) {
            matched.push(&topic.name);
        }
    }
    if matched.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.weak(a.t("라이브러리 주제", "Library topics"));
        for name in matched {
            if ui.small_button(name).clicked() {
                view::open_scope(a, topic_scope(kind, name.into()));
            }
        }
    });
}

pub(crate) fn best_industry_scope(name: &str, topics: &[TopicFacet]) -> String {
    let name = name.trim();
    topics
        .iter()
        .filter(|topic| {
            topic.report_count > 0 && TopicKind::Industry.matches_scope(name, &topic.name)
        })
        .max_by_key(|topic| topic.name.len())
        .map_or_else(|| name.to_owned(), |topic| topic.name.clone())
}

pub(crate) fn company_industry_scope(a: &Atlas, ui: &egui::Ui, stock: &Stock) -> String {
    let industry = stock.industry.trim();
    if industry.is_empty() {
        return String::new();
    }
    match topic_section(a, ui, TopicKind::Industry) {
        Some(Ok(section)) => best_industry_scope(industry, &section.topics),
        _ => industry.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn company_industry_prefers_available_exact_scope_then_nearest_parent() {
        let facet = |name: &str, report_count| TopicFacet {
            name: name.into(),
            report_count,
        };
        let topics = [
            facet("반도체", 3),
            facet("반도체/HBM", 2),
            facet("반도체/HBM/장비", 0),
            facet("반도체/DRAM", 1),
        ];
        assert_eq!(
            best_industry_scope("반도체 / Semiconductor", &topics),
            "반도체"
        );
        assert_eq!(best_industry_scope("반도체 / HBM", &topics), "반도체/HBM");
        assert_eq!(
            best_industry_scope("반도체/HBM/장비", &topics),
            "반도체/HBM"
        );
        assert_eq!(best_industry_scope("금융", &topics), "금융");
    }
}

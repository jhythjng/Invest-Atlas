use crate::{
    app::{Atlas, Command, Page},
    calculators,
    database::Database,
    domain::{Document, Kind, Version},
    page_kit, theme,
    writing::report_list::cell,
};
use anyhow::{Context, Result};
use eframe::egui::{self, Color32};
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
        {
            let title = self.title.trim();
            let title = if title.is_empty() {
                "제목 없음"
            } else {
                title
            };
            format!("{}  {title}  ·  #{}", self.date, self.version)
        }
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

/// Widest the comparison runs; two columns of text need the room.
const WIDTH: f32 = 1680.;

/// 과거와 현재의 판단: the saved versions of the record being edited, or two
/// saved reviews of one company.
pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    theme::constrain(ui, WIDTH);
    if a.editor.is_some() {
        versions(a, ui);
    } else {
        reviews(a, ui);
    }
}

fn heading(a: &Atlas, ui: &mut egui::Ui, note: &str, actions: impl FnOnce(&mut egui::Ui)) {
    page_kit::header(
        ui,
        a.t("종목 · 분석 도구", "Companies · Tools"),
        a.t("과거와 현재의 판단", "Then and now"),
        note,
        actions,
    );
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
}

fn versions(a: &mut Atlas, ui: &mut egui::Ui) {
    let stock = a
        .editor
        .as_ref()
        .filter(|d| d.kind != Kind::Decision)
        .and_then(|d| d.stock_ids.first())
        .cloned();
    let (mut back, mut other) = (false, false);
    let labels = [
        a.t("‹ 편집으로 돌아가기", "‹ Back to editing"),
        a.t("종목의 다른 리뷰와 비교", "Compare company reviews"),
    ];
    heading(
        a,
        ui,
        a.t(
            "저장된 이전 버전을 골라 지금 기록과 나란히 봅니다. 최근 100개 버전까지 고를 수 있습니다.",
            "Pick a saved version to read beside the current record, from the latest 100.",
        ),
        |ui| {
            back = ui.button(labels[0]).clicked();
            other = stock.is_some() && ui.button(labels[1]).clicked();
        },
    );
    if back {
        if let Some(d) = &a.editor {
            a.prefs.page = Page::Documents(d.kind);
        }
        return;
    }
    if let Some(stock) = stock.filter(|_| other) {
        a.navigate(Page::Compare);
        a.switch_comparison_company(stock);
        return;
    }
    let en = a.prefs.english;
    let title = a
        .editor
        .as_ref()
        .map(|d| d.display_title().to_string())
        .unwrap_or_default();
    page_kit::list(
        ui,
        &title,
        None,
        |_| {},
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let chosen = a.comparison.as_ref().map_or_else(
                    || local(en, "비교할 과거 버전 선택", "Select an earlier version").to_owned(),
                    |d| crate::domain::local_time(&d.updated),
                );
                let mut pick = None;
                egui::ComboBox::from_id_salt("version_picker")
                    .width(380.)
                    .selected_text(chosen)
                    .show_ui(ui, |ui| {
                        for v in &a.versions {
                            let label = format!(
                                "{} · {} · #{}",
                                crate::domain::local_time(&v.created),
                                crate::ui::one(&v.reason),
                                v.id
                            );
                            if ui.selectable_label(false, label).clicked() {
                                pick = Some(v.document.clone());
                            }
                        }
                    });
                if pick.is_some() {
                    a.comparison = pick;
                }
                theme::check(
                    ui,
                    &mut a.desk.differences,
                    local(en, "변경 사항만", "Changes only"),
                );
            });
            if a.comparison.is_none() {
                page_kit::list_empty(
                    ui,
                    local(en, "비교할 버전을 고르세요.", "Select a version."),
                    local(
                        en,
                        "기록을 저장할 때마다 이전 내용이 버전으로 남습니다.",
                        "Every save keeps the earlier text as a version.",
                    ),
                );
            }
        },
    );
    let (Some(old), Some(current)) = (&a.comparison, &a.editor) else {
        return;
    };
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    comparison_result(
        ui,
        old,
        current,
        a.prefs.english,
        a.desk.differences,
        a.prefs.layout.local_colors,
    );
}

fn local(english: bool, korean: &'static str, en: &'static str) -> &'static str {
    if english {
        en
    } else {
        korean
    }
}

fn reviews(a: &mut Atlas, ui: &mut egui::Ui) {
    heading(
        a,
        ui,
        a.t(
            "한 종목의 리뷰 가운데 두 시점을 골라 숫자와 글이 어떻게 달라졌는지 봅니다.",
            "Pick two points in a company's reviews to see how the figures and the text changed.",
        ),
        |_| {},
    );
    let en = a.prefs.english;
    page_kit::list(
        ui,
        local(en, "비교할 리뷰", "Reviews to compare"),
        None,
        |_| {},
        |ui| picker(a, ui),
    );
    if let [Some(left), Some(right)] = &a.picker.pair {
        let saved_order =
            |v: &Version| (chrono::DateTime::parse_from_rfc3339(&v.created).ok(), v.id);
        let (earlier, later) = if saved_order(left) < saved_order(right) {
            (left, right)
        } else {
            (right, left)
        };
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
        comparison_result(
            ui,
            &earlier.document,
            &later.document,
            en,
            a.desk.differences,
            a.prefs.layout.local_colors,
        );
    }
}

fn picker(a: &mut Atlas, ui: &mut egui::Ui) {
    let en = a.prefs.english;
    // A company deleted since the last visit has no reviews to offer.
    if !a
        .stocks
        .iter()
        .any(|s| s.id == a.picker.stock && !s.deleted)
    {
        a.picker.stock.clear();
    }
    let mut company = a.picker.stock.clone();
    let name = a
        .stocks
        .iter()
        .find(|s| s.id == company)
        .map_or(a.t("종목 선택", "Select company"), |s| s.name.as_str())
        .to_owned();
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("comparison-company")
            .selected_text(name)
            .width(220.)
            .show_ui(ui, |ui| {
                for stock in a.stocks.iter().filter(|s| !s.deleted) {
                    ui.selectable_value(&mut company, stock.id.clone(), &stock.name);
                }
            });
        if !a.picker.stock.is_empty() {
            let id = ui.make_persistent_id("comparison-search");
            let hint = local(en, "리뷰 제목 또는 작성일", "Review title or date");
            if page_kit::search(ui, &mut a.picker.query, hint, id, 180.).changed() {
                a.picker.offset = 0;
                a.refresh_picker();
            }
        }
    });
    if company != a.picker.stock {
        a.switch_comparison_company(company);
    }
    if a.picker.stock.is_empty() {
        let none = a.stocks.iter().all(|s| s.deleted);
        page_kit::list_empty(
            ui,
            if none {
                local(en, "등록한 종목이 없습니다.", "No companies yet.")
            } else {
                local(en, "종목을 고르세요.", "Select a company.")
            },
            local(
                en,
                "종목에 연결된 리뷰의 저장 시점이 목록에 나옵니다.",
                "The saved points of its reviews appear here.",
            ),
        );
        return;
    }
    if a.picker.entries.is_empty() && a.picker.pair.iter().all(Option::is_none) {
        page_kit::list_empty(
            ui,
            local(en, "비교할 리뷰가 없습니다.", "No reviews to compare."),
            if a.picker.query.trim().is_empty() {
                local(
                    en,
                    "종목 화면의 투자 판단 › 리뷰에서 리뷰를 쓰면 저장할 때마다 시점이 남습니다.",
                    "Write a review on the company page; every save keeps a point.",
                )
            } else {
                local(en, "다른 검색어로 찾아보세요.", "Try another search.")
            },
        );
        return;
    }
    ui.add_space(4.);
    let slots = [
        local(en, "첫 번째 시점", "First point"),
        local(en, "두 번째 시점", "Second point"),
    ];
    if ui.available_width() >= 620. {
        ui.columns(2, |columns| {
            for (side, column) in columns.iter_mut().enumerate() {
                slot(a, column, side, slots[side]);
            }
        });
    } else {
        for (side, label) in slots.into_iter().enumerate() {
            slot(a, ui, side, label);
        }
    }
    ui.add_space(4.);
    ui.horizontal(|ui| {
        theme::check(
            ui,
            &mut a.desk.differences,
            local(en, "변경 사항만", "Changes only"),
        );
        if a.picker.offset > 0 || a.picker.entries.len() > PAGE_SIZE {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let next = ui.add_enabled(
                    a.picker.entries.len() > PAGE_SIZE,
                    egui::Button::new(local(en, "다음 ›", "Next ›")),
                );
                ui.weak(format!(
                    "{} {}",
                    a.picker.offset / PAGE_SIZE + 1,
                    local(en, "쪽", "page")
                ));
                let previous = ui.add_enabled(
                    a.picker.offset > 0,
                    egui::Button::new(local(en, "‹ 이전", "‹ Previous")),
                );
                if next.clicked() {
                    a.picker.offset += PAGE_SIZE;
                    a.refresh_picker();
                }
                if previous.clicked() {
                    a.picker.offset = a.picker.offset.saturating_sub(PAGE_SIZE);
                    a.refresh_picker();
                }
            });
        }
    });
}

/// One of the two points: what is chosen, the versions to choose from and
/// a way to the review itself.
fn slot(a: &mut Atlas, ui: &mut egui::Ui, side: usize, label: &str) {
    let en = a.prefs.english;
    ui.weak(egui::RichText::new(label).small());
    let selected = a.picker.pair[side].as_ref().map_or_else(
        || {
            if a.picker.selected[side].is_some() {
                local(en, "불러오는 중…", "Loading…").to_owned()
            } else {
                local(en, "리뷰 시점 선택", "Select a saved point").to_owned()
            }
        },
        |v| format!("{} · {}", v.document.date, v.document.display_title()),
    );
    let saved = a.picker.pair[side].as_ref().map_or_else(String::new, |v| {
        format!(
            "{} {}",
            local(en, "저장", "Saved"),
            crate::domain::local_time(&v.created)
        )
    });
    let mut choice = None;
    ui.horizontal(|ui| {
        let open = local(en, "리뷰 열기", "Open review");
        let room = if a.picker.pair[side].is_some() {
            110.
        } else {
            0.
        };
        // A combo box cuts its text at the room left in the row, not at its own
        // width, so it gets a space of that width.
        let width = (ui.available_width() - room).max(160.);
        let space = egui::vec2(width, ui.spacing().interact_size.y);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let combo = ui
            .allocate_ui_with_layout(space, layout, |ui| {
                egui::ComboBox::from_id_salt(("review-side", side))
                    .selected_text(selected)
                    .width(width)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for (index, item) in a.picker.entries.iter().take(PAGE_SIZE).enumerate() {
                            let response = ui
                                .add_enabled(
                                    a.picker.selected[1 - side] != Some(item.version),
                                    egui::Button::new(item.label()).frame(false),
                                )
                                .on_hover_text(format!(
                                    "{} · {}",
                                    crate::domain::local_time(&item.saved),
                                    crate::ui::one(&item.reason)
                                ));
                            let name = format!("{label} · {}번째 리뷰", index + 1);
                            crate::ui_audit::mark(ui, &response, &name, "button");
                            if response.clicked() {
                                choice = Some(item.version);
                                ui.close_menu();
                            }
                        }
                    })
            })
            .inner;
        let combo_response = if saved.is_empty() {
            combo.response
        } else {
            combo.response.on_hover_text(saved)
        };
        crate::ui_audit::mark(ui, &combo_response, &format!("{label} 고르기"), "combo_box");
        if let Some(version) = &a.picker.pair[side] {
            let id = version.document.id.clone();
            if ui.button(open).clicked() {
                crate::workspace::open_doc(a, id, Kind::Review);
            }
        }
    });
    if let Some(id) = choice {
        a.picker.selected[side] = Some(id);
        a.picker.pair[side] = None;
        a.send(Command::ReviewSnapshot(side, a.picker.stock.clone(), id));
    }
}

/// A figure in the table of changes: its name, both values and the unit.
type Figure = (&'static str, Option<f64>, Option<f64>, &'static str);

/// The figures of two versions. The score comes from the weighted sections,
/// so it changes when an answer does.
fn figures(old: &Document, current: &Document, en: bool) -> Vec<Figure> {
    let score = |d: &Document| {
        crate::analytics::score(&d.sections)
            .ok()
            .filter(|(score, _)| score.is_some())
    };
    let (before, after) = (score(old), score(current));
    let t = |ko, translated| local(en, ko, translated);
    vec![
        (
            t("매력도", "Score"),
            before.and_then(|s| s.0),
            after.and_then(|s| s.0),
            t("점", ""),
        ),
        (
            t("평가 범위", "Coverage"),
            before.map(|s| s.1 * 100.),
            after.map(|s| s.1 * 100.),
            "%",
        ),
        (t("주가", "Price"), old.price, current.price, ""),
        (
            t("적정가치", "Fair value"),
            old.fair_value,
            current.fair_value,
            "",
        ),
        (
            t("시가총액", "Market cap"),
            old.market_cap,
            current.market_cap,
            "",
        ),
        (
            t("적정 시가총액", "Fair market cap"),
            old.fair_cap,
            current.fair_cap,
            "",
        ),
        (
            t("기대수익률", "Expected return"),
            old.expected_return_pct,
            current.expected_return_pct,
            "%",
        ),
        (
            t("포트폴리오 비중", "Portfolio weight"),
            old.portfolio_weight_pct,
            current.portfolio_weight_pct,
            "%",
        ),
        (
            t("예상 순이익", "Expected profit"),
            old.expected_profit,
            current.expected_profit,
            "",
        ),
        (
            t("공시 순이익", "Reported net income"),
            old.reported_profit,
            current.reported_profit,
            "",
        ),
        (
            t("확신도", "Confidence"),
            Some(old.confidence),
            Some(current.confidence),
            "",
        ),
    ]
}

/// The rows worth showing: a figure neither version recorded says nothing,
/// and an unchanged one is left out when only changes are asked for.
fn shown_figures(rows: Vec<Figure>, only_changes: bool) -> Vec<Figure> {
    rows.into_iter()
        .filter(|(_, x, y, _)| (x.is_some() || y.is_some()) && (!only_changes || x != y))
        .collect()
}

fn figure_table(ui: &mut egui::Ui, rows: &[Figure], en: bool, local_colors: bool) {
    let gap = ui.spacing().item_spacing.x;
    let name = (ui.available_width() * 0.24).clamp(96., 240.);
    let value = ((ui.available_width() - name - gap * 3.) / 3.).clamp(70., 260.);
    page_kit::columns(ui, |ui| {
        for (width, title) in [
            (name, local(en, "항목", "Figure")),
            (value, local(en, "이전", "Earlier")),
            (value, local(en, "이후", "Later")),
            (value, local(en, "변화", "Change")),
        ] {
            cell(ui, width, |ui| {
                ui.weak(egui::RichText::new(title).small());
            });
        }
    });
    ui.add_space(4.);
    let shown = |v: Option<f64>, unit: &str| {
        v.map(|v| format!("{}{unit}", calculators::plain(v)))
            .unwrap_or_else(|| local(en, "미입력", "Not set").into())
    };
    for (index, &(label, x, y, unit)) in rows.iter().enumerate() {
        if index > 0 {
            page_kit::rule(ui);
        }
        page_kit::row(ui, |ui| {
            ui.set_min_height(26.);
            cell(ui, name, |ui| {
                ui.weak(label);
            });
            for v in [x, y] {
                cell(ui, value, |ui| {
                    let text = shown(v, unit);
                    ui.add(
                        egui::Label::new(if v.is_some() {
                            egui::RichText::new(text).strong()
                        } else {
                            egui::RichText::new(text).weak()
                        })
                        .truncate(),
                    );
                });
            }
            cell(ui, value, |ui| {
                let (Some(x), Some(y)) = (x, y) else {
                    ui.weak("—");
                    return;
                };
                if x == y {
                    ui.weak(local(en, "그대로", "Unchanged"));
                    return;
                }
                let sign = if y > x { "+" } else { "" };
                let mut text = format!("{sign}{}", calculators::plain(y - x));
                if unit == "%" {
                    text.push_str("%p");
                } else if x != 0. {
                    text.push_str(&format!(" ({:+.1}%)", (y - x) / x.abs() * 100.));
                }
                let ink = crate::quotes::change_color(ui, y - x, local_colors);
                ui.add(egui::Label::new(egui::RichText::new(text).strong().color(ink)).truncate());
            });
        });
    }
}

/// Two versions of a record: the figures that moved, then the text line by
/// line with removals on the left and additions on the right.
pub(crate) fn comparison_result(
    ui: &mut egui::Ui,
    old: &Document,
    current: &Document,
    en: bool,
    only_changes: bool,
    local_colors: bool,
) {
    egui::ScrollArea::vertical()
        .id_salt("comparison-result")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let decision = current.kind == Kind::Decision && old.kind == Kind::Decision;
            let gap = page_kit::GAP - ui.spacing().item_spacing.y;
            if decision {
                if !only_changes || old.decision_process != current.decision_process {
                    decision_version_summary(ui, old, current);
                    ui.add_space(gap);
                }
            } else {
                let rows = shown_figures(figures(old, current, en), only_changes);
                let previous = old.decision_at_review.trim();
                let next = current.decision_at_review.trim();
                let judged = !(previous.is_empty() && next.is_empty())
                    && (!only_changes || previous != next);
                if !rows.is_empty() || judged {
                    page_kit::list(
                        ui,
                        local(en, "숫자의 변화", "Figures"),
                        None,
                        |_| {},
                        |ui| {
                            if !rows.is_empty() {
                                figure_table(ui, &rows, en, local_colors);
                            }
                            if judged {
                                ui.add_space(4.);
                                let dash = |s: &str| {
                                    if s.is_empty() {
                                        "—".to_owned()
                                    } else {
                                        s.to_owned()
                                    }
                                };
                                ui.add(
                                    egui::Label::new(format!(
                                        "{}  {} → {}",
                                        local(en, "투자 판단", "Decision"),
                                        dash(previous),
                                        dash(next)
                                    ))
                                    .wrap(),
                                );
                            }
                        },
                    );
                    ui.add_space(gap);
                }
            }
            text_changes(ui, old, current, en, only_changes);
            ui.add_space(8.);
        });
}

/// The record's text for the comparison: its title and date stand above the
/// two columns, so they are left out, as are the fields nobody filled in.
fn compared_text(document: &Document) -> String {
    let mut document = document.clone();
    document.sections.retain(crate::domain::Section::assessed);
    let text = document.markdown();
    let body = text.splitn(5, '\n').nth(4).unwrap_or_default();
    let Some(rest) = body.strip_prefix(document.body.as_str()) else {
        return body.to_owned();
    };
    // The tags follow the sources without a heading of their own.
    let tags = format!("\n\n태그: {}\n", document.tags);
    let rest = rest.replacen(
        &tags,
        &format!("\n\n## 태그 / Tags\n{}\n", document.tags),
        1,
    );
    let mut shown = document.body.trim_end().to_owned();
    for part in rest.split("\n## ") {
        let (heading, value) = part.split_once('\n').unwrap_or((part, ""));
        if heading.trim().is_empty() || value.trim().is_empty() {
            continue;
        }
        let heading = crate::ui::one(heading);
        shown.push_str(&format!("\n\n## {heading}\n{}", value.trim_end()));
    }
    shown.push('\n');
    shown
}

fn text_changes(
    ui: &mut egui::Ui,
    old: &Document,
    current: &Document,
    en: bool,
    only_changes: bool,
) {
    let left = compared_text(old);
    let right = compared_text(current);
    let diff = similar::TextDiff::from_lines(&left, &right);
    let left_lines = diff.old_slices();
    let right_lines = diff.new_slices();
    let changed = diff
        .ops()
        .iter()
        .filter(|operation| operation.tag() != similar::DiffTag::Equal)
        .count();
    let jump = std::cell::Cell::new(None);
    let count = if en {
        format!("{changed} changed")
    } else {
        format!("바뀐 곳 {changed}")
    };
    page_kit::list(
        ui,
        local(en, "글의 변화", "Text"),
        Some(&count),
        |ui| {
            ui.add_enabled_ui(changed > 0 || !only_changes, |ui| {
                let label = local(en, "구간 이동 ▼", "Jump to ▼");
                let menu = ui.menu_button(label, |ui| {
                    for (index, operation) in diff.ops().iter().enumerate() {
                        if only_changes && operation.tag() == similar::DiffTag::Equal {
                            continue;
                        }
                        let heading = right_lines[operation.new_range()]
                            .iter()
                            .chain(left_lines[operation.old_range()].iter())
                            .find_map(|line| line.trim_end().strip_prefix("## "));
                        if let Some(heading) = heading {
                            if ui.button(heading).clicked() {
                                jump.set(Some(index));
                                ui.close_menu();
                            }
                        } else if operation.tag() != similar::DiffTag::Equal
                            && ui
                                .button(if en {
                                    format!("Change {}", index + 1)
                                } else {
                                    format!("변경 구간 {}", index + 1)
                                })
                                .clicked()
                        {
                            jump.set(Some(index));
                            ui.close_menu();
                        }
                    }
                });
                crate::ui_audit::mark_scrolled(ui, &menu.response, label, "button");
            });
        },
        |ui| {
            ui.columns(2, |cols| {
                for (column, (title, document)) in cols.iter_mut().zip([
                    (local(en, "이전", "Earlier"), old),
                    (local(en, "이후", "Later"), current),
                ]) {
                    column.horizontal(|ui| {
                        ui.label(theme::headline(title, 15.));
                        let name = format!("{} · {}", document.display_title(), document.date);
                        ui.add(egui::Label::new(name).truncate())
                            .on_hover_text(format!(
                                "{} {}",
                                local(en, "저장", "Saved"),
                                crate::domain::local_time(&document.updated)
                            ));
                    });
                }
            });
            page_kit::rule(ui);
            if changed == 0 && only_changes {
                page_kit::list_empty(
                    ui,
                    local(en, "글은 그대로입니다.", "The text is the same."),
                    local(
                        en,
                        "‘변경 사항만’을 끄면 전체 내용을 볼 수 있습니다.",
                        "Turn off “Changes only” to read it all.",
                    ),
                );
            }
            let dark = ui.visuals().dark_mode;
            for (index, operation) in diff.ops().iter().enumerate() {
                if only_changes && operation.tag() == similar::DiffTag::Equal {
                    continue;
                }
                let before = &left_lines[operation.old_range()];
                let after = &right_lines[operation.new_range()];
                let modified = operation.tag() == similar::DiffTag::Replace;
                if jump.get() == Some(index) {
                    ui.scroll_to_cursor(Some(egui::Align::TOP));
                }
                for row in 0..before.len().max(after.len()) {
                    ui.columns(2, |columns| {
                        for (side, line) in
                            [before.get(row), after.get(row)].into_iter().enumerate()
                        {
                            let Some(text) = line else { continue };
                            let text = text.trim_end_matches(['\r', '\n']);
                            if operation.tag() == similar::DiffTag::Equal {
                                columns[side].label(text);
                                continue;
                            }
                            let marker = if modified {
                                "~"
                            } else if side == 0 {
                                "−"
                            } else {
                                "+"
                            };
                            let tint = match (side, dark) {
                                (0, true) => Color32::from_rgb(45, 34, 38),
                                (0, false) => Color32::from_rgb(248, 232, 232),
                                (_, true) => Color32::from_rgb(30, 43, 39),
                                (_, false) => Color32::from_rgb(229, 241, 234),
                            };
                            egui::Frame::new()
                                .fill(tint)
                                .corner_radius(4)
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(&mut columns[side], |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(format!("{marker} {text}"));
                                });
                        }
                    });
                }
            }
        },
    );
}

fn decision_version_summary(ui: &mut egui::Ui, old: &Document, current: &Document) {
    ui.columns(2, |columns| {
        for (panel, (label, document)) in columns
            .iter_mut()
            .zip([("이전 버전의 총점", old), ("현재 버전의 총점", current)])
        {
            theme::panel(panel).show(panel, |ui| {
                ui.set_min_width(ui.available_width());
                ui.weak(label);
                if let Some((process, action)) = document
                    .decision_process
                    .as_ref()
                    .and_then(|process| process.action.map(|action| (process, action)))
                {
                    let score = process.assessment(action).summary(action);
                    ui.label(theme::headline(
                        format!(
                            "{}   {} / {}점",
                            action.label(),
                            score.earned,
                            score.possible
                        ),
                        19.,
                    ));
                    ui.weak(format!("{} / {}개 평가", score.answered, score.total));
                } else {
                    ui.weak("점수 기록 없음");
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figure_table_leaves_out_what_neither_version_recorded() {
        let mut old = Document::new(Kind::Review);
        let mut new = old.clone();
        old.price = Some(100.);
        new.price = Some(120.);
        old.fair_value = Some(150.);
        new.fair_value = Some(150.);
        let names = |only| {
            shown_figures(figures(&old, &new, false), only)
                .iter()
                .map(|row| row.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(true), ["주가"]);
        assert!(names(false).contains(&"적정가치"));
        assert!(!names(false).contains(&"시가총액"));
        assert!(!names(false).contains(&"매력도"));
    }

    #[test]
    fn the_compared_text_leaves_out_empty_fields_and_internal_names() {
        let mut review = Document::new(Kind::Review);
        review.title = "분기 점검".into();
        review.body = "## 매출 / 이익\n출하량을 본다.".into();
        let text = compared_text(&review);
        assert!(text.starts_with("## 매출 / 이익\n출하량을 본다."), "{text}");
        assert!(!text.contains("분기 점검") && !text.contains("review"));
        assert!(!text.contains("출처") && !text.contains("태그"), "{text}");
        review.facts = "수주 잔고 증가".into();
        review.tags = "반도체".into();
        let text = compared_text(&review);
        assert!(text.contains("## 객관적 사실\n수주 잔고 증가"), "{text}");
        assert!(text.contains("## 태그\n반도체"), "{text}");
    }
}

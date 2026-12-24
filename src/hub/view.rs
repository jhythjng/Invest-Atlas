//! 허브 화면: 한 대상(종목 · 기업 · 주제)의 자료를 저장소와 상관없이 한 목록으로 본다.

use super::items::{self, Company, Entity, Filter, Item, ItemKind, Page, Target};
use super::state::{self, VERIFICATIONS};
use crate::writing::report_list::{cell, display, plain_header};
use crate::{app::Atlas, domain::Stock, page_kit, theme};
use eframe::egui::{self, RichText};

/// 종목 화면 타임라인 묶음의 "모든 자료" 탭 번호.
pub(crate) const STOCK_TAB: usize = 15;

#[derive(Default)]
pub(crate) struct State {
    target: Option<Target>,
    name: String,
    filter: Filter,
    page: Page,
    loaded: Option<(Target, Filter, usize)>,
    pages: usize,
    loading: bool,
    generation: u64,
    pub(super) error: String,
    pub(super) info: String,
    // 연구 도구 화면의 대상 고르기
    tool_kind: usize,
    companies: Vec<Company>,
    topics: Vec<String>,
    pick: String,
    lists_loaded: bool,
    sources: Vec<state::SourceRecord>,
    // 주제 짝
    entities: Vec<Entity>,
    entities_for: String,
    // 직접 연결
    linking: bool,
    link_query: String,
    candidates: Vec<Item>,
    candidates_for: Option<String>,
    // 상태 편집
    pub(super) editing: Option<state::Edit>,
    /// 다음 그리기 끝에 열 자료. 연구 도구는 그리는 동안 상태를 빌려 쓰므로 미룬다.
    pending: Option<Item>,
    /// 연구 데스크 "검증 필요" 카드: 전체 건수와 앞쪽 몇 건.
    checks: Option<(usize, Vec<state::Pending>)>,
    /// 기록 한 건에 근거로 연결된 자료 중 반박된 것(기록 ID, 제목들).
    refuted: Option<(String, Vec<String>)>,
    /// 행 메뉴 도구 창
    pub(super) suggesting: Option<super::tools::Suggesting>,
    pub(super) tabling: Option<super::tools::Tabling>,
}

impl State {
    /// 지금 보고 있는 대상과 이름(표를 추적 지표로 보낼 때 연결할 종목).
    pub(super) fn target_now(&self) -> Option<Target> {
        self.target.clone()
    }
    pub(super) fn name_now(&self) -> String {
        self.name.clone()
    }
    /// 저장된 자료가 바뀌었을 때 다음 그리기에서 다시 읽게 한다.
    pub(crate) fn invalidate(&mut self) {
        self.loaded = None;
        self.refuted = None;
        self.lists_loaded = false;
        self.entities_for.clear();
        self.candidates_for = None;
    }
}

pub(super) fn job<T: Send + 'static>(
    a: &Atlas,
    work: impl FnOnce(&mut crate::database::Database) -> anyhow::Result<T> + Send + 'static,
    apply: impl FnOnce(&mut Atlas, T) + Send + 'static,
) {
    crate::library::view::job(
        a,
        move |db| Ok(work(db).map_err(|e| format!("{e:#}"))),
        move |a, result| match result {
            Ok(value) => apply(a, value),
            Err(error) => {
                a.hub.loading = false;
                a.hub.error = error;
            }
        },
    );
}

fn set_target(a: &mut Atlas, target: Target) {
    if a.hub.target.as_ref() != Some(&target) {
        a.hub.target = Some(target);
        a.hub.filter.query.clear();
        a.hub.pages = 1;
        a.hub.loaded = None;
        a.hub.linking = false;
        a.hub.editing = None;
        a.hub.info.clear();
    }
}

fn load(a: &mut Atlas) {
    let Some(target) = a.hub.target.clone() else {
        return;
    };
    let pages = a.hub.pages.max(1);
    let key = (target.clone(), a.hub.filter.clone(), pages);
    if a.hub.loaded.as_ref() == Some(&key) {
        return;
    }
    a.hub.loaded = Some(key);
    a.hub.loading = true;
    a.hub.error.clear();
    a.hub.generation += 1;
    let generation = a.hub.generation;
    let filter = a.hub.filter.clone();
    job(
        a,
        move |db| {
            let started = std::time::Instant::now();
            let name = items::target_name(&db.conn, &target)?;
            let mut page = items::page(&db.conn, &target, &filter, 0)?;
            for index in 1..pages {
                if !page.more {
                    break;
                }
                let next = items::page(&db.conn, &target, &filter, index * items::PAGE)?;
                page.more = next.more;
                page.items.extend(next.items);
            }
            tracing::debug!(elapsed = ?started.elapsed(), "hub page");
            Ok((name, page))
        },
        move |a, (name, page)| {
            if a.hub.generation == generation {
                a.hub.loading = false;
                a.hub.name = name;
                a.hub.page = page;
            }
        },
    );
}

/// 종목 화면의 "모든 자료" 탭.
pub(crate) fn stock(a: &mut Atlas, ui: &mut egui::Ui, s: &Stock) {
    set_target(a, Target::Stock(s.id.clone()));
    load(a);
    egui::ScrollArea::vertical()
        .id_salt("hub-stock")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            list(a, ui, "모든 자료");
        });
    flush(a);
}

/// 목록에서 고른 자료를 기존 읽기 화면으로 연다. 돌아오면 필터와 스크롤은 그대로다.
pub(crate) fn flush(a: &mut Atlas) {
    if let Some(item) = a.hub.pending.take() {
        open_reader(a, &item);
    }
}

/// 연구 도구의 "자료 허브" 탭: 기업이나 주제를 골라 자료를 모아 본다.
pub(crate) fn tool(a: &mut Atlas, ui: &mut egui::Ui) {
    if !a.hub.lists_loaded {
        a.hub.lists_loaded = true;
        job(
            a,
            |db| {
                Ok((
                    items::companies(&db.conn)?,
                    items::topics(&db.conn)?,
                    state::source_records(&db.conn)?,
                ))
            },
            |a, (companies, topics, sources)| {
                a.hub.companies = companies;
                a.hub.topics = topics;
                a.hub.sources = sources;
            },
        );
    }
    match a.hub.target {
        Some(Target::Company(_)) => a.hub.tool_kind = 0,
        Some(Target::Topic(_)) => a.hub.tool_kind = 1,
        _ => {}
    }
    ui.horizontal_wrapped(|ui| {
        if let Some(index) =
            page_kit::segmented(ui, &["기업", "산업 · 주제", "출처별 기록"], a.hub.tool_kind)
        {
            if index != a.hub.tool_kind {
                a.hub.tool_kind = index;
                a.hub.target = None;
                a.hub.pick.clear();
                a.hub.lists_loaded = false;
            }
        }
        ui.add(
            theme::field(&mut a.hub.pick)
                .hint_text(if a.hub.tool_kind == 0 {
                    "기업 이름 · 코드"
                } else {
                    "산업 경로"
                })
                .desired_width(260.),
        );
    });
    if a.hub.tool_kind == 2 {
        sources(a, ui);
        return;
    }
    let needle = a.hub.pick.trim().to_lowercase();
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        if a.hub.tool_kind == 0 {
            for c in a
                .hub
                .companies
                .iter()
                .filter(|c| {
                    needle.is_empty()
                        || format!("{} {}", c.name, c.market)
                            .to_lowercase()
                            .contains(&needle)
                })
                .take(40)
            {
                let on = a.hub.target == Some(Target::Company(c.id.clone()));
                let label = if c.stock.is_some() {
                    c.name.clone()
                } else {
                    format!("{} · 앱 종목 아님", c.name)
                };
                if ui.selectable_label(on, label).clicked() {
                    chosen = Some(Target::Company(c.id.clone()));
                }
            }
            if a.hub.companies.is_empty() {
                ui.weak("등록된 인텔리전스 기업이 없습니다. 리서치를 저장하면 기업이 등록됩니다.");
            }
        } else {
            let open = match &a.hub.target {
                Some(Target::Topic(path)) => path.as_str(),
                _ => "",
            };
            for path in shown_topics(&a.hub.topics, open, &needle)
                .into_iter()
                .take(60)
            {
                let on = a.hub.target == Some(Target::Topic(path.clone()));
                if ui.selectable_label(on, path).clicked() {
                    chosen = Some(Target::Topic(path.clone()));
                }
            }
            if a.hub.topics.is_empty() {
                ui.weak("산업 경로가 없습니다. 산업 분류 탭에서 추가하세요.");
            }
        }
    });
    if let Some(target) = chosen {
        set_target(a, target);
    }
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    if a.hub.target.is_none() {
        page_kit::list_empty(
            ui,
            "대상을 고르세요",
            "기업이나 산업 · 주제를 고르면 받은 리서치 · 리포트 · 기록 · 텔레그램 분석을 한 목록으로 모읍니다.",
        );
        return;
    }
    load(a);
    if let Some(Target::Topic(path)) = a.hub.target.clone() {
        topic_map(a, ui, &path);
    }
    list(a, ui, "모든 자료");
}

/// 고를 수 있는 산업 경로. 검색하지 않을 때는 맨 위 분류와, 고른 경로가
/// 속한 분류의 하위 경로만 보여 준다. 전부 늘어놓으면 찾기 어렵다.
fn shown_topics<'a>(topics: &'a [String], open: &str, needle: &str) -> Vec<&'a String> {
    let root = |path: &str| path.split('/').next().unwrap_or(path).to_owned();
    let open = root(open);
    topics
        .iter()
        .filter(|path| {
            if needle.is_empty() {
                // A path whose parent is not a topic itself has no other way in.
                !path.contains('/')
                    || root(path) == open
                    || !topics.iter().any(|top| **top == root(path))
            } else {
                path.to_lowercase().contains(needle)
            }
        })
        .collect()
}

/// 연구 도구의 자료 허브를 연다. 대상이 없으면 지난 대상을 그대로 둔다.
pub(crate) fn open(a: &mut Atlas, target: Option<Target>) {
    if let Some(target) = target {
        set_target(a, target);
    }
    crate::intelligence::open_hub(a);
}

/// 연구 데스크의 "검증 필요" 카드. 자료를 열었으면 참.
pub(crate) fn desk_card(a: &mut Atlas, ui: &mut egui::Ui) -> bool {
    if a.desk_hub_stale {
        a.desk_hub_stale = false;
        job(
            a,
            |db| state::pending(&db.conn, 5),
            |a, checks| a.hub.checks = Some(checks),
        );
    }
    let Some((total, rows)) = a.hub.checks.clone() else {
        return false;
    };
    if total == 0 {
        return false;
    }
    let mut chosen = None;
    let mut all = false;
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.;
        ui.horizontal(|ui| {
            ui.label(theme::headline("검증 필요", 19.));
            page_kit::chip(ui, &format!("{total}건"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let response = ui.button("자료 허브");
                crate::ui_audit::mark_scrolled(ui, &response, "자료 허브", "button");
                all = response.clicked();
            });
        });
        ui.weak("확인 중으로 표시했거나 아직 판정하지 않은 X · AI 출처 리서치입니다.");
        ui.separator();
        for row in &rows {
            page_kit::row(ui, |ui| {
                let weak = ui.visuals().weak_text_color();
                ui.label(RichText::new(&row.date).color(weak));
                if !row.source_kind.is_empty() {
                    page_kit::chip(ui, super::store::source_label(&row.source_kind));
                }
                let response = ui
                    .add(
                        egui::Label::new(&row.title)
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    chosen = Some(row.clone());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let color = state::color(ui, &row.verification);
                    page_kit::status(ui, state::label(&VERIFICATIONS, &row.verification), color);
                });
            });
        }
    });
    if all {
        open(a, None);
        return true;
    }
    if let Some(row) = chosen {
        crate::intelligence::open_item(a, row.batch, row.id);
        return true;
    }
    ui.add_space(16. - ui.spacing().item_spacing.y);
    false
}

/// 연구 도구 안에서 허브 대상만 바꾼다(탭 전환은 호출한 쪽이 한다).
pub(crate) fn show_target(a: &mut Atlas, target: Target) {
    set_target(a, target);
}

fn topic_map(a: &mut Atlas, ui: &mut egui::Ui, path: &str) {
    if a.hub.entities_for != path {
        a.hub.entities_for = path.to_owned();
        let path = path.to_owned();
        job(
            a,
            move |db| items::entities(&db.conn, &path),
            |a, rows| a.hub.entities = rows,
        );
    }
    let mapped = a
        .hub
        .entities
        .iter()
        .filter(|e| e.mapped)
        .map(|e| e.name.clone())
        .collect::<Vec<_>>();
    let title = if mapped.is_empty() {
        "리포트 보관함 주제 연결 · 없음".to_owned()
    } else {
        format!("리포트 보관함 주제 연결 · {}", mapped.join(", "))
    };
    let mut toggle = None;
    egui::CollapsingHeader::new(title)
        .id_salt("hub-topic-map")
        .show(ui, |ui| {
            ui.weak("리포트 보관함의 산업 · 주제를 이 경로와 짝지으면 그 리포트도 함께 보입니다. 짝은 직접 고른 것만 씁니다.");
            let leaf = path.rsplit('/').next().unwrap_or(path).to_lowercase();
            ui.horizontal_wrapped(|ui| {
                for entity in &a.hub.entities {
                    let mut on = entity.mapped;
                    let same = entity.name.to_lowercase() == path.to_lowercase()
                        || entity
                            .name
                            .rsplit('/')
                            .next()
                            .is_some_and(|n| n.to_lowercase() == leaf);
                    let label = if same && !on {
                        format!("{} · 이름이 같음", entity.name)
                    } else {
                        entity.name.clone()
                    };
                    if crate::theme::check(ui, &mut on, label).changed() {
                        toggle = Some((entity.id.clone(), on));
                    }
                }
                if a.hub.entities.is_empty() {
                    ui.weak("리포트 보관함에 산업 · 주제가 없습니다.");
                }
            });
        });
    if let Some((entity, on)) = toggle {
        let path = path.to_owned();
        job(
            a,
            move |db| items::map_topic(&db.conn, &path, &entity, on),
            |a, ()| a.hub.invalidate(),
        );
    }
}

fn list(a: &mut Atlas, ui: &mut egui::Ui, title: &str) {
    let count = if a.hub.page.items.is_empty() && a.hub.loading {
        None
    } else {
        Some(page_kit::count(a.hub.page.total, false, false))
    };
    let mut open_item = None;
    let mut more = false;
    let mut unlink = None;
    let mut toggle_linking = false;
    let mut copy_bundle = false;
    let (linking, loading) = (a.hub.linking, a.hub.loading);
    page_kit::list(
        ui,
        title,
        count.as_deref(),
        |ui| {
            let copy = ui
                .add_enabled(!loading, egui::Button::new("AI 검토용 복사"))
                .on_hover_text("지금 목록의 자료를 Markdown 한 편으로 묶어 클립보드에 복사합니다. 아무 곳에도 보내지 않습니다.");
            crate::ui_audit::mark(ui, &copy, "AI 검토용 복사", "button");
            copy_bundle = copy.clicked();
            let label = if linking {
                "연결 닫기"
            } else {
                "자료 연결"
            };
            let response = ui.button(label).on_hover_text(
                "연결 정보가 없는 텔레그램 분석 · 기록을 이 대상에 직접 연결합니다.",
            );
            crate::ui_audit::mark(ui, &response, label, "button");
            toggle_linking = response.clicked();
            if loading {
                ui.spinner();
            }
        },
        |ui| {
            filters(a, ui);
            if !a.hub.error.is_empty() {
                let tone = ui.visuals().error_fg_color;
                if page_kit::banner(ui, &a.hub.error, tone, "닫기") {
                    a.hub.error.clear();
                }
            }
            if !a.hub.info.is_empty() {
                let tone = ui.visuals().hyperlink_color;
                if page_kit::banner(ui, &a.hub.info, tone, "닫기") {
                    a.hub.info.clear();
                }
            }
            if a.hub.linking {
                link_picker(a, ui);
            }
            if a.hub.page.items.is_empty() && !a.hub.loading {
                page_kit::list_empty(
                    ui,
                    "모은 자료가 없습니다",
                    "받은 리서치 · 리포트 · 기록이 이 대상과 연결되면 여기에 모입니다. 텔레그램 분석은 자료 연결로 넣으세요.",
                );
                return;
            }
            page_kit::columns(ui, |ui| {
                cell(ui, DATE, |ui| plain_header(ui, "날짜"));
                cell(ui, STORE, |ui| plain_header(ui, "저장소"));
                plain_header(ui, "제목");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(MENU);
                    plain_header(ui, "종류 · 출처");
                });
            });
            for item in a.hub.page.items.clone() {
                let refuted = item.verification == "refuted";
                page_kit::row(ui, |ui| {
                    let weak = ui.visuals().weak_text_color();
                    cell(ui, DATE, |ui| {
                        ui.label(RichText::new(display(&item.date)).color(weak));
                    });
                    cell(ui, STORE, |ui| page_kit::chip(ui, item.kind.label()));
                    let mut text = RichText::new(&item.title);
                    if refuted {
                        text = text.color(weak).strikethrough();
                    }
                    let response = ui
                        .add(
                            egui::Label::new(text)
                                .truncate()
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        open_item = Some(item.clone());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let menu = ui.menu_button("⋯", |ui| {
                            if state::menu(a, ui, &item) {
                                ui.close_menu();
                            }
                            if super::tools::menu(a, ui, &item) {
                                ui.close_menu();
                            }
                            if item.manual && ui.button("연결 해제").clicked() {
                                unlink = Some(item.clone());
                                ui.close_menu();
                            }
                        });
                        crate::ui_audit::mark_scrolled(ui, &menu.response, "자료 메뉴", "button");
                        state::marks(ui, &item);
                        if !item.source_kind.is_empty() {
                            ui.label(
                                RichText::new(super::store::source_label(&item.source_kind))
                                    .small()
                                    .color(weak),
                            );
                        }
                        let detail = detail(&item);
                        if !detail.is_empty() {
                            ui.label(RichText::new(clip(&detail, 24)).small().color(weak));
                        }
                        if item.manual {
                            ui.label(RichText::new("직접 연결").small().color(weak));
                        }
                    });
                });
                page_kit::rule(ui);
            }
            if a.hub.page.more {
                ui.add_space(6.);
                more = ui
                    .add_enabled(!a.hub.loading, egui::Button::new("60건 더 보기"))
                    .clicked();
            }
        },
    );
    if toggle_linking {
        a.hub.linking = !a.hub.linking;
    }
    if copy_bundle && !a.hub.page.items.is_empty() {
        let (name, rows) = (a.hub.name.clone(), a.hub.page.items.clone());
        let ctx = ui.ctx().clone();
        job(
            a,
            move |db| items::bundle(&db.conn, &name, &rows),
            move |a, text| {
                let count = a.hub.page.items.len();
                ctx.copy_text(text);
                a.hub.info = format!(
                    "자료 {count}건을 Markdown으로 복사했습니다. 길면 뒤쪽 본문은 빠집니다({}자 제한).",
                    items::BUNDLE_LIMIT
                );
            },
        );
    }
    state::editor(a, ui.ctx());
    super::tools::windows(a, ui.ctx());
    if more {
        a.hub.pages += 1;
    }
    if let Some(item) = unlink {
        if let Some(target) = a.hub.target.clone() {
            job(
                a,
                move |db| items::unlink(&db.conn, item.kind, &item.id, &target),
                |a, _| {
                    a.hub.invalidate();
                    a.hub.info = "직접 연결을 해제했습니다.".into();
                },
            );
        }
    }
    if let Some(item) = open_item {
        a.hub.pending = Some(item);
    }
}

/// Widths of the 날짜 and 저장소 columns, and the room of a row's ⋯ button.
const DATE: f32 = 92.;
const STORE: f32 = 82.;
const MENU: f32 = 34.;

/// The kind of a stored record, or nothing for an unknown name.
fn record_kind(item: &Item) -> Option<crate::domain::Kind> {
    crate::domain::Kind::ALL
        .into_iter()
        .find(|kind| kind.key() == item.detail)
}

/// What a row says beside its title: a record's kind by its Korean name, or
/// the broker, provider or channel as stored.
fn detail(item: &Item) -> String {
    match item.kind {
        ItemKind::Document => {
            record_kind(item).map_or_else(String::new, |kind| kind.label(false).to_owned())
        }
        _ => item.detail.clone(),
    }
}

fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(limit).collect::<String>())
    }
}

fn filters(a: &mut Atlas, ui: &mut egui::Ui) {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let search = page_kit::search(
            ui,
            &mut a.hub.filter.query,
            "제목 검색",
            egui::Id::new("hub-search"),
            560.,
        );
        crate::ui_audit::mark_scrolled(ui, &search, "hub-search", "text_input");
        changed |= search.changed();
        let kind = a.hub.filter.kind.map_or("모든 저장소", ItemKind::label);
        egui::ComboBox::from_id_salt("hub-kind")
            .selected_text(kind)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(&mut a.hub.filter.kind, None, "모든 저장소")
                    .changed();
                for k in ItemKind::ALL {
                    changed |= ui
                        .selectable_value(&mut a.hub.filter.kind, Some(k), k.label())
                        .changed();
                }
            });
        let source = if a.hub.filter.source.is_empty() {
            "모든 출처"
        } else {
            super::store::source_label(&a.hub.filter.source)
        };
        egui::ComboBox::from_id_salt("hub-source")
            .selected_text(source)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(&mut a.hub.filter.source, String::new(), "모든 출처")
                    .changed();
                for (key, label) in super::store::SOURCE_KINDS {
                    changed |= ui
                        .selectable_value(&mut a.hub.filter.source, key.to_owned(), label)
                        .changed();
                }
            });
        let verification = VERIFICATIONS
            .iter()
            .find(|(k, _)| *k == a.hub.filter.verification)
            .map_or("모든 검증 상태", |(_, l)| l);
        egui::ComboBox::from_id_salt("hub-verification")
            .selected_text(verification)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(
                        &mut a.hub.filter.verification,
                        String::new(),
                        "모든 검증 상태",
                    )
                    .changed();
                for (key, label) in VERIFICATIONS {
                    changed |= ui
                        .selectable_value(&mut a.hub.filter.verification, key.to_owned(), label)
                        .changed();
                }
            });
        changed |=
            crate::theme::check(ui, &mut a.hub.filter.hide_refuted, "반박된 자료 숨기기").changed();
    });
    if changed {
        a.hub.pages = 1;
    }
}

fn link_picker(a: &mut Atlas, ui: &mut egui::Ui) {
    let Some(target) = a.hub.target.clone() else {
        return;
    };
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("{}에 자료 연결", a.hub.name)).strong());
            ui.weak(
                "제목으로 찾아 연결하세요. 연결은 이 목록에만 영향을 주며 원문은 바꾸지 않습니다.",
            );
            page_kit::search(
                ui,
                &mut a.hub.link_query,
                "텔레그램 분석 · 기록 · 받은 리서치 제목",
                egui::Id::new("hub-link-search"),
                0.,
            );
            let query = a.hub.link_query.trim().to_owned();
            if a.hub.candidates_for.as_deref() != Some(query.as_str()) {
                a.hub.candidates_for = Some(query.clone());
                job(
                    a,
                    move |db| items::candidates(&db.conn, &query),
                    |a, rows| a.hub.candidates = rows,
                );
            }
            let present = a
                .hub
                .page
                .items
                .iter()
                .map(|i| (i.kind, i.id.clone()))
                .collect::<std::collections::HashSet<_>>();
            let mut add = None;
            for item in &a.hub.candidates {
                ui.horizontal(|ui| {
                    ui.weak(&item.date);
                    page_kit::chip(ui, item.kind.label());
                    ui.label(clip(&item.title, 80));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if present.contains(&(item.kind, item.id.clone())) {
                            ui.weak("이미 있음");
                        } else if ui.button("연결").clicked() {
                            add = Some(item.clone());
                        }
                    });
                });
            }
            if a.hub.candidates.is_empty() {
                ui.weak("찾은 자료가 없습니다.");
            }
            if let Some(item) = add {
                job(
                    a,
                    move |db| items::link(&db.conn, item.kind, &item.id, &target),
                    |a, _| {
                        a.hub.loaded = None;
                        a.hub.info = "자료를 연결했습니다.".into();
                    },
                );
            }
        });
}

fn open_reader(a: &mut Atlas, item: &Item) {
    match item.kind {
        ItemKind::Intel => crate::intelligence::open_item(a, item.batch.clone(), item.id.clone()),
        ItemKind::Library => {
            a.navigate(crate::app::Page::Library);
            crate::library::view::open(a, item.id.clone(), None);
        }
        ItemKind::Telegram => crate::telegram::open_report(a, item.id.clone()),
        ItemKind::Document => {
            let kind = record_kind(item).unwrap_or(crate::domain::Kind::Note);
            crate::workspace::open_doc(a, item.id.clone(), kind);
        }
    }
}

/// 가설 · 리뷰 · 판단 기록 위에 "근거 반박됨"을 알린다. 기록 내용은 바꾸지 않는다.
pub(crate) fn refuted_notice(a: &mut Atlas, ui: &mut egui::Ui, document: &str) {
    if a.hub.refuted.as_ref().is_none_or(|(id, _)| id != document) {
        a.hub.refuted = Some((document.to_owned(), Vec::new()));
        let id = document.to_owned();
        job(
            a,
            move |db| Ok((id.clone(), state::refuted_evidence(&db.conn, &id)?)),
            |a, (id, titles)| {
                if a.hub
                    .refuted
                    .as_ref()
                    .is_some_and(|(current, _)| *current == id)
                {
                    a.hub.refuted = Some((id, titles));
                }
            },
        );
    }
    let Some((_, titles)) = &a.hub.refuted else {
        return;
    };
    if titles.is_empty() {
        return;
    }
    let color = ui.visuals().error_fg_color;
    egui::Frame::new()
        .stroke(egui::Stroke::new(1_f32, color))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("근거 반박됨").color(color).strong());
            ui.label(format!(
                "이 기록에 근거로 연결된 자료 {}건이 반박됨으로 표시됐습니다: {}",
                titles.len(),
                titles.join(", ")
            ));
        });
    ui.add_space(6.);
}

/// 출처별 판정 건수. 하나의 신뢰 점수로 합치지 않는다.
fn sources(a: &mut Atlas, ui: &mut egui::Ui) {
    let needle = a.hub.pick.trim().to_lowercase();
    let rows = a
        .hub
        .sources
        .iter()
        .filter(|r| needle.is_empty() || r.handle.to_lowercase().contains(&needle))
        .cloned()
        .collect::<Vec<_>>();
    let count = page_kit::count(rows.len(), false, false);
    page_kit::list(
        ui,
        "출처별 기록",
        Some(&count),
        |_| {},
        |ui| {
            ui.weak(format!(
            "직접 판정한 건수만 셉니다. 판정이 {}건보다 적으면 표본이 적다고 표시합니다. 점수로 합치지 않습니다.",
            state::SMALL_SAMPLE
        ));
            if rows.is_empty() {
                page_kit::list_empty(
                    ui,
                    "기록된 출처가 없습니다",
                    "X 게시물이나 AI 리서치를 저장하면 출처가 쌓입니다.",
                );
                return;
            }
            egui::Grid::new("hub-sources")
                .striped(true)
                .num_columns(8)
                .show(ui, |ui| {
                    for head in [
                        "종류",
                        "이름",
                        "자료",
                        "확인됨",
                        "일부 확인",
                        "반박됨",
                        "확인 중",
                        "표본",
                    ] {
                        ui.label(RichText::new(head).small().strong());
                    }
                    ui.end_row();
                    for row in &rows {
                        ui.label(super::store::source_label(&row.kind));
                        ui.label(if row.handle.is_empty() {
                            "(이름 없음)"
                        } else {
                            &row.handle
                        });
                        ui.label(row.total.to_string());
                        ui.label(row.confirmed.to_string());
                        ui.label(row.partly.to_string());
                        ui.label(row.refuted.to_string());
                        ui.label(row.checking.to_string());
                        if row.small() {
                            ui.label(
                                RichText::new("표본이 적음")
                                    .small()
                                    .color(ui.visuals().warn_fg_color),
                            );
                        } else {
                            ui.weak(format!("판정 {}건", row.judged()));
                        }
                        ui.end_row();
                    }
                });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::shown_topics;

    #[test]
    fn topics_open_one_branch_at_a_time() {
        let topics = [
            "금융",
            "반도체",
            "반도체/메모리",
            "반도체/메모리/HBM",
            "조선/기자재",
        ]
        .map(str::to_owned)
        .to_vec();
        let shown = |open, needle| {
            shown_topics(&topics, open, needle)
                .into_iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        };
        // A path whose own top is not listed stays reachable.
        assert_eq!(shown("", ""), ["금융", "반도체", "조선/기자재"]);
        assert_eq!(
            shown("반도체/메모리", ""),
            [
                "금융",
                "반도체",
                "반도체/메모리",
                "반도체/메모리/HBM",
                "조선/기자재"
            ]
        );
        assert_eq!(shown("", "hbm"), ["반도체/메모리/HBM"]);
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    #[test]
    fn a_record_row_names_its_kind_in_korean() {
        let mut item = Item {
            kind: ItemKind::Document,
            id: String::new(),
            title: String::new(),
            date: String::new(),
            detail: "thesis".into(),
            batch: String::new(),
            source_kind: String::new(),
            verification: String::new(),
            nature: String::new(),
            stance: String::new(),
            manual: false,
        };
        assert_eq!(detail(&item), "투자 가설");
        // Every stored name is known, so a record opens on its own page.
        for kind in crate::domain::Kind::ALL {
            item.detail = kind.key().into();
            assert_eq!(record_kind(&item), Some(kind));
        }
        item.detail = "unknown".into();
        assert_eq!(detail(&item), "");
        item.kind = ItemKind::Library;
        assert_eq!(detail(&item), "unknown");
    }
}

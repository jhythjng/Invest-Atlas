//! 종목 추가와 종목 정보 대화상자, 관심 종목과 보유 종목 사이의 이동.
//!
//! 새 종목은 검색 한 칸에서 고르고 담을 목록(관심 · 보유)만 정하면 등록된다.
//! 나머지 속성은 등록한 뒤 종목 정보에서 채운다.
use crate::{
    app::{Atlas, Command},
    deletion,
    domain::Stock,
    kind_catalog::Listing,
    page_kit, stock_suggest, theme, workspace,
};
use eframe::egui::{self, RichText};

const ADD_WIDTH: f32 = 440.;
const EDIT_WIDTH: f32 = 480.;

/// Opens the add dialog with the list it adds to.
pub(crate) fn add(a: &mut Atlas, held: bool) {
    a.stock_editor = Some(Stock {
        holding: held,
        ..Stock::default()
    });
}

/// Opens the add dialog with a name already in the search box, for a
/// company named somewhere else (a report's company tag).
pub(crate) fn add_named(a: &mut Atlas, name: &str) {
    a.stock_editor = Some(Stock {
        name: name.trim().to_owned(),
        ..Stock::default()
    });
}

/// Opens the add dialog on its type-in form, for a company that is not in
/// the KRX list, with the list and category it goes to.
pub(crate) fn add_manual(a: &mut Atlas, ctx: &egui::Context, held: bool, category: &str) {
    let draft = Stock {
        holding: held,
        category: category.to_owned(),
        ..Stock::default()
    };
    ctx.data_mut(|data| {
        data.insert_temp(
            state_id(),
            AddState {
                draft: draft.id.clone(),
                manual: true,
                ..AddState::default()
            },
        )
    });
    a.stock_editor = Some(draft);
}

pub(crate) fn edit(a: &mut Atlas, stock: &Stock) {
    a.stock_editor = Some(stock.clone());
}

fn list_name(en: bool, held: bool) -> &'static str {
    match (held, en) {
        (true, false) => "보유 종목",
        (true, true) => "Holdings",
        (false, false) => "관심 종목",
        (false, true) => "Watchlist",
    }
}

/// Menu and button label that moves a company to the other list.
pub(crate) fn move_label(en: bool, held: bool) -> &'static str {
    match (held, en) {
        (true, false) => "관심 종목으로 옮기기",
        (true, true) => "Move to watchlist",
        (false, false) => "보유 종목으로 옮기기",
        (false, true) => "Move to holdings",
    }
}

/// Menu and button label that adds a company to the other list as well.
pub(crate) fn copy_label(en: bool, to: bool) -> &'static str {
    match (to, en) {
        (true, false) => "보유 종목에도 담기",
        (true, true) => "Also add to holdings",
        (false, false) => "관심 종목에도 담기",
        (false, true) => "Also add to watchlist",
    }
}

/// Korean particle after a name: `with` after a final consonant, `without`
/// after a vowel, both when the name does not end in Hangul.
pub(crate) fn particle(name: &str, with: &str, without: &str) -> String {
    match name.trim().chars().last() {
        Some(last @ '가'..='힣') if !(last as u32 - 0xAC00).is_multiple_of(28) => {
            format!("{name}{with}")
        }
        Some('가'..='힣') => format!("{name}{without}"),
        _ => format!("{name}{with}({without})"),
    }
}

/// A name followed by 으로 or 로 (로 after a vowel or a final ㄹ).
pub(crate) fn toward(name: &str) -> String {
    match name.trim().chars().last() {
        Some(last @ '가'..='힣') => {
            let tail = (last as u32 - 0xAC00) % 28;
            if tail == 0 || tail == 8 {
                format!("{name}로")
            } else {
                format!("{name}으로")
            }
        }
        _ => format!("{name}(으)로"),
    }
}

fn moved_message(en: bool, name: &str, held: bool) -> String {
    if en {
        format!("Moved {name} to {}", list_name(en, held).to_lowercase())
    } else {
        format!(
            "{} {}으로 옮겼습니다",
            particle(name, "을", "를"),
            list_name(en, held)
        )
    }
}

/// Adds a saved company to the draft's list and category as well,
/// keeping the places it already has.
fn add_place(a: &mut Atlas, id: &str, draft: &Stock) -> Option<String> {
    let en = a.prefs.english;
    let stock = a.stocks.iter_mut().find(|s| s.id == id && !s.deleted)?;
    // Shown at once; the reload after saving brings the same value back.
    if !crate::stock_category::add_place(stock, draft.holding, &draft.category) {
        return None;
    }
    let stock = stock.clone();
    let place = target_label(en, draft);
    let message = if en {
        format!("Also added {} to {place}", stock.name)
    } else {
        format!(
            "{} {place}에도 담았습니다",
            particle(&stock.name, "을", "를")
        )
    };
    a.send(Command::Stock(Box::new(stock), message.clone()));
    Some(message)
}

/// The list and category the draft goes to, e.g. "관심 종목 · 반도체".
fn target_label(en: bool, draft: &Stock) -> String {
    let category = crate::stock_category::normalize(&draft.category);
    let categories: Vec<String> = (!category.is_empty())
        .then_some(category)
        .into_iter()
        .collect();
    crate::stock_category::place_label(en, draft.holding, &categories)
}

pub(crate) fn show(a: &mut Atlas, ctx: &egui::Context) {
    let Some(draft) = a.stock_editor.take() else {
        return;
    };
    if a.stocks.iter().any(|stock| stock.id == draft.id) {
        edit_dialog(a, ctx, draft);
    } else {
        add_dialog(a, ctx, draft);
    }
}

/// What the add dialog remembers between frames while it is open.
#[derive(Clone, Default)]
struct AddState {
    draft: String,
    query: String,
    picked: Option<Listing>,
    saved: Option<String>,
    manual: bool,
    focus: bool,
    added: Option<String>,
}

fn state_id() -> egui::Id {
    egui::Id::new("stock-add-state")
}

/// Country for a company typed in by hand, read from its currency.
fn country_for(currency: &str) -> &'static str {
    match currency.trim().to_uppercase().as_str() {
        "" | "KRW" => "KR",
        "USD" => "US",
        "JPY" => "JP",
        "CNY" => "CN",
        "HKD" => "HK",
        "TWD" => "TW",
        "GBP" => "GB",
        "EUR" => "EU",
        _ => "",
    }
}

/// A listing whose name or code is exactly what was typed.
fn exact_listing<'l>(listings: &'l [Listing], query: &str) -> Option<&'l Listing> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    listings.iter().find(|row| {
        row.ticker.eq_ignore_ascii_case(query) || row.name.trim().eq_ignore_ascii_case(query)
    })
}

/// A saved company with the typed name or code.
fn exact_saved<'s>(stocks: &'s [Stock], query: &str) -> Option<&'s Stock> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    stocks.iter().find(|s| {
        !s.deleted
            && (s.name.trim().eq_ignore_ascii_case(query)
                || (!s.ticker.trim().is_empty() && s.ticker.trim().eq_ignore_ascii_case(query)))
    })
}

fn company_card(ui: &mut egui::Ui, name: &str, facts: &str, industry: &str) {
    theme::panel(ui)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(egui::vec2(40., 40.), egui::Sense::hover());
                page_kit::monogram(ui, tile, name, industry);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.add(egui::Label::new(theme::headline(name, 18.)).wrap());
                    if !facts.is_empty() {
                        ui.weak(facts);
                    }
                });
            });
        });
}

fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

enum AddOutcome {
    None,
    Close,
    Open(String),
    /// Add a saved company to the draft's list and category too.
    Place(String),
    Add(Box<Stock>),
}

fn add_dialog(a: &mut Atlas, ctx: &egui::Context, mut draft: Stock) {
    let en = a.prefs.english;
    let mut state = ctx
        .data(|data| data.get_temp::<AddState>(state_id()))
        .filter(|state| state.draft == draft.id)
        .unwrap_or_else(|| AddState {
            draft: draft.id.clone(),
            query: std::mem::take(&mut draft.name),
            focus: true,
            ..AddState::default()
        });
    let categories = crate::stock_category::names(a);
    let catalog = a
        .kind_catalog
        .get_or_insert_with(|| crate::kind_catalog::Catalog::open(&a.root));
    let mut outcome = AddOutcome::None;
    let modal = egui::Modal::new(egui::Id::new("stock-add")).show(ctx, |ui| {
        ui.set_width(ADD_WIDTH);
        ui.label(theme::headline(
            if en { "Add company" } else { "종목 추가" },
            22.,
        ));
        ui.weak(if en {
            "Find it by name or code, then choose the list."
        } else {
            "종목명이나 종목코드로 찾고 담을 목록을 고르세요."
        });
        ui.add_space(10.);
        let lists = [list_name(en, false), list_name(en, true)];
        ui.horizontal(|ui| {
            if let Some(index) = page_kit::segmented(ui, &lists, usize::from(draft.holding)) {
                draft.holding = index == 1;
            }
            if !categories.is_empty() {
                ui.add_space(8.);
                ui.weak(if en { "Category" } else { "분류" });
                crate::stock_category::picker(
                    ui,
                    "stock-add-category",
                    &mut draft.category,
                    &categories,
                    en,
                    120.,
                );
            }
        });
        ui.add_space(10.);

        let mut existing: Option<&Stock> = None;
        let mut ready: Option<Stock> = None;
        if state.manual {
            egui::Grid::new("stock-add-manual")
                .num_columns(2)
                .spacing([12., 8.])
                .show(ui, |ui| {
                    for (label, value, hint) in [
                        (
                            if en { "Name" } else { "종목명" },
                            &mut draft.name,
                            if en { "Required" } else { "필수" },
                        ),
                        (
                            if en { "Code" } else { "종목코드" },
                            &mut draft.ticker,
                            if en { "e.g. AAPL" } else { "예: AAPL" },
                        ),
                        (
                            if en { "Exchange" } else { "거래소" },
                            &mut draft.exchange,
                            if en {
                                "e.g. NASDAQ, empty if unlisted"
                            } else {
                                "예: NASDAQ, 비상장이면 비움"
                            },
                        ),
                        (
                            if en { "Currency" } else { "통화" },
                            &mut draft.currency,
                            if en { "e.g. USD" } else { "예: USD" },
                        ),
                    ] {
                        ui.label(label);
                        ui.add(
                            egui::TextEdit::singleline(value)
                                .hint_text(hint)
                                .desired_width(ui.available_width().max(260.)),
                        );
                        ui.end_row();
                    }
                });
            draft.country = country_for(&draft.currency).to_owned();
            if !draft.name.trim().is_empty() {
                existing = stock_suggest::registered_ticker(&a.stocks, &draft)
                    .or_else(|| exact_saved(&a.stocks, &draft.name));
                ready = Some(draft.clone());
            }
        } else {
            let field_id = ui.make_persistent_id("stock-add-search");
            if std::mem::take(&mut state.focus) {
                ui.memory_mut(|memory| memory.request_focus(field_id));
            }
            let before = state.query.clone();
            let choice = stock_suggest::field(
                ui,
                field_id,
                &mut state.query,
                stock_suggest::Source {
                    stocks: &a.stocks,
                    exclude: &[],
                    listings: &catalog.listings,
                },
                if en {
                    "Name or code, e.g. Samsung Electronics, 005930"
                } else {
                    "종목명 또는 종목코드 (예: 삼성전자, 005930)"
                },
                a.desk.ime_preedit,
                en,
            );
            let search = ctx.read_response(field_id);
            if let Some(response) = &search {
                crate::ui_audit::mark(ui, response, "stock-add-search", "text");
            }
            if state.query != before {
                state.picked = None;
                state.saved = None;
            }
            match choice {
                Some(stock_suggest::Choice::Listed(listing)) => {
                    state.query.clone_from(&listing.name);
                    state.picked = Some(listing.clone());
                    state.saved = None;
                }
                Some(stock_suggest::Choice::Saved(stock)) => {
                    state.query.clone_from(&stock.name);
                    state.saved = Some(stock.id.clone());
                    state.picked = None;
                }
                None => {}
            }
            ui.label(
                RichText::new(catalog.status(en))
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
            existing = state
                .saved
                .as_ref()
                .and_then(|id| a.stocks.iter().find(|s| &s.id == id && !s.deleted))
                .or_else(|| {
                    state
                        .picked
                        .is_none()
                        .then(|| exact_saved(&a.stocks, &state.query))
                        .flatten()
                });
            let picked = state.picked.clone().or_else(|| {
                existing
                    .is_none()
                    .then(|| exact_listing(&catalog.listings, &state.query).cloned())
                    .flatten()
            });
            if let Some(picked) = &picked {
                let mut stock = draft.clone();
                picked.fill(&mut stock);
                existing = existing.or_else(|| stock_suggest::registered_ticker(&a.stocks, &stock));
                ready = Some(stock);
            }
            ui.add_space(8.);
            if let Some(stock) = existing {
                company_card(
                    ui,
                    &stock.name,
                    &joined(&[&stock.ticker, &stock.exchange, &stock.industry]),
                    &stock.industry,
                );
            } else if let Some(picked) = &picked {
                company_card(
                    ui,
                    &picked.name,
                    &joined(&[&picked.ticker, &picked.exchange, &picked.industry]),
                    &picked.industry,
                );
            } else if !state.query.trim().is_empty() {
                ui.weak(if en {
                    "Pick a company from the suggestions, or type it in by hand below."
                } else {
                    "검색 결과에서 종목을 고르거나, 아래에서 직접 입력하세요."
                });
            }
            // Enter adds once a company is chosen and the suggestions are closed.
            if ready.is_some()
                && existing.is_none()
                && search.is_some_and(|response| response.lost_focus())
                && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                if let Some(stock) = ready.take() {
                    outcome = AddOutcome::Add(Box::new(stock));
                }
            }
        }

        ui.add_space(8.);
        if let Some(stock) = existing {
            let place = crate::stock_category::summary(stock, en);
            ui.label(if en {
                format!("{} is already on {place}.", stock.name)
            } else {
                format!(
                    "{} 이미 {place}에 있습니다.",
                    particle(&stock.name, "은", "는")
                )
            });
            // The same company can sit on both lists and in several
            // categories, so one saved elsewhere can be added here too.
            let here = crate::stock_category::present(stock, draft.holding, &draft.category);
            ui.horizontal_wrapped(|ui| {
                if !here {
                    let target = target_label(en, &draft);
                    let label = if en {
                        format!("Also add to {target}")
                    } else {
                        format!("{target}에도 추가")
                    };
                    if theme::primary(ui, &label).clicked() {
                        outcome = AddOutcome::Place(stock.id.clone());
                    }
                }
                let open = if en { "Open company" } else { "종목 열기" };
                let opened = if here {
                    theme::primary(ui, open).clicked()
                } else {
                    ui.button(open).clicked()
                };
                if opened {
                    outcome = AddOutcome::Open(stock.id.clone());
                }
            });
        } else {
            let label = if draft.holding {
                if en {
                    "Add to holdings"
                } else {
                    "보유 종목에 추가"
                }
            } else if en {
                "Add to watchlist"
            } else {
                "관심 종목에 추가"
            };
            let add = ui.add_enabled(
                ready.is_some(),
                theme::primary_button(ui, label).min_size(egui::vec2(ui.available_width(), 32.)),
            );
            crate::ui_audit::mark(ui, &add, label, "button");
            if add.clicked() {
                if let Some(stock) = ready.take() {
                    outcome = AddOutcome::Add(Box::new(stock));
                }
            }
        }
        if let Some(added) = &state.added {
            ui.add_space(4.);
            ui.label(RichText::new(format!("✓ {added}")).color(ui.visuals().hyperlink_color));
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            let toggle = if state.manual {
                if en {
                    "Search the listing instead"
                } else {
                    "목록에서 찾기"
                }
            } else if en {
                "Not listed? Type it in"
            } else {
                "목록에 없는 종목(해외 · 비상장) 직접 입력"
            };
            if ui.link(toggle).clicked() {
                state.manual = !state.manual;
                if state.manual {
                    draft.name = state.query.trim().to_owned();
                    draft.exchange.clear();
                } else {
                    state.focus = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(if en { "Close" } else { "닫기" }).clicked() {
                    outcome = AddOutcome::Close;
                }
            });
        });
    });
    if matches!(outcome, AddOutcome::None) && modal.should_close() {
        outcome = AddOutcome::Close;
    }
    match outcome {
        AddOutcome::None => {
            ctx.data_mut(|data| data.insert_temp(state_id(), state));
            a.stock_editor = Some(draft);
        }
        AddOutcome::Close => ctx.data_mut(|data| data.remove::<AddState>(state_id())),
        AddOutcome::Open(id) => {
            ctx.data_mut(|data| data.remove::<AddState>(state_id()));
            workspace::open_stock(a, &id);
        }
        AddOutcome::Place(id) => {
            if let Some(message) = add_place(a, &id, &draft) {
                state.added = Some(message);
            }
            ctx.data_mut(|data| data.insert_temp(state_id(), state));
            a.stock_editor = Some(draft);
        }
        AddOutcome::Add(stock) => {
            let list = list_name(en, stock.holding);
            let message = if en {
                format!("Added {} to {}", stock.name, list.to_lowercase())
            } else {
                format!(
                    "{} {list}에 추가했습니다",
                    particle(&stock.name, "을", "를")
                )
            };
            // Listed at once so a second add finds it; the reload after
            // saving brings the stored copy back.
            a.stocks.push((*stock).clone());
            a.send(Command::Stock(stock.clone(), message.clone()));
            // A fresh draft keeps the dialog open for the next company.
            let next = Stock {
                holding: stock.holding,
                category: stock.category.clone(),
                ..Stock::default()
            };
            let manual = state.manual;
            ctx.data_mut(|data| {
                data.insert_temp(
                    state_id(),
                    AddState {
                        draft: next.id.clone(),
                        manual,
                        focus: !manual,
                        added: Some(message),
                        ..AddState::default()
                    },
                )
            });
            a.stock_editor = Some(next);
        }
    }
}

fn edit_dialog(a: &mut Atlas, ctx: &egui::Context, mut s: Stock) {
    let en = a.prefs.english;
    let mut save = false;
    let mut cancel = false;
    let mut delete = false;
    let was_held = a
        .stocks
        .iter()
        .find(|stock| stock.id == s.id)
        .is_some_and(|stock| stock.holding);
    let categories = crate::stock_category::names(a);
    // On several places or on none, the places are changed elsewhere.
    let several = !s.also.is_empty() || s.unlisted;
    let modal = egui::Modal::new(egui::Id::new("stock-edit")).show(ctx, |ui| {
        ui.set_width(EDIT_WIDTH);
        ui.label(theme::headline(
            if en {
                "Company details"
            } else {
                "종목 정보"
            },
            22.,
        ));
        ui.add_space(8.);
        if several {
            // Its places are changed on the lists, one place at a time.
            ui.label(if en {
                format!("On {}", crate::stock_category::summary(&s, en))
            } else {
                format!("담긴 곳: {}", crate::stock_category::summary(&s, en))
            });
            ui.weak(match (s.unlisted, en) {
                (true, false) => "관심 · 보유 종목에는 종목 화면의 종목 관리에서 넣습니다.",
                (true, true) => "Add it to a list from Manage on its page.",
                (false, false) => "목록과 분류는 관심 종목 · 보유 종목 화면에서 바꿉니다.",
                (false, true) => "Lists and categories are changed on the watchlist and holdings.",
            });
        } else {
            let lists = [list_name(en, false), list_name(en, true)];
            if let Some(index) = page_kit::segmented(ui, &lists, usize::from(s.holding)) {
                s.holding = index == 1;
            }
        }
        ui.add_space(10.);
        let width = EDIT_WIDTH - 120.;
        egui::Grid::new("stock-edit-grid")
            .num_columns(2)
            .spacing([12., 8.])
            .show(ui, |ui| {
                if !categories.is_empty() && !several {
                    ui.label(if en { "Category" } else { "분류" });
                    crate::stock_category::picker(
                        ui,
                        "stock-edit-category",
                        &mut s.category,
                        &categories,
                        en,
                        width - 24.,
                    );
                    ui.end_row();
                }
                for (label, value, hint) in [
                    (if en { "Name" } else { "기업명" }, &mut s.name, ""),
                    (if en { "Code" } else { "종목코드" }, &mut s.ticker, ""),
                    (if en { "Exchange" } else { "거래소" }, &mut s.exchange, ""),
                    (if en { "Currency" } else { "통화" }, &mut s.currency, ""),
                    (if en { "Country" } else { "국가" }, &mut s.country, ""),
                    (if en { "Industry" } else { "산업" }, &mut s.industry, ""),
                    (
                        if en { "Tags" } else { "태그" },
                        &mut s.tags,
                        if en {
                            "Separate with commas"
                        } else {
                            "쉼표로 구분"
                        },
                    ),
                    (
                        if en { "Website" } else { "홈페이지" },
                        &mut s.website,
                        "https://",
                    ),
                    (
                        if en { "IR page" } else { "IR 페이지" },
                        &mut s.ir,
                        "https://",
                    ),
                ] {
                    ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text(hint)
                            .desired_width(width),
                    );
                    ui.end_row();
                }
            });
        ui.collapsing(
            if en {
                "English name and aliases"
            } else {
                "영문명 · 별칭"
            },
            |ui| {
                egui::Grid::new("stock-edit-alias")
                    .num_columns(2)
                    .spacing([12., 8.])
                    .show(ui, |ui| {
                        ui.label(if en { "English name" } else { "영문명" });
                        ui.add(
                            egui::TextEdit::singleline(&mut s.english_name).desired_width(width),
                        );
                        ui.end_row();
                        ui.label(if en { "Aliases" } else { "별칭" });
                        ui.add(
                            egui::TextEdit::singleline(&mut s.aliases)
                                .hint_text(if en {
                                    "Separate with commas"
                                } else {
                                    "쉼표로 구분"
                                })
                                .desired_width(width),
                        );
                        ui.end_row();
                    });
            },
        );
        ui.add_space(8.);
        ui.horizontal(|ui| {
            save = ui
                .add_enabled(
                    !s.name.trim().is_empty(),
                    theme::primary_button(ui, if en { "Save" } else { "저장" }),
                )
                .clicked();
            cancel = ui.button(if en { "Cancel" } else { "취소" }).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                delete = deletion::button(ui, en, s.deleted).clicked();
            });
        });
    });
    if delete {
        deletion::stock(a, &s);
        a.stock_editor = Some(s);
    } else if save {
        if let Some(current) = a.stocks.iter().find(|stock| stock.id == s.id) {
            s.comment.clone_from(&current.comment);
            if several || !current.also.is_empty() || current.unlisted {
                // Places are not edited here; keep them as they are now.
                s.holding = current.holding;
                s.category.clone_from(&current.category);
                s.also.clone_from(&current.also);
                s.unlisted = current.unlisted;
            }
        }
        let message = if s.holding != was_held {
            moved_message(en, &s.name, s.holding)
        } else if en {
            "Company details saved".to_owned()
        } else {
            "종목 정보를 저장했습니다".to_owned()
        };
        a.send(Command::Stock(Box::new(s), message));
    } else if !cancel && !modal.should_close() {
        a.stock_editor = Some(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(name: &str, ticker: &str) -> Listing {
        Listing {
            name: name.into(),
            ticker: ticker.into(),
            exchange: "KOSPI".into(),
            industry: String::new(),
        }
    }

    #[test]
    fn exact_matches_use_name_or_code() {
        let rows = [listing("삼성전자", "005930"), listing("삼성SDI", "006400")];
        assert_eq!(
            exact_listing(&rows, " 005930 ").map(|l| &l.name[..]),
            Some("삼성전자")
        );
        assert_eq!(
            exact_listing(&rows, "삼성sdi").map(|l| &l.ticker[..]),
            Some("006400")
        );
        assert!(exact_listing(&rows, "삼성").is_none());
        assert!(exact_listing(&rows, "  ").is_none());
    }

    #[test]
    fn saved_match_skips_deleted_and_blank_codes() {
        let stocks = vec![
            Stock {
                name: "가온소재".into(),
                ticker: String::new(),
                ..Stock::default()
            },
            Stock {
                name: "지운 종목".into(),
                ticker: "000001".into(),
                deleted: true,
                ..Stock::default()
            },
        ];
        assert!(exact_saved(&stocks, "가온소재").is_some());
        assert!(exact_saved(&stocks, "000001").is_none());
        assert!(exact_saved(&stocks, "").is_none());
    }

    #[test]
    fn particle_follows_the_last_syllable() {
        assert_eq!(particle("가온소재", "을", "를"), "가온소재를");
        assert_eq!(particle("삼성전자", "은", "는"), "삼성전자는");
        assert_eq!(particle("현대차", "을", "를"), "현대차를");
        assert_eq!(particle("삼성SDI", "을", "를"), "삼성SDI을(를)");
        assert_eq!(particle("카카오뱅크", "을", "를"), "카카오뱅크를");
        assert_eq!(particle("LG전자", "을", "를"), "LG전자를");
        assert_eq!(particle("셀트리온", "을", "를"), "셀트리온을");
    }

    #[test]
    fn toward_uses_ro_after_vowels_and_final_rieul() {
        assert_eq!(toward("관심 종목"), "관심 종목으로");
        assert_eq!(toward("바이오"), "바이오로");
        assert_eq!(toward("자율주행 소프트웨어"), "자율주행 소프트웨어로");
        assert_eq!(toward("반도체 장비"), "반도체 장비로");
        assert_eq!(toward("서울"), "서울로");
        assert_eq!(toward("AI"), "AI(으)로");
    }

    #[test]
    fn typed_currency_sets_country() {
        assert_eq!(country_for(""), "KR");
        assert_eq!(country_for("usd"), "US");
        assert_eq!(country_for("CHF"), "");
    }
}

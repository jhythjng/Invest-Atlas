//! 관심 종목 · 보유 종목 화면.
//!
//! 한 카드 안에 위에서 아래로 분류 탭, 종목 추가 칸, 종목 표를 둔다.
//! 종목 추가 칸은 이미 담은 종목을 거르는 검색이 아니라 KRX 상장사에서
//! 새 종목을 찾아 담는 칸이다. 후보의 **＋ 추가**를 누르면 결과를 연 채
//! 이어서 담고, Enter는 맨 위(또는 고른) 후보를 담고 칸을 비운다. 쉼표나
//! 줄바꿈으로 여러 이름 · 코드를 넣으면 정확히 맞는 종목을 한꺼번에 담는다.
//! 목록은 사용자가 끌어 정한 순서가 기본이고 열 제목을 누르면 잠시 그 열로
//! 정렬한다. 한 종목을 관심 종목과 보유 종목에, 여러 분류에 함께 담을 수
//! 있어서 다른 곳에 있는 종목도 **＋ 추가**로 이 목록 · 분류에 더 담는다.
//! 분류 탭에서 행의 ×는 그 분류에서만 빼고, 전체 · 미분류 탭에서는 이
//! 목록에서 뺀다. 다른 목록에도 없으면 휴지통으로 보내고 상태 줄에서
//! 되돌린다. 편집을 누르면 여러 종목을 골라 분류에 담거나 빼고, 다른
//! 목록으로 옮기거나 함께 담고, 삭제한다.
//!
//! 한글 마지막 글자를 조합하던 중의 Enter도 맨 위 후보를 담는다. 분류 탭은
//! 더블클릭으로 그 자리에서 이름을 바꾸고, 끌어서 순서를 바꾸며, **＋ 분류**는
//! 빈 탭을 열어 바로 이름을 쓰게 한다.
use crate::{
    app::{Atlas, Command},
    deletion,
    domain::Stock,
    kind_catalog::Listing,
    page_kit,
    quotes::{self, Book, QuoteSnapshot},
    stock_category, stock_form, stock_suggest, theme, watch_search, workspace,
};
use eframe::egui::{self, Color32, FontId, Rect, RichText, Sense, Vec2};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, HashMap},
};

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Sort {
    Company,
    Price,
    Change,
    Weight,
}

impl Sort {
    fn label(self, en: bool) -> &'static str {
        match self {
            Self::Company => text(en, "종목명", "Company"),
            Self::Price => text(en, "현재가", "Price"),
            Self::Change => text(en, "등락률", "Change"),
            Self::Weight => text(en, "기록 비중", "Weight"),
        }
    }

    /// Numbers start with the largest first, names from ㄱ.
    fn descending_first(self) -> bool {
        !matches!(self, Self::Company)
    }
}

/// Saved view of one list: a column sort, if any, and the category tab.
#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct View {
    /// Column the list is sorted by for now; `None` keeps the user's
    /// own order. Older versions saved `sort`, which is ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<Sort>,
    descending: bool,
    /// Category tab: `None` shows every company, `Some("")` the
    /// uncategorized ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
}

impl View {
    /// Shows one category's tab when the list is next opened.
    pub(crate) fn show_category(&mut self, name: &str) {
        self.category = Some(name.to_owned());
    }

    /// A column header click: sort, then the other way, then back to
    /// the user's order.
    fn set_sort(&mut self, sort: Sort) {
        match self.column {
            Some(current) if current == sort => {
                if self.descending == sort.descending_first() {
                    self.descending = !self.descending;
                } else {
                    self.column = None;
                }
            }
            _ => {
                self.column = Some(sort);
                self.descending = sort.descending_first();
            }
        }
    }
}

/// What the page keeps between frames while it is open.
#[derive(Clone, Default)]
struct Session {
    /// Text in the add field.
    query: String,
    /// Category new companies go to. It follows the open tab (전체 and 미분류 mean
    /// none) and can be changed beside the field.
    target: String,
    /// The tab the target last followed.
    followed: Option<Option<String>>,
    /// Whether the market results under the add field are showing.
    open: bool,
    /// Result row the arrow keys are on.
    index: usize,
    notice: Option<Notice>,
    focus: bool,
    editing: bool,
    chosen: BTreeSet<String>,
    /// Company being dragged to a new place in the list.
    dragging: Option<String>,
    /// Company to light up, with the time it started.
    flash: Option<(String, f64)>,
    /// Company to scroll into view once.
    reveal: Option<String>,
    /// Category tab whose name is being typed in place.
    tab_edit: Option<TabEdit>,
    /// Why the last in-place name was not kept.
    tab_error: Option<String>,
    /// Category tab being dragged to a new place.
    tab_drag: Option<String>,
}

/// A category name typed in place on its tab.
#[derive(Clone, Default)]
struct TabEdit {
    /// Category being renamed; `None` names a new one.
    of: Option<String>,
    text: String,
    /// Why Enter did not keep the name.
    error: Option<String>,
    /// Focus the field and select its text on the next frame.
    start: bool,
}

#[derive(Clone)]
enum Notice {
    Added(String),
    /// A company that is already where the add would put it, by id.
    Found(String),
    /// A company taken out of a category or off this list, with what it
    /// was before for the undo.
    Removed(String, Vec<Stock>),
}

struct Row<'a> {
    stock: &'a Stock,
    quote: QuoteSnapshot,
    weight: Option<f64>,
    pinned: bool,
}

enum Action {
    Open(String),
    Reports(String),
    Edit(String),
    Pin(String),
    /// Move to the other list (`true` is holdings).
    Move(Vec<String>, bool),
    /// Add to the other list as well.
    Copy(Vec<String>, bool),
    AddCategory(Vec<String>, String),
    DropCategory(Vec<String>, String),
    Uncategorize(Vec<String>),
    /// Take off this list, asking before the trash for a last list.
    Delete(Vec<String>),
    /// The row ×: out of the open category, or off this list with undo.
    Remove(String),
    /// Put companies back as they were before a removal.
    Undo(Vec<Stock>),
    /// Add listings; `true` also empties the field for the next name.
    Add(Vec<Listing>, bool),
    /// Point at a company that is already saved.
    Locate(String),
    /// Put a dragged company before one company or after another.
    Reorder {
        id: String,
        before: Option<String>,
        after: Option<String>,
    },
    Manual,
    Browse,
    CreateCategory(String),
    RenameCategory(String, String),
    RemoveCategory(String),
    ShiftCategory(String, isize),
    /// Put a dragged category at this place among the tabs.
    MoveCategory(String, usize),
}

/// What a market result is to the open list.
#[derive(Clone, Copy)]
enum Saved<'s> {
    New,
    Here(&'s Stock),
    Elsewhere(&'s Stock),
}

/// `Here` when adding to `category` on the list would change nothing;
/// `Elsewhere` for a saved company the add would put in one more place.
fn saved<'s>(stocks: &'s [Stock], listing: &Listing, held: bool, category: &str) -> Saved<'s> {
    match stock_suggest::saved_listing(stocks, &listing.ticker) {
        None => Saved::New,
        Some(stock) if stock_category::present(stock, held, category) => Saved::Here(stock),
        Some(stock) => Saved::Elsewhere(stock),
    }
}

fn text<'a>(en: bool, ko: &'a str, en_text: &'a str) -> &'a str {
    if en {
        en_text
    } else {
        ko
    }
}

fn list_name(en: bool, held: bool) -> &'static str {
    if held {
        text(en, "보유 종목", "Holdings")
    } else {
        text(en, "관심 종목", "Watchlist")
    }
}

fn uncategorized(en: bool) -> &'static str {
    text(en, "미분류", "Uncategorized")
}

fn session_id(held: bool) -> egui::Id {
    egui::Id::new(("company-list-session", held))
}

fn browse_id(held: bool) -> egui::Id {
    egui::Id::new(("company-list-browse", held))
}

fn field_id(held: bool) -> egui::Id {
    egui::Id::new(("company-list-add", held))
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui, held: bool) {
    ui.set_max_width(ui.available_width().min(1480.));
    let index = usize::from(held);
    let previous = a.prefs.layout.company_lists[index].clone();
    let mut view = previous.clone();
    let en = a.prefs.english;
    let ctx = ui.ctx().clone();
    let mut session: Session = ctx
        .data(|data| data.get_temp(session_id(held)))
        .unwrap_or_default();
    let categories = stock_category::names(a);
    if view
        .category
        .as_ref()
        .is_some_and(|c| !c.is_empty() && !categories.iter().any(|n| n == c))
    {
        view.category = None;
    }
    if session.followed.as_ref() != Some(&view.category) {
        session.target = view.category.clone().unwrap_or_default();
        session.followed = Some(view.category.clone());
    }
    if !session.target.is_empty() && !categories.contains(&session.target) {
        session.target.clear();
    }

    let title = list_name(en, held);
    let note = if held {
        text(
            en,
            "보유 종목을 분류별로 모아 기록 비중과 시세를 봅니다. 비중은 최근 종목 리뷰에 적은 값입니다.",
            "Holdings by category with recorded weights and prices. Weights come from the latest company reviews.",
        )
    } else {
        text(
            en,
            "지켜보는 종목을 분류별로 모아 시세와 등락을 봅니다. 종목을 누르면 종목 연구가 열립니다.",
            "The companies you follow, by category, with prices and moves. Click one to open its research.",
        )
    };
    let overline = format!("{} · {title}", text(en, "종목", "Companies"));
    page_kit::header(ui, &overline, title, note, |ui| {
        a.quotes.refresh_button(ui, en);
    });
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);

    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt(("market-workspace-scroll", held))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if held {
                crate::portfolio_overview::show(a, ui);
            }
            card(
                a,
                ui,
                held,
                &mut view,
                &mut session,
                &categories,
                &mut action,
            );
            if held {
                ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
                crate::portfolio_overview::reports(a, ui);
            }
        });
    if let Some(action) = action {
        apply(a, &ctx, held, action, &mut view, &mut session);
    }
    browse_dialog(a, &ctx, held, &categories, &mut session);
    if view != previous {
        a.prefs.layout.company_lists[index] = view;
        a.persist();
    }
    ctx.data_mut(|data| data.insert_temp(session_id(held), session));
}

/// The list card: category tabs, the add field, then the table.
fn card(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    held: bool,
    view: &mut View,
    session: &mut Session,
    categories: &[String],
    action: &mut Option<Action>,
) {
    let en = a.prefs.english;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let listed: Vec<&Stock> = a
                .stocks
                .iter()
                .filter(|s| !s.deleted && stock_category::on_list(s, held))
                .collect();
            category_tabs(
                ui,
                (en, held, a.desk.ime_preedit),
                &listed,
                view,
                session,
                categories,
                action,
            );
            ui.add_space(10.);
            add_box(a, ui, held, session, categories, action);
            ui.add_space(10.);

            let weights = a
                .desk
                .weights
                .iter()
                .filter_map(|weight| Some((weight.stock_id.as_str(), weight.weight?)))
                .collect::<HashMap<_, _>>();
            let tab_name = view.category.clone();
            let tab = tab_name.as_deref();
            let listed: Vec<&Stock> = a
                .stocks
                .iter()
                .filter(|s| !s.deleted && stock_category::on_list(s, held))
                .collect();
            let quotes = &mut a.quotes;
            let mut rows: Vec<Row<'_>> = listed
                .iter()
                .filter(|s| stock_category::in_tab(s, held, tab))
                .map(|stock| Row {
                    quote: quotes.snapshot(stock),
                    weight: weights.get(stock.id.as_str()).copied(),
                    pinned: a.prefs.pinned.contains(&stock.id),
                    stock,
                })
                .collect();
            match view.column {
                Some(sort) => sort_rows(&mut rows, sort, view.descending),
                None => {
                    let position = positions(&a.prefs.layout.stock_order);
                    rows.sort_by_cached_key(|row| user_key(&position, row.stock));
                }
            }
            session
                .chosen
                .retain(|id| rows.iter().any(|row| &row.stock.id == id));
            if session.editing && rows.is_empty() {
                session.editing = false;
            }

            toolbar(ui, en, held, &rows, view, session, categories, action);
            ui.add_space(6.);
            if listed.is_empty() {
                empty_list(ui, en, held, action);
            } else if rows.is_empty() {
                let name = match tab {
                    Some("") => uncategorized(en).to_owned(),
                    Some(name) => name.to_owned(),
                    None => String::new(),
                };
                empty_note(
                    ui,
                    &if en {
                        format!("No company in {name} yet")
                    } else {
                        format!("{name} 분류에 담긴 종목이 없습니다")
                    },
                    text(
                        en,
                        "위 칸에서 종목을 찾아 ＋ 추가를 누르면 이 분류에 담깁니다. 다른 분류의 종목은 편집에서 옮길 수 있습니다.",
                        "Find a company above and press ＋ Add to put it here. Companies in other categories move from Edit.",
                    ),
                );
            } else {
                let show_category = tab.is_none() && !categories.is_empty();
                table(
                    ui,
                    &rows,
                    &mut a.quotes,
                    view,
                    session,
                    categories,
                    (en, held, a.prefs.layout.local_colors, show_category),
                    action,
                );
                ui.add_space(8.);
                let newest = rows.iter().filter_map(|row| row.quote.day).max();
                let source = match (newest, en) {
                    (Some(day), false) => {
                        format!("국내 시세 NAVER 증권 · 최근 거래일 {}", day.format("%m-%d"))
                    }
                    (Some(day), true) => format!(
                        "Korean prices from NAVER Finance · last trading day {}",
                        day.format("%m-%d")
                    ),
                    (None, false) => "국내 시세 NAVER 증권".into(),
                    (None, true) => "Korean prices from NAVER Finance".into(),
                };
                ui.label(
                    RichText::new(source)
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            }
        });
}

/// The category tabs. A tab is picked with a click, renamed in place with a
/// double click and moved by dragging it; ＋ 분류 adds an empty tab whose
/// name is typed in place. Right click, or ⋯ on the open tab, offers the
/// same and removal.
fn category_tabs(
    ui: &mut egui::Ui,
    (en, held, ime_preedit): (bool, bool, bool),
    listed: &[&Stock],
    view: &mut View,
    session: &mut Session,
    categories: &[String],
    action: &mut Option<Action>,
) {
    let count = |category: &str| {
        listed
            .iter()
            .filter(|s| stock_category::in_tab(s, held, Some(category)))
            .count()
    };
    let field_id = egui::Id::new(("company-list-category-name", held));
    let mut ended = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
        if page_kit::tab_pill(
            ui,
            text(en, "전체", "All"),
            listed.len(),
            view.category.is_none(),
        )
        .clicked()
        {
            view.category = None;
        }
        let mut placed: Vec<Rect> = Vec::new();
        for name in categories {
            if let Some(edit) = session
                .tab_edit
                .as_mut()
                .filter(|edit| edit.of.as_deref() == Some(name.as_str()))
            {
                let (rect, end) = name_field(ui, field_id, edit, en, ime_preedit);
                placed.push(rect);
                ended = end.or(ended);
                continue;
            }
            let on = view.category.as_deref() == Some(name.as_str());
            let response = page_kit::tab_pill(ui, name, count(name), on).interact(Sense::drag());
            placed.push(response.rect);
            if session.tab_drag.as_deref() == Some(name.as_str()) {
                // The tab being moved stays faint in its old place.
                let fill = ui.visuals().window_fill.gamma_multiply(0.7);
                ui.painter().rect_filled(response.rect, 14., fill);
            }
            if response.clicked() {
                view.category = Some(name.clone());
            }
            if response.double_clicked() {
                start_rename(session, name);
            } else if response.drag_started() && categories.len() > 1 && session.tab_edit.is_none()
            {
                session.tab_drag = Some(name.clone());
            }
            let response = if session.tab_drag.is_none() {
                response.on_hover_text(text(
                    en,
                    "더블클릭: 이름 바꾸기 · 끌어서 순서 바꾸기",
                    "Double-click to rename · drag to reorder",
                ))
            } else {
                response
            };
            response.context_menu(|ui| category_menu(ui, en, name, categories, session, action));
        }
        if let Some(edit) = session.tab_edit.as_mut().filter(|edit| edit.of.is_none()) {
            ended = name_field(ui, field_id, edit, en, ime_preedit).1.or(ended);
        }
        let loose = count("");
        if !categories.is_empty() && (loose > 0 || view.category.as_deref() == Some("")) {
            let on = view.category.as_deref() == Some("");
            if page_kit::tab_pill(ui, uncategorized(en), loose, on).clicked() {
                view.category = Some(String::new());
            }
        }
        if !session
            .tab_edit
            .as_ref()
            .is_some_and(|edit| edit.of.is_none())
        {
            let add = ui
                .add(
                    egui::Button::new(text(en, "＋ 분류", "＋ Category"))
                        .corner_radius(14)
                        .min_size(egui::vec2(0., 28.)),
                )
                .on_hover_text(text(
                    en,
                    "빈 분류를 추가하고 바로 이름을 씁니다",
                    "Adds an empty category to name in place",
                ));
            crate::ui_audit::mark_scrolled(ui, &add, "＋ 분류", "button");
            if add.clicked() {
                session.tab_edit = Some(TabEdit {
                    of: None,
                    start: true,
                    ..Default::default()
                });
                session.tab_error = None;
            }
        }
        if let Some(name) = view.category.as_ref().filter(|c| !c.is_empty()) {
            let manage = ui
                .menu_button("⋯", |ui| {
                    category_menu(ui, en, name, categories, session, action);
                })
                .response
                .on_hover_text(text(en, "분류 관리", "Manage category"));
            crate::ui_audit::mark_scrolled(ui, &manage, "분류 관리", "button");
        }
        if let Some(dragged) = session.tab_drag.clone() {
            drop_tab(ui, &placed, categories, &dragged, session, action);
        }
    });
    if let Some(end) = ended {
        finish_edit(session, categories, en, end, action);
    }
    let error = session
        .tab_edit
        .as_ref()
        .and_then(|edit| edit.error.clone())
        .or_else(|| session.tab_error.clone());
    if let Some(error) = error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
}

/// Opens the in-place name field on a tab with its name selected.
fn start_rename(session: &mut Session, name: &str) {
    session.tab_edit = Some(TabEdit {
        of: Some(name.to_owned()),
        text: name.to_owned(),
        error: None,
        start: true,
    });
    session.tab_error = None;
    session.tab_drag = None;
}

/// How the in-place name field ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EditEnd {
    Enter,
    /// A click elsewhere took the focus.
    Away,
    Escape,
}

/// The tab-shaped name field. Returns its place and how editing ended, if
/// it did this frame.
fn name_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    edit: &mut TabEdit,
    en: bool,
    ime_preedit: bool,
) -> (Rect, Option<EditEnd>) {
    let enter = stock_suggest::take_enter(ui, id, ime_preedit);
    // Egui drops the focus on Escape before this runs, so the key itself
    // decides, or the lost focus would keep the name.
    let escape = !ime_preedit
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let visuals = ui.visuals().clone();
    let font = theme::title_font(14.);
    let hint = text(en, "분류 이름", "Category name");
    let shown = if edit.text.is_empty() {
        hint
    } else {
        edit.text.as_str()
    };
    let width = ui
        .fonts(|fonts| {
            fonts
                .layout_no_wrap(shown.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .clamp(56., 220.)
        + 8.;
    let frame = egui::Frame::new()
        .fill(theme::tint(
            visuals.window_fill,
            visuals.hyperlink_color,
            0.16,
        ))
        .stroke(egui::Stroke::new(1_f32, visuals.hyperlink_color))
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(10, 4));
    let shown = frame.show(ui, |ui| {
        egui::TextEdit::singleline(&mut edit.text)
            .id(id)
            .frame(false)
            .font(font)
            .hint_text(hint)
            .char_limit(stock_category::MAX_NAME)
            .desired_width(width)
            .show(ui)
    });
    let output = shown.inner;
    crate::ui_audit::mark_scrolled(ui, &output.response, "category-name", "text");
    if std::mem::take(&mut edit.start) {
        output.response.request_focus();
        let mut state = output.state;
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(edit.text.chars().count()),
        );
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
    }
    if output.response.changed() {
        edit.error = None;
    }
    let end = if escape {
        Some(EditEnd::Escape)
    } else if enter {
        Some(EditEnd::Enter)
    } else if output.response.lost_focus() {
        Some(EditEnd::Away)
    } else {
        None
    };
    (shown.response.rect, end)
}

/// Ends the in-place name field: creates or renames the category when the
/// name is new and allowed. Enter with a wrong name keeps the field open
/// with the reason; a click elsewhere drops the edit and shows the reason.
fn finish_edit(
    session: &mut Session,
    categories: &[String],
    en: bool,
    end: EditEnd,
    action: &mut Option<Action>,
) {
    let Some(edit) = session.tab_edit.as_mut() else {
        return;
    };
    let name = stock_category::normalize(&edit.text);
    let unchanged = match &edit.of {
        None => name.is_empty(),
        Some(old) => name == *old,
    };
    if end == EditEnd::Escape || unchanged {
        session.tab_edit = None;
        return;
    }
    let others: Vec<String> = categories
        .iter()
        .filter(|known| edit.of.as_ref() != Some(*known))
        .cloned()
        .collect();
    match stock_category::validate(&others, &name, en) {
        Ok(name) => {
            *action = Some(match edit.of.take() {
                None => Action::CreateCategory(name),
                Some(old) => Action::RenameCategory(old, name),
            });
            session.tab_edit = None;
        }
        Err(error) if end == EditEnd::Enter => edit.error = Some(error),
        Err(error) => {
            session.tab_edit = None;
            session.tab_error = Some(error);
        }
    }
}

/// While a tab is dragged: a bar where it would land and the move when the
/// button is let go.
fn drop_tab(
    ui: &mut egui::Ui,
    placed: &[Rect],
    categories: &[String],
    dragged: &str,
    session: &mut Session,
    action: &mut Option<Action>,
) {
    let released = ui.input(|input| !input.pointer.primary_down());
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let (Some(pointer), Some(from)) = (pointer, categories.iter().position(|n| n == dragged))
    else {
        if released {
            session.tab_drag = None;
        }
        return;
    };
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    ui.ctx().request_repaint();
    let Some((gap, x, rows)) = tab_slot(placed, pointer) else {
        return;
    };
    ui.painter().vline(
        x,
        rows,
        egui::Stroke::new(2_f32, ui.visuals().hyperlink_color),
    );
    if released {
        session.tab_drag = None;
        let to = if gap > from { gap - 1 } else { gap };
        if to != from {
            *action = Some(Action::MoveCategory(dragged.to_owned(), to));
        }
    }
}

/// Where a dragged tab would land among the tab rectangles: the gap index
/// (0 is before the first tab), the bar's x and its vertical span. The
/// nearest tab decides, and its left or right half picks the side.
fn tab_slot(placed: &[Rect], pointer: egui::Pos2) -> Option<(usize, f32, egui::Rangef)> {
    let (index, rect) = placed.iter().enumerate().min_by(|(_, a), (_, b)| {
        a.distance_sq_to_pos(pointer)
            .total_cmp(&b.distance_sq_to_pos(pointer))
    })?;
    let after = pointer.x > rect.center().x;
    let x = if after {
        rect.right() + 3.
    } else {
        rect.left() - 3.
    };
    Some((index + usize::from(after), x, rect.y_range()))
}

/// Rename, reorder and remove one category.
fn category_menu(
    ui: &mut egui::Ui,
    en: bool,
    name: &str,
    categories: &[String],
    session: &mut Session,
    action: &mut Option<Action>,
) {
    ui.set_min_width(200.);
    if ui.button(text(en, "이름 바꾸기", "Rename")).clicked() {
        start_rename(session, name);
        ui.close_menu();
    }
    let position = categories.iter().position(|n| n == name).unwrap_or(0);
    if ui
        .add_enabled(
            position > 0,
            egui::Button::new(text(en, "← 앞으로", "← Move left")),
        )
        .clicked()
    {
        *action = Some(Action::ShiftCategory(name.to_owned(), -1));
        ui.close_menu();
    }
    if ui
        .add_enabled(
            position + 1 < categories.len(),
            egui::Button::new(text(en, "뒤로 →", "Move right →")),
        )
        .clicked()
    {
        *action = Some(Action::ShiftCategory(name.to_owned(), 1));
        ui.close_menu();
    }
    ui.separator();
    if ui
        .button(
            RichText::new(text(
                en,
                "분류 삭제 (종목은 미분류로)",
                "Remove category (companies stay)",
            ))
            .color(ui.visuals().error_fg_color),
        )
        .clicked()
    {
        *action = Some(Action::RemoveCategory(name.to_owned()));
        ui.close_menu();
    }
}

/// Keys the add field takes for its results.
#[derive(Default)]
struct Keys {
    up: bool,
    down: bool,
    enter: bool,
    escape: bool,
}

/// The add field. It searches the KRX listings to add new companies, not
/// the companies already saved. Beside it sits the category new
/// companies go to; under it, what the last add did and the other ways
/// to add. The results open over the list.
fn add_box(
    a: &mut Atlas,
    ui: &mut egui::Ui,
    held: bool,
    session: &mut Session,
    categories: &[String],
    action: &mut Option<Action>,
) {
    let en = a.prefs.english;
    let id = field_id(held);
    let composing = a.desk.ime_preedit
        || ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Preedit(_))
                )
            })
        });
    let mut keys = Keys::default();
    let plain = egui::Modifiers::NONE;
    if session.open && !composing {
        // Esc closes the results even after a click on ＋ 추가 moved focus.
        keys.escape = ui.input_mut(|input| input.consume_key(plain, egui::Key::Escape));
    }
    if ui.memory(|memory| memory.has_focus(id)) && !composing && session.open {
        ui.input_mut(|input| {
            keys.down = input.consume_key(plain, egui::Key::ArrowDown);
            keys.up = input.consume_key(plain, egui::Key::ArrowUp);
        });
    }
    // Enter adds the top (or chosen) result even when it also ends the last
    // Korean syllable of a half-typed name.
    keys.enter =
        !session.query.trim().is_empty() && stock_suggest::take_enter(ui, id, a.desk.ime_preedit);
    let catalog = a
        .kind_catalog
        .get_or_insert_with(|| crate::kind_catalog::Catalog::open(&a.root));
    let picker_width = if categories.is_empty() { 0. } else { 168. };
    let mut field_rect = Rect::NOTHING;
    ui.horizontal(|ui| {
        let gap = ui.spacing().item_spacing.x;
        let clear = if session.query.is_empty() { 0. } else { 26. };
        let beside = [clear, picker_width]
            .into_iter()
            .filter(|width| *width > 0.)
            .map(|width| width + gap)
            .sum::<f32>();
        let width = (ui.available_width() - beside).max(160.);
        if std::mem::take(&mut session.focus) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let field = ui.add(
            theme::field(&mut session.query)
                .id(id)
                .min_size(egui::vec2(0., 34.))
                .hint_text(text(
                    en,
                    "＋ 종목 추가 · 종목명이나 종목코드를 입력하세요 (예: 삼성전자, 005930)",
                    "＋ Add a company · type a name or code, e.g. Samsung Electronics, 005930",
                ))
                // The width is inside the field's 10-point margins.
                .desired_width(width - 20.),
        );
        crate::ui_audit::mark_scrolled(ui, &field, "company-list-add", "text");
        if field.changed() {
            session.open = true;
            session.index = 0;
            session.notice = None;
        } else if field.gained_focus() || field.clicked() {
            session.open = true;
        }
        if field.has_focus() || !session.query.is_empty() {
            catalog.update(ui.ctx());
        }
        field_rect = field.rect;
        if !session.query.is_empty()
            && ui
                .small_button("×")
                .on_hover_text(text(en, "지우기", "Clear"))
                .clicked()
        {
            session.query.clear();
            session.notice = None;
            session.focus = true;
        }
        if !categories.is_empty() {
            ui.weak(text(en, "담을 분류", "Add to"));
            stock_category::picker(
                ui,
                ("company-list-target", held),
                &mut session.target,
                categories,
                en,
                picker_width - 64.,
            );
        }
    });

    if keys.escape {
        // Esc ends this search: the results close and the field empties.
        session.query.clear();
    }
    let query = session.query.trim().to_owned();
    // The results hang under the field, so they close with it off screen.
    if query.is_empty() || !ui.clip_rect().intersects(field_rect) {
        session.open = false;
    }
    if !query.is_empty() && (session.open || keys.enter) {
        let listings = &catalog.listings;
        let found = match watch_search::batch(listings, &query) {
            Some(batch) => Found::Many(batch),
            None => Found::One(watch_search::find(listings, &query, watch_search::LIMIT)),
        };
        if keys.enter {
            *action = enter_action(&found, &a.stocks, (held, &session.target), session.index);
        }
        if session.open && action.is_none() {
            let place = place(en, held, &session.target);
            let area = results(
                ui,
                id,
                field_rect,
                (en, held),
                &a.stocks,
                &found,
                &query,
                &place,
                session,
                &keys,
                action,
            );
            let pressed = ui.input(|input| {
                input
                    .pointer
                    .any_pressed()
                    .then(|| input.pointer.interact_pos())
                    .flatten()
            });
            if pressed.is_some_and(|pos| !area.contains(pos) && !field_rect.contains(pos)) {
                session.open = false;
            }
        }
    }

    // What the last add did, with the follow-up it may need.
    match &session.notice {
        Some(Notice::Added(message)) => {
            ui.label(RichText::new(format!("✓ {message}")).color(ui.visuals().hyperlink_color));
        }
        Some(Notice::Found(stock)) => {
            if let Some(stock) = a.stocks.iter().find(|s| &s.id == stock && !s.deleted) {
                ui.horizontal_wrapped(|ui| {
                    let place = stock_category::summary(stock, en);
                    ui.label(if en {
                        format!("{} is already on {place}.", stock.name)
                    } else {
                        format!(
                            "{} 이미 {place}에 있습니다.",
                            stock_form::particle(&stock.name, "은", "는")
                        )
                    });
                    if ui.button(text(en, "종목 열기", "Open company")).clicked() {
                        *action = Some(Action::Open(stock.id.clone()));
                    }
                });
            }
        }
        Some(Notice::Removed(message, before)) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(message.as_str());
                let undo = ui.button(text(en, "되돌리기", "Undo"));
                crate::ui_audit::mark_scrolled(ui, &undo, "되돌리기", "button");
                if undo.clicked() {
                    *action = Some(Action::Undo(before.clone()));
                }
            });
        }
        None => {}
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        let browse = ui.link(text(en, "업종별로 고르기", "Browse by industry"));
        crate::ui_audit::mark_scrolled(ui, &browse, "업종별로 고르기", "link");
        if browse.clicked() {
            *action = Some(Action::Browse);
        }
        let manual = ui.link(text(
            en,
            "목록에 없는 종목 직접 입력",
            "Type in an unlisted company",
        ));
        crate::ui_audit::mark_scrolled(ui, &manual, "목록에 없는 종목 직접 입력", "link");
        if manual.clicked() {
            *action = Some(Action::Manual);
        }
        ui.label(
            RichText::new(catalog.status(en))
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
}

/// Market results for what is in the add field.
enum Found<'l> {
    /// One name or code: the best matches.
    One(Vec<&'l Listing>),
    /// Several names or codes: the exact matches and what was not found.
    Many(watch_search::Batch<'l>),
}

/// What Enter does: add the chosen result, or every new exact match;
/// for a company that is already saved, point at it.
fn enter_action(
    found: &Found<'_>,
    stocks: &[Stock],
    (held, category): (bool, &str),
    index: usize,
) -> Option<Action> {
    match found {
        Found::One(hits) => {
            let listing = hits.get(index.min(hits.len().saturating_sub(1)))?;
            Some(match saved(stocks, listing, held, category) {
                Saved::New | Saved::Elsewhere(_) => Action::Add(vec![(*listing).clone()], true),
                Saved::Here(stock) => Action::Locate(stock.id.clone()),
            })
        }
        Found::Many(batch) => {
            let new: Vec<Listing> = batch
                .found
                .iter()
                .filter(|listing| !matches!(saved(stocks, listing, held, category), Saved::Here(_)))
                .map(|listing| (*listing).clone())
                .collect();
            if new.is_empty() {
                let first = batch.found.first()?;
                stock_suggest::saved_listing(stocks, &first.ticker)
                    .map(|stock| Action::Locate(stock.id.clone()))
            } else {
                Some(Action::Add(new, true))
            }
        }
    }
}

/// The results panel under the add field; returns where it was drawn.
#[allow(clippy::too_many_arguments)]
fn results(
    ui: &egui::Ui,
    id: egui::Id,
    field: Rect,
    (en, held): (bool, bool),
    stocks: &[Stock],
    found: &Found<'_>,
    query: &str,
    place: &str,
    session: &mut Session,
    keys: &Keys,
    action: &mut Option<Action>,
) -> Rect {
    let width = field.width().clamp(320., 680.);
    // Room under the field for the rows, leaving the footer on screen.
    let room = (ui.ctx().screen_rect().bottom() - field.bottom() - 84.).max(140.);
    egui::Area::new(id.with("market-results"))
        .order(egui::Order::Foreground)
        .fixed_pos(field.left_bottom() + egui::vec2(0., 4.))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    let inner = width - 12.;
                    ui.set_width(inner);
                    match found {
                        Found::One(hits) if hits.is_empty() => {
                            ui.add_space(4.);
                            ui.label(if en {
                                format!("No listed company matches ‘{query}’.")
                            } else {
                                format!("‘{query}’와 맞는 상장 종목이 없습니다.")
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.weak(text(
                                    en,
                                    "해외 · 비상장 종목은",
                                    "Overseas or unlisted companies:",
                                ));
                                if ui
                                    .link(text(en, "직접 입력해 담습니다", "type them in"))
                                    .clicked()
                                {
                                    *action = Some(Action::Manual);
                                }
                            });
                            ui.add_space(4.);
                        }
                        Found::One(hits) => {
                            let count = hits.len();
                            session.index = session.index.min(count - 1);
                            if keys.down {
                                session.index = (session.index + 1) % count;
                            } else if keys.up {
                                session.index = (session.index + count - 1) % count;
                            }
                            egui::ScrollArea::vertical()
                                .id_salt(id.with("market-one"))
                                .max_height(room)
                                .show(ui, |ui| {
                                    for (row, listing) in hits.iter().enumerate() {
                                        let on = row == session.index;
                                        let response = result_row(
                                            ui,
                                            inner,
                                            listing,
                                            saved(stocks, listing, held, &session.target),
                                            on,
                                            en,
                                            action,
                                        );
                                        if on && (keys.up || keys.down) {
                                            response.scroll_to_me(None);
                                        }
                                        if response.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                            session.index = row;
                                        }
                                    }
                                });
                        }
                        Found::Many(batch) => {
                            let new = batch
                                .found
                                .iter()
                                .filter(|listing| {
                                    !matches!(saved(stocks, listing, held, &session.target), Saved::Here(_))
                                })
                                .count();
                            ui.add_space(2.);
                            ui.strong(if en {
                                format!("Found {} of {} names", batch.found.len(), batch.found.len() + batch.missing.len())
                            } else {
                                format!(
                                    "{}개 중 {}개 종목을 찾았습니다",
                                    batch.found.len() + batch.missing.len(),
                                    batch.found.len()
                                )
                            });
                            egui::ScrollArea::vertical()
                                .id_salt(id.with("market-many"))
                                .max_height((room - 90.).max(120.))
                                .show(ui, |ui| {
                                    for listing in &batch.found {
                                        result_row(
                                            ui,
                                            inner,
                                            listing,
                                            saved(stocks, listing, held, &session.target),
                                            false,
                                            en,
                                            action,
                                        );
                                    }
                                });
                            if !batch.missing.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(if en {
                                            format!("Not found exactly: {}", batch.missing.join(", "))
                                        } else {
                                            format!("정확히 맞는 종목이 없음: {}", batch.missing.join(", "))
                                        })
                                        .color(ui.visuals().warn_fg_color),
                                    )
                                    .wrap(),
                                );
                            }
                            ui.add_space(4.);
                            let label = if en {
                                format!("Add {new} to {place}")
                            } else {
                                format!("{place}에 {new}개 추가")
                            };
                            let add = ui.add_enabled(new > 0, theme::primary_button(ui, &label));
                            crate::ui_audit::mark_scrolled(ui, &add, "여러 종목 추가", "button");
                            if add.clicked() {
                                *action = enter_action(found, stocks, (held, &session.target), 0);
                            }
                        }
                    }
                    ui.add_space(2.);
                    ui.separator();
                    ui.label(
                        RichText::new(text(
                            en,
                            "↑ ↓ 고르기  ·  Enter 추가  ·  Esc 닫기  ·  여러 종목은 쉼표로 (예: 005930, 000660)",
                            "↑ ↓ choose  ·  Enter add  ·  Esc close  ·  several at once with commas (005930, 000660)",
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                });
        })
        .response
        .rect
}

/// One market result: name, code · market · industry (or where a saved
/// company already is), and on the right ＋ 추가 or ✓ 추가됨.
fn result_row(
    ui: &mut egui::Ui,
    width: f32,
    listing: &Listing,
    saved: Saved<'_>,
    on: bool,
    en: bool,
    action: &mut Option<Action>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 46.), Sense::click());
    crate::ui_audit::mark_scrolled(ui, &response, &format!("후보 {}", listing.name), "row");
    let visuals = ui.visuals().clone();
    if on || response.hovered() {
        ui.painter().rect_filled(
            rect,
            6.,
            theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.06),
        );
    }
    let tile = Rect::from_min_size(rect.min + egui::vec2(6., 8.), egui::vec2(30., 30.));
    page_kit::monogram(ui, tile, &listing.name, &listing.industry);
    let slot = 150.;
    let right = rect.right() - slot;
    theme::single_line(
        ui,
        Rect::from_min_max(
            rect.min + egui::vec2(46., 6.),
            egui::pos2(right, rect.top() + 25.),
        ),
        &listing.name,
        theme::title_font(14.),
        visuals.strong_text_color(),
    );
    theme::single_line(
        ui,
        Rect::from_min_max(
            rect.min + egui::vec2(46., 26.),
            egui::pos2(right, rect.bottom() - 4.),
        ),
        match saved {
            Saved::Elsewhere(stock) => {
                let place = stock_category::summary(stock, en);
                let at = if en {
                    format!("on {place}")
                } else {
                    format!("{place}에 있음")
                };
                joined([&listing.ticker, &listing.exchange, &at])
            }
            _ => joined([&listing.ticker, &listing.exchange, &listing.industry]),
        },
        FontId::proportional(12.),
        visuals.weak_text_color(),
    );
    let center = egui::pos2(rect.right() - 8., rect.center().y);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    match saved {
        Saved::New | Saved::Elsewhere(_) => {
            let label = text(en, "＋ 추가", "＋ Add");
            let button = ui.put(
                Rect::from_min_max(center - egui::vec2(78., 14.), center + egui::vec2(0., 14.)),
                theme::primary_button(ui, label).min_size(egui::vec2(78., 28.)),
            );
            crate::ui_audit::mark_scrolled(
                ui,
                &button,
                &format!("추가 {}", listing.name),
                "button",
            );
            if button.clicked() || response.clicked() {
                *action = Some(Action::Add(vec![listing.clone()], false));
            }
        }
        Saved::Here(stock) => {
            ui.painter().text(
                center - egui::vec2(6., 0.),
                egui::Align2::RIGHT_CENTER,
                text(en, "✓ 추가됨", "✓ Added"),
                theme::title_font(13.),
                visuals.hyperlink_color,
            );
            if response.clicked() {
                *action = Some(Action::Locate(stock.id.clone()));
            }
        }
    }
    response
}

/// List and category a company is on, e.g. "관심 종목 · 반도체".
fn place(en: bool, held: bool, category: &str) -> String {
    let list = list_name(en, held);
    let category = stock_category::normalize(category);
    if category.is_empty() {
        list.to_owned()
    } else {
        format!("{list} · {category}")
    }
}

/// Count and Edit on the left and right, or the bulk actions while editing.
#[allow(clippy::too_many_arguments)]
fn toolbar(
    ui: &mut egui::Ui,
    en: bool,
    held: bool,
    rows: &[Row<'_>],
    view: &mut View,
    session: &mut Session,
    categories: &[String],
    action: &mut Option<Action>,
) {
    ui.horizontal_wrapped(|ui| {
        if session.editing {
            let all = !rows.is_empty() && session.chosen.len() == rows.len();
            let mut every = all;
            let toggle = crate::theme::check(ui, &mut every, text(en, "전체 선택", "Select all"));
            crate::ui_audit::mark_scrolled(ui, &toggle, "전체 선택", "checkbox");
            if every != all {
                session.chosen = if every {
                    rows.iter().map(|row| row.stock.id.clone()).collect()
                } else {
                    BTreeSet::new()
                };
            }
            let picked: Vec<String> = session.chosen.iter().cloned().collect();
            ui.weak(if en {
                format!("{} selected", picked.len())
            } else {
                format!("{}개 선택", picked.len())
            });
            ui.add_enabled_ui(!picked.is_empty(), |ui| {
                let tab = view.category.clone().filter(|c| !c.is_empty());
                ui.menu_button(text(en, "분류 ▼", "Category ▼"), |ui| {
                    bulk_category_menu(ui, en, &picked, tab.as_deref(), categories, action);
                });
                if ui.button(stock_form::move_label(en, held)).clicked() {
                    *action = Some(Action::Move(picked.clone(), !held));
                }
                let copy = ui.button(stock_form::copy_label(en, !held));
                crate::ui_audit::mark_scrolled(
                    ui,
                    &copy,
                    stock_form::copy_label(false, !held),
                    "button",
                );
                if copy.clicked() {
                    *action = Some(Action::Copy(picked.clone(), !held));
                }
                // Listings stay saved on no list; only the others can go to
                // the trash, so the button says what will happen.
                let stays = rows
                    .iter()
                    .filter(|row| picked.contains(&row.stock.id))
                    .all(|row| {
                        stock_category::on_list(row.stock, !held)
                            || stock_category::stays_without_list(row.stock)
                    });
                let delete = if stays {
                    ui.button(if en {
                        format!("Take off {}", list_name(en, held).to_lowercase())
                    } else {
                        format!("{}에서 빼기", list_name(en, held))
                    })
                } else {
                    deletion::text_button(ui, en, false)
                };
                crate::ui_audit::mark_scrolled(ui, &delete, "선택 삭제", "button");
                if delete.clicked() {
                    *action = Some(Action::Delete(picked.clone()));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary(ui, text(en, "완료", "Done")).clicked() {
                    session.editing = false;
                    session.chosen.clear();
                }
            });
        } else {
            let weak = ui.visuals().weak_text_color();
            ui.label(
                RichText::new(if en {
                    format!("{} companies", rows.len())
                } else {
                    format!("종목 {}개", rows.len())
                })
                .color(weak),
            );
            if let Some(sort) = view.column {
                let arrow = if view.descending { "↓" } else { "↑" };
                ui.label(
                    RichText::new(if en {
                        format!("· sorted by {} {arrow}", sort.label(en))
                    } else {
                        format!("· {} {arrow} 정렬", sort.label(en))
                    })
                    .color(weak),
                );
                let back = ui
                    .link(text(en, "내 순서로", "Back to my order"))
                    .on_hover_text(text(
                        en,
                        "끌어서 정한 순서로 돌아갑니다",
                        "Return to the order you dragged",
                    ));
                crate::ui_audit::mark_scrolled(ui, &back, "내 순서로", "link");
                if back.clicked() {
                    view.column = None;
                }
            } else if rows.len() > 1 {
                ui.label(
                    RichText::new(text(
                        en,
                        "· 행 왼쪽 손잡이를 끌어 순서를 바꿉니다",
                        "· drag a row by its left handle to reorder",
                    ))
                    .small()
                    .color(weak),
                );
            }
            if !rows.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let edit = ui.button(text(en, "편집", "Edit")).on_hover_text(text(
                        en,
                        "여러 종목을 골라 분류 담기 · 옮기기 · 함께 담기 · 삭제",
                        "Pick several companies to categorize, move, also add or delete",
                    ));
                    crate::ui_audit::mark_scrolled(ui, &edit, "편집", "button");
                    if edit.clicked() {
                        session.editing = true;
                    }
                });
            }
        }
    });
}

/// The edit-mode category menu: add the picked companies to a category,
/// take them out of the open one, or clear their categories.
fn bulk_category_menu(
    ui: &mut egui::Ui,
    en: bool,
    picked: &[String],
    tab: Option<&str>,
    categories: &[String],
    action: &mut Option<Action>,
) {
    ui.set_min_width(180.);
    if categories.is_empty() {
        ui.weak(text(
            en,
            "‘＋ 분류’로 분류를 먼저 만드세요.",
            "Create one with ‘＋ Category’ first.",
        ));
        return;
    }
    ui.weak(text(en, "분류에 담기", "Add to category"));
    for name in categories.iter().filter(|name| Some(name.as_str()) != tab) {
        if ui.button(name).clicked() {
            *action = Some(Action::AddCategory(picked.to_vec(), name.clone()));
            ui.close_menu();
        }
    }
    ui.separator();
    if let Some(tab) = tab {
        let label = if en {
            format!("Take out of {tab}")
        } else {
            format!("{tab}에서 빼기")
        };
        if ui.button(label).clicked() {
            *action = Some(Action::DropCategory(picked.to_vec(), tab.to_owned()));
            ui.close_menu();
        }
    }
    if ui
        .button(text(en, "분류 모두 빼기 (미분류로)", "Clear categories"))
        .clicked()
    {
        *action = Some(Action::Uncategorize(picked.to_vec()));
        ui.close_menu();
    }
}

fn empty_note(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.add_space(8.);
    ui.label(theme::headline(title, 17.));
    ui.add(egui::Label::new(RichText::new(note).color(ui.visuals().weak_text_color())).wrap());
    ui.add_space(8.);
}

fn empty_list(ui: &mut egui::Ui, en: bool, held: bool, action: &mut Option<Action>) {
    empty_note(
        ui,
        if held {
            text(en, "보유 종목이 비어 있습니다", "No holdings yet")
        } else {
            text(en, "관심 종목이 비어 있습니다", "Your watchlist is empty")
        },
        text(
            en,
            "위 칸에 종목명이나 종목코드를 입력하고 ＋ 추가를 누르면 담깁니다. 쉼표로 여러 종목을 한 번에 넣거나(예: 005930, 000660) 업종별로 골라 담을 수도 있습니다.",
            "Type a name or code above and press ＋ Add. Several at once work with commas (005930, 000660), or browse by industry.",
        ),
    );
    if ui
        .button(text(en, "업종별로 고르기", "Browse by industry"))
        .clicked()
    {
        *action = Some(Action::Browse);
    }
}

/// Positions of the companies the user dragged into place.
fn positions(order: &[String]) -> HashMap<&str, usize> {
    order
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect()
}

/// Where the user's order puts a company: dragged ones by their place,
/// the rest after them in the order they were added.
fn user_key<'s>(
    position: &HashMap<&str, usize>,
    stock: &'s Stock,
) -> (usize, &'s str, &'s str, &'s str) {
    (
        position
            .get(stock.id.as_str())
            .copied()
            .unwrap_or(usize::MAX),
        stock.created.as_str(),
        stock.name.as_str(),
        stock.id.as_str(),
    )
}

/// Every saved company id in the user's order.
fn ordered_ids(stocks: &[Stock], order: &[String]) -> Vec<String> {
    let position = positions(order);
    let mut live: Vec<&Stock> = stocks.iter().filter(|s| !s.deleted).collect();
    live.sort_by_cached_key(|stock| user_key(&position, stock));
    live.into_iter().map(|stock| stock.id.clone()).collect()
}

/// The order with `id` moved before `before`, or else after `after`, or
/// else to the end.
fn reordered(
    mut ids: Vec<String>,
    id: &str,
    before: Option<&str>,
    after: Option<&str>,
) -> Vec<String> {
    ids.retain(|other| other != id);
    let at = before
        .and_then(|before| ids.iter().position(|other| other == before))
        .or_else(|| {
            after
                .and_then(|after| ids.iter().position(|other| other == after))
                .map(|index| index + 1)
        })
        .unwrap_or(ids.len());
    ids.insert(at, id.to_owned());
    ids
}

fn compare_number<T>(
    a: Option<T>,
    b: Option<T>,
    descending: bool,
    compare: impl FnOnce(T, T) -> Ordering,
) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => {
            let order = compare(a, b);
            if descending {
                order.reverse()
            } else {
                order
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

fn sort_rows(rows: &mut [Row<'_>], sort: Sort, descending: bool) {
    let newest = rows.iter().filter_map(|row| row.quote.day).max();
    let change = |row: &Row<'_>| {
        (newest.is_some() && row.quote.day == newest)
            .then_some(row.quote.percent)
            .flatten()
    };
    rows.sort_by(|left, right| {
        let order = match sort {
            Sort::Company => compare_number(
                Some(&left.stock.name),
                Some(&right.stock.name),
                descending,
                Ord::cmp,
            ),
            Sort::Price => {
                compare_number(left.quote.price, right.quote.price, descending, |a, b| {
                    a.cmp(&b)
                })
            }
            Sort::Change => compare_number(change(left), change(right), descending, |a, b| {
                a.total_cmp(&b)
            }),
            Sort::Weight => compare_number(left.weight, right.weight, descending, |a, b| {
                a.total_cmp(&b)
            }),
        };
        order
            .then_with(|| left.stock.name.cmp(&right.stock.name))
            .then_with(|| left.stock.id.cmp(&right.stock.id))
    });
}

/// Right edges of the table columns, from the right: menu and remove,
/// weight, change, price, then the category column when there is room.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    name_x: f32,
    name_right: f32,
    category: Option<(f32, f32)>,
    price_right: f32,
    change_right: f32,
    weight_right: Option<f32>,
}

impl Columns {
    fn new(width: f32, held: bool, editing: bool, show_category: bool) -> Self {
        let name_x = if editing { 82. } else { 66. };
        let mut x = width - if editing { 12. } else { 76. };
        let weight_right = (held && width >= 420.).then(|| {
            let right = x;
            x -= 84.;
            right
        });
        let change_right = x;
        x -= (width * 0.14).clamp(76., 100.);
        let price_right = x;
        x -= (width * 0.16).clamp(84., 120.);
        let category = (show_category && width >= 640.).then(|| {
            let right = x - 12.;
            x -= 140.;
            (x, right)
        });
        Self {
            name_x,
            name_right: (x - 8.).max(name_x + 60.),
            category,
            price_right,
            change_right,
            weight_right,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn table(
    ui: &mut egui::Ui,
    rows: &[Row<'_>],
    quotes: &mut Book,
    view: &mut View,
    session: &mut Session,
    categories: &[String],
    flags: (bool, bool, bool, bool),
    action: &mut Option<Action>,
) {
    let (en, held, _, show_category) = flags;
    let width = ui.available_width();
    let columns = Columns::new(width, held, session.editing, show_category);
    // Rows move by dragging only in the user's own order.
    let movable = view.column.is_none() && !session.editing && rows.len() > 1;
    if !movable {
        session.dragging = None;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        table_header(ui, columns, width, view, en, show_category);
        ui.add_space(4.);
        let mut placed = Vec::with_capacity(rows.len());
        for row in rows {
            let rect = table_row(
                ui,
                row,
                columns,
                width,
                quotes,
                session,
                (categories, view.category.as_deref()),
                flags,
                movable,
                action,
            );
            placed.push((row.stock.id.as_str(), rect));
        }
        if let Some(dragged) = session.dragging.clone() {
            drop_target(ui, &placed, &dragged, session, action);
        }
    });
}

/// While a row is dragged: a line where it would land, scrolling near the
/// edges, and the move when the button is let go.
fn drop_target(
    ui: &mut egui::Ui,
    placed: &[(&str, Rect)],
    dragged: &str,
    session: &mut Session,
    action: &mut Option<Action>,
) {
    let (Some(first), Some(last)) = (placed.first(), placed.last()) else {
        session.dragging = None;
        return;
    };
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let released = ui.input(|input| !input.pointer.primary_down());
    let Some(pointer) = pointer else {
        if released {
            session.dragging = None;
        }
        return;
    };
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let gap = placed
        .iter()
        .position(|(_, rect)| pointer.y < rect.center().y)
        .unwrap_or(placed.len());
    let y = placed
        .get(gap)
        .map_or(last.1.bottom(), |(_, rect)| rect.top());
    ui.painter().hline(
        (first.1.left() + 8.)..=(first.1.right() - 8.),
        y,
        egui::Stroke::new(2_f32, ui.visuals().hyperlink_color),
    );
    let clip = ui.clip_rect();
    if pointer.y < clip.top() + 36. {
        ui.scroll_with_delta(egui::vec2(0., 12.));
    } else if pointer.y > clip.bottom() - 36. {
        ui.scroll_with_delta(egui::vec2(0., -12.));
    }
    ui.ctx().request_repaint();
    if released {
        session.dragging = None;
        let before = placed.get(gap).map(|(id, _)| *id);
        let after = gap
            .checked_sub(1)
            .and_then(|i| placed.get(i))
            .map(|(id, _)| *id);
        if before != Some(dragged) && after != Some(dragged) {
            *action = Some(Action::Reorder {
                id: dragged.to_owned(),
                before: before.map(str::to_owned),
                after: after.map(str::to_owned),
            });
        }
    }
}

fn table_header(
    ui: &mut egui::Ui,
    columns: Columns,
    width: f32,
    view: &mut View,
    en: bool,
    show_category: bool,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 32.), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 6., visuals.faint_bg_color);
    let weak = visuals.weak_text_color();
    let caption = |sort: Sort| {
        let title = sort.label(en);
        if view.column == Some(sort) {
            RichText::new(format!(
                "{title} {}",
                if view.descending { "↓" } else { "↑" }
            ))
            .small()
            .color(visuals.strong_text_color())
        } else {
            RichText::new(title).small().color(weak)
        }
    };
    let mut next = None;
    let mut sortable = |ui: &mut egui::Ui, area: Rect, sort: Sort, layout: egui::Layout| {
        let clicked = ui
            .allocate_new_ui(egui::UiBuilder::new().max_rect(area).layout(layout), |ui| {
                ui.spacing_mut().button_padding.x = 0.;
                ui.add(egui::Button::new(caption(sort)).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
            })
            .inner
            .clicked();
        if clicked {
            next = Some(sort);
        }
    };
    let left = egui::Layout::left_to_right(egui::Align::Center);
    let right = egui::Layout::right_to_left(egui::Align::Center);
    sortable(
        ui,
        Rect::from_min_max(
            rect.min + egui::vec2(columns.name_x, 1.),
            rect.min + egui::vec2(columns.name_x + 120., 31.),
        ),
        Sort::Company,
        left,
    );
    for (edge, sort) in [
        (Some(columns.price_right), Sort::Price),
        (Some(columns.change_right), Sort::Change),
        (columns.weight_right, Sort::Weight),
    ] {
        if let Some(edge) = edge {
            sortable(
                ui,
                Rect::from_min_max(
                    rect.min + egui::vec2(edge - 100., 1.),
                    rect.min + egui::vec2(edge, 31.),
                ),
                sort,
                right,
            );
        }
    }
    if let (Some((start, end)), true) = (columns.category, show_category) {
        theme::single_line(
            ui,
            Rect::from_min_max(
                rect.min + egui::vec2(start, 9.),
                rect.min + egui::vec2(end, 25.),
            ),
            text(en, "분류", "Category"),
            FontId::proportional(12.),
            weak,
        );
    }
    if let Some(next) = next {
        view.set_sort(next);
        ui.ctx().request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
fn table_row(
    ui: &mut egui::Ui,
    row: &Row<'_>,
    columns: Columns,
    width: f32,
    quotes: &mut Book,
    session: &mut Session,
    (categories, tab): (&[String], Option<&str>),
    (en, held, local_colors, show_category): (bool, bool, bool, bool),
    movable: bool,
    action: &mut Option<Action>,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 54.), Sense::hover());
    let stock = row.stock;
    if session.reveal.as_deref() == Some(stock.id.as_str()) {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
        session.reveal = None;
    }
    if !ui.is_rect_visible(rect) {
        return rect;
    }
    quotes.subscribe(stock);
    let editing = session.editing;
    let chosen = session.chosen.contains(&stock.id);
    let clickable = if editing {
        rect
    } else {
        Rect::from_min_max(rect.min, rect.max - egui::vec2(72., 0.))
    };
    let response = ui.interact(
        clickable,
        ui.id().with(("company-row", &stock.id)),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            if editing {
                egui::WidgetType::Checkbox
            } else {
                egui::WidgetType::Button
            },
            ui.is_enabled(),
            chosen,
            &stock.name,
        )
    });
    crate::ui_audit::mark_scrolled(ui, &response, &stock.name, "row");
    let visuals = ui.visuals().clone();
    let band = rect.shrink2(egui::vec2(0., 2.));
    if chosen {
        ui.painter()
            .rect_filled(band, 8., visuals.selection.bg_fill.gamma_multiply(0.7));
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            band,
            8.,
            theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.05),
        );
    } else {
        ui.painter().hline(
            (rect.left() + 8.)..=(rect.right() - 8.),
            rect.bottom(),
            egui::Stroke::new(1_f32, visuals.window_stroke.color.gamma_multiply(0.6)),
        );
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(band, 8., visuals.selection.stroke, egui::StrokeKind::Inside);
    }
    let now = ui.input(|input| input.time);
    if let Some((_, start)) = session.flash.as_ref().filter(|(id, _)| id == &stock.id) {
        let left = 1. - ((now - start) / 1.6) as f32;
        if left > 0. {
            ui.painter().rect_filled(
                band,
                8.,
                visuals.hyperlink_color.gamma_multiply(0.22 * left),
            );
            ui.ctx().request_repaint();
        } else {
            session.flash = None;
        }
    }
    let dragging = session.dragging.as_deref() == Some(stock.id.as_str());
    if dragging {
        ui.painter()
            .rect_filled(band, 8., visuals.selection.bg_fill.gamma_multiply(0.45));
    }
    let strong = visuals.strong_text_color();
    let weak = visuals.weak_text_color();
    let accent = visuals.hyperlink_color;
    if editing {
        let mut on = chosen;
        let mark = Rect::from_center_size(
            rect.left_center() + egui::vec2(18., 0.),
            egui::vec2(20., 20.),
        );
        let check = ui.put(mark, crate::theme::Check::new(&mut on, ""));
        if check.clicked() {
            toggle(&mut session.chosen, &stock.id);
        }
    }
    let tile = Rect::from_min_size(
        rect.min + egui::vec2(columns.name_x - 42., 10.),
        egui::vec2(34., 34.),
    );
    page_kit::monogram(ui, tile, &stock.name, &stock.industry);
    if row.pinned {
        let badge = egui::pos2(tile.right() - 2., tile.top() + 2.);
        ui.painter().circle_filled(badge, 7., accent);
        ui.painter().text(
            badge,
            egui::Align2::CENTER_CENTER,
            "★",
            FontId::proportional(9.),
            theme::ink_on(accent),
        );
    }
    let name_end = rect.min + egui::vec2(columns.name_right, 50.);
    theme::single_line(
        ui,
        Rect::from_min_max(rect.min + egui::vec2(columns.name_x, 8.), name_end),
        &stock.name,
        theme::title_font(15.),
        strong,
    );
    let category = stock_category::categories_on(stock, held).join(", ");
    let meta = joined([
        stock.ticker.as_str(),
        stock.exchange.as_str(),
        // On the All tab of a narrow list the category takes the
        // industry's place; inside a category tab the tab already says it.
        if show_category && columns.category.is_none() && !category.is_empty() {
            category.as_str()
        } else {
            stock.industry.as_str()
        },
    ]);
    theme::single_line(
        ui,
        Rect::from_min_max(rect.min + egui::vec2(columns.name_x, 30.), name_end),
        meta,
        FontId::proportional(12.),
        weak,
    );
    if let Some((start, end)) = columns.category {
        theme::single_line(
            ui,
            Rect::from_min_max(
                rect.min + egui::vec2(start, 19.),
                rect.min + egui::vec2(end, 37.),
            ),
            if category.is_empty() {
                uncategorized(en)
            } else {
                category.as_str()
            },
            FontId::proportional(13.),
            if category.is_empty() {
                weak
            } else {
                visuals.text_color()
            },
        );
    }
    let quote = row.quote;
    let status = quote_status(quote, en);
    if let Some(price) = quote.price {
        right_text(
            ui,
            rect,
            columns.price_right,
            if quote.change.is_some() { 20. } else { 27. },
            &quotes::grouped(price),
            15.,
            strong,
        );
        if let Some(change) = quote.change {
            right_text(
                ui,
                rect,
                columns.price_right,
                38.,
                &signed_change(change),
                11.,
                weak,
            );
        }
    } else {
        right_text(
            ui,
            rect,
            columns.price_right,
            27.,
            if status.is_empty() { "—" } else { status },
            12.,
            weak,
        );
    }
    if let Some(percent) = quote.percent {
        change_pill(
            ui,
            rect,
            columns.change_right,
            27.,
            &format!("{percent:+.2}%"),
            quotes::change_color(ui, percent, local_colors),
        );
    } else if quote.price.is_some() {
        right_text(ui, rect, columns.change_right, 27., "—", 13., weak);
    }
    if let Some(x) = columns.weight_right {
        let weight = row
            .weight
            .map_or_else(|| "—".into(), |weight| format!("{weight:.1}%"));
        right_text(ui, rect, x, 27., &weight, 14., strong);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let tooltip = match (quote.day, status.is_empty()) {
        (Some(day), _) => format!("{} · {}", stock.name, day.format("%Y-%m-%d")),
        (None, false) => format!("{} · {status}", stock.name),
        (None, true) => stock.name.clone(),
    };
    let response = response.on_hover_text(tooltip);
    let enter = response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    if editing {
        if response.clicked() || enter {
            toggle(&mut session.chosen, &stock.id);
        }
    } else if response.clicked() || enter {
        *action = Some(Action::Open(stock.id.clone()));
    }
    response.context_menu(|ui| row_menu(ui, row, (en, held), (categories, tab), action));
    let hovered = ui.rect_contains_pointer(rect) && session.dragging.is_none();
    if movable {
        // Drag handle left of the tile, shown on hover.
        let handle_rect = Rect::from_min_size(rect.min + egui::vec2(2., 13.), egui::vec2(18., 28.));
        let handle = ui
            .interact(
                handle_rect,
                ui.id().with(("company-drag", &stock.id)),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(text(en, "끌어서 순서 바꾸기", "Drag to reorder"));
        crate::ui_audit::mark_scrolled(ui, &handle, &format!("{} 순서", stock.name), "handle");
        if hovered || dragging {
            // Two columns of three dots, painted so no font has to carry a
            // grip glyph.
            let color = if handle.hovered() || dragging {
                strong
            } else {
                weak
            };
            let center = handle_rect.center();
            for column in [-2.5_f32, 2.5] {
                for row in [-5.0_f32, 0., 5.] {
                    ui.painter()
                        .circle_filled(center + egui::vec2(column, row), 1.4, color);
                }
            }
        }
        if handle.drag_started() {
            session.dragging = Some(stock.id.clone());
        }
    }
    if !editing {
        if hovered {
            let list = list_name(en, held);
            let label = match (tab.filter(|t| !t.is_empty()), en) {
                (Some(tab), false) => format!("{tab}에서 빼기 · {list}에는 남습니다"),
                (Some(tab), true) => format!("Take out of {tab}; it stays on {list}"),
                (None, false) if stock_category::on_list(stock, !held) => {
                    format!("{list}에서 빼기 · {}에는 남습니다", list_name(en, !held))
                }
                (None, true) if stock_category::on_list(stock, !held) => {
                    format!("Take off {list}; it stays on {}", list_name(en, !held))
                }
                (None, false) if stock_category::stays_without_list(stock) => {
                    format!("{list}에서 빼기 · 종목 화면은 테마 → 전체 종목에 남습니다")
                }
                (None, true) if stock_category::stays_without_list(stock) => {
                    format!("Take off {list}; its page stays under Themes → All stocks")
                }
                (None, false) => format!("{list}에서 삭제"),
                (None, true) => format!("Remove from {list}"),
            };
            // In a child so placing the button does not move the parent's
            // cursor and pull the rows below up while the pointer is here.
            let slot = Rect::from_center_size(
                egui::pos2(rect.right() - 54., rect.center().y),
                egui::vec2(28., 26.),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("company-remove", &stock.id))
                    .max_rect(slot),
            );
            let remove = deletion::icon_at(&mut child, slot, &label);
            crate::ui_audit::mark_scrolled(ui, &remove, &format!("{} 삭제", stock.name), "button");
            if remove.clicked() {
                *action = Some(Action::Remove(stock.id.clone()));
            }
        }
        let menu_pos = egui::pos2(rect.right() - 34., rect.top() + 13.);
        let mut menu = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("company-actions", &stock.id))
                .max_rect(Rect::from_min_size(menu_pos, egui::vec2(28., 29.))),
        );
        menu.menu_button("⋯", |ui| {
            row_menu(ui, row, (en, held), (categories, tab), action);
        })
        .response
        .on_hover_text(text(en, "종목 작업", "Company actions"));
    }
    rect
}

fn toggle(chosen: &mut BTreeSet<String>, id: &str) {
    if !chosen.remove(id) {
        chosen.insert(id.to_owned());
    }
}

/// Daily change as a tinted pill whose right edge sits on `right`.
fn change_pill(ui: &egui::Ui, rect: Rect, right: f32, y: f32, value: &str, color: Color32) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let galley = painter.layout_no_wrap(value.to_owned(), theme::title_font(13.), color);
    let size = galley.size() + egui::vec2(16., 6.);
    let pill = Rect::from_min_size(rect.min + egui::vec2(right - size.x, y - size.y / 2.), size);
    painter.rect_filled(pill, size.y / 2., color.gamma_multiply(0.14));
    painter.galley(pill.center() - galley.size() / 2., galley, color);
}

fn joined<const N: usize>(parts: [&str; N]) -> String {
    parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn right_text(
    ui: &egui::Ui,
    rect: Rect,
    right: f32,
    y: f32,
    value: &str,
    size: f32,
    color: Color32,
) {
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .text(
            rect.min + Vec2::new(right, y),
            egui::Align2::RIGHT_CENTER,
            value,
            FontId::proportional(size),
            color,
        );
}

fn signed_change(value: i64) -> String {
    let sign = if value > 0 {
        "+"
    } else if value < 0 {
        "−"
    } else {
        ""
    };
    format!("{sign}{}", quotes::grouped(value.unsigned_abs()))
}

fn quote_status(quote: QuoteSnapshot, en: bool) -> &'static str {
    if !quote.supported {
        text(en, "시세 없음", "No price")
    } else if quote.loading {
        text(en, "갱신 중", "Updating")
    } else if quote.failed {
        text(en, "갱신 실패", "Refresh failed")
    } else if quote.price.is_none() {
        text(en, "조회 대기", "Pending")
    } else {
        ""
    }
}

/// Row menu in three groups: open, organize, delete.
fn row_menu(
    ui: &mut egui::Ui,
    row: &Row<'_>,
    (en, held): (bool, bool),
    (categories, tab): (&[String], Option<&str>),
    action: &mut Option<Action>,
) {
    let id = &row.stock.id;
    if ui
        .button(text(en, "종목 연구 열기", "Open company research"))
        .clicked()
    {
        *action = Some(Action::Open(id.clone()));
        ui.close_menu();
    }
    if ui.button(text(en, "리포트 보기", "View reports")).clicked() {
        *action = Some(Action::Reports(id.clone()));
        ui.close_menu();
    }
    ui.separator();
    ui.menu_button(text(en, "분류", "Category"), |ui| {
        // A company can be in several categories: each one toggles.
        let mine = stock_category::categories_on(row.stock, held);
        if ui
            .selectable_label(mine.is_empty(), uncategorized(en))
            .clicked()
        {
            if !mine.is_empty() {
                *action = Some(Action::Uncategorize(vec![id.clone()]));
            }
            ui.close_menu();
        }
        for name in categories {
            let on = stock_category::in_tab(row.stock, held, Some(name));
            let label = if on {
                format!("✓ {name}")
            } else {
                name.clone()
            };
            if ui.selectable_label(on, label).clicked() {
                *action = Some(if on {
                    Action::DropCategory(vec![id.clone()], name.clone())
                } else {
                    Action::AddCategory(vec![id.clone()], name.clone())
                });
                ui.close_menu();
            }
        }
        if categories.is_empty() {
            ui.weak(text(
                en,
                "‘＋ 분류’로 분류를 먼저 만드세요.",
                "Create one with ‘＋ Category’ first.",
            ));
        }
    });
    if ui.button(stock_form::move_label(en, held)).clicked() {
        *action = Some(Action::Move(vec![id.clone()], !held));
        ui.close_menu();
    }
    if !stock_category::on_list(row.stock, !held)
        && ui.button(stock_form::copy_label(en, !held)).clicked()
    {
        *action = Some(Action::Copy(vec![id.clone()], !held));
        ui.close_menu();
    }
    let pin = if row.pinned {
        text(en, "즐겨찾기 해제", "Remove from favorites")
    } else {
        text(en, "즐겨찾기 추가", "Add to favorites")
    };
    if ui.button(pin).clicked() {
        *action = Some(Action::Pin(id.clone()));
        ui.close_menu();
    }
    if ui
        .button(text(en, "종목 정보 편집", "Edit company"))
        .clicked()
    {
        *action = Some(Action::Edit(id.clone()));
        ui.close_menu();
    }
    ui.separator();
    if let Some(tab) = tab.filter(|t| !t.is_empty()) {
        let label = if en {
            format!("Take out of {tab}")
        } else {
            format!("{tab}에서 빼기")
        };
        if ui.button(label).clicked() {
            *action = Some(Action::DropCategory(vec![id.clone()], tab.to_owned()));
            ui.close_menu();
        }
    }
    let leaves = if stock_category::on_list(row.stock, !held)
        || stock_category::stays_without_list(row.stock)
    {
        // Still on the other list, or a listing that stays saved on no
        // list, so this only takes it off this one.
        let label = if en {
            format!("Take off {}", list_name(en, held).to_lowercase())
        } else {
            format!("{}에서 빼기", list_name(en, held))
        };
        ui.button(label).clicked()
    } else {
        deletion::button(ui, en, false).clicked()
    };
    if leaves {
        *action = Some(Action::Delete(vec![id.clone()]));
        ui.close_menu();
    }
}

/// Adds KRX listings to a list and category and returns the status
/// message with their ids. A company saved elsewhere gains this place and
/// keeps the others; one already here is left alone. New companies go to
/// the end of the user's order.
pub(crate) fn add_listings(
    a: &mut Atlas,
    held: bool,
    listings: &[Listing],
    category: &str,
) -> Option<(String, Vec<String>)> {
    let en = a.prefs.english;
    let mut changed: Vec<Stock> = Vec::new();
    for listing in listings {
        let mut stock = Stock {
            holding: held,
            category: category.to_owned(),
            ..Stock::default()
        };
        listing.fill(&mut stock);
        if let Some(id) = stock_suggest::registered_ticker(&a.stocks, &stock).map(|s| s.id.clone())
        {
            if let Some(saved) = a.stocks.iter_mut().find(|s| s.id == id) {
                if stock_category::add_place(saved, held, category)
                    && !changed.iter().any(|s| s.id == id)
                {
                    changed.push(saved.clone());
                }
            }
            continue;
        }
        a.stocks.push(stock.clone());
        changed.push(stock);
    }
    let place = place(en, held, category);
    let message = match (changed.as_slice(), en) {
        ([], _) => return None,
        ([one], false) => format!(
            "{} {place}에 추가했습니다",
            stock_form::particle(&one.name, "을", "를")
        ),
        ([one], true) => format!("Added {} to {place}", one.name),
        (many, false) => format!("종목 {}개를 {place}에 추가했습니다", many.len()),
        (many, true) => format!("Added {} companies to {place}", many.len()),
    };
    let ids = changed.iter().map(|stock| stock.id.clone()).collect();
    a.send(Command::Stocks(changed, message.clone()));
    Some((message, ids))
}

fn apply(
    a: &mut Atlas,
    ctx: &egui::Context,
    held: bool,
    action: Action,
    view: &mut View,
    session: &mut Session,
) {
    match action {
        Action::Open(id) => workspace::open_stock(a, &id),
        Action::Reports(id) => {
            // Company reports live on the company's report tab.
            workspace::open_stock(a, &id);
            crate::research_view::select_company_tab(a, crate::stock_reports::TAB);
        }
        Action::Pin(id) => {
            if let Some(index) = a.prefs.pinned.iter().position(|s| s == &id) {
                a.prefs.pinned.remove(index);
            } else {
                a.prefs.pinned.push(id);
            }
            a.persist();
        }
        Action::Edit(id) => {
            if let Some(stock) = a.stocks.iter().find(|s| s.id == id && !s.deleted).cloned() {
                stock_form::edit(a, &stock);
            }
        }
        Action::Move(ids, to) => {
            stock_category::move_lists(a, &ids, to);
            session.chosen.retain(|id| !ids.contains(id));
            session.notice = None;
        }
        Action::Copy(ids, to) => {
            stock_category::copy_lists(a, &ids, to);
            session.chosen.clear();
            session.notice = None;
        }
        Action::AddCategory(ids, category) => {
            stock_category::add_category(a, &ids, held, &category);
            session.chosen.clear();
            session.notice = None;
        }
        Action::DropCategory(ids, category) => {
            let undo = stock_category::drop_category_of(a, &ids, held, &category);
            session.chosen.clear();
            session.notice = undo.map(|(message, before)| Notice::Removed(message, before));
        }
        Action::Uncategorize(ids) => {
            stock_category::uncategorize_all(a, &ids, held);
            session.chosen.clear();
            session.notice = None;
        }
        Action::Delete(ids) => {
            // Off this list at once; a company with no other list goes to
            // the trash after the usual question.
            let (undo, last) = stock_category::leave_list(a, &ids, held);
            session.notice = undo.map(|(message, before)| Notice::Removed(message, before));
            session.chosen.retain(|id| !ids.contains(id));
            if let [id] = last.as_slice() {
                if let Some(stock) = a.stocks.iter().find(|s| &s.id == id).cloned() {
                    deletion::stock(a, &stock);
                }
            } else if !last.is_empty() {
                deletion::stocks(a, last);
            }
        }
        Action::Add(listings, clear) => {
            let target = session.target.clone();
            if let Some((message, ids)) = add_listings(a, held, &listings, &target) {
                session.notice = Some(Notice::Added(message));
                // The new row lights up at the end of the list; the page
                // stays put so the field and its results stay in reach.
                if let Some(last) = ids.last() {
                    session.flash = Some((last.clone(), ctx.input(|input| input.time)));
                }
            }
            if clear {
                session.query.clear();
                session.open = false;
            }
            session.focus = true;
        }
        Action::Locate(id) => {
            if let Some(stock) = a.stocks.iter().find(|s| s.id == id && !s.deleted) {
                if stock_category::on_list(stock, held) {
                    if !stock_category::in_tab(stock, held, view.category.as_deref()) {
                        view.category = None;
                    }
                    session.reveal = Some(id.clone());
                    session.flash = Some((id.clone(), ctx.input(|input| input.time)));
                }
                session.notice = Some(Notice::Found(id));
            }
            session.query.clear();
            session.open = false;
            session.focus = true;
        }
        Action::Remove(id) => {
            let ids = vec![id.clone()];
            match view.category.clone().filter(|c| !c.is_empty()) {
                Some(tab) => {
                    let undo = stock_category::drop_category_of(a, &ids, held, &tab);
                    session.notice = undo.map(|(message, before)| Notice::Removed(message, before));
                }
                None => {
                    let (undo, last) = stock_category::leave_list(a, &ids, held);
                    session.notice = undo.map(|(message, before)| Notice::Removed(message, before));
                    // Its last list: to the trash, with the undo in the status bar.
                    if !last.is_empty() && deletion::stocks_now(a, last) {
                        session.notice = None;
                    }
                }
            }
            session.chosen.remove(&id);
        }
        Action::Undo(before) => {
            for stock in &before {
                if let Some(saved) = a.stocks.iter_mut().find(|s| s.id == stock.id) {
                    saved.clone_from(stock);
                }
            }
            let message = text(a.prefs.english, "되돌렸습니다", "Undone").to_owned();
            a.send(Command::Stocks(before, message));
            session.notice = None;
        }
        Action::Reorder { id, before, after } => {
            let ids = ordered_ids(&a.stocks, &a.prefs.layout.stock_order);
            a.prefs.layout.stock_order = reordered(ids, &id, before.as_deref(), after.as_deref());
            a.persist();
        }
        Action::Manual => stock_form::add_manual(a, ctx, held, &session.target),
        Action::Browse => ctx.data_mut(|data| {
            data.insert_temp(
                browse_id(held),
                Browse {
                    open: true,
                    target: session.target.clone(),
                    ..Browse::default()
                },
            );
        }),
        Action::CreateCategory(name) => match stock_category::create(a, &name) {
            Ok(name) => {
                view.category = Some(name.clone());
                session.target = name;
                session.tab_error = None;
            }
            Err(error) => a.status = error,
        },
        Action::RenameCategory(old, new) => match stock_category::rename(a, &old, &new) {
            Ok(new) => {
                if view.category.as_deref() == Some(old.as_str()) {
                    view.category = Some(new.clone());
                }
                if session.target == old {
                    session.target.clone_from(&new);
                }
                session.tab_error = None;
            }
            Err(error) => a.status = error,
        },
        Action::RemoveCategory(name) => {
            stock_category::remove(a, &name);
            if view.category.as_deref() == Some(name.as_str()) {
                view.category = None;
            }
            if session.target == name {
                session.target.clear();
            }
        }
        Action::ShiftCategory(name, step) => stock_category::shift(a, &name, step),
        Action::MoveCategory(name, index) => stock_category::move_to(a, &name, index),
    }
}

/// The browse-by-industry dialog's state while it is open.
#[derive(Clone, Default)]
struct Browse {
    open: bool,
    filter: String,
    industry: String,
    picked: BTreeSet<String>,
    target: String,
}

fn browse_dialog(
    a: &mut Atlas,
    ctx: &egui::Context,
    held: bool,
    categories: &[String],
    session: &mut Session,
) {
    let id = browse_id(held);
    let Some(mut state) = ctx
        .data(|data| data.get_temp::<Browse>(id))
        .filter(|state| state.open)
    else {
        return;
    };
    let en = a.prefs.english;
    let catalog = a
        .kind_catalog
        .get_or_insert_with(|| crate::kind_catalog::Catalog::open(&a.root));
    catalog.update(ctx);
    let mut groups: BTreeMap<String, Vec<&Listing>> = BTreeMap::new();
    for row in &catalog.listings {
        let industry = row.industry.trim();
        let industry = if industry.is_empty() {
            text(en, "기타", "Other")
        } else {
            industry
        };
        groups.entry(industry.to_owned()).or_default().push(row);
    }
    for rows in groups.values_mut() {
        rows.sort_by(|left, right| left.name.cmp(&right.name));
    }
    let saved = |listing: &Listing| {
        let probe = Stock {
            ticker: listing.ticker.clone(),
            ..Stock::default()
        };
        stock_suggest::registered_ticker(&a.stocks, &probe)
    };
    let screen = ctx.screen_rect();
    let width = (screen.width() - 48.).min(700.);
    let height = (screen.height() - 290.).clamp(150., 360.);
    let mut add = false;
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::new("company-browse")).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(theme::headline(
            text(en, "업종별로 고르기", "Browse by industry"),
            22.,
        ));
        ui.weak(if en {
            format!(
                "Pick an industry, tick the companies and add them to {} at once.",
                list_name(en, held).to_lowercase()
            )
        } else {
            format!(
                "업종을 고르고 종목에 체크한 뒤 {}에 한 번에 담습니다.",
                list_name(en, held)
            )
        });
        ui.add_space(8.);
        let side = (width * 0.38).clamp(180., 260.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(side, height + 34.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(side);
                    ui.set_height(height + 34.);
                    let filter = ui.add(
                        crate::theme::field(&mut state.filter)
                            .hint_text(text(en, "업종 검색 (예: 반도체)", "Search industries"))
                            .desired_width(side),
                    );
                    crate::ui_audit::mark(ui, &filter, "industry-search", "text");
                    let needle = state.filter.trim().to_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt("company-browse-industries")
                        .max_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let mut shown = 0;
                            for (industry, rows) in &groups {
                                if !needle.is_empty() && !industry.to_lowercase().contains(&needle)
                                {
                                    continue;
                                }
                                shown += 1;
                                let on = &state.industry == industry;
                                let label = format!("{industry}  {}", rows.len());
                                let response = ui.add(
                                    egui::Button::new(&label)
                                        .frame(on)
                                        .selected(on)
                                        .corner_radius(crate::theme::RADIUS_CONTROL)
                                        .truncate()
                                        .min_size(egui::vec2(side - 14., 24.)),
                                );
                                crate::ui_audit::mark(ui, &response, industry, "option");
                                if response.on_hover_text(&label).clicked() {
                                    state.industry.clone_from(industry);
                                }
                            }
                            if shown == 0 {
                                ui.weak(text(en, "맞는 업종이 없습니다", "No matching industry"));
                            }
                        });
                },
            );
            ui.add_space(10.);
            let right = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(right, height + 34.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(right);
                    ui.set_height(height + 34.);
                    let Some(rows) = groups.get(&state.industry) else {
                        ui.add_space(8.);
                        ui.weak(text(
                            en,
                            "왼쪽에서 업종을 고르면 그 업종의 상장사가 보입니다.",
                            "Pick an industry on the left to see its listed companies.",
                        ));
                        return;
                    };
                    let open: Vec<&Listing> = rows
                        .iter()
                        .copied()
                        .filter(|r| {
                            !saved(r)
                                .is_some_and(|s| stock_category::present(s, held, &state.target))
                        })
                        .collect();
                    ui.horizontal(|ui| {
                        ui.label(theme::headline(&state.industry, 15.));
                        let all = !open.is_empty()
                            && open.iter().all(|r| state.picked.contains(&r.ticker));
                        let mut every = all;
                        if !open.is_empty()
                            && crate::theme::check(ui, &mut every, text(en, "모두", "All"))
                                .changed()
                        {
                            for row in &open {
                                if every {
                                    state.picked.insert(row.ticker.clone());
                                } else {
                                    state.picked.remove(&row.ticker);
                                }
                            }
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt(("company-browse-rows", &state.industry))
                        .max_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for row in rows {
                                let facts = joined([row.ticker.as_str(), row.exchange.as_str()]);
                                match saved(row) {
                                    Some(stock)
                                        if stock_category::present(stock, held, &state.target) =>
                                    {
                                        ui.add_enabled(
                                            false,
                                            crate::theme::Check::new(
                                                &mut true,
                                                format!(
                                                    "{}  {facts} · {}",
                                                    row.name,
                                                    stock_category::summary(stock, en)
                                                ),
                                            ),
                                        );
                                    }
                                    other => {
                                        // A company saved elsewhere can go here too.
                                        let label = match other {
                                            Some(stock) => format!(
                                                "{}  {facts} · {}",
                                                row.name,
                                                if en {
                                                    format!(
                                                        "on {}",
                                                        stock_category::summary(stock, en)
                                                    )
                                                } else {
                                                    format!(
                                                        "{}에 있음",
                                                        stock_category::summary(stock, en)
                                                    )
                                                }
                                            ),
                                            None => format!("{}  {facts}", row.name),
                                        };
                                        let mut on = state.picked.contains(&row.ticker);
                                        let check = crate::theme::check(ui, &mut on, label);
                                        crate::ui_audit::mark(ui, &check, &row.name, "checkbox");
                                        if check.changed() {
                                            if on {
                                                state.picked.insert(row.ticker.clone());
                                            } else {
                                                state.picked.remove(&row.ticker);
                                            }
                                        }
                                    }
                                }
                            }
                        });
                },
            );
        });
        ui.add_space(4.);
        page_kit::rule(ui);
        ui.horizontal_wrapped(|ui| {
            ui.weak(if en {
                format!("{} selected", state.picked.len())
            } else {
                format!("{}개 선택", state.picked.len())
            });
            if !categories.is_empty() {
                ui.weak(text(en, "담을 분류", "Add to"));
                stock_category::picker(
                    ui,
                    "company-browse-target",
                    &mut state.target,
                    categories,
                    en,
                    130.,
                );
            }
            let label = if en {
                format!(
                    "Add {} to {}",
                    state.picked.len(),
                    list_name(en, held).to_lowercase()
                )
            } else {
                format!("{}에 {}개 추가", list_name(en, held), state.picked.len())
            };
            let button =
                ui.add_enabled(!state.picked.is_empty(), theme::primary_button(ui, &label));
            crate::ui_audit::mark(ui, &button, "선택 종목 추가", "button");
            add = button.clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.button(text(en, "닫기", "Close")).clicked();
            });
        });
    });
    if add {
        let listings: Vec<Listing> = catalog
            .listings
            .iter()
            .filter(|row| state.picked.contains(&row.ticker))
            .cloned()
            .collect();
        let target = state.target.clone();
        if let Some((message, ids)) = add_listings(a, held, &listings, &target) {
            session.notice = Some(Notice::Added(message));
            session.reveal = ids.last().cloned();
        }
        close = true;
    }
    if close || modal.should_close() {
        ctx.data_mut(|data| data.remove::<Browse>(id));
    } else {
        ctx.data_mut(|data| data.insert_temp(id, state));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_in_place_name_adds_renames_or_says_why_not() {
        let categories = ["반도체", "2차전지"].map(String::from).to_vec();
        let end = |of: Option<&str>, typed: &str, end: EditEnd| {
            let mut session = Session {
                tab_edit: Some(TabEdit {
                    of: of.map(String::from),
                    text: typed.into(),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let mut action = None;
            finish_edit(&mut session, &categories, false, end, &mut action);
            let open = session.tab_edit.map(|edit| edit.error.unwrap_or_default());
            let action = match action {
                Some(Action::CreateCategory(name)) => format!("create {name}"),
                Some(Action::RenameCategory(old, new)) => format!("rename {old} {new}"),
                Some(_) => "other".into(),
                None => String::new(),
            };
            (action, open, session.tab_error)
        };
        assert_eq!(
            end(None, " 배당주 ", EditEnd::Enter),
            ("create 배당주".into(), None, None)
        );
        assert_eq!(
            end(None, "배당주", EditEnd::Away),
            ("create 배당주".into(), None, None)
        );
        // Nothing typed, or Esc, puts the tabs back as they were.
        assert_eq!(end(None, "  ", EditEnd::Enter), (String::new(), None, None));
        assert_eq!(
            end(None, "배당주", EditEnd::Escape),
            (String::new(), None, None)
        );
        assert_eq!(
            end(Some("반도체"), "반도체", EditEnd::Enter),
            (String::new(), None, None)
        );
        assert_eq!(
            end(Some("반도체"), "AI 반도체", EditEnd::Enter),
            ("rename 반도체 AI 반도체".into(), None, None)
        );
        // A taken name keeps the field open on Enter and drops it on a click away.
        let (action, open, error) = end(None, "2차전지", EditEnd::Enter);
        assert!(action.is_empty() && open.is_some_and(|why| !why.is_empty()) && error.is_none());
        let (action, open, error) = end(Some("반도체"), "2차전지", EditEnd::Away);
        assert!(action.is_empty() && open.is_none() && error.is_some());
    }

    #[test]
    fn the_rename_field_opens_with_the_name_selected() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let id = egui::Id::new("rename-test-field");
        let mut edit = TabEdit {
            of: Some("2차전지".into()),
            text: "2차전지".into(),
            start: true,
            ..Default::default()
        };
        let frame = |edit: &mut TabEdit, events: Vec<egui::Event>| {
            let mut end = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        end = name_field(ui, id, edit, false, false).1;
                    });
                },
            );
            end
        };
        assert_eq!(frame(&mut edit, vec![]), None);
        assert_eq!(frame(&mut edit, vec![]), None);
        assert!(ctx.memory(|memory| memory.has_focus(id)));
        // Typing replaces the whole name.
        assert_eq!(
            frame(&mut edit, vec![egui::Event::Text("배터리".into())]),
            None
        );
        assert_eq!(edit.text, "배터리");
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(frame(&mut edit, vec![escape]), Some(EditEnd::Escape));
    }

    #[test]
    fn a_dragged_tab_lands_on_the_side_of_the_nearest_tab() {
        let tab = |x: f32, y: f32| Rect::from_min_size(egui::pos2(x, y), egui::vec2(80., 28.));
        // Two tabs on the first row, one wrapped to the second.
        let placed = [tab(0., 0.), tab(90., 0.), tab(0., 40.)];
        let gap = |x, y| tab_slot(&placed, egui::pos2(x, y)).map(|(gap, ..)| gap);
        assert_eq!(gap(10., 14.), Some(0));
        assert_eq!(gap(70., 14.), Some(1));
        assert_eq!(gap(100., 14.), Some(1));
        assert_eq!(gap(300., 14.), Some(2));
        assert_eq!(gap(20., 50.), Some(2));
        assert_eq!(gap(75., 54.), Some(3));
        assert_eq!(tab_slot(&[], egui::pos2(0., 0.)), None);
    }

    #[test]
    fn header_clicks_sort_reverse_then_return_to_the_users_order() {
        let mut view = View::default();
        assert!(view.column.is_none());
        view.set_sort(Sort::Change);
        assert!(view.column == Some(Sort::Change) && view.descending);
        view.set_sort(Sort::Change);
        assert!(view.column == Some(Sort::Change) && !view.descending);
        view.set_sort(Sort::Change);
        assert!(view.column.is_none());
        view.set_sort(Sort::Company);
        assert!(view.column == Some(Sort::Company) && !view.descending);
        view.set_sort(Sort::Price);
        assert!(view.column == Some(Sort::Price) && view.descending);
    }

    #[test]
    fn the_users_order_keeps_dragged_places_then_the_order_added() {
        let stock = |id: &str, name: &str, created: &str, deleted: bool| Stock {
            id: id.into(),
            name: name.into(),
            created: created.into(),
            deleted,
            ..Stock::default()
        };
        let stocks = vec![
            stock("a", "가", "2026-01-03", false),
            stock("b", "나", "2026-01-01", false),
            stock("c", "다", "2026-01-02", false),
            stock("x", "삭제", "2026-01-01", true),
        ];
        // Nothing dragged yet: the order they were added.
        assert_eq!(ordered_ids(&stocks, &[]), ["b", "c", "a"]);
        // Dragged ones first, unknown ids skipped, the rest by date.
        let order = vec!["a".to_owned(), "gone".to_owned()];
        assert_eq!(ordered_ids(&stocks, &order), ["a", "b", "c"]);
        let ids = ordered_ids(&stocks, &[]);
        assert_eq!(
            reordered(ids.clone(), "a", Some("b"), None),
            ["a", "b", "c"]
        );
        assert_eq!(
            reordered(ids.clone(), "b", None, Some("a")),
            ["c", "a", "b"]
        );
        assert_eq!(
            reordered(ids.clone(), "b", Some("missing"), Some("c")),
            ["c", "b", "a"]
        );
        assert_eq!(reordered(ids, "c", None, None), ["b", "a", "c"]);
    }

    #[test]
    fn tabs_follow_each_list_and_a_company_saved_elsewhere_can_be_added_here() {
        use stock_category::in_tab;
        // SK하이닉스 on the watchlist in 반도체 and on holdings uncategorized.
        let mut chip = Stock {
            ticker: "000660".into(),
            category: "반도체".into(),
            ..Stock::default()
        };
        stock_category::add_place(&mut chip, true, "");
        let loose = Stock {
            ticker: "005930".into(),
            ..Stock::default()
        };
        assert!(in_tab(&chip, false, Some("반도체")) && in_tab(&chip, true, Some("")));
        assert!(!in_tab(&chip, true, Some("반도체")) && !in_tab(&chip, false, Some("")));
        assert!(in_tab(&loose, false, None) && !in_tab(&loose, true, None));
        let stocks = [chip, loose];
        let listing = |ticker: &str| Listing {
            name: String::new(),
            ticker: ticker.into(),
            exchange: "KOSPI".into(),
            industry: String::new(),
        };
        let here = |ticker: &str, held: bool, category: &str| match saved(
            &stocks,
            &listing(ticker),
            held,
            category,
        ) {
            Saved::New => "new",
            Saved::Here(_) => "here",
            Saved::Elsewhere(_) => "elsewhere",
        };
        assert_eq!(here("000660", false, "반도체"), "here");
        assert_eq!(here("000660", false, ""), "here");
        assert_eq!(here("000660", false, "AI"), "elsewhere");
        assert_eq!(here("000660", true, "반도체"), "elsewhere");
        assert_eq!(here("005930", true, ""), "elsewhere");
        assert_eq!(here("035420", false, ""), "new");
    }

    #[test]
    fn columns_keep_the_name_wide_and_drop_the_category_when_narrow() {
        let wide = Columns::new(1000., true, false, true);
        assert!(wide.category.is_some());
        assert!(wide.weight_right.is_some());
        assert!(wide.name_right - wide.name_x >= 200.);
        let narrow = Columns::new(600., false, true, true);
        assert!(narrow.category.is_none());
        assert!(narrow.weight_right.is_none());
        assert!(narrow.price_right < narrow.change_right);
        assert!(narrow.name_right - narrow.name_x >= 200.);
    }

    #[test]
    fn saved_views_from_older_versions_still_load() {
        let old = r#"{"sort":"Price","descending":true,"query":"삼성","pinned_only":true,"selected":"x","hide_preview":true}"#;
        let view: View = serde_json::from_str(old).unwrap();
        // The old sort is dropped: lists open in the user's own order.
        assert!(view.column.is_none() && view.category.is_none());
        let saved = r#"{"column":"Change","descending":true,"category":"반도체"}"#;
        let view: View = serde_json::from_str(saved).unwrap();
        assert!(view.column == Some(Sort::Change) && view.category.as_deref() == Some("반도체"));
    }

    #[test]
    fn quote_sorts_keep_missing_values_last_and_do_not_rank_old_moves() {
        let stocks: Vec<_> = ["현재", "과거", "누락"]
            .into_iter()
            .map(|name| Stock {
                name: name.to_owned(),
                ..Stock::default()
            })
            .collect();
        let quotes = [
            QuoteSnapshot {
                day: "2026-11-27".parse().ok(),
                price: Some(1000),
                percent: Some(-2.),
                ..Default::default()
            },
            QuoteSnapshot {
                day: "2026-11-26".parse().ok(),
                price: Some(1800),
                percent: Some(8.),
                ..Default::default()
            },
            QuoteSnapshot::default(),
        ];
        let mut rows: Vec<_> = stocks
            .iter()
            .zip(quotes)
            .map(|(stock, quote)| Row {
                stock,
                quote,
                weight: None,
                pinned: false,
            })
            .collect();
        sort_rows(&mut rows, Sort::Change, true);
        assert_eq!(rows[0].stock.name, "현재");
        sort_rows(&mut rows, Sort::Price, true);
        assert_eq!(rows[0].stock.name, "과거");
        assert_eq!(rows[2].stock.name, "누락");
        sort_rows(&mut rows, Sort::Price, false);
        assert_eq!(rows[0].stock.name, "현재");
        assert_eq!(rows[2].stock.name, "누락");
    }
}

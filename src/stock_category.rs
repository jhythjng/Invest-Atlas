//! 관심 종목 · 보유 종목을 묶는 사용자 분류와 종목이 담긴 곳.
//!
//! 한 종목은 관심 종목과 보유 종목 양쪽에, 한 목록 안에서도 여러 분류에
//! 함께 담길 수 있다. 담긴 곳(목록 × 분류)은 종목의 `holding` · `category`와
//! `also`에 저장하고, 탭 순서와 아직 종목이 없는 분류는 화면 설정
//! (`stock_categories`)에 둔다. 분류를 지우거나 분류에서 빼도 종목은 그
//! 목록에 미분류로 남는다.
use crate::{
    app::{Atlas, Command},
    domain::{Place, Stock},
    stock_form::{particle, toward},
};

/// Longest category name, in characters.
pub(crate) const MAX_NAME: usize = 20;

fn text<'a>(en: bool, ko: &'a str, en_text: &'a str) -> &'a str {
    if en {
        en_text
    } else {
        ko
    }
}

/// Category name with surrounding and repeated spaces removed.
pub(crate) fn normalize(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

/// Category names in tab order: the saved order first, then names found on
/// companies that the order does not list yet (from a backup or an older
/// version), alphabetically.
pub(crate) fn ordered(saved: &[String], stocks: &[Stock]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in saved {
        let name = normalize(name);
        if !name.is_empty() && !names.iter().any(|known| same(known, &name)) {
            names.push(name);
        }
    }
    let mut found: Vec<String> = Vec::new();
    for place in stocks.iter().filter(|s| !s.deleted).flat_map(places) {
        let name = normalize(&place.category);
        if !name.is_empty() && !names.iter().chain(&found).any(|known| same(known, &name)) {
            found.push(name);
        }
    }
    found.sort();
    names.extend(found);
    names
}

pub(crate) fn names(a: &Atlas) -> Vec<String> {
    ordered(&a.prefs.layout.stock_categories, &a.stocks)
}

/// Every list and category the company shows in, holdings first. A
/// company on no list has none.
pub(crate) fn places(stock: &Stock) -> Vec<Place> {
    if stock.unlisted {
        return Vec::new();
    }
    std::iter::once(Place {
        holding: stock.holding,
        category: stock.category.clone(),
    })
    .chain(stock.also.iter().cloned())
    .collect()
}

/// Stores `places` tidied: names normalized, no place twice, no
/// uncategorized place on a list that has a category, and holdings first
/// so `holding` says whether the company is held at all. Returns whether
/// the company changed. An empty list changes nothing: a company with no
/// place left is unlisted (`unlist`) or goes to the trash instead.
pub(crate) fn set_places(stock: &mut Stock, places: Vec<Place>) -> bool {
    let mut tidy: Vec<Place> = Vec::new();
    for place in places {
        let place = Place {
            holding: place.holding,
            category: normalize(&place.category),
        };
        if !tidy
            .iter()
            .any(|p| p.holding == place.holding && same(&p.category, &place.category))
        {
            tidy.push(place);
        }
    }
    let named = |held: bool| {
        tidy.iter()
            .any(|p| p.holding == held && !p.category.is_empty())
    };
    let named = [named(false), named(true)];
    tidy.retain(|p| !p.category.is_empty() || !named[usize::from(p.holding)]);
    tidy.sort_by_key(|p| !p.holding);
    let Some(first) = tidy.first().cloned() else {
        return false;
    };
    let also = tidy.split_off(1);
    let changed = stock.unlisted
        || stock.holding != first.holding
        || stock.category != first.category
        || stock.also != also;
    stock.unlisted = false;
    stock.holding = first.holding;
    stock.category = first.category;
    stock.also = also;
    changed
}

/// Takes the company off every list, keeping it and its research. Returns
/// whether it changed.
pub(crate) fn unlist(stock: &mut Stock) -> bool {
    if stock.unlisted {
        return false;
    }
    stock.unlisted = true;
    stock.holding = false;
    stock.category.clear();
    stock.also.clear();
    true
}

/// Whether the company stays saved when it leaves its last list: a KRX
/// listing can always be found again under 테마 → 전체 종목. Others go to
/// the trash as before.
pub(crate) fn stays_without_list(stock: &Stock) -> bool {
    let ticker = stock.ticker.trim();
    crate::stock_suggest::domestic(stock)
        && ticker.len() == 6
        && ticker.as_bytes()[0].is_ascii_digit()
        && ticker
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

/// Whether the company is on holdings (`true`) or the watchlist.
pub(crate) fn on_list(stock: &Stock, held: bool) -> bool {
    !stock.unlisted && (stock.holding == held || stock.also.iter().any(|p| p.holding == held))
}

/// The named categories the company has on one list, in the order given.
pub(crate) fn categories_on(stock: &Stock, held: bool) -> Vec<String> {
    places(stock)
        .into_iter()
        .filter(|p| p.holding == held)
        .map(|p| normalize(&p.category))
        .filter(|name| !name.is_empty())
        .collect()
}

/// Whether a company shows under a list's tab: `None` is All, `""` is
/// Uncategorized.
pub(crate) fn in_tab(stock: &Stock, held: bool, tab: Option<&str>) -> bool {
    match tab {
        None => on_list(stock, held),
        Some(category) if category.trim().is_empty() => {
            on_list(stock, held) && categories_on(stock, held).is_empty()
        }
        Some(category) => categories_on(stock, held)
            .iter()
            .any(|name| same(name, category)),
    }
}

/// Whether adding the company to `category` on a list would change
/// nothing: it has that category there, or for `""` it is on the list.
pub(crate) fn present(stock: &Stock, held: bool, category: &str) -> bool {
    if category.trim().is_empty() {
        on_list(stock, held)
    } else {
        in_tab(stock, held, Some(category))
    }
}

/// Adds the company to `category` on a list (`""` puts it there
/// uncategorized), keeping every other place.
pub(crate) fn add_place(stock: &mut Stock, held: bool, category: &str) -> bool {
    if present(stock, held, category) {
        return false;
    }
    let mut all = places(stock);
    all.push(Place {
        holding: held,
        category: category.to_owned(),
    });
    set_places(stock, all)
}

/// Takes a category off a list; with none left the company stays on the
/// list uncategorized.
pub(crate) fn drop_category(stock: &mut Stock, held: bool, category: &str) -> bool {
    let mut all = places(stock);
    let before = all.len();
    all.retain(|p| !(p.holding == held && same(&p.category, category)));
    if all.len() == before {
        return false;
    }
    if !all.iter().any(|p| p.holding == held) {
        all.push(Place {
            holding: held,
            category: String::new(),
        });
    }
    set_places(stock, all)
}

/// Clears the categories on a list, leaving the company there
/// uncategorized.
pub(crate) fn uncategorize(stock: &mut Stock, held: bool) -> bool {
    if !on_list(stock, held) {
        return false;
    }
    let mut all: Vec<Place> = places(stock)
        .into_iter()
        .filter(|p| p.holding != held)
        .collect();
    all.push(Place {
        holding: held,
        category: String::new(),
    });
    set_places(stock, all)
}

/// The places left after taking the company off a list, or `None` when
/// that list was its last.
pub(crate) fn without_list(stock: &Stock, held: bool) -> Option<Vec<Place>> {
    let rest: Vec<Place> = places(stock)
        .into_iter()
        .filter(|p| p.holding != held)
        .collect();
    (!rest.is_empty()).then_some(rest)
}

/// Moves the company from the other list to `to`, categories included.
pub(crate) fn move_list(stock: &mut Stock, to: bool) -> bool {
    if !on_list(stock, !to) {
        return false;
    }
    let all = places(stock)
        .into_iter()
        .map(|p| Place { holding: to, ..p })
        .collect();
    set_places(stock, all)
}

/// Adds the company to `to` as well, with the categories it has on the
/// other list.
pub(crate) fn copy_list(stock: &mut Stock, to: bool) -> bool {
    if on_list(stock, to) {
        return false;
    }
    let mut all = places(stock);
    let copies: Vec<Place> = all
        .iter()
        .filter(|p| p.holding != to)
        .map(|p| Place {
            holding: to,
            category: p.category.clone(),
        })
        .collect();
    all.extend(copies);
    set_places(stock, all)
}

fn list_label(en: bool, held: bool) -> &'static str {
    match (held, en) {
        (true, false) => "보유 종목",
        (true, true) => "Holdings",
        (false, false) => "관심 종목",
        (false, true) => "Watchlist",
    }
}

/// One list with its categories, e.g. "관심 종목 · 반도체 · AI".
pub(crate) fn place_label(en: bool, held: bool, categories: &[String]) -> String {
    std::iter::once(list_label(en, held).to_owned())
        .chain(categories.iter().cloned())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Where the company is, e.g. "보유 종목, 관심 종목 · 반도체".
pub(crate) fn summary(stock: &Stock, en: bool) -> String {
    if stock.unlisted {
        return text(en, "목록 밖", "no list").to_owned();
    }
    [true, false]
        .into_iter()
        .filter(|&held| on_list(stock, held))
        .map(|held| place_label(en, held, &categories_on(stock, held)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Checks a new category name against the existing ones.
pub(crate) fn validate(existing: &[String], name: &str, en: bool) -> Result<String, String> {
    let name = normalize(name);
    if name.is_empty() {
        return Err(text(en, "분류 이름을 입력하세요", "Enter a category name").into());
    }
    if name.chars().count() > MAX_NAME {
        return Err(if en {
            format!("Keep it within {MAX_NAME} characters")
        } else {
            format!("{MAX_NAME}자 이내로 입력하세요")
        });
    }
    if ["전체", "미분류", "all", "uncategorized"]
        .iter()
        .any(|reserved| same(reserved, &name))
    {
        return Err(text(
            en,
            "‘전체’와 ‘미분류’는 분류 이름으로 쓸 수 없습니다",
            "‘All’ and ‘Uncategorized’ are reserved",
        )
        .into());
    }
    if existing.iter().any(|known| same(known, &name)) {
        return Err(text(
            en,
            "같은 이름의 분류가 있습니다",
            "That category already exists",
        )
        .into());
    }
    Ok(name)
}

/// Adds an empty category at the end of the tabs.
pub(crate) fn create(a: &mut Atlas, name: &str) -> Result<String, String> {
    let mut names = names(a);
    let name = validate(&names, name, a.prefs.english)?;
    names.push(name.clone());
    a.prefs.layout.stock_categories = names;
    a.persist();
    a.status = if a.prefs.english {
        format!("Added category {name}")
    } else {
        format!("{name} 분류를 만들었습니다")
    };
    Ok(name)
}

/// Renames a category on every company in it, the trashed ones included,
/// so a restored company comes back to the renamed category.
pub(crate) fn rename(a: &mut Atlas, old: &str, new: &str) -> Result<String, String> {
    let mut names = names(a);
    let others: Vec<String> = names.iter().filter(|n| !same(n, old)).cloned().collect();
    let new = validate(&others, new, a.prefs.english)?;
    for name in &mut names {
        if same(name, old) {
            name.clone_from(&new);
        }
    }
    a.prefs.layout.stock_categories = names;
    a.persist();
    crate::article_topics::category_changed(a, old, Some(new.clone()));
    let message = if a.prefs.english {
        format!("Renamed {old} to {new}")
    } else {
        format!("{old} 분류 이름을 {} 바꿨습니다", toward(&new))
    };
    let changed = rewrite_all(a, |stock| {
        let all = places(stock)
            .into_iter()
            .map(|p| {
                if same(&p.category, old) {
                    Place {
                        category: new.clone(),
                        ..p
                    }
                } else {
                    p
                }
            })
            .collect();
        set_places(stock, all)
    });
    if changed.is_empty() {
        a.status = message;
    } else {
        a.send(Command::Stocks(changed, message));
    }
    Ok(new)
}

/// Removes a category; its companies stay on their list, uncategorized.
pub(crate) fn remove(a: &mut Atlas, name: &str) {
    let mut names = names(a);
    names.retain(|n| !same(n, name));
    a.prefs.layout.stock_categories = names;
    a.persist();
    crate::article_topics::category_changed(a, name, None);
    let changed = rewrite_all(a, |stock| {
        let held = drop_category(stock, true, name);
        let watched = drop_category(stock, false, name);
        held || watched
    });
    let en = a.prefs.english;
    let message = match (changed.iter().filter(|s| !s.deleted).count(), en) {
        (0, false) => format!("{name} 분류를 지웠습니다"),
        (0, true) => format!("Removed category {name}"),
        (count, false) => format!("{name} 분류를 지웠습니다. 종목 {count}개는 미분류로 남았습니다"),
        (count, true) => {
            format!("Removed category {name}; {count} companies are now uncategorized")
        }
    };
    if changed.is_empty() {
        a.status = message;
    } else {
        a.send(Command::Stocks(changed, message));
    }
}

/// Moves a category one place left (`-1`) or right (`1`) among the tabs.
pub(crate) fn shift(a: &mut Atlas, name: &str, step: isize) {
    let mut names = names(a);
    let Some(index) = names.iter().position(|n| same(n, name)) else {
        return;
    };
    let target = index as isize + step;
    if target < 0 || target as usize >= names.len() {
        return;
    }
    names.swap(index, target as usize);
    a.prefs.layout.stock_categories = names;
    a.persist();
}

/// Puts a dragged category at `index` among the tabs, counted after it has
/// left its old place.
pub(crate) fn move_to(a: &mut Atlas, name: &str, index: usize) {
    let Some(names) = moved(names(a), name, index) else {
        return;
    };
    let place = names.iter().position(|n| same(n, name)).unwrap_or(0) + 1;
    a.prefs.layout.stock_categories = names;
    a.persist();
    a.status = if a.prefs.english {
        format!("Moved category {name} to place {place}")
    } else {
        format!("{name} 분류를 {place}번째로 옮겼습니다")
    };
}

/// `names` with `name` moved to `index`, or `None` when nothing changes.
fn moved(mut names: Vec<String>, name: &str, index: usize) -> Option<Vec<String>> {
    let from = names.iter().position(|n| same(n, name))?;
    let item = names.remove(from);
    let to = index.min(names.len());
    names.insert(to, item);
    (to != from).then_some(names)
}

/// Applies `change` to every company, the trashed ones included so a
/// restored company comes back as renamed, and returns the changed ones.
fn rewrite_all(a: &mut Atlas, change: impl Fn(&mut Stock) -> bool) -> Vec<Stock> {
    let mut changed = Vec::new();
    for stock in &mut a.stocks {
        if change(stock) {
            changed.push(stock.clone());
        }
    }
    changed
}

/// Applies `change` in memory at once to the given companies that are not
/// in the trash. Returns them as they were and as they are now.
fn rewrite(
    a: &mut Atlas,
    ids: &[String],
    change: impl Fn(&mut Stock) -> bool,
) -> (Vec<Stock>, Vec<Stock>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for stock in a
        .stocks
        .iter_mut()
        .filter(|s| ids.contains(&s.id) && !s.deleted)
    {
        let was = stock.clone();
        if change(stock) {
            before.push(was);
            after.push(stock.clone());
        }
    }
    (before, after)
}

/// A status line with `{who}` as the company and its particle, or the count.
fn tell(en: bool, changed: &[Stock], ko: &str, en_text: &str) -> String {
    let who = match (changed, en) {
        ([one], false) => particle(&one.name, "을", "를"),
        ([one], true) => one.name.clone(),
        (many, false) => format!("종목 {}개를", many.len()),
        (many, true) => format!("{} companies", many.len()),
    };
    if en { en_text } else { ko }.replace("{who}", &who)
}

/// What a change said, with the companies as they were before it.
pub(crate) type Undo = Option<(String, Vec<Stock>)>;

/// Saves what `rewrite` changed and returns its message with the
/// companies as they were, for an undo.
fn save(a: &mut Atlas, (before, after): (Vec<Stock>, Vec<Stock>), ko: &str, en: &str) -> Undo {
    if after.is_empty() {
        return None;
    }
    let message = tell(a.prefs.english, &after, ko, en);
    a.send(Command::Stocks(after, message.clone()));
    Some((message, before))
}

/// Puts the given companies on a list uncategorized, keeping their other
/// places; one on no list joins it.
pub(crate) fn add_to_list(a: &mut Atlas, ids: &[String], held: bool) {
    let list = list_label(a.prefs.english, held);
    let changed = rewrite(a, ids, |s| add_place(s, held, ""));
    save(
        a,
        changed,
        &format!("{{who}} {list}에 담았습니다"),
        &format!("Put {{who}} on {}", list.to_lowercase()),
    );
}

/// Adds the given companies to `category` on a list, keeping the
/// categories they have; a name not among the tabs yet joins them.
pub(crate) fn add_category(a: &mut Atlas, ids: &[String], held: bool, category: &str) {
    let category = normalize(category);
    if category.is_empty() {
        return;
    }
    if !names(a).iter().any(|n| same(n, &category)) {
        a.prefs.layout.stock_categories = names(a);
        a.prefs.layout.stock_categories.push(category.clone());
        a.persist();
    }
    let place = place_label(a.prefs.english, held, std::slice::from_ref(&category));
    let changed = rewrite(a, ids, |s| add_place(s, held, &category));
    save(
        a,
        changed,
        &format!("{{who}} {place}에 담았습니다"),
        &format!("Added {{who}} to {place}"),
    );
}

/// Takes the given companies out of `category` on a list; ones left with
/// no category stay there uncategorized.
pub(crate) fn drop_category_of(a: &mut Atlas, ids: &[String], held: bool, category: &str) -> Undo {
    let place = place_label(a.prefs.english, held, &[normalize(category)]);
    let changed = rewrite(a, ids, |s| drop_category(s, held, category));
    save(
        a,
        changed,
        &format!("{{who}} {place}에서 뺐습니다"),
        &format!("Took {{who}} out of {place}"),
    )
}

/// Clears the categories of the given companies on a list.
pub(crate) fn uncategorize_all(a: &mut Atlas, ids: &[String], held: bool) {
    let changed = rewrite(a, ids, |s| uncategorize(s, held));
    save(
        a,
        changed,
        "{who} 미분류로 옮겼습니다",
        "Moved {who} to Uncategorized",
    );
}

/// Moves the given companies from the other list to `to`.
pub(crate) fn move_lists(a: &mut Atlas, ids: &[String], to: bool) {
    let list = list_label(a.prefs.english, to);
    let changed = rewrite(a, ids, |s| move_list(s, to));
    save(
        a,
        changed,
        &format!("{{who}} {} 옮겼습니다", toward(list)),
        &format!("Moved {{who}} to {}", list.to_lowercase()),
    );
}

/// Adds the given companies to `to` as well, keeping them where they are.
pub(crate) fn copy_lists(a: &mut Atlas, ids: &[String], to: bool) {
    let list = list_label(a.prefs.english, to);
    let changed = rewrite(a, ids, |s| copy_list(s, to));
    save(
        a,
        changed,
        &format!("{{who}} {list}에도 담았습니다"),
        &format!("Also added {{who}} to {}", list.to_lowercase()),
    );
}

/// Takes the given companies off a list. Ones still on the other list
/// stay there, and KRX listings whose last list this was stay saved on no
/// list with their research. The ids of the other companies whose last
/// list this was come back for the trash, with the changed companies as
/// they were, for an undo.
pub(crate) fn leave_list(a: &mut Atlas, ids: &[String], held: bool) -> (Undo, Vec<String>) {
    let last: Vec<String> = a
        .stocks
        .iter()
        .filter(|s| ids.contains(&s.id) && !s.deleted && on_list(s, held))
        .filter(|s| without_list(s, held).is_none() && !stays_without_list(s))
        .map(|s| s.id.clone())
        .collect();
    let list = list_label(a.prefs.english, held);
    let changed = rewrite(a, ids, |s| match without_list(s, held) {
        Some(rest) => set_places(s, rest),
        None => on_list(s, held) && stays_without_list(s) && unlist(s),
    });
    let kept = changed.1.iter().any(|s| s.unlisted);
    let (ko, en) = if kept {
        (
            format!(
                "{{who}} {list}에서 뺐습니다 · 종목 화면과 리서치는 테마 → 전체 종목에 남습니다"
            ),
            format!(
                "Took {{who}} off {} · its page and research stay under Themes → All stocks",
                list.to_lowercase()
            ),
        )
    } else {
        (
            format!("{{who}} {list}에서 뺐습니다"),
            format!("Took {{who}} off {}", list.to_lowercase()),
        )
    };
    let undo = save(a, changed, &ko, &en);
    (undo, last)
}

/// Drop-down of the categories with 미분류 first. Returns true on change.
pub(crate) fn picker(
    ui: &mut eframe::egui::Ui,
    id: impl std::hash::Hash,
    value: &mut String,
    names: &[String],
    en: bool,
    width: f32,
) -> bool {
    let none = text(en, "미분류", "Uncategorized");
    let shown = if value.trim().is_empty() {
        none
    } else {
        value.as_str()
    }
    .to_owned();
    let mut changed = false;
    let combo = eframe::egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(width)
        .show_ui(ui, |ui| {
            changed |= ui.selectable_value(value, String::new(), none).changed();
            for name in names {
                changed |= ui.selectable_value(value, name.clone(), name).changed();
            }
        });
    crate::ui_audit::mark(
        ui,
        &combo.response,
        text(en, "분류 선택", "Category"),
        "combo",
    );
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock(name: &str, category: &str, deleted: bool) -> Stock {
        Stock {
            name: name.into(),
            category: category.into(),
            deleted,
            ..Stock::default()
        }
    }

    #[test]
    fn saved_order_comes_first_and_found_names_follow_once() {
        let saved = vec!["2차전지".into(), " 반도체 ".into(), "빈 분류".into()];
        let stocks = [
            stock("가", "반도체", false),
            stock("나", "바이오", false),
            stock("다", "  바이오", false),
            stock("라", "지운 분류", true),
            stock("마", "", false),
            stock("바", "AI", false),
        ];
        assert_eq!(
            ordered(&saved, &stocks),
            ["2차전지", "반도체", "빈 분류", "AI", "바이오"]
        );
    }

    #[test]
    fn names_are_checked_for_blanks_reserved_words_length_and_duplicates() {
        let existing = vec!["반도체".to_owned()];
        assert_eq!(
            validate(&existing, "  2차   전지 ", false),
            Ok("2차 전지".into())
        );
        assert!(validate(&existing, "   ", false).is_err());
        assert!(validate(&existing, "미분류", false).is_err());
        assert!(validate(&existing, "ALL", true).is_err());
        assert!(validate(&existing, " 반도체", false).is_err());
        assert!(validate(&existing, &"가".repeat(MAX_NAME + 1), false).is_err());
        assert!(validate(&existing, &"가".repeat(MAX_NAME), false).is_ok());
    }

    fn at(holding: bool, category: &str) -> Place {
        Place {
            holding,
            category: category.into(),
        }
    }

    #[test]
    fn a_company_on_no_list_shows_nowhere_until_a_list_takes_it_back() {
        let mut s = Stock {
            name: "가상전자".into(),
            ticker: "900010".into(),
            exchange: "KOSPI".into(),
            unlisted: true,
            ..Stock::default()
        };
        assert!(!on_list(&s, false) && !on_list(&s, true));
        assert!(places(&s).is_empty() && categories_on(&s, false).is_empty());
        assert!(!in_tab(&s, false, None) && !in_tab(&s, false, Some("")));
        assert_eq!(summary(&s, false), "목록 밖");
        // Moving or copying needs a list to start from.
        assert!(!move_list(&mut s, true) && !copy_list(&mut s, true) && s.unlisted);
        assert!(!uncategorize(&mut s, false) && !drop_category(&mut s, false, "반도체"));
        assert!(add_place(&mut s, false, "반도체"));
        assert!(!s.unlisted && in_tab(&s, false, Some("반도체")) && !on_list(&s, true));
        // Off its last list it is kept, on no list again.
        assert_eq!(without_list(&s, false), None);
        assert!(stays_without_list(&s) && unlist(&mut s) && !unlist(&mut s));
        assert!(s.unlisted && !s.holding && s.category.is_empty() && s.also.is_empty());
        // Only KRX listings stay; a hand-made foreign company goes to the trash.
        let foreign = Stock {
            name: "Example Inc".into(),
            ticker: "EXMP".into(),
            country: "US".into(),
            exchange: "NASDAQ".into(),
            ..Stock::default()
        };
        assert!(!stays_without_list(&foreign));
        let blank = Stock {
            ticker: String::new(),
            ..s.clone()
        };
        assert!(!stays_without_list(&blank));
    }

    #[test]
    fn the_no_list_mark_is_stored_only_when_set_and_old_rows_read_as_listed() {
        let listed = Stock {
            name: "가".into(),
            ..Stock::default()
        };
        let json = serde_json::to_string(&listed).unwrap();
        assert!(
            !json.contains("unlisted"),
            "listed rows keep their old shape"
        );
        let unlisted = Stock {
            unlisted: true,
            ..listed.clone()
        };
        let json = serde_json::to_string(&unlisted).unwrap();
        assert!(json.contains("\"unlisted\":true"));
        let back: Stock = serde_json::from_str(&json).unwrap();
        assert!(back.unlisted);
        let old = r#"{"id":"s1","name":"가","ticker":"005930","country":"KR","exchange":"KOSPI","currency":"KRW","industry":"","holding":false,"tags":"","website":"","ir":"","created":"2026-01-01T00:00:00Z","deleted":false}"#;
        let old: Stock = serde_json::from_str(old).unwrap();
        assert!(!old.unlisted && on_list(&old, false));
    }

    #[test]
    fn a_company_can_sit_on_both_lists_and_in_several_categories() {
        let mut s = stock("가", "반도체", false);
        assert!(in_tab(&s, false, Some(" 반도체 ")) && !on_list(&s, true));
        assert!(add_place(&mut s, false, "AI"));
        assert!(!add_place(&mut s, false, " ai"), "already there");
        assert!(add_place(&mut s, true, ""));
        // Holdings first, so `holding` says whether it is held at all.
        assert!(s.holding && s.category.is_empty());
        assert_eq!(categories_on(&s, false), ["반도체", "AI"]);
        assert!(in_tab(&s, true, Some("")) && in_tab(&s, true, None));
        assert!(!in_tab(&s, false, Some("")) && in_tab(&s, false, Some("ai")));
        assert!(present(&s, false, "") && !present(&s, false, "배당"));
        assert_eq!(summary(&s, false), "보유 종목, 관심 종목 · 반도체 · AI");
        assert_eq!(ordered(&[], std::slice::from_ref(&s)), ["AI", "반도체"]);
        // A category on a list takes the place of its uncategorized one.
        assert!(add_place(&mut s, true, "배당"));
        assert_eq!(
            places(&s),
            [at(true, "배당"), at(false, "반도체"), at(false, "AI")]
        );
        // Taking the last category off keeps the company on that list.
        assert!(drop_category(&mut s, true, "배당"));
        assert!(in_tab(&s, true, Some("")));
        assert!(!drop_category(&mut s, true, "배당"));
        // Leaving one list keeps the other; the last list gives nothing.
        let rest = without_list(&s, true).unwrap();
        assert!(set_places(&mut s, rest));
        assert!(!s.holding && s.category == "반도체" && s.also == [at(false, "AI")]);
        assert!(without_list(&s, false).is_none());
        assert!(!set_places(&mut s, Vec::new()));
    }

    #[test]
    fn moving_and_copying_between_lists_keep_the_categories() {
        let mut s = stock("가", "반도체", false);
        assert!(copy_list(&mut s, true));
        assert_eq!(places(&s), [at(true, "반도체"), at(false, "반도체")]);
        assert!(!copy_list(&mut s, true));
        let mut t = stock("나", "반도체", false);
        add_place(&mut t, false, "AI");
        assert!(move_list(&mut t, true));
        assert!(!on_list(&t, false));
        assert_eq!(categories_on(&t, true), ["반도체", "AI"]);
        assert!(!move_list(&mut t, true));
        assert!(uncategorize(&mut t, true));
        assert_eq!(places(&t), [at(true, "")]);
    }

    #[test]
    fn a_company_in_one_place_is_saved_as_older_versions_saved_it() {
        let mut s = stock("가", "반도체", false);
        add_place(&mut s, true, "");
        let both = serde_json::to_value(&s).unwrap();
        assert_eq!(
            both["also"],
            serde_json::json!([{"holding": false, "category": "반도체"}])
        );
        let back: Stock = serde_json::from_value(both).unwrap();
        assert_eq!(places(&back), places(&s));
        let rest = without_list(&s, true).unwrap();
        set_places(&mut s, rest);
        let one = serde_json::to_value(&s).unwrap();
        assert!(one.get("also").is_none());
        assert_eq!(one["holding"], false);
        assert_eq!(one["category"], "반도체");
        // A file from an older version has no `also` and reads as one place.
        let mut old = one.clone();
        old.as_object_mut().unwrap().remove("also");
        let old: Stock = serde_json::from_value(old).unwrap();
        assert_eq!(places(&old), [at(false, "반도체")]);
    }

    #[test]
    fn a_dragged_category_lands_where_it_was_dropped() {
        let names = || {
            ["반도체", "2차전지", "배당주", "바이오"]
                .map(String::from)
                .to_vec()
        };
        assert_eq!(
            moved(names(), "바이오", 0).unwrap(),
            ["바이오", "반도체", "2차전지", "배당주"]
        );
        assert_eq!(
            moved(names(), "반도체", 2).unwrap(),
            ["2차전지", "배당주", "반도체", "바이오"]
        );
        // Past the end goes last; dropping in place or an unknown name is no change.
        assert_eq!(
            moved(names(), "2차전지", 9).unwrap(),
            ["반도체", "배당주", "바이오", "2차전지"]
        );
        assert!(moved(names(), "배당주", 2).is_none());
        assert!(moved(names(), "없음", 0).is_none());
    }
}

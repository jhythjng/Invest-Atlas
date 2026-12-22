use crate::{domain::Stock, kind_catalog::Listing};
use eframe::egui;
use std::collections::{HashMap, HashSet};

const RESULT_LIMIT: usize = 8;

fn rank(value: &str, query: &str) -> Option<u8> {
    let value = value.trim().to_lowercase();
    if value == query {
        Some(0)
    } else if value.starts_with(query) {
        Some(1)
    } else if value.contains(query) {
        Some(2)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Choice<'s> {
    Saved(&'s Stock),
    Listed(&'s Listing),
}

impl<'s> Choice<'s> {
    fn parts(self) -> (&'s str, &'s str, &'s str) {
        match self {
            Self::Saved(s) => (&s.name, &s.ticker, &s.exchange),
            Self::Listed(s) => (&s.name, &s.ticker, &s.exchange),
        }
    }
}

pub(crate) fn domestic(s: &Stock) -> bool {
    matches!(
        s.country.trim().to_uppercase().as_str(),
        "KR" | "KOR" | "KOREA" | "한국" | "대한민국"
    ) || matches!(
        s.exchange.trim().to_uppercase().as_str(),
        "KRX" | "KOSPI" | "KOSDAQ" | "KONEX" | "코스피" | "코스닥" | "코넥스"
    )
}

pub(crate) fn registered_ticker<'s>(stocks: &'s [Stock], draft: &Stock) -> Option<&'s Stock> {
    if !domestic(draft) || draft.ticker.trim().is_empty() {
        return None;
    }
    stocks.iter().find(|s| {
        !s.deleted && domestic(s) && s.ticker.trim().eq_ignore_ascii_case(draft.ticker.trim())
    })
}

/// The saved domestic company with a KRX ticker, if any.
pub(crate) fn saved_listing<'s>(stocks: &'s [Stock], ticker: &str) -> Option<&'s Stock> {
    let ticker = ticker.trim();
    if ticker.is_empty() {
        return None;
    }
    stocks
        .iter()
        .find(|s| !s.deleted && domestic(s) && s.ticker.trim().eq_ignore_ascii_case(ticker))
}

pub(crate) struct Source<'s> {
    pub stocks: &'s [Stock],
    pub exclude: &'s [String],
    pub listings: &'s [Listing],
}

impl<'s> Source<'s> {
    fn matches(&self, text: &str) -> Vec<Choice<'s>> {
        let query = text.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut registered = HashMap::new();
        let mut candidates = vec![];
        let mut add = |choice: Choice<'s>, name: &str, ticker: &str| {
            if let Some(score) = rank(name, &query)
                .into_iter()
                .chain(rank(ticker, &query))
                .min()
            {
                candidates.push((score, choice));
            }
        };
        for s in self
            .stocks
            .iter()
            .filter(|s| !s.deleted && !self.exclude.contains(&s.id))
        {
            if !self.listings.is_empty() && domestic(s) {
                registered.insert(s.ticker.trim().to_ascii_uppercase(), s);
            }
            add(Choice::Saved(s), &s.name, &s.ticker);
        }
        for row in self.listings {
            let choice = registered
                .get(&row.ticker)
                .map(|s| Choice::Saved(s))
                .unwrap_or(Choice::Listed(row));
            add(choice, &row.name, &row.ticker);
        }
        candidates.sort_by_key(|(score, choice)| {
            let (name, ticker, _) = choice.parts();
            (*score, matches!(choice, Choice::Listed(_)), name, ticker)
        });
        let mut seen = HashSet::new();
        candidates
            .into_iter()
            .map(|(_, choice)| choice)
            .filter(|c| match c {
                Choice::Saved(s) => seen.insert(&s.id),
                Choice::Listed(_) => true,
            })
            .take(RESULT_LIMIT)
            .collect()
    }
}

#[derive(Clone, Copy)]
struct ActivePopup {
    id: egui::Id,
    rendered_on: u64,
}

fn active_popup_id() -> egui::Id {
    egui::Id::new("active-stock-suggestion")
}

pub fn finish_frame(ctx: &egui::Context) {
    let active = ctx.data(|data| data.get_temp::<ActivePopup>(active_popup_id()));
    if let Some(popup) = active.filter(|popup| popup.rendered_on != ctx.cumulative_pass_nr()) {
        ctx.memory_mut(|memory| {
            if memory.is_popup_open(popup.id) {
                memory.close_popup();
            }
        });
        ctx.data_mut(|data| data.remove::<ActivePopup>(active_popup_id()));
    }
}

/// Enter pressed in the text field `id`, counted even when the same key ends
/// a Korean syllable. The IME's commit can arrive in the same frame as the
/// Enter, or a frame after it, and a single-line field gives up focus on
/// Enter, which used to drop the key. So the key is taken here before the
/// field sees it, and reported on the first frame the composition has ended
/// (within half a second). Call it every frame the field is shown.
pub(crate) fn take_enter(ui: &egui::Ui, id: egui::Id, ime_preedit: bool) -> bool {
    let key = id.with("enter-after-composition");
    let now = ui.input(|input| input.time);
    let pressed = ui.memory(|memory| memory.has_focus(id))
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let waiting = ui
        .data_mut(|data| data.remove_temp::<f64>(key))
        .filter(|since| now - since < 0.5);
    if !pressed && waiting.is_none() {
        return false;
    }
    if ime_preedit {
        ui.data_mut(|data| data.insert_temp(key, waiting.unwrap_or(now)));
        ui.ctx().request_repaint();
        return false;
    }
    true
}

fn caption(choice: Choice<'_>) -> String {
    let (name, ticker, exchange) = choice.parts();
    if ticker.trim().is_empty() {
        return name.to_owned();
    }
    if exchange.trim().is_empty() {
        return format!("{name}  ·  {ticker}");
    }
    format!("{name}  ·  {ticker}  {exchange}")
}

/// Searches the supplied names and tickers without changing the registration draft.
#[allow(clippy::too_many_arguments)]
pub(crate) fn field<'s>(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    source: Source<'s>,
    hint: &str,
    ime_preedit: bool,
    english: bool,
) -> Option<Choice<'s>> {
    let popup_id = id.with("stock-suggestions");
    let index_id = popup_id.with("index");
    let open = ui.memory(|memory| memory.is_popup_open(popup_id));
    let focused = ui.memory(|memory| memory.has_focus(id));
    let composing = ime_preedit
        || ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Preedit(_))
                )
            })
        });
    let mut down = false;
    let mut up = false;
    let mut dismiss = false;
    if open && !composing {
        ui.input_mut(|input| {
            let plain = egui::Modifiers::NONE;
            dismiss =
                input.consume_key(plain, egui::Key::Escape) || input.key_pressed(egui::Key::Tab);
            if focused && !dismiss {
                down = input.consume_key(plain, egui::Key::ArrowDown);
                up = input.consume_key(plain, egui::Key::ArrowUp);
            }
        });
    }
    // Enter picks the top match even when it also ends the last syllable.
    // Once a pick has filled the field, Enter is left to the form around it.
    let picked_id = id.with("picked");
    let settled = !open
        && ui
            .data(|data| data.get_temp::<String>(picked_id))
            .is_some_and(|picked| picked == *text);
    let enter = !dismiss && !settled && !text.trim().is_empty() && take_enter(ui, id, ime_preedit);
    let input = ui.add(
        crate::theme::field(text)
            .id(id)
            .hint_text(hint)
            .desired_width(ui.available_width()),
    );
    if dismiss {
        ui.memory_mut(|memory| memory.close_popup());
        return None;
    }
    if !input.has_focus() && !open {
        return None;
    }

    let candidates = source.matches(text);
    if candidates.is_empty() {
        if open {
            ui.memory_mut(|memory| memory.close_popup());
        }
        return None;
    }

    let start = input.gained_focus() || input.clicked() || input.changed();
    // Typing Korean keeps a syllable composing, so the list may not have
    // opened yet when Enter comes; Enter then opens it on the top match.
    if !open && input.has_focus() && !ime_preedit && (start || enter) {
        ui.memory_mut(|memory| memory.open_popup(popup_id));
    }
    if !ui.memory(|memory| memory.is_popup_open(popup_id)) {
        return None;
    }

    let count = candidates.len();
    let mut index = if start || !open {
        0
    } else {
        ui.data(|data| data.get_temp::<usize>(index_id))
            .unwrap_or(0)
    }
    .min(count - 1);
    if down {
        index = (index + 1) % count;
    } else if up {
        index = (index + count - 1) % count;
    }
    let rendered_on = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| {
        data.insert_temp(index_id, index);
        data.insert_temp(
            active_popup_id(),
            ActivePopup {
                id: popup_id,
                rendered_on,
            },
        );
    });

    let screen = ui.ctx().screen_rect();
    let above = input.rect.top() - screen.top();
    let below = screen.bottom() - input.rect.bottom();
    let popup_height = (count as f32 * 32. + 34.).min(224.);
    let side = if below < popup_height && above > below {
        egui::AboveOrBelow::Above
    } else {
        egui::AboveOrBelow::Below
    };

    let mut chosen = enter.then_some(candidates[index]);
    egui::popup::popup_above_or_below_widget(
        ui,
        popup_id,
        &input,
        side,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt(popup_id)
                .max_height(186.)
                .show(ui, |ui| {
                    for (row, stock) in candidates.into_iter().enumerate() {
                        let mut label = caption(stock);
                        if !source.listings.is_empty() && matches!(stock, Choice::Saved(_)) {
                            label.push_str(if english {
                                "  ·  Saved"
                            } else {
                                "  ·  등록됨"
                            });
                        }
                        let response = ui.add(
                            egui::Button::new(&label)
                                .frame(false)
                                .truncate()
                                .selected(index == row)
                                .corner_radius(crate::theme::RADIUS_CONTROL),
                        );
                        if index == row && (up || down) {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        if response.on_hover_text(label).clicked() && !composing {
                            chosen = Some(stock);
                        }
                    }
                });
            ui.separator();
            ui.weak(if english {
                "↑ ↓ Navigate  ·  Enter Select"
            } else {
                "↑ ↓ 이동  ·  Enter 선택"
            });
        },
    );
    if let Some(choice) = chosen {
        ui.memory_mut(|memory| memory.close_popup());
        let name = choice.parts().0.to_owned();
        ui.data_mut(|data| data.insert_temp(picked_id, name));
    }
    chosen
}

/// Searches for another stock and offers removal of the document's existing links.
pub fn links(
    ui: &mut egui::Ui,
    id: egui::Id,
    selected: &mut Vec<String>,
    stocks: &[Stock],
    ime_preedit: bool,
    english: bool,
) {
    if !selected.is_empty() {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for stock_id in selected.iter() {
                let title = stocks
                    .iter()
                    .find(|stock| &stock.id == stock_id)
                    .map(|s| caption(Choice::Saved(s)))
                    .unwrap_or_else(|| {
                        if english {
                            "Unknown company"
                        } else {
                            "알 수 없는 종목"
                        }
                        .into()
                    });
                let mut display: String = title.chars().take(27).collect();
                if display.len() < title.len() {
                    display.push('…');
                }
                egui::Frame::new()
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(5)
                    .inner_margin(egui::Margin::symmetric(5, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.small(display).on_hover_text(&title);
                            let remove_label = if english {
                                "Remove link"
                            } else {
                                "연결 해제"
                            };
                            if ui.small_button("×").on_hover_text(remove_label).clicked() {
                                remove = Some(stock_id.clone());
                            }
                        });
                    });
            }
        });
        if let Some(stock_id) = remove {
            selected.retain(|id| id != &stock_id);
        }
    }

    let query_id = id.with("query");
    let field_id = id.with("search");
    let mut query = ui
        .data(|data| data.get_temp::<String>(query_id))
        .unwrap_or_default();
    let hint = if english {
        "Search names or tickers"
    } else {
        "종목명 또는 코드 검색"
    };
    if let Some(Choice::Saved(stock)) = field(
        ui,
        field_id,
        &mut query,
        Source {
            stocks,
            exclude: selected,
            listings: &[],
        },
        hint,
        ime_preedit,
        english,
    ) {
        selected.push(stock.id.clone());
        query.clear();
        ui.memory_mut(|memory| memory.request_focus(field_id));
    }
    ui.data_mut(|data| data.insert_temp(query_id, query));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str, ticker: &str) -> Stock {
        Stock {
            id: id.into(),
            name: name.into(),
            ticker: ticker.into(),
            ..Default::default()
        }
    }

    #[test]
    fn exact_matches_precede_prefixes_and_substrings() {
        let stocks = [
            item("suffix", "Beta ABC", "222"),
            item("prefix", "ABC Energy", "333"),
            item("ticker", "Energy", "AbC"),
        ];
        let ids: Vec<_> = Source {
            stocks: &stocks,
            exclude: &[],
            listings: &[],
        }
        .matches(" aBc ")
        .into_iter()
        .map(|stock| stock.parts().0)
        .collect();
        assert_eq!(ids, ["Energy", "ABC Energy", "Beta ABC"]);
    }

    #[test]
    fn listing_and_saved_alias_share_one_result_but_foreign_ticker_is_separate() {
        let local = item("domestic", "내 관심 기업", "005930");
        let mut foreign = item("foreign", "Other company", "005930");
        foreign.country = "US".into();
        foreign.exchange = "NYSE".into();
        let stocks = [local, foreign];
        let listings = [Listing {
            name: "삼성전자".into(),
            ticker: "005930".into(),
            exchange: "KOSPI".into(),
            industry: "반도체".into(),
        }];
        let source = Source {
            stocks: &stocks,
            exclude: &[],
            listings: &listings,
        };
        assert!(
            matches!(source.matches("삼성").as_slice(), [Choice::Saved(s)] if s.id == "domestic")
        );
        assert_eq!(source.matches("005930").len(), 2);
        assert!(registered_ticker(&stocks[1..], &stocks[0]).is_none());
    }

    #[test]
    fn korean_names_and_tickers_filter_archived_or_linked_stocks() {
        let mut archived = item("archived", "삼성전자", "005930");
        archived.deleted = true;
        let stocks = [
            archived,
            item("linked", "삼성전자", "005930"),
            item("other", "한국삼성테크", "015930"),
        ];
        let excluded = ["linked".into()];
        for query in ["삼성", "5930"] {
            let result = Source {
                stocks: &stocks,
                exclude: &excluded,
                listings: &[],
            }
            .matches(query);
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].parts().0, "한국삼성테크");
        }
        assert!(Source {
            stocks: &stocks,
            exclude: &[],
            listings: &[]
        }
        .matches(" ")
        .is_empty());
    }

    /// One frame of a field that takes Enter the way the add fields do.
    /// Returns whether Enter counted and whether the field kept focus.
    fn enter_frame(
        ctx: &egui::Context,
        text: &mut String,
        events: Vec<egui::Event>,
        ime_preedit: bool,
    ) -> (bool, bool) {
        let id = egui::Id::new("enter-test-field");
        let mut taken = false;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    taken = take_enter(ui, id, ime_preedit);
                    ui.add(crate::theme::field(text).id(id));
                });
            },
        );
        (taken, ctx.memory(|memory| memory.has_focus(id)))
    }

    fn enter() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_first_enter_picks_and_the_next_is_left_to_the_form() {
        let listings = [Listing {
            name: "삼성전자".into(),
            ticker: "005930".into(),
            exchange: "KOSPI".into(),
            industry: "반도체".into(),
        }];
        let ctx = egui::Context::default();
        let id = egui::Id::new("pick-test-field");
        let mut text = String::new();
        // Returns the pick's name and whether a plain Enter reached the form.
        let frame = |text: &mut String, events: Vec<egui::Event>| {
            let mut picked = None;
            let mut passed = false;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let source = Source {
                            stocks: &[],
                            exclude: &[],
                            listings: &listings,
                        };
                        picked = field(ui, id, text, source, "", false, false)
                            .map(|choice| choice.parts().0.to_owned());
                        passed = ui.input(|input| input.key_pressed(egui::Key::Enter));
                    });
                },
            );
            if let Some(name) = &picked {
                text.clone_from(name);
            }
            (picked, passed)
        };
        frame(&mut text, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(id));
        frame(&mut text, vec![egui::Event::Text("삼성".into())]);
        assert_eq!(
            frame(&mut text, vec![enter()]),
            (Some("삼성전자".into()), false)
        );
        assert_eq!(text, "삼성전자");
        assert_eq!(frame(&mut text, vec![enter()]), (None, true));
    }

    #[test]
    fn enter_that_ends_a_korean_syllable_still_counts() {
        use egui::{Event, ImeEvent};
        let ctx = egui::Context::default();
        let mut text = String::new();
        let id = egui::Id::new("enter-test-field");
        enter_frame(&ctx, &mut text, vec![], false);
        ctx.memory_mut(|memory| memory.request_focus(id));
        enter_frame(&ctx, &mut text, vec![], false);
        let composing = vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("삼성".into())),
        ];
        assert_eq!(enter_frame(&ctx, &mut text, composing, true), (false, true));
        // Windows sends the commit and the Enter in one frame.
        let commit = vec![Event::Ime(ImeEvent::Commit("삼성".into())), enter()];
        assert_eq!(enter_frame(&ctx, &mut text, commit, false), (true, true));
        assert_eq!(text, "삼성");
        // The key counts once.
        assert_eq!(enter_frame(&ctx, &mut text, vec![], false), (false, true));

        // Enter a frame before the commit waits for it.
        let composing = vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("전".into())),
        ];
        enter_frame(&ctx, &mut text, composing, true);
        assert_eq!(
            enter_frame(&ctx, &mut text, vec![enter()], true),
            (false, true)
        );
        let commit = vec![Event::Ime(ImeEvent::Commit("전".into()))];
        assert_eq!(enter_frame(&ctx, &mut text, commit, false), (true, true));
        assert_eq!(text, "삼성전");
    }
}

use crate::{
    app::{Atlas, Page},
    workspace,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tab {
    Document(String),
    Company(String),
    Report(String),
}

struct Entry {
    tab: Tab,
    pinned: bool,
}

fn entries(a: &Atlas) -> Vec<Entry> {
    let documents = a
        .prefs
        .layout
        .document_tabs
        .iter()
        .filter(|tab| !a.desk.deleted_documents.contains(&tab.id))
        .map(|tab| Entry {
            tab: Tab::Document(tab.id.clone()),
            pinned: tab.pinned,
        });
    let companies = a.prefs.tabs.iter().filter_map(|id| {
        a.stocks.iter().find(|s| s.id == *id && !s.deleted)?;
        Some(Entry {
            tab: Tab::Company(id.clone()),
            pinned: a.prefs.pinned.contains(id),
        })
    });
    let reports = a.prefs.library.tabs.iter().map(|(id, _)| Entry {
        tab: Tab::Report(id.clone()),
        pinned: a.prefs.library.pins.contains(id),
    });
    let mut all = documents
        .chain(companies)
        .chain(reports)
        .collect::<Vec<_>>();
    all.sort_by_key(|entry| {
        (
            !entry.pinned,
            a.prefs
                .layout
                .tab_order
                .iter()
                .position(|t| t == &entry.tab)
                .unwrap_or(usize::MAX),
        )
    });
    all
}

fn current(a: &Atlas) -> Option<Tab> {
    if a.prefs.page == Page::Library {
        return (!a.prefs.library.selected.is_empty())
            .then(|| Tab::Report(a.prefs.library.selected.clone()));
    }
    a.selected
        .as_ref()
        .map(|id| Tab::Document(id.clone()))
        .or_else(|| a.active_stock.as_ref().map(|id| Tab::Company(id.clone())))
}

fn select(a: &mut Atlas, tab: &Tab) {
    match tab {
        Tab::Document(id) => {
            if let Some(kind) = a
                .prefs
                .layout
                .document_tabs
                .iter()
                .find(|t| t.id == *id)
                .map(|t| t.kind)
            {
                workspace::open_doc(a, id.clone(), kind);
            }
        }
        Tab::Company(id) => workspace::open_stock(a, id),
        Tab::Report(id) => {
            if a.prefs.page != Page::Library {
                a.navigate(Page::Library);
            }
            crate::library::view::reopen(a, id.clone());
        }
    }
}

pub fn cycle(a: &mut Atlas, backward: bool) {
    let entries = entries(a);
    if entries.is_empty() {
        return;
    }
    let active = current(a);
    let index = entries.iter().position(|e| Some(&e.tab) == active.as_ref());
    let index = index.map_or(if backward { entries.len() - 1 } else { 0 }, |i| {
        (i + if backward { entries.len() - 1 } else { 1 }) % entries.len()
    });
    if Some(&entries[index].tab) != active.as_ref() {
        select(a, &entries[index].tab);
    }
}

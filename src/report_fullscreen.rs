use crate::app::{Atlas, Page};
use eframe::egui;

pub(crate) struct Fullscreen {
    page: Page,
    prior: bool,
}

pub(crate) fn active(a: &Atlas) -> bool {
    a.report_fullscreen
        .as_ref()
        .is_some_and(|state| state.page == a.prefs.page)
}

/// Puts the window into full screen for the reader on the current page.
pub(crate) fn enter(a: &mut Atlas, ctx: &egui::Context) {
    a.report_fullscreen = Some(Fullscreen {
        page: a.prefs.page,
        prior: ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)),
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
    ctx.request_repaint();
}

pub(crate) fn exit(a: &mut Atlas, ctx: &egui::Context) {
    if let Some(state) = a.report_fullscreen.take() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(state.prior));
        ctx.request_repaint();
    }
}

pub(crate) fn toolbar(a: &mut Atlas, ui: &mut egui::Ui) {
    // The letters reader keeps its own bar, which holds the same tools.
    if a.prefs.page == Page::Letters {
        return;
    }
    let find = a.prefs.page != Page::Library || crate::library::view::reading_markdown(a);
    let mut bar = crate::reading_tools::Bar::new("fullscreen-bar");
    bar.fullscreen = true;
    if find {
        bar.actions
            .push(crate::reading_tools::Action::new(a.t("본문 찾기", "Find")).hint("Ctrl+F"));
    }
    let picked = crate::reading_tools::bar(ui, a, bar, |_, _| {}, |_, _| {});
    if picked.action.is_some() {
        crate::document_viewer::request_find(ui.ctx());
    }
    if picked.fullscreen {
        exit(a, ui.ctx());
    }
}

pub(crate) fn update(a: &mut Atlas, ctx: &egui::Context) {
    let Some(state) = &a.report_fullscreen else {
        return;
    };
    let reading = state.page == a.prefs.page
        && (a.md_reader.is_some()
            || match state.page {
                Page::Telegram => crate::telegram::reading(a),
                Page::Intelligence | Page::ResearchInbox => crate::intelligence::reading(a),
                Page::Library => crate::library::view::reading_body(a),
                Page::Letters => crate::letters_view::reading(a),
                _ => a.desk.reader.is_some(),
            });
    let esc = !a.desk.reading_settings
        && !crate::document_viewer::overlay_has_keyboard(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if !reading || esc {
        exit(a, ctx);
    }
}

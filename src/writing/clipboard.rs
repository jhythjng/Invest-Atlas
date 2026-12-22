use eframe::egui;

#[derive(Default)]
pub(crate) struct PasteShortcut {
    pub(crate) delivered: bool,
}

pub(crate) enum Paste {
    Text(String),
    Clipboard,
}

impl PasteShortcut {
    pub(crate) fn take(&mut self, input: &mut egui::InputState) -> Option<Paste> {
        let mut paste = None;
        input.events.retain_mut(|event| {
            match event {
                egui::Event::Paste(text) => {
                    self.delivered = true;
                    paste = Some(Paste::Text(std::mem::take(text)));
                    return false;
                }
                // egui-winit consumes the key press even when its clipboard read fails.
                // Retry through the explicit clipboard path on release in that case.
                egui::Event::Key {
                    key: egui::Key::V,
                    pressed: false,
                    modifiers,
                    ..
                } => {
                    let delivered = std::mem::take(&mut self.delivered);
                    if !delivered
                        && (modifiers.ctrl || modifiers.command)
                        && !modifiers.alt
                        && !modifiers.shift
                    {
                        paste.get_or_insert(Paste::Clipboard);
                    }
                }
                egui::Event::WindowFocused(false) => self.delivered = false,
                _ => {}
            }
            true
        });
        paste
    }
}

/// True while a text field has keyboard focus, so Ctrl+V belongs to it.
pub(crate) fn typing(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some())
}

/// Text pasted onto a page with Ctrl+V outside any text field, for pages
/// that start an upload from it. Returns `None` while a dialog, menu,
/// overlay or text field owns the keyboard, and an empty string when the
/// clipboard holds no text.
pub(crate) fn page_paste(
    a: &crate::app::Atlas,
    ctx: &egui::Context,
    shortcut: &mut PasteShortcut,
) -> Option<String> {
    if a.removal.is_some()
        || a.removal_pending
        || a.error.is_some()
        || a.palette
        || a.desk.quick
        || a.desk.reading_settings
        || a.material_import.is_some()
        || typing(ctx)
        || crate::document_viewer::overlay_has_keyboard(ctx)
        || ctx.memory(|m| m.any_popup_open() || m.top_modal_layer().is_some())
    {
        shortcut.delivered = false;
        return None;
    }
    match ctx.input_mut(|input| shortcut.take(input))? {
        Paste::Text(text) => Some(text),
        Paste::Clipboard => Some(
            arboard::Clipboard::new()
                .and_then(|mut clipboard| clipboard.get_text())
                .unwrap_or_default(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_true_only_while_a_text_field_has_focus() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let mut frame = |focus_field: bool, focus_button: bool| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let field = ui.add(crate::theme::field(&mut text));
                    let button = ui.button("붙여넣기 대상 아님");
                    if focus_field {
                        field.request_focus();
                    }
                    if focus_button {
                        button.request_focus();
                    }
                });
            });
        };
        frame(false, false);
        assert!(!typing(&ctx), "nothing focused");
        frame(true, false);
        frame(false, false);
        assert!(typing(&ctx), "the text field keeps Ctrl+V");
        frame(false, true);
        frame(false, false);
        assert!(!typing(&ctx), "a focused button leaves Ctrl+V to the page");
    }

    #[test]
    fn paste_event_is_taken_once() {
        let mut shortcut = PasteShortcut::default();
        let mut input = egui::InputState::default();
        input.events.push(egui::Event::Paste("# 합성 글".into()));
        assert!(matches!(shortcut.take(&mut input), Some(Paste::Text(t)) if t == "# 합성 글"));
        assert!(input.events.is_empty());
        assert!(shortcut.take(&mut input).is_none());
    }
}

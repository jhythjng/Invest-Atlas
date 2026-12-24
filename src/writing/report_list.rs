use eframe::egui;

pub(crate) const LABELS: [&str; 4] = ["날짜", "제목", "작성자", "출처"];

pub(crate) const MAX_WIDTH: f32 = 1680.;
pub(crate) const TITLE_WIDTH: f32 = 520.;

/// Date, title, author and source widths that together fill `available`, so
/// the row's buttons end at the panel's edge. The title takes what the others
/// leave; with a title width set in the settings, the source takes the rest.
pub(crate) fn widths(available: f32, title_limit: Option<f32>) -> [f32; 4] {
    let available = available.max(235.);
    let date = (available * 0.16).clamp(80., 110.);
    let author = (available * 0.18).clamp(66., 220.);
    let source = (available * 0.22).clamp(76., 280.);
    let room = (available - date - author - source).max(48.);
    let title = title_limit.map_or(room, |limit| room.min(limit.clamp(280., 760.)));
    [date, title, author, source + room - title]
}

pub(crate) fn cell(ui: &mut egui::Ui, width: f32, item: impl FnOnce(&mut egui::Ui)) {
    // As tall as a button, so a cell holding one does not grow past its
    // neighbours and set its text lower than theirs.
    let height = ui.spacing().interact_size.y.max(25.);
    ui.allocate_ui_with_layout(
        egui::vec2(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            item(ui);
        },
    );
}

/// Column caption for a sortable list. It has no frame or padding, so the
/// caption starts at the same x as the values below it; the sorted column is
/// shown in the body colour with its direction arrow.
pub(crate) fn sort_header(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    descending: bool,
) -> egui::Response {
    let caption = if active {
        egui::RichText::new(format!("{label} {}", if descending { "↓" } else { "↑" }))
            .small()
            .strong()
    } else {
        egui::RichText::new(label).small().weak()
    };
    // Added to the row itself, not to a scope inside it, which would start at
    // the row's middle and hang below the plain captions.
    let padding = std::mem::take(&mut ui.spacing_mut().button_padding);
    let response = ui.add(egui::Button::new(caption).frame(false));
    ui.spacing_mut().button_padding = padding;
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("눌러서 정렬 · 다시 누르면 방향 전환");
    crate::ui_audit::mark(ui, &response, &format!("{label} 정렬"), "button");
    response
}

pub(crate) fn plain_header(ui: &mut egui::Ui, label: &str) {
    ui.label(egui::RichText::new(label).small().weak());
}

pub(crate) fn display(value: &str) -> &str {
    if value.trim().is_empty() {
        "—"
    } else {
        value
    }
}

pub(crate) fn text(ui: &mut egui::Ui, value: &str) {
    ui.add(egui::Label::new(display(value)).truncate())
        .on_hover_text(value);
}

#[cfg(test)]
mod tests {
    use super::widths;

    #[test]
    fn columns_fill_the_row_at_every_width() {
        for available in [400., 720., 1100., 1600., 2400.] {
            for limit in [None, Some(280.), Some(520.), Some(760.)] {
                let total: f32 = widths(available, limit).iter().sum();
                assert!((total - available).abs() < 0.5, "{available} {limit:?}");
            }
        }
        assert_eq!(widths(1600., Some(520.))[1], 520.);
        assert!(widths(1600., None)[1] > 900.);
    }
}

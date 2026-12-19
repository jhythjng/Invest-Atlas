//! 종목 코멘트: 종목 화면 머리말 바로 아래, 어느 탭에서나 보이는 짧은 메모. 입력을 멈추거나
//! 다른 곳을 누르면 `Stock.comment`에 저장한다. 다른 종목 정보는 저장 시점의 DB 값을 읽어
//! 그대로 두므로 종목 편집 창의 변경을 덮어쓰지 않는다.

use crate::{app::Atlas, domain::Stock, library::view::job, theme};
use eframe::egui::{self, Align, Layout, RichText};
use std::time::{Duration, Instant};

const MAX_CHARS: usize = 4000;
const IDLE: Duration = Duration::from_millis(1200);

#[derive(Default)]
pub(crate) struct State {
    stock: Option<String>,
    text: String,
    saved: String,
    edited: Option<Instant>,
    saving: bool,
    saved_at: Option<String>,
    error: Option<String>,
}

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

/// Saves an unsaved comment, for example before another company opens.
pub(crate) fn flush(a: &mut Atlas) {
    let st = &a.stock_comment;
    if st.stock.is_some() && st.text != st.saved && !st.saving {
        save(a);
    }
}

fn save(a: &mut Atlas) {
    let st = &mut a.stock_comment;
    let Some(id) = st.stock.clone() else {
        return;
    };
    let text = if st.text.trim().is_empty() {
        String::new()
    } else {
        st.text.clone()
    };
    st.saving = true;
    st.edited = None;
    st.error = None;
    let typed = st.text.clone();
    if let Some(stock) = a.stocks.iter_mut().find(|s| s.id == id) {
        stock.comment = text.clone();
    }
    let key = id.clone();
    job(
        a,
        move |db| {
            Ok((|| -> anyhow::Result<()> {
                let json: String =
                    db.conn
                        .query_row("SELECT json FROM stocks WHERE id=?1", [&key], |r| r.get(0))?;
                let mut stock: Stock = serde_json::from_str(&json)?;
                stock.comment = text;
                db.save_stock(&stock)
            })()
            .map_err(|e| e.to_string()))
        },
        move |a, result| {
            let st = &mut a.stock_comment;
            st.saving = false;
            match result {
                Ok(()) if st.stock.as_deref() == Some(id.as_str()) => {
                    st.saved = typed;
                    st.saved_at = Some(chrono::Local::now().format("%H:%M").to_string());
                }
                Ok(()) => {}
                Err(error) => st.error = Some(error),
            }
        },
    );
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui, stock: &Stock) {
    let current = a
        .stocks
        .iter()
        .find(|s| s.id == stock.id)
        .map(|s| s.comment.clone())
        .unwrap_or_default();
    if a.stock_comment.stock.as_deref() != Some(stock.id.as_str()) {
        flush(a);
        a.stock_comment = State {
            stock: Some(stock.id.clone()),
            text: current.clone(),
            saved: current.clone(),
            ..State::default()
        };
    }
    let en = a.prefs.english;
    let st = &mut a.stock_comment;
    if st.edited.is_none() && !st.saving && st.text == st.saved && current != st.saved {
        // Changed elsewhere (restore, another window): show the stored text.
        st.text = current.clone();
        st.saved = current;
    }
    let status = if let Some(error) = &st.error {
        RichText::new(format!("{} {error}", t(en, "저장 실패:", "Not saved:")))
            .small()
            .color(ui.visuals().error_fg_color)
    } else if st.saving {
        RichText::new(t(en, "저장 중…", "Saving…")).small().weak()
    } else if st.text != st.saved {
        RichText::new(t(en, "입력 중", "Editing")).small().weak()
    } else if let Some(at) = &st.saved_at {
        RichText::new(format!("{} · {at}", t(en, "저장됨", "Saved")))
            .small()
            .weak()
    } else {
        RichText::new(t(en, "자동 저장", "Saves automatically"))
            .small()
            .weak()
    };
    let mut changed = false;
    let mut lost_focus = false;
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(15, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    theme::overline(ui, t(en, "내 코멘트", "My comment"))
                        .color(ui.visuals().hyperlink_color),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(status);
                });
            });
            ui.add_space(2.);
            let rows = st.text.lines().count().clamp(2, 8);
            let response = ui.add(
                egui::TextEdit::multiline(&mut st.text)
                    .id(egui::Id::new(("stock-comment", &stock.id)))
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .char_limit(MAX_CHARS)
                    .hint_text(t(
                        en,
                        "이 종목에 대한 생각을 짧게 적어 두세요. 입력을 멈추면 자동으로 저장됩니다.",
                        "Jot down your view on this company. It saves when you pause.",
                    )),
            );
            crate::ui_audit::mark(ui, &response, "stock-comment", "text_input");
            changed = response.changed();
            lost_focus = response.lost_focus();
        });
    if changed {
        st.edited = Some(Instant::now());
        st.error = None;
    }
    let idle = st.edited.is_some_and(|at| at.elapsed() >= IDLE);
    let pending = st.text != st.saved && !st.saving;
    if pending && (lost_focus || idle) && !a.desk.ime_preedit {
        save(a);
    } else if let Some(at) = a.stock_comment.edited {
        ui.ctx()
            .request_repaint_after(IDLE.saturating_sub(at.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::Stock;

    #[test]
    fn comment_is_optional_in_stored_json() -> anyhow::Result<()> {
        let old = serde_json::to_value(Stock::default())?;
        assert!(
            old.get("comment").is_none(),
            "empty comments are not written"
        );
        let restored: Stock = serde_json::from_value(old)?;
        assert!(restored.comment.is_empty());
        let stock = Stock {
            comment: "수주 확인 전까지 관망".into(),
            ..Default::default()
        };
        let back: Stock = serde_json::from_str(&serde_json::to_string(&stock)?)?;
        assert_eq!(back.comment, "수주 확인 전까지 관망");
        Ok(())
    }
}

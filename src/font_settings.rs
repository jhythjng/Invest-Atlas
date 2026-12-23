//! 글꼴과 크기: the settings section, the quick controls in the View menu,
//! and Ctrl+= · Ctrl+- · Ctrl+0.

use crate::{
    app::{Atlas, Page},
    fonts::{self, Face, Family},
    theme, workspace,
};
use eframe::egui::{self, RichText};

/// The settings section that holds these controls.
pub const SECTION: usize = 9;

const SAMPLE_TITLE: &str = "투자 아틀라스 Investment Atlas";
const SAMPLE_BODY: &str =
    "2024년 4분기 영업이익은 6.5조 원으로 예상치를 밑돌았다. 미국 금리 인하 기대에 반도체 업종이 반등했다.";
const SAMPLE_FIGURES: &str = "KOSPI 2,481.52 (+1.24%) · 순이익률 12.8% · 2024-12-15";
const SAMPLE_READING: &str = "좋은 기업을 적정한 가격에 사는 것이 적당한 기업을 싼 가격에 사는 것보다 훨씬 낫다. It's far better to buy a wonderful company at a fair price.";

fn save(a: &mut Atlas, ctx: &egui::Context) {
    workspace::apply_layout(a, ctx);
    a.persist();
}

fn percent(zoom: f32) -> String {
    format!("{:.0}%", zoom * 100.)
}

pub(crate) fn set_zoom(a: &mut Atlas, ctx: &egui::Context, zoom: f32) {
    let zoom = fonts::normalize_zoom(zoom);
    if (a.prefs.layout.zoom - zoom).abs() < 0.001 {
        return;
    }
    a.prefs.layout.zoom = zoom;
    a.status = format!(
        "{} {}  ·  Ctrl+0 {}",
        a.t("화면 크기", "Zoom"),
        percent(zoom),
        a.t("기본 크기", "reset")
    );
    save(a, ctx);
}

/// 화면 크기 as egui draws it: the chosen zoom, raised on a 4K screen that
/// Windows shows at a low scale.
pub(crate) fn factor(a: &Atlas, ctx: &egui::Context) -> f32 {
    let fit = if a.prefs.layout.screen_fit == Some(false) {
        1.
    } else {
        screen_fit(ctx)
    };
    fonts::normalize_zoom(a.prefs.layout.zoom) * fit
}

/// The screen's width is reported in points of the frame before, so a value
/// counts only once two frames agree on it.
fn screen_fit(ctx: &egui::Context) -> f32 {
    let (monitor, native) = ctx.input(|i| {
        let view = i.viewport();
        (view.monitor_size, view.native_pixels_per_point)
    });
    let (Some(monitor), Some(native)) = (monitor, native) else {
        return 1.;
    };
    let width = monitor.x.max(monitor.y) * ctx.pixels_per_point();
    let id = egui::Id::new("screen-fit");
    ctx.data_mut(|data| {
        let (last, fit) = data.get_temp::<(f32, f32)>(id).unwrap_or((0., 1.));
        let fit = if (last - width).abs() < 2. {
            fonts::screen_fit(width, native)
        } else {
            fit
        };
        data.insert_temp(id, (width, fit));
        fit
    })
}

/// Follows the window to another screen.
pub(crate) fn follow_screen(a: &Atlas, ctx: &egui::Context) {
    let factor = factor(a, ctx);
    if (ctx.zoom_factor() - factor).abs() > 0.001 {
        ctx.set_zoom_factor(factor);
        ctx.request_repaint();
    }
}

/// -1 smaller, 0 default, 1 larger.
pub(crate) fn step(a: &mut Atlas, ctx: &egui::Context, direction: i8) {
    let zoom = match direction {
        0 => 1.,
        d => fonts::step_zoom(a.prefs.layout.zoom, d > 0),
    };
    set_zoom(a, ctx, zoom);
}

/// Ctrl+= · Ctrl+- · Ctrl+0 change the whole screen, so titles, text and
/// spacing grow together. A reader that has claimed Ctrl+= and Ctrl+- for
/// its own text size has consumed them before this runs.
pub(crate) fn keys(a: &mut Atlas, ctx: &egui::Context) {
    let ctrl = egui::Modifiers::COMMAND;
    let mut direction = None;
    ctx.input_mut(|i| {
        if i.consume_key(ctrl, egui::Key::Equals) || i.consume_key(ctrl, egui::Key::Plus) {
            direction = Some(1);
        } else if i.consume_key(ctrl, egui::Key::Minus) {
            direction = Some(-1);
        } else if i.consume_key(ctrl, egui::Key::Num0) {
            direction = Some(0);
        }
    });
    // Ctrl and the wheel, too, except over a post, where they change its text.
    if direction.is_none() && !crate::reading_tools::on_screen(ctx) {
        direction = match crate::reading_tools::wheel(ctx) {
            0 => None,
            way => Some(way),
        };
    }
    if let Some(direction) = direction {
        step(a, ctx, direction);
    }
}

fn set_ui_font(a: &mut Atlas, ctx: &egui::Context, face: Option<Face>) {
    if a.prefs.layout.fonts.ui != face {
        a.prefs.layout.fonts.ui = face;
        save(a, ctx);
    }
}

fn set_reading_font(a: &mut Atlas, ctx: &egui::Context, face: Option<Face>) {
    if a.prefs.layout.fonts.reading != face {
        a.prefs.layout.fonts.reading = face;
        save(a, ctx);
    }
}

fn current_name(a: &Atlas, face: &Option<Face>, empty: (&'static str, &'static str)) -> String {
    face.as_ref()
        .map(|face| face.name.clone())
        .unwrap_or_else(|| a.t(empty.0, empty.1).to_owned())
}

const DEFAULT_UI: (&str, &str) = ("Pretendard (기본)", "Pretendard (default)");
const SAME_AS_UI: (&str, &str) = ("화면 글꼴과 같게", "Same as interface");

/// The list of fonts to choose from: the default first, then every Korean
/// font on the computer, filtered by `query`.
fn font_list(
    a: &Atlas,
    ui: &mut egui::Ui,
    reading: bool,
    query_id: egui::Id,
    scroll: bool,
) -> Option<Option<Face>> {
    let current = if reading {
        &a.prefs.layout.fonts.reading
    } else {
        &a.prefs.layout.fonts.ui
    };
    let current = current.as_ref().map(|f| f.name.clone());
    font_choices(
        ui,
        a.prefs.english,
        &a.root,
        current,
        reading,
        query_id,
        scroll,
    )
}

/// The font list itself, from the values it needs.
pub(crate) fn font_choices(
    ui: &mut egui::Ui,
    english: bool,
    root: &std::path::Path,
    current_name: Option<String>,
    reading: bool,
    query_id: egui::Id,
    scroll: bool,
) -> Option<Option<Face>> {
    let t = |ko: &'static str, en: &'static str| if english { en } else { ko };
    let mut picked = None;
    let mut query: String = ui.data(|d| d.get_temp(query_id)).unwrap_or_default();
    let search = ui.add(
        crate::theme::field(&mut query)
            .hint_text(t("글꼴 이름 찾기", "Find a font"))
            .desired_width(f32::INFINITY),
    );
    crate::ui_audit::mark(ui, &search, t("글꼴 찾기", "Find font"), "text");
    ui.data_mut(|d| d.insert_temp(query_id, query.clone()));
    let first = if reading { SAME_AS_UI } else { DEFAULT_UI };
    if ui
        .selectable_label(current_name.is_none(), t(first.0, first.1))
        .clicked()
    {
        picked = Some(None);
    }
    if reading {
        // Pretendard for reading even when the interface uses another font.
        let pretendard = "Pretendard";
        if ui
            .selectable_label(current_name.as_deref() == Some(pretendard), pretendard)
            .on_hover_text(t("프로그램에 들어 있는 기본 글꼴", "The bundled font"))
            .clicked()
        {
            picked = Some(Some(bundled_face()));
        }
    }
    match fonts::families(ui.ctx(), root, false) {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(t("설치된 글꼴을 찾는 중…", "Finding installed fonts…")).weak(),
                );
            });
        }
        Some(list) => {
            let needle = query.trim().to_lowercase();
            let shown: Vec<&Family> = list
                .iter()
                .filter(|f| needle.is_empty() || f.name.to_lowercase().contains(&needle))
                .filter(|f| f.name != "Pretendard" || !reading)
                .collect();
            if shown.is_empty() {
                ui.label(
                    RichText::new(if list.is_empty() {
                        t(
                            "한글을 그리는 다른 글꼴이 이 컴퓨터에 없습니다.",
                            "No other font with Korean is installed.",
                        )
                    } else {
                        t("찾는 글꼴이 없습니다.", "No font matches.")
                    })
                    .weak(),
                );
            }
            // A combo box scrolls on its own; a menu needs a scroll area.
            let rows = |ui: &mut egui::Ui| {
                for family in shown {
                    let selected = current_name.as_deref() == Some(family.name.as_str());
                    let mut label = family.name.clone();
                    if family.added {
                        label.push_str(t("  · 추가한 글꼴", "  · added"));
                    }
                    let mut response = ui.selectable_label(selected, label);
                    if family.bold.is_none() && !reading {
                        response = response.on_hover_text(t(
                            "굵은 모양이 없어 제목도 보통 굵기로 보입니다.",
                            "No bold face: titles use the regular weight.",
                        ));
                    }
                    if response.clicked() {
                        picked = Some(Some(family.face()));
                    }
                }
            };
            if scroll {
                egui::ScrollArea::vertical()
                    .id_salt((query_id, "list"))
                    .max_height(300.)
                    .auto_shrink([false, true])
                    .show(ui, rows);
            } else {
                rows(ui);
            }
        }
    }
    picked
}

/// Pretendard as a reading choice: the bundled file has no path, so it is
/// written out to the data folder once.
fn bundled_face() -> Face {
    Face {
        name: "Pretendard".into(),
        regular: fonts::FontFile {
            path: BUNDLED.into(),
            index: 0,
        },
        bold: None,
    }
}

/// The stored path that stands for the bundled Pretendard.
pub(crate) const BUNDLED: &str = "fonts/Pretendard-Regular.otf";

fn ensure_bundled(root: &std::path::Path) {
    let path = root.join(BUNDLED);
    if !path.exists() {
        let _ = std::fs::create_dir_all(root.join(fonts::ADDED));
        let _ = std::fs::write(
            &path,
            include_bytes!("../assets/fonts/Pretendard-Regular.otf"),
        );
    }
}

fn font_picker(a: &mut Atlas, ui: &mut egui::Ui, reading: bool) {
    let (face, empty, salt) = if reading {
        (&a.prefs.layout.fonts.reading, SAME_AS_UI, "reading-font")
    } else {
        (&a.prefs.layout.fonts.ui, DEFAULT_UI, "ui-font")
    };
    let name = current_name(a, face, empty);
    let label = if reading {
        a.t("본문 글꼴", "Reading font")
    } else {
        a.t("화면 글꼴", "Interface font")
    };
    let mut picked = None;
    let combo = egui::ComboBox::from_id_salt(salt)
        .width(ui.available_width().min(300.))
        .height(360.)
        .truncate()
        .selected_text(name)
        .show_ui(ui, |ui| {
            ui.set_min_width(260.);
            picked = font_list(a, ui, reading, egui::Id::new((salt, "query")), false);
        });
    crate::ui_audit::mark(ui, &combo.response, label, "combo");
    if let Some(face) = picked {
        let ctx = ui.ctx().clone();
        if reading {
            set_reading_face(a, &ctx, face);
        } else {
            set_ui_font(a, &ctx, face);
        }
    }
}

/// The body font list of the reading tools (Aa): the same choices as
/// 설정 → 글꼴과 크기 → 본문 글꼴, with a search box.
pub(crate) fn reading_font_list(a: &Atlas, ui: &mut egui::Ui) -> Option<Option<Face>> {
    font_list(a, ui, true, egui::Id::new("reading-tools-font-query"), true)
}

pub(crate) fn reading_font_choices(
    ui: &mut egui::Ui,
    english: bool,
    root: &std::path::Path,
    current: Option<String>,
) -> Option<Option<Face>> {
    font_choices(
        ui,
        english,
        root,
        current,
        true,
        egui::Id::new("reading-tools-font-query"),
        true,
    )
}

/// Sets the body font, writing the bundled Pretendard out first if that is
/// the choice.
pub(crate) fn set_reading_face(a: &mut Atlas, ctx: &egui::Context, face: Option<Face>) {
    if face
        .as_ref()
        .is_some_and(|f| f.regular.path == std::path::Path::new(BUNDLED))
    {
        ensure_bundled(&a.root);
    }
    set_reading_font(a, ctx, face);
}

fn add_font_file(a: &mut Atlas, ctx: &egui::Context) {
    let Some(path) = rfd::FileDialog::new()
        .set_title(a.t("글꼴 파일 추가", "Add a font file"))
        .add_filter(a.t("글꼴", "Fonts"), &["ttf", "otf", "ttc", "otc"])
        .pick_file()
    else {
        return;
    };
    match fonts::add_file(&path, &a.root) {
        Ok(families) => {
            let family = &families[0];
            a.status = format!(
                "{} '{}'",
                a.t(
                    "글꼴을 추가하고 화면 글꼴로 정했습니다:",
                    "Added and applied the font"
                ),
                family.name
            );
            a.prefs.layout.fonts.ui = Some(family.face());
            fonts::families(ctx, &a.root, true);
            save(a, ctx);
        }
        Err(why) => {
            a.status = format!(
                "{}: {why}",
                a.t("글꼴을 추가하지 못했습니다", "Could not add the font")
            );
        }
    }
}

fn chips<T: Copy + PartialEq>(ui: &mut egui::Ui, options: &[(T, String)], current: T) -> Option<T> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        for (value, label) in options {
            if ui.selectable_label(*value == current, label).clicked() {
                picked = Some(*value);
            }
        }
    });
    picked
}

fn stepper(ui: &mut egui::Ui, value: &str, minus: &str, plus: &str, width: f32) -> i8 {
    let mut direction = 0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let less = ui
            .add_sized([28., 26.], egui::Button::new("−"))
            .on_hover_text(minus);
        crate::ui_audit::mark(ui, &less, minus, "button");
        if less.clicked() {
            direction = -1;
        }
        ui.add_sized(
            [width, 26.],
            egui::Label::new(RichText::new(value).strong()),
        );
        let more = ui
            .add_sized([28., 26.], egui::Button::new("+"))
            .on_hover_text(plus);
        crate::ui_audit::mark(ui, &more, plus, "button");
        if more.clicked() {
            direction = 1;
        }
    });
    direction
}

fn reading_step(a: &mut Atlas, ctx: &egui::Context, direction: i8) {
    use crate::writing::reading_size;
    let size = reading_size::normalize(a.prefs.layout.size + f32::from(direction));
    if size != a.prefs.layout.size {
        a.prefs.layout.size = size;
        save(a, ctx);
    }
}

fn preview(a: &Atlas, ui: &mut egui::Ui) {
    let colors = theme::palette(a.prefs.layout.theme);
    let frame = egui::Frame::new()
        .fill(colors.canvas)
        .stroke(egui::Stroke::new(1_f32, colors.line))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::overline(ui, a.t("미리 보기", "Preview")));
            ui.add_space(4.);
            ui.label(theme::headline(SAMPLE_TITLE, 20.));
            ui.add(egui::Label::new(SAMPLE_BODY).wrap());
            ui.label(RichText::new(SAMPLE_FIGURES).small().weak());
            ui.add_space(8.);
            ui.separator();
            ui.add_space(4.);
            ui.label(theme::overline(ui, a.t("본문", "Reading")));
            let size = crate::writing::reading_size::normalize(a.prefs.layout.size);
            ui.add(
                egui::Label::new(RichText::new(SAMPLE_READING).font(theme::reading_font(size)))
                    .wrap(),
            );
        });
    crate::ui_audit::mark(ui, &frame.response, a.t("미리 보기", "Preview"), "region");
}

/// 화면 크기: − 100% + and the sizes to jump to. Returns the size picked.
/// The same controls stand in 설정 and in a post's 읽기 설정.
pub(crate) fn zoom_controls(ui: &mut egui::Ui, en: bool, zoom: f32) -> Option<f32> {
    let t = |ko: &'static str, english: &'static str| if en { english } else { ko };
    let zoom = fonts::normalize_zoom(zoom);
    let mut picked = None;
    ui.horizontal(|ui| {
        let direction = stepper(
            ui,
            &percent(zoom),
            t("화면 작게", "Zoom out"),
            t("화면 크게", "Zoom in"),
            52.,
        );
        if direction != 0 {
            picked = Some(fonts::step_zoom(zoom, direction > 0));
        }
        let options: Vec<_> = fonts::ZOOM_PRESETS
            .iter()
            .map(|&z| ((z * 100.).round() as i32, percent(z)))
            .collect();
        if let Some(preset) = chips(ui, &options, (zoom * 100.).round() as i32) {
            picked = Some(preset as f32 / 100.);
        }
    });
    picked
}

/// The settings section.
pub(crate) fn section(a: &mut Atlas, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if let Some(problem) = fonts::problem() {
        ui.add_space(2.);
        ui.colored_label(ui.visuals().warn_fg_color, problem);
    }
    crate::settings::row(
        ui,
        a.t("화면 크기", "Zoom"),
        a.t(
            "제목 · 글자 · 여백을 함께 키우거나 줄여 화면의 비율을 그대로 둡니다. 5%씩 바뀝니다. Ctrl+= 크게 · Ctrl+- 작게 · Ctrl+0 기본 · Ctrl+마우스 휠.",
            "Scales titles, text and spacing together. Moves by 5 %. Ctrl+= larger · Ctrl+- smaller · Ctrl+0 default · Ctrl+wheel.",
        ),
        |ui| {
            if let Some(zoom) = zoom_controls(ui, a.prefs.english, a.prefs.layout.zoom) {
                set_zoom(a, &ctx, zoom);
            }
        },
    );
    crate::settings::row(
        ui,
        a.t("4K 화면 맞춤", "Fit 4K screens"),
        a.t(
            "4K 모니터인데 Windows 배율이 150%보다 낮으면 글자가 작아지지 않게 화면 전체를 150%만큼 키웁니다. 배율이 150% 이상이면 그대로입니다.",
            "On a 4K monitor that Windows shows below 150 %, draws the whole app as at 150 %. No change at 150 % and above.",
        ),
        |ui| {
            let mut on = a.prefs.layout.screen_fit != Some(false);
            let label = a.t("자동", "Automatic");
            if theme::check(ui, &mut on, label).changed() {
                a.prefs.layout.screen_fit = Some(on);
                save(a, &ctx);
            }
        },
    );
    crate::settings::row(
        ui,
        a.t("글자 크기", "Text size"),
        a.t(
            "메뉴와 표의 글자만 한 단계씩 조정합니다. 더 크게 보려면 화면 크기를 키우세요.",
            "Menu and table text, in small steps. For more, raise the zoom.",
        ),
        |ui| {
            let options: Vec<_> = fonts::TEXT_SIZES
                .iter()
                .map(|&(size, ko, en)| ((size as i32), a.t(ko, en).to_owned()))
                .collect();
            if let Some(size) = chips(ui, &options, a.prefs.font.round() as i32) {
                a.prefs.font = size as f32;
                save(a, &ctx);
            }
        },
    );
    crate::settings::row(
        ui,
        a.t("화면 글꼴", "Interface font"),
        a.t(
            "메뉴 · 표 · 제목에 쓰는 글꼴입니다. 이 컴퓨터에 설치된 한글 글꼴에서 고릅니다. 고르면 바로 바뀝니다.",
            "Menus, tables and titles. Choose from the Korean fonts installed on this computer.",
        ),
        |ui| {
            font_picker(a, ui, false);
            ui.horizontal_wrapped(|ui| {
                let add = ui.button(a.t("파일에서 글꼴 추가…", "Add from file…"));
                crate::ui_audit::mark(ui, &add, a.t("파일에서 글꼴 추가", "Add from file"), "button");
                if add.clicked() {
                    add_font_file(a, &ctx);
                }
                let again = ui
                    .button(a.t("목록 새로 고침", "Refresh list"))
                    .on_hover_text(a.t("방금 설치한 글꼴을 찾습니다.", "Find newly installed fonts."));
                if again.clicked() {
                    fonts::families(&ctx, &a.root, true);
                }
            });
        },
    );
    crate::settings::row(
        ui,
        a.t("본문 글꼴", "Reading font"),
        a.t(
            "문서 · 리포트 요약 · 공시 · 블로그 글 · 투자 서한의 본문 글꼴입니다. 제목은 화면 글꼴을 그대로 씁니다.",
            "Body text of documents, reports, posts and letters. Titles keep the interface font.",
        ),
        |ui| font_picker(a, ui, true),
    );
    crate::settings::row(
        ui,
        a.t("본문 글자 크기", "Reading text size"),
        a.t(
            "문서 · 리포트 요약 · 공시 · 블로그 글 · 투자 서한 본문의 크기입니다. 읽는 화면에서는 Ctrl+= · Ctrl+- · Ctrl+마우스 휠로도 바꿉니다.",
            "Body text of documents, reports, posts and letters. In a reader, Ctrl+=, Ctrl+- and Ctrl+wheel change it too.",
        ),
        |ui| {
            use crate::writing::reading_size;
            let mut size = reading_size::normalize(a.prefs.layout.size);
            let slider = crate::reading_tools::exact(
                ui,
                egui::Slider::new(&mut size, reading_size::MIN..=reading_size::MAX)
                    .integer()
                    .suffix(" px"),
            );
            if slider.changed() {
                a.prefs.layout.size = size;
                save(a, &ctx);
            }
        },
    );
    crate::settings::row(
        ui,
        a.t("본문 너비", "Text width"),
        a.t(
            "글 한 줄이 차지하는 최대 너비입니다. 가득은 화면 폭을 모두 씁니다. 모든 글 화면에 함께 적용됩니다.",
            "The longest a line of text runs. Full uses the whole room. Shared by every reading screen.",
        ),
        |ui| {
            let mut look = crate::reading_tools::Look::of(&a.prefs.layout);
            if crate::reading_tools::width_row(ui, a.prefs.english, &mut look) {
                look.apply(&mut a.prefs.layout);
                save(a, &ctx);
            }
        },
    );
    ui.add_space(10.);
    preview(a, ui);
    let default = a.prefs.layout.fonts.is_default()
        && a.prefs.font == 14.
        && (a.prefs.layout.zoom - 1.).abs() < 0.001
        && a.prefs.layout.size == crate::writing::reading_size::DEFAULT
        && crate::reading_tools::Look::of(&a.prefs.layout).measure()
            == crate::reading_tools::Look::default().measure();
    ui.add_space(10.);
    let reset = ui.add_enabled(
        !default,
        egui::Button::new(a.t("모두 기본값으로", "Reset all")),
    );
    crate::ui_audit::mark(ui, &reset, a.t("모두 기본값으로", "Reset all"), "button");
    if reset.clicked() {
        a.prefs.layout.fonts = Default::default();
        a.prefs.font = 14.;
        a.prefs.layout.zoom = 1.;
        a.prefs.layout.size = crate::writing::reading_size::DEFAULT;
        a.prefs.layout.document_width = crate::reading_tools::Look::default().width;
        a.prefs.layout.reader.width = Default::default();
        a.prefs.layout.reader.wide = false;
        save(a, &ctx);
    }
}

/// The 글자 part of the View menu: the sizes and fonts at hand.
pub(crate) fn view_menu(a: &mut Atlas, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.label(theme::headline(a.t("글꼴과 크기", "Fonts and size"), 12.).weak());
    let line = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.horizontal(|ui| {
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
        });
    };
    let mut zoom_step = 0;
    let zoom = percent(fonts::normalize_zoom(a.prefs.layout.zoom));
    let (zoom_out, zoom_in) = (a.t("화면 작게", "Zoom out"), a.t("화면 크게", "Zoom in"));
    line(ui, a.t("화면 크기", "Zoom"), &mut |ui| {
        // Right to left: + first.
        let inverted = stepper_rtl(ui, &zoom, zoom_out, zoom_in, 44.);
        zoom_step = inverted;
    });
    if zoom_step != 0 {
        step(a, &ctx, zoom_step);
    }
    let mut reading = 0;
    let size = format!(
        "{:.0}",
        crate::writing::reading_size::normalize(a.prefs.layout.size)
    );
    let (smaller, larger) = (
        a.t("본문 작게", "Smaller text"),
        a.t("본문 크게", "Larger text"),
    );
    line(ui, a.t("본문 글자", "Reading text"), &mut |ui| {
        reading = stepper_rtl(ui, &size, smaller, larger, 44.);
    });
    if reading != 0 {
        reading_step(a, &ctx, reading);
    }
    let name = current_name(a, &a.prefs.layout.fonts.ui, DEFAULT_UI);
    let mut picked_ui = None;
    ui.menu_button(
        format!("{}: {name}", a.t("화면 글꼴", "Interface font")),
        |ui| {
            ui.set_min_width(240.);
            if let Some(face) = font_list(a, ui, false, egui::Id::new("menu-font-query"), true) {
                picked_ui = Some(face);
                ui.close_menu();
            }
        },
    );
    if let Some(face) = picked_ui {
        set_ui_font(a, &ctx, face);
    }
    let name = current_name(a, &a.prefs.layout.fonts.reading, SAME_AS_UI);
    let mut picked_reading = None;
    ui.menu_button(
        format!("{}: {name}", a.t("본문 글꼴", "Reading font")),
        |ui| {
            ui.set_min_width(240.);
            if let Some(face) = reading_font_list(a, ui) {
                picked_reading = Some(face);
                ui.close_menu();
            }
        },
    );
    if let Some(face) = picked_reading {
        set_reading_face(a, &ctx, face);
    }
    if ui
        .button(a.t("글꼴과 크기 설정…", "Font settings…"))
        .clicked()
    {
        open_settings(a);
        ui.close_menu();
    }
}

/// A stepper laid out right to left (inside a right-aligned row).
fn stepper_rtl(ui: &mut egui::Ui, value: &str, minus: &str, plus: &str, width: f32) -> i8 {
    let mut direction = 0;
    ui.spacing_mut().item_spacing.x = 4.;
    let more = ui
        .add_sized([26., 24.], egui::Button::new("+"))
        .on_hover_text(plus);
    crate::ui_audit::mark(ui, &more, plus, "button");
    if more.clicked() {
        direction = 1;
    }
    ui.add_sized(
        [width, 24.],
        egui::Label::new(RichText::new(value).strong()),
    );
    let less = ui
        .add_sized([26., 24.], egui::Button::new("−"))
        .on_hover_text(minus);
    crate::ui_audit::mark(ui, &less, minus, "button");
    if less.clicked() {
        direction = -1;
    }
    direction
}

pub(crate) fn open_settings(a: &mut Atlas) {
    a.desk.settings_tab = SECTION;
    a.navigate(Page::Settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_reading_face_is_written_once_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        ensure_bundled(dir.path());
        ensure_bundled(dir.path());
        let loaded = fonts::load(&bundled_face(), dir.path()).unwrap();
        assert!(loaded.bold.is_none());
    }
}

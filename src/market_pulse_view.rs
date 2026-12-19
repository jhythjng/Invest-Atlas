//! 홈의 투자 환경: 종합 신호, 금리·환율·유동성·시장 지표 카드와 국내 업종·수급 지도.
use crate::{
    app::Atlas,
    market_pulse::{
        indicator_by_id, signed, Band, Climate, Flow, Indicator, Industry, Pillar, Pulse, Series,
        Signal, Snapshot, Tone, Unit, MONTH,
    },
    quotes, research_desk,
    theme::{self, Palette},
    ui_audit,
};
use chrono::Local;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind,
};

const GAP: f32 = 16.;
const CARD_GAP: f32 = 10.;
const CARD_MIN: f32 = 190.;

const RATES: [&str; 6] = ["us2y", "us10y", "us_curve", "kr3y", "kr10y", "kr_us"];
const CURRENCIES: [&str; 4] = ["usdkrw", "dxy", "jpykrw", "eurkrw"];
const MARKETS: [&str; 6] = ["kospi", "kosdaq", "spx", "nasdaq", "wti", "gold"];
const LIQUIDITY: [&str; 4] = ["net_liquidity", "nfci", "hy", "vix"];

#[derive(Clone, Copy)]
struct Look {
    english: bool,
    colors: Palette,
    /// Korean convention: rising values in red.
    local: bool,
}

impl Look {
    fn t(self, korean: &'static str, english: &'static str) -> &'static str {
        if self.english {
            english
        } else {
            korean
        }
    }

    fn tone(self, tone: Option<Tone>) -> Color32 {
        match tone {
            Some(Tone::Support) => self.colors.positive,
            Some(Tone::Burden) => self.colors.negative,
            _ => self.colors.muted,
        }
    }
}

/// The market environment block at the top of the home screen.
pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    a.pulse.ensure(ui.ctx());
    let look = Look {
        english: a.prefs.english,
        colors: theme::palette(a.prefs.layout.theme),
        local: a.prefs.layout.local_colors,
    };
    let refresh = hero(ui, look, &a.pulse);
    if let Some(snapshot) = &a.pulse.snapshot {
        let climate = snapshot.climate();
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        sections(ui, look, snapshot, &climate);
    }
    if refresh {
        a.pulse.refresh();
    }
}

fn hero(ui: &mut egui::Ui, look: Look, pulse: &Pulse) -> bool {
    let mut refresh = false;
    theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::overline(ui, look.t("오늘의 투자 환경", "Market climate")));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = look.t("시장 지표 새로 고침", "Refresh indicators");
                let button = ui.add_enabled(!pulse.loading, egui::Button::new(label));
                ui_audit::mark_scrolled(ui, &button, label, "button");
                refresh = button.clicked();
                status(ui, look, pulse);
            });
        });
        let Some(snapshot) = &pulse.snapshot else {
            ui.add_space(6.);
            ui.label(theme::headline(
                if pulse.offline {
                    look.t("시장 지표를 불러오지 못했습니다", "Indicators unavailable")
                } else {
                    look.t("시장 지표를 불러오는 중…", "Loading indicators…")
                },
                22.,
            ));
            ui.label(
                RichText::new(if pulse.offline {
                    look.t(
                        "인터넷 연결을 확인한 뒤 새로 고침을 누르세요. NAVER 증권과 FRED의 공개 자료를 사용합니다.",
                        "Check the connection and refresh. Data comes from NAVER Finance and FRED.",
                    )
                } else {
                    look.t(
                        "미국·한국 국채 금리, 환율, 유동성, 지수와 업종 흐름을 모읍니다.",
                        "Collecting yields, currencies, liquidity, indices and industries.",
                    )
                })
                .color(look.colors.muted),
            );
            return;
        };
        let climate = snapshot.climate();
        ui.add_space(4.);
        let width = ui.available_width();
        if width >= 860. {
            let left = 300_f32.min(width * 0.32);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP + 6.;
                ui.allocate_ui_with_layout(vec2(left, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    verdict(ui, look, &climate);
                });
                ui.vertical(|ui| pillars(ui, look, &climate, 3));
            });
        } else {
            verdict(ui, look, &climate);
            ui.add_space(8.);
            pillars(ui, look, &climate, if width >= 520. { 2 } else { 1 });
        }
        shortcuts(ui, look);
    });
    refresh
}

/// Sections of the home screen, in order, for the shortcut row.
const SECTIONS: [(&str, &str, &str); 6] = [
    ("rates", "금리", "Rates"),
    ("currencies", "환율", "Currencies"),
    ("liquidity", "유동성", "Liquidity"),
    ("markets", "지수·원자재", "Indices"),
    ("domestic", "업종·수급", "Industries"),
    ("work", "오늘의 작업", "Today's work"),
];

fn jump_id() -> egui::Id {
    egui::Id::new("market-pulse-jump")
}

fn shortcuts(ui: &mut egui::Ui, look: Look) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.;
        ui.label(
            RichText::new(look.t("바로 가기", "Jump to"))
                .small()
                .color(look.colors.muted),
        );
        for (key, korean, english) in SECTIONS {
            let label = look.t(korean, english);
            let response = ui.link(RichText::new(label).small());
            ui_audit::mark_scrolled(ui, &response, &format!("바로 가기: {korean}"), "link");
            if response.clicked() {
                let jump: Jump = (key, JUMP_FRAMES, f32::NAN, ui.input(|input| input.time));
                ui.ctx().data_mut(|data| data.insert_temp(jump_id(), jump));
            }
        }
    });
}

/// Frames over which a chosen section keeps being brought to the top, so a
/// scroll that is still easing out cannot cancel the jump.
const JUMP_FRAMES: u32 = 90;

/// Seconds after which egui's own scroll animation (at most 0.3 s) is over.
const SCROLL_EASE: f64 = 0.4;

/// The chosen section, frames left, its last distance from the top and when
/// the jump began.
type Jump = (&'static str, u32, f32, f64);

/// Ends a jump still under way, for a page that is being reset to its top.
pub(crate) fn cancel_jump(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Jump>(jump_id()));
}

/// Scrolls a section to the top of the view when its shortcut was chosen.
pub(crate) fn land(ui: &egui::Ui, response: &egui::Response, key: &'static str) {
    let Some((target, frames, last_gap, start)) =
        ui.ctx().data(|data| data.get_temp::<Jump>(jump_id()))
    else {
        return;
    };
    if target != key {
        return;
    }
    // egui leaves one item spacing above a target aligned to the top.
    let gap = response.rect.top() - ui.clip_rect().top();
    let arrived = gap.abs() <= ui.spacing().item_spacing.y + 4.;
    // On a tall screen a section near the end cannot reach the top: once the
    // page stops moving the jump is over, and a wheel or drag by the reader
    // ends it at once so the page never pulls against them. egui eases a
    // scroll in, so the first frames barely move: only a page that is still
    // after the easing has had time to finish counts as stuck. Only a new
    // wheel step counts as the reader's: the eased rest of a wheel turn that
    // brought the shortcuts into view must not cancel the jump it led to.
    let eased = ui.input(|input| input.time) - start > SCROLL_EASE;
    let stuck = eased && (gap - last_gap).abs() < 0.5;
    let reader = ui
        .ctx()
        .input(|input| input.raw_scroll_delta.y != 0. || input.pointer.is_decidedly_dragging());
    let done = arrived || stuck || reader || frames == 0;
    ui.ctx().data_mut(|data| {
        if done {
            data.remove::<Jump>(jump_id());
        } else {
            data.insert_temp(jump_id(), (key, frames - 1, gap, start));
        }
    });
    if !done {
        response.scroll_to_me(Some(Align::Min));
        ui.ctx().request_repaint();
    }
}

fn status(ui: &mut egui::Ui, look: Look, pulse: &Pulse) {
    if pulse.loading {
        ui.add(egui::Spinner::new().size(14.));
        ui.label(
            RichText::new(look.t("갱신 중", "Updating"))
                .small()
                .color(look.colors.muted),
        );
        return;
    }
    let Some(snapshot) = &pulse.snapshot else {
        return;
    };
    if !pulse.failed.is_empty() {
        let text = if pulse.offline {
            look.t("연결 실패 · 저장된 값", "Offline · cached values")
                .to_owned()
        } else if look.english {
            format!("{} not updated", pulse.failed.len())
        } else {
            format!("{}개 갱신 실패", pulse.failed.len())
        };
        ui.label(
            RichText::new(text)
                .small()
                .color(ui.visuals().warn_fg_color),
        )
        .on_hover_text(pulse.failed.join(", "));
    }
    if let Some(time) = snapshot.fetched {
        let local = time.with_timezone(&Local);
        let text = if look.english {
            format!("NAVER Finance · FRED · {}", local.format("%b %-d %H:%M"))
        } else {
            format!(
                "NAVER 증권 · FRED · {} 갱신",
                local.format("%-m월 %-d일 %H:%M")
            )
        };
        ui.label(RichText::new(text).small().color(look.colors.muted));
    }
}

/// Overall band, a five-step bar and the tally of signals.
fn verdict(ui: &mut egui::Ui, look: Look, climate: &Climate) {
    ui.spacing_mut().item_spacing.y = 6.;
    let band = climate.band();
    let color = match band {
        Some(Band::Support | Band::StrongSupport) => look.colors.positive,
        Some(Band::Burden | Band::StrongBurden) => look.colors.negative,
        _ => ui.visuals().strong_text_color(),
    };
    ui.label(
        RichText::new(look.t("주식 투자 환경", "For stocks"))
            .small()
            .color(look.colors.muted),
    );
    ui.label(
        theme::headline(
            band.map_or(look.t("판단 보류", "Not enough data"), |band| {
                band.label(look.english)
            }),
            30.,
        )
        .color(color),
    );
    scale(ui, look, climate);
    let tally = if look.english {
        format!(
            "Tailwind {} · Neutral {} · Headwind {}",
            climate.count(Tone::Support),
            climate.count(Tone::Neutral),
            climate.count(Tone::Burden)
        )
    } else {
        format!(
            "우호 {} · 중립 {} · 부담 {}",
            climate.count(Tone::Support),
            climate.count(Tone::Neutral),
            climate.count(Tone::Burden)
        )
    };
    ui.label(RichText::new(tally).strong());
    ui.label(
        RichText::new(look.t(
            "공개 지표에 정해진 기준을 적용한 참고 신호입니다. 기준은 각 항목에 마우스를 올리면 보입니다.",
            "A rule-based reading of public indicators. Hover an item for its rule.",
        ))
        .small()
        .color(look.colors.muted),
    );
}

/// Five zones from strong headwind to strong tailwind with a marker at the score.
fn scale(ui: &mut egui::Ui, look: Look, climate: &Climate) {
    let width = ui.available_width().min(320.);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
    let painter = ui.painter();
    let bar = Rect::from_min_size(rect.min + vec2(0., 8.), vec2(width, 8.));
    let step = bar.width() / Band::ALL.len() as f32;
    let active = climate.band();
    for (index, band) in Band::ALL.iter().enumerate() {
        let color = match band {
            Band::StrongBurden => look.colors.negative,
            Band::Burden => theme::tint(look.colors.negative, look.colors.muted, 0.45),
            Band::Neutral => look.colors.muted,
            Band::Support => theme::tint(look.colors.positive, look.colors.muted, 0.45),
            Band::StrongSupport => look.colors.positive,
        };
        let alpha = if active == Some(*band) { 1. } else { 0.3 };
        let segment = Rect::from_min_max(
            pos2(bar.left() + step * index as f32 + 1., bar.top()),
            pos2(bar.left() + step * (index + 1) as f32 - 1., bar.bottom()),
        );
        painter.rect_filled(segment, 3., color.gamma_multiply(alpha));
    }
    if active.is_some() {
        let span = (Pillar::ALL.len() * 2) as f32;
        let fraction = ((climate.score as f32 + Pillar::ALL.len() as f32) / span).clamp(0., 1.);
        let x = bar.left() + fraction * bar.width();
        let ink = ui.visuals().strong_text_color();
        painter.add(Shape::convex_polygon(
            vec![
                pos2(x, bar.top() - 1.),
                pos2(x - 5., bar.top() - 8.),
                pos2(x + 5., bar.top() - 8.),
            ],
            ink,
            Stroke::NONE,
        ));
    }
    let font = FontId::proportional(11.);
    painter.text(
        pos2(bar.left(), bar.bottom() + 3.),
        Align2::LEFT_TOP,
        look.t("부담", "Headwind"),
        font.clone(),
        look.colors.negative,
    );
    painter.text(
        pos2(bar.center().x, bar.bottom() + 3.),
        Align2::CENTER_TOP,
        look.t("중립", "Neutral"),
        font.clone(),
        look.colors.muted,
    );
    painter.text(
        pos2(bar.right(), bar.bottom() + 3.),
        Align2::RIGHT_TOP,
        look.t("우호", "Tailwind"),
        font,
        look.colors.positive,
    );
}

fn pillars(ui: &mut egui::Ui, look: Look, climate: &Climate, columns: usize) {
    let width = ui.available_width();
    let cell = (width - CARD_GAP * (columns - 1) as f32) / columns as f32;
    for row in climate.signals.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for signal in row {
                pillar(ui, look, signal, cell);
            }
        });
        ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
    }
}

fn pillar(ui: &mut egui::Ui, look: Look, signal: &Signal, width: f32) {
    let color = look.tone(signal.tone);
    let frame = egui::Frame::new()
        .fill(theme::tint(ui.visuals().faint_bg_color, color, 0.06))
        .stroke(Stroke::new(
            1_f32,
            theme::tint(ui.visuals().window_stroke.color, color, 0.35),
        ))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10));
    let shown = frame.show(ui, |ui| {
        ui.set_width(width - 26.);
        ui.set_min_height(66.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.5, color);
                ui.label(RichText::new(signal.pillar.label(look.english)).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            signal.tone.map_or(look.t("자료 부족", "No data"), |tone| {
                                tone.label(look.english)
                            }),
                        )
                        .strong()
                        .color(color),
                    );
                });
            });
            ui.add(egui::Label::new(&signal.summary).wrap());
            if !signal.detail.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&signal.detail)
                            .small()
                            .color(look.colors.muted),
                    )
                    .wrap(),
                );
            }
        });
    });
    let name = signal.pillar.label(look.english);
    let response = shown.response.on_hover_text(signal.pillar.rule());
    ui_audit::mark_scrolled(ui, &response, &format!("투자 환경: {name}"), "group");
}

/// Indicator panels: two per row on wide screens, then the domestic market map.
fn sections(ui: &mut egui::Ui, look: Look, snapshot: &Snapshot, climate: &Climate) {
    let width = ui.available_width();
    // Side by side, both panels of a row wrap to the same number of card
    // rows, so a wide screen does not leave one panel half as tall.
    let cap = if width >= 1000. { 3 } else { 4 };
    let tone = |pillar: Pillar| {
        climate
            .signals
            .iter()
            .find(|signal| signal.pillar == pillar)
            .cloned()
    };
    let rates = |ui: &mut egui::Ui| {
        let note = snapshot
            .get("fed")
            .and_then(|series| series.last())
            .map(|(_, value)| {
                if look.english {
                    format!("Fed funds upper {value:.2}%")
                } else {
                    format!("미 기준금리 상단 {value:.2}%")
                }
            });
        group(
            ui,
            look,
            "rates",
            look.t("금리 · 미국과 한국 국채", "Rates · US and Korea"),
            &[tone(Pillar::Rates)],
            note,
            snapshot,
            &RATES,
            cap,
        );
    };
    let currencies = |ui: &mut egui::Ui| {
        group(
            ui,
            look,
            "currencies",
            look.t("환율 · 달러", "Currencies"),
            &[tone(Pillar::Currency)],
            None,
            snapshot,
            &CURRENCIES,
            cap,
        );
    };
    let markets = |ui: &mut egui::Ui| {
        group(
            ui,
            look,
            "markets",
            look.t("지수 · 원자재", "Indices · commodities"),
            &[tone(Pillar::Trend)],
            None,
            snapshot,
            &MARKETS,
            cap,
        );
    };
    let liquidity = |ui: &mut egui::Ui| {
        group(
            ui,
            look,
            "liquidity",
            look.t("유동성 · 위험 심리", "Liquidity · risk"),
            &[tone(Pillar::Liquidity), tone(Pillar::Risk)],
            breakdown(look, snapshot),
            snapshot,
            &LIQUIDITY,
            cap,
        );
    };
    if width >= 1000. {
        let left = ((width - GAP) * 0.58).floor();
        let right = width - GAP - left;
        research_desk::split(
            ui,
            left,
            right,
            &mut (),
            |_, ui| rates(ui),
            |_, ui| currencies(ui),
        );
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        research_desk::split(
            ui,
            left,
            right,
            &mut (),
            |_, ui| markets(ui),
            |_, ui| liquidity(ui),
        );
    } else {
        rates(ui);
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        currencies(ui);
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        liquidity(ui);
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        markets(ui);
    }
    ui.add_space(GAP - ui.spacing().item_spacing.y);
    domestic(ui, look, snapshot, tone(Pillar::Breadth));
}

/// Net liquidity components as one line.
fn breakdown(look: Look, snapshot: &Snapshot) -> Option<String> {
    let value = |id: &str| snapshot.get(id).and_then(|series| series.last());
    let (day, assets) = value("walcl")?;
    let (_, tga) = value("tga")?;
    let (_, rrp) = value("rrp")?;
    let indicator = |id| indicator_by_id(id).map(|i| i.unit).unwrap_or(Unit::Level);
    Some(if look.english {
        format!(
            "Fed assets {} − TGA {} − reverse repo {} ({})",
            amount(assets, indicator("walcl"), true),
            amount(tga, indicator("tga"), true),
            amount(rrp, indicator("rrp"), true),
            day.format("%m.%d")
        )
    } else {
        format!(
            "연준 자산 {} − TGA {} − 역레포 {} ({} 기준)",
            amount(assets, indicator("walcl"), false),
            amount(tga, indicator("tga"), false),
            amount(rrp, indicator("rrp"), false),
            day.format("%m.%d")
        )
    })
}

fn heading(ui: &mut egui::Ui, look: Look, title: &str, signals: &[Option<Signal>]) {
    ui.horizontal(|ui| {
        ui.label(theme::headline(title, 17.));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for signal in signals.iter().rev().flatten() {
                chip(ui, look, signal);
            }
        });
    });
}

fn chip(ui: &mut egui::Ui, look: Look, signal: &Signal) {
    let color = look.tone(signal.tone);
    let text = format!(
        "{} {}",
        signal.pillar.label(look.english),
        signal
            .tone
            .map_or(look.t("자료 부족", "No data"), |tone| tone
                .label(look.english))
    );
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(12.), color);
    let size = galley.size() + vec2(16., 8.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(
        rect,
        10.,
        theme::tint(ui.visuals().faint_bg_color, color, 0.14),
    );
    ui.painter().rect_stroke(
        rect,
        10.,
        Stroke::new(
            1_f32,
            theme::tint(ui.visuals().window_stroke.color, color, 0.4),
        ),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + vec2(8., 4.), galley, color);
    let detail = if signal.detail.is_empty() {
        signal.summary.clone()
    } else {
        format!("{} · {}", signal.summary, signal.detail)
    };
    response.on_hover_text(format!("{detail}\n기준: {}", signal.pillar.rule()));
}

#[allow(clippy::too_many_arguments)]
fn group(
    ui: &mut egui::Ui,
    look: Look,
    key: &'static str,
    title: &str,
    signals: &[Option<Signal>],
    note: Option<String>,
    snapshot: &Snapshot,
    ids: &[&str],
    cap: usize,
) {
    let shown = theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        heading(ui, look, title, signals);
        if let Some(note) = note {
            ui.label(RichText::new(note).small().color(look.colors.muted));
        }
        ui.add_space(4.);
        let width = ui.available_width();
        let columns = (((width + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor() as usize)
            .clamp(1, ids.len().min(cap));
        // Spread cards evenly over rows so the last row is not left with one card.
        let rows = ids.len().div_ceil(columns);
        let columns = ids.len().div_ceil(rows);
        let cell = (width - CARD_GAP * (columns - 1) as f32) / columns as f32;
        for row in ids.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                for id in row {
                    if let Some(indicator) = indicator_by_id(id) {
                        card(ui, look, indicator, snapshot.get(id).as_deref(), cell);
                    }
                }
            });
            ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
        }
    });
    ui_audit::mark_scrolled(ui, &shown.response, title, "group");
    land(ui, &shown.response, key);
}

fn card(ui: &mut egui::Ui, look: Look, indicator: &Indicator, series: Option<&Series>, width: f32) {
    let visuals = ui.visuals().clone();
    let frame = egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.window_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10));
    let shown = frame.show(ui, |ui| {
        ui.set_width(width - 26.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let name = indicator.label(look.english);
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(name).small().strong()).truncate());
                if let Some((day, _)) = series.and_then(Series::last) {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(day.format("%m.%d").to_string())
                                .small()
                                .color(look.colors.muted),
                        );
                    });
                }
            });
            let Some(series) = series.filter(|series| series.last().is_some()) else {
                ui.label(theme::headline("—", 21.).color(look.colors.muted));
                ui.label(
                    RichText::new(look.t("자료 없음", "No data"))
                        .small()
                        .color(look.colors.muted),
                );
                ui.add_space(30.);
                return;
            };
            let (_, value) = series.last().unwrap_or_default();
            ui.label(theme::headline(
                amount(value, indicator.unit, look.english),
                21.,
            ));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let weekly = series
                    .last()
                    .zip(series.previous())
                    .is_some_and(|((last, _), (previous, _))| (last - previous).num_days() >= 5);
                if let Some((text, sign)) = change(series, indicator.unit, None, look.english) {
                    let label = match (weekly, look.english) {
                        (true, false) => "전주",
                        (false, false) => "전일",
                        (true, true) => "1W",
                        (false, true) => "1D",
                    };
                    ui.label(
                        RichText::new(format!("{label} {text}"))
                            .small()
                            .color(quotes::change_color(ui, sign, look.local)),
                    );
                }
                if let Some((text, sign)) =
                    change(series, indicator.unit, Some(MONTH), look.english)
                {
                    ui.label(
                        RichText::new(format!("{} {text}", look.t("1개월", "1M")))
                            .small()
                            .color(quotes::change_color(ui, sign, look.local)),
                    );
                }
            });
            ui.add_space(2.);
            spark(ui, look, series, ui.available_width(), 30.);
        });
    });
    let response =
        shown
            .response
            .on_hover_text(format!("{}\n{}", indicator.hint, indicator.source()));
    let name = indicator.label(look.english);
    ui_audit::mark_scrolled(ui, &response, &format!("지표: {name}"), "group");
}

/// Formatted change and its sign; over the previous observation when `days` is `None`.
fn change(series: &Series, unit: Unit, days: Option<u64>, english: bool) -> Option<(String, f64)> {
    let difference = match days {
        Some(days) => series.change_over(days)?,
        None => series.change()?,
    };
    let percent = || match days {
        Some(days) => series.percent_over(days),
        None => series.percent(),
    };
    let text = match unit {
        Unit::Yield | Unit::Spread => {
            let bp = difference * 100.;
            format!("{}bp", signed(bp, if bp.abs() < 10. { 1 } else { 0 }))
        }
        Unit::Won | Unit::Index | Unit::Dollar => format!("{}%", signed(percent()?, 2)),
        // Millions of dollars: weekly moves are tens of billions.
        Unit::Trillions if english => format!("{}B", signed(difference / 1000., 1)),
        Unit::Trillions => {
            let hundreds = difference / 100.;
            let sign = if hundreds >= 0.5 { "+" } else { "" };
            format!("{sign}{}억", grouped(hundreds, 0))
        }
        Unit::Billions if english => format!("{}B", signed(difference, 1)),
        Unit::Billions => format!("{}억", signed(difference * 10., 1)),
        Unit::Level => signed(difference, 2),
        Unit::Score => signed(difference, 3),
    };
    Some((text, difference))
}

pub(crate) fn amount(value: f64, unit: Unit, english: bool) -> String {
    match unit {
        Unit::Yield => format!("{value:.2}%"),
        Unit::Spread => format!("{}%p", signed(value, 2)),
        Unit::Won if english => format!("{} KRW", grouped(value, 2)),
        Unit::Won => format!("{}원", grouped(value, 2)),
        Unit::Index => grouped(value, 2),
        Unit::Dollar => format!("${}", grouped(value, 2)),
        Unit::Trillions if english => format!("${:.2}T", value / 1_000_000.),
        Unit::Trillions => format!("{:.2}조 달러", value / 1_000_000.),
        Unit::Billions if english => format!("${value:.1}B"),
        Unit::Billions if value >= 100. => format!("{:.2}조 달러", value / 1000.),
        Unit::Billions => format!("{:.1}억 달러", value * 10.),
        Unit::Level => format!("{value:.2}"),
        Unit::Score => format!("{value:.3}"),
    }
}

/// Thousands separators with a fixed number of decimals.
fn grouped(value: f64, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = text
        .split_once('.')
        .map_or((text.as_str(), ""), |(w, f)| (w, f));
    let mut out = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(fraction);
    }
    if value < 0. && out.chars().any(|c| c != '0' && c != '.' && c != ',') {
        out.insert(0, '−');
    }
    out
}

/// Small line of the recent history, coloured by its direction.
fn spark(ui: &mut egui::Ui, look: Look, series: &Series, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let points = &series.points[series.points.len().saturating_sub(60)..];
    if points.len() < 2 {
        return;
    }
    let (low, high) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), (_, value)| {
            (low.min(*value), high.max(*value))
        });
    let span = if high - low > f64::EPSILON {
        high - low
    } else {
        1.
    };
    let first = points[0].0;
    let days = (points[points.len() - 1].0 - first).num_days().max(1) as f32;
    let inner = rect.shrink2(vec2(2., 3.));
    let line = points
        .iter()
        .map(|(day, value)| {
            let x = inner.left() + (*day - first).num_days() as f32 / days * inner.width();
            let y = inner.bottom() - ((value - low) / span) as f32 * inner.height();
            pos2(x, y)
        })
        .collect::<Vec<_>>();
    let direction = points[points.len() - 1].1 - points[0].1;
    let color = quotes::change_color(ui, direction, look.local);
    let painter = ui.painter_at(rect.expand(2.));
    painter.line_segment(
        [
            pos2(inner.left(), line[0].y),
            pos2(inner.right(), line[0].y),
        ],
        Stroke::new(1_f32, look.colors.line),
    );
    let end = *line.last().unwrap_or(&inner.center());
    painter.add(Shape::line(line, Stroke::new(1.6_f32, color)));
    painter.circle_filled(end, 2.6, color);
}

/// Investor flows, advancing issues and the industry map for the Korean market.
fn domestic(ui: &mut egui::Ui, look: Look, snapshot: &Snapshot, signal: Option<Signal>) {
    let title = look.t("국내 업종 · 수급", "Korean industries · flows");
    let shown = theme::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        heading(ui, look, title, &[signal]);
        let day = snapshot.flows.iter().find_map(|flow| flow.day);
        let mut note = Vec::new();
        if let Some(day) = day {
            note.push(day.format("%m.%d").to_string());
        }
        if !snapshot.industries.is_empty() {
            note.push(
                if snapshot.market_open {
                    look.t("장중 업종 등락률", "Intraday industry moves")
                } else {
                    look.t("업종 등락률", "Industry moves")
                }
                .to_owned(),
            );
        }
        if !note.is_empty() {
            ui.label(
                RichText::new(note.join(" · "))
                    .small()
                    .color(look.colors.muted),
            );
        }
        ui.add_space(4.);
        let width = ui.available_width();
        if width >= 760. {
            let left = ((width - GAP) * 0.42).floor();
            let right = width - GAP - left;
            research_desk::split(
                ui,
                left,
                right,
                &mut (),
                |_, ui| flows(ui, look, &snapshot.flows),
                |_, ui| leaders(ui, look, &snapshot.industries),
            );
        } else {
            flows(ui, look, &snapshot.flows);
            ui.add_space(8.);
            leaders(ui, look, &snapshot.industries);
        }
        if !snapshot.industries.is_empty() {
            ui.add_space(10.);
            let title = look.t("업종 지도", "Industry map");
            ui.label(RichText::new(title).strong());
            let map = ui
                .scope(|ui| heatmap(ui, look, &snapshot.industries))
                .response;
            ui_audit::mark_scrolled(ui, &map, title, "group");
        }
    });
    ui_audit::mark_scrolled(ui, &shown.response, title, "group");
    land(ui, &shown.response, "domestic");
}

fn flows(ui: &mut egui::Ui, look: Look, rows: &[Flow]) {
    if rows.is_empty() {
        ui.label(
            RichText::new(look.t("수급 자료가 없습니다.", "No flow data."))
                .color(look.colors.muted),
        );
        return;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        ui.label(RichText::new(look.t("상승 · 하락 종목", "Advancers · decliners")).strong());
        for flow in rows {
            breadth(ui, look, flow);
        }
        ui.add_space(10.);
        ui.label(RichText::new(look.t("투자자별 순매수 (억원)", "Net purchases (₩100M)")).strong());
        let scale = rows
            .iter()
            .flat_map(|flow| [flow.individual, flow.foreign, flow.institution])
            .fold(1_f64, |max, value| max.max(value.abs()));
        for flow in rows {
            ui.add_space(2.);
            ui.label(RichText::new(flow.label()).small().color(look.colors.muted));
            for (name, value) in [
                (look.t("외국인", "Foreign"), flow.foreign),
                (look.t("기관", "Institutions"), flow.institution),
                (look.t("개인", "Individuals"), flow.individual),
            ] {
                bar_row(ui, look, name, value, scale, &grouped(value, 0), true);
            }
        }
    });
}

const ROW: f32 = 22.;
const ROW_FONT: f32 = 12.5;

/// Width of the name column in a bar row.
fn name_width(width: f32) -> f32 {
    (width * 0.28).clamp(56., 150.)
}

fn breadth(ui: &mut egui::Ui, look: Look, flow: &Flow) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let painter = ui.painter_at(rect);
    let font = FontId::proportional(ROW_FONT);
    painter.text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        flow.label(),
        font.clone(),
        ui.visuals().text_color(),
    );
    let track = Rect::from_min_max(
        pos2(rect.left() + name_width(width), rect.center().y - 5.),
        pos2(rect.right() - 86., rect.center().y + 5.),
    );
    let total = (flow.rise + flow.fall + flow.steady).max(1) as f32;
    let rise = track.width() * flow.rise as f32 / total;
    let steady = track.width() * flow.steady as f32 / total;
    painter.rect_filled(
        Rect::from_min_size(track.min, vec2(rise, track.height())),
        3.,
        quotes::change_color(ui, 1., look.local),
    );
    painter.rect_filled(
        Rect::from_min_size(track.min + vec2(rise, 0.), vec2(steady, track.height())),
        0.,
        look.colors.line,
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(track.left() + rise + steady, track.top()), track.max),
        3.,
        quotes::change_color(ui, -1., look.local),
    );
    painter.text(
        pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{} / {}", flow.rise, flow.fall),
        font,
        look.colors.muted,
    );
    response.on_hover_text(if look.english {
        format!(
            "Up {} · unchanged {} · down {}",
            flow.rise, flow.steady, flow.fall
        )
    } else {
        format!(
            "상승 {} · 보합 {} · 하락 {}",
            flow.rise, flow.steady, flow.fall
        )
    });
}

/// One labelled bar: centred for signed amounts, from the left for magnitudes.
fn bar_row(
    ui: &mut egui::Ui,
    look: Look,
    name: &str,
    value: f64,
    scale: f64,
    text: &str,
    centred: bool,
) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let painter = ui.painter_at(rect);
    let ink = ui.visuals().text_color();
    let color = quotes::change_color(ui, value, look.local);
    let label = name_width(width);
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_owned(),
        FontId::proportional(ROW_FONT),
        ink,
    );
    job.wrap = egui::text::TextWrapping {
        max_width: label - 8.,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    painter.galley(
        pos2(rect.left(), rect.center().y - galley.size().y / 2.),
        galley,
        ink,
    );
    let track = Rect::from_min_max(
        pos2(rect.left() + label, rect.center().y - 5.),
        pos2(rect.right() - 70., rect.center().y + 5.),
    );
    let fraction = (value.abs() / scale).clamp(0., 1.) as f32;
    let bar = if centred {
        let mid = track.center().x;
        painter.line_segment(
            [pos2(mid, rect.top() + 3.), pos2(mid, rect.bottom() - 3.)],
            Stroke::new(1_f32, look.colors.line),
        );
        let length = fraction * track.width() / 2.;
        if value >= 0. {
            Rect::from_min_max(pos2(mid, track.top()), pos2(mid + length, track.bottom()))
        } else {
            Rect::from_min_max(pos2(mid - length, track.top()), pos2(mid, track.bottom()))
        }
    } else {
        painter.rect_filled(track, 3., look.colors.line.gamma_multiply(0.4));
        Rect::from_min_size(track.min, vec2(fraction * track.width(), track.height()))
    };
    painter.rect_filled(bar, 3., color);
    painter.text(
        pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        text,
        FontId::proportional(ROW_FONT),
        color,
    );
    response.on_hover_text(format!("{name} {text}"));
}

/// Strongest and weakest industries today.
fn leaders(ui: &mut egui::Ui, look: Look, rows: &[Industry]) {
    if rows.is_empty() {
        ui.label(
            RichText::new(look.t("업종 자료가 없습니다.", "No industry data."))
                .color(look.colors.muted),
        );
        return;
    }
    let scale = rows
        .iter()
        .fold(0.5_f64, |max, row| max.max(row.change.abs()));
    let count = 5.min(rows.len() / 2).max(1);
    let strong = rows[..count].iter().collect::<Vec<_>>();
    let weak = rows[rows.len() - count..].iter().rev().collect::<Vec<_>>();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        for (index, (title, list)) in [
            (look.t("강한 업종", "Leading"), strong),
            (look.t("약한 업종", "Lagging"), weak),
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                ui.add_space(10.);
            }
            ui.label(RichText::new(title).strong());
            for row in list {
                let text = format!("{}%", signed(row.change, 2));
                bar_row(ui, look, &row.name, row.change, scale, &text, false);
            }
        }
    });
}

/// Every industry as a tile tinted by today's move, strongest first.
fn heatmap(ui: &mut egui::Ui, look: Look, rows: &[Industry]) {
    let width = ui.available_width();
    // Spread the tiles over as few rows as fit, each row filled across the
    // width, so a wide screen has no empty tail on the row.
    let fit = ((width + 4.) / 122.).floor().max(2.) as usize;
    let rows_needed = rows.len().div_ceil(fit).max(1);
    let columns = rows.len().div_ceil(rows_needed).max(2);
    let cell = (width - 4. * (columns - 1) as f32) / columns as f32;
    let base = ui.visuals().faint_bg_color;
    let ink = ui.visuals().text_color();
    for row in rows.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for industry in row {
                let (rect, response) = ui.allocate_exact_size(vec2(cell, 38.), Sense::hover());
                let strength = (industry.change.abs() / 3.).clamp(0., 1.) as f32;
                let color = quotes::change_color(ui, industry.change, look.local);
                let fill = theme::tint(base, color, 0.12 + 0.5 * strength);
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 5., fill);
                let text_color = if strength > 0.6 {
                    theme::ink_on(fill)
                } else {
                    ink
                };
                let name = egui::text::LayoutJob::simple_singleline(
                    industry.name.clone(),
                    FontId::proportional(11.5),
                    text_color,
                );
                let mut name = name;
                name.wrap.max_width = rect.width() - 10.;
                name.wrap.max_rows = 1;
                name.wrap.break_anywhere = true;
                let galley = ui.fonts(|fonts| fonts.layout_job(name));
                painter.galley(rect.min + vec2(5., 4.), galley, text_color);
                painter.text(
                    pos2(rect.left() + 5., rect.bottom() - 4.),
                    Align2::LEFT_BOTTOM,
                    format!("{}%", signed(industry.change, 2)),
                    theme::title_font(11.5),
                    text_color,
                );
                response.on_hover_text(format!(
                    "{} {}% · 상승 {} · 하락 {} · 전체 {}",
                    industry.name,
                    signed(industry.change, 2),
                    industry.rise,
                    industry.fall,
                    industry.total
                ));
            }
        });
        ui.add_space(4. - ui.spacing().item_spacing.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_follow_units() {
        assert_eq!(amount(5.004, Unit::Yield, false), "5.00%");
        assert_eq!(amount(-0.32, Unit::Spread, false), "−0.32%p");
        assert_eq!(amount(1314.3, Unit::Won, false), "1,314.30원");
        assert_eq!(amount(5_211.82, Unit::Index, false), "5,211.82");
        assert_eq!(amount(6_737_773., Unit::Trillions, false), "6.74조 달러");
        assert_eq!(amount(0.686, Unit::Billions, false), "6.9억 달러");
        assert_eq!(grouped(-4175., 0), "−4,175");
        assert_eq!(grouped(-0.001, 2), "0.00");
        assert_eq!(grouped(1_234_567.891, 1), "1,234,567.9");
    }

    #[test]
    fn changes_use_basis_points_for_yields_and_percent_for_prices() {
        let day = |text: &str| text.parse().unwrap();
        let yields = Series {
            points: vec![
                (day("2026-11-01"), 5.2),
                (day("2026-12-03"), 5.05),
                (day("2026-12-04"), 5.0),
            ],
        };
        assert_eq!(
            change(&yields, Unit::Yield, None, false).unwrap().0,
            "−5.0bp"
        );
        assert_eq!(
            change(&yields, Unit::Yield, Some(30), false).unwrap().0,
            "−20bp"
        );
        let prices = Series {
            points: vec![(day("2026-12-03"), 100.), (day("2026-12-04"), 101.5)],
        };
        assert_eq!(
            change(&prices, Unit::Index, None, false).unwrap().0,
            "+1.50%"
        );
        assert!(change(&prices, Unit::Index, Some(30), false).is_none());
        let liquidity = Series {
            points: vec![
                (day("2026-11-26"), 5_810_000.),
                (day("2026-12-03"), 5_798_000.),
            ],
        };
        assert_eq!(
            change(&liquidity, Unit::Trillions, None, false).unwrap().0,
            "−120억"
        );
        assert_eq!(
            change(&liquidity, Unit::Trillions, None, true).unwrap().0,
            "−12.0B"
        );
    }
}

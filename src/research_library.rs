//! 리서치 라이브러리: 매크로 · 산업 테마 분석글(Markdown), NAVER 증권의 **증권사 리포트**,
//! 저장한 PDF · 웹 리포트의 **리포트 보관함**. 네 갈래는 위 도구 막대의 탭으로 고른다.
//! 앞의 셋은 한 화면(`Page::Research`)을 나눠 쓰고, 보관함은 `Page::Library`다.
//! 개별 종목 리서치(리포트 PDF, 연구 글, 코멘트)는 종목 화면에서 관리한다.

use crate::{
    app::{Atlas, Page},
    domain::Kind,
    md_board::{self, Scope, Slot, Texts},
    page_kit,
};
use eframe::egui;

/// The library's tabs in the top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Macro,
    Industry,
    Reports,
    Archive,
}

impl Section {
    pub(crate) const ALL: [Self; 4] = [Self::Macro, Self::Industry, Self::Reports, Self::Archive];

    pub(crate) fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Macro, false) => "매크로",
            (Self::Macro, true) => "Macro",
            (Self::Industry, false) => "산업 테마",
            (Self::Industry, true) => "Industry & themes",
            (Self::Reports, false) => "증권사 리포트",
            (Self::Reports, true) => "Brokers' reports",
            (Self::Archive, false) => "리포트 보관함",
            (Self::Archive, true) => "Report archive",
        }
    }

    /// The tab of the screen open now, when it is one of the library's.
    pub(crate) fn current(a: &Atlas) -> Option<Self> {
        match a.prefs.page {
            Page::Library => Some(Self::Archive),
            Page::Research | Page::Documents(Kind::Macro | Kind::Industry) => {
                Some(if a.prefs.layout.research_reports {
                    Self::Reports
                } else if a.prefs.layout.research_industry {
                    Self::Industry
                } else {
                    Self::Macro
                })
            }
            _ => None,
        }
    }
}

/// Opens one tab of the library.
pub(crate) fn open_section(a: &mut Atlas, section: Section) {
    if section == Section::Archive {
        a.navigate(Page::Library);
        return;
    }
    if a.prefs.page != Page::Research || a.active_stock.is_some() || a.editor.is_some() {
        a.navigate(Page::Research);
    }
    a.prefs.layout.research_reports = section == Section::Reports;
    if section != Section::Reports {
        a.prefs.layout.research_industry = section == Section::Industry;
        crate::md_board::close_post(a, crate::md_board::Slot::Research);
    }
    a.persist();
}

const MACRO: Texts = Texts {
    list: ("매크로 분석글", "Macro articles"),
    empty: ("아직 매크로 분석글이 없습니다", "No macro articles yet"),
    empty_note: (
        "금리 · 환율 · 경기처럼 거시 흐름을 정리한 Markdown을 ＋ 글 올리기로 올리세요. 이 화면에서 Ctrl+V로 붙여 넣거나 파일을 끌어다 놓아도 됩니다.",
        "Add Markdown on rates, currencies or the cycle with Add article, Ctrl+V on this page or a dropped file.",
    ),
};

const INDUSTRY: Texts = Texts {
    list: ("산업 테마 분석글", "Industry and theme articles"),
    empty: (
        "아직 산업 테마 분석글이 없습니다",
        "No industry or theme articles yet",
    ),
    empty_note: (
        "업황 · 수급 · 경쟁 구도를 정리한 Markdown을 ＋ 글 올리기로 올리세요. 이 화면에서 Ctrl+V로 붙여 넣거나 파일을 끌어다 놓아도 됩니다.",
        "Add Markdown on demand, supply and competition with Add article, Ctrl+V on this page or a dropped file.",
    ),
};

/// Opens a macro or industry article in the research library.
pub(crate) fn open(a: &mut Atlas, id: String, kind: Kind) {
    if a.prefs.page != Page::Research || a.active_stock.is_some() || a.editor.is_some() {
        a.navigate(Page::Research);
    }
    a.prefs.layout.research_industry = kind == Kind::Industry;
    a.prefs.layout.research_reports = false;
    md_board::select(a, Slot::Research, Scope { kind, stock: None }, id);
}

/// Shows the articles on one industry, theme or category, or starts a new
/// one that already carries it.
pub(crate) fn open_topic(a: &mut Atlas, topic: crate::domain::Topic, new: bool) {
    open_section(a, Section::Industry);
    let scope = Scope {
        kind: Kind::Industry,
        stock: None,
    };
    md_board::show_topic(a, Slot::Research, scope, topic);
    if new {
        md_board::request_add(a, Slot::Research);
    }
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    if a.editor.is_some() {
        // An older article opened in the full record editor.
        crate::ui::documents(a, ui);
        return;
    }
    let section = Section::current(a).unwrap_or(Section::Macro);
    // A report open takes the whole page, as the other readers do.
    if section == Section::Reports && a.broker_view.reading.is_some() {
        crate::broker_reports_view::chapter(a, ui);
        return;
    }
    let en = a.prefs.english;
    let t = |ko: &'static str, english: &'static str| if en { english } else { ko };
    let (title, note) = match section {
        Section::Industry => (
            t("산업 테마 분석", "Industry and theme analysis"),
            t(
                "업황 · 수급 · 경쟁 구도를 정리한 Markdown 분석글을 산업과 테마별로 모아 봅니다. 글 앞의 이름표를 누르면 테마 화면의 업종 · 테마와 내 종목 분류에서 골라 붙입니다.",
                "Industry and theme write-ups in Markdown. Press the label before an article to pick from the industries, themes and categories in the app.",
            ),
        ),
        Section::Reports => (
            t("증권사 리포트", "Brokers' reports"),
            t(
                "NAVER 증권에 올라온 리포트를 게시판별로 봅니다. 매크로 · 산업 리포트는 보관함에, 종목 리포트는 종목 화면의 리포트 탭에 저장합니다.",
                "Reports on NAVER Finance by board. Save macro and industry reports to the archive, company reports to the company's Reports tab.",
            ),
        ),
        _ => (
            t("매크로 분석", "Macro analysis"),
            t(
                "금리 · 환율 · 경기 흐름을 정리한 Markdown 분석글을 모아 읽고 고칩니다. ＋ 글 올리기, Ctrl+V 붙여넣기나 파일 끌어다 놓기로 올립니다.",
                "Macro write-ups in Markdown. Add one with Add article, Ctrl+V or a dropped file.",
            ),
        ),
    };
    let (kind, texts) = if section == Section::Industry {
        (Kind::Industry, &INDUSTRY)
    } else {
        (Kind::Macro, &MACRO)
    };
    // An article open takes the whole page too.
    let scope = Scope { kind, stock: None };
    if section != Section::Reports && md_board::post_open(a, Slot::Research, &scope) {
        md_board::show(a, ui, Slot::Research, Scope { kind, stock: None }, texts);
        return;
    }
    let mut add = false;
    let board = section != Section::Reports;
    let en = a.prefs.english;
    page_kit::header(
        ui,
        t("리서치 라이브러리", "Research library"),
        title,
        note,
        |ui| {
            if board {
                add = md_board::add_button(ui, en);
            }
        },
    );
    if add {
        md_board::request_add(a, Slot::Research);
    }
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    if section == Section::Reports {
        crate::broker_reports_view::chapter(a, ui);
        return;
    }
    md_board::show(a, ui, Slot::Research, Scope { kind, stock: None }, texts);
}

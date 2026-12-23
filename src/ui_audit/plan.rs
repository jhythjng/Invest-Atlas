use super::{decision, Config, Profile};
use crate::{app::Page, domain::Kind};
use serde::Serialize;

#[derive(Clone, Serialize)]
pub(super) struct Menu {
    pub id: String,
    pub name: &'static str,
    pub page: Page,
}

pub(super) fn catalog() -> Vec<Menu> {
    let mut pages = Page::menu();
    for page in [
        Page::Telegram,
        Page::Feeds,
        Page::Themes,
        Page::Letters,
        Page::LetterNotes,
        Page::ResearchInbox,
        Page::Collections,
        Page::Documents(Kind::Note),
    ] {
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    pages
        .into_iter()
        .map(|page| Menu {
            id: match page {
                Page::Dashboard => "desk",
                Page::Stocks(true) => "portfolio",
                Page::Stocks(false) => "watchlist",
                Page::Documents(kind) => kind.key(),
                Page::Intelligence => "global",
                Page::ResearchInbox => "inbox",
                Page::Library => "library",
                Page::Research => "research",
                Page::Telegram => "telegram",
                Page::Feeds => "feeds",
                Page::Themes => "themes",
                Page::Letters => "letters",
                Page::LetterNotes => "letter-notes",
                Page::Collections => "collections",
                Page::Compare => "compare",
                Page::Valuation => "valuation",
                Page::Scenarios => "scenarios",
                Page::Search => "search",
                Page::Settings => "settings",
            }
            .into(),
            name: page.label(false),
            page,
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) enum View {
    Main(Page),
    DeskTop,
    Settings(usize),
    Company(usize),
    Decision,
    DecisionCatalog,
    DecisionSample,
    DecisionCompass,
    RecordEmpty,
    Library,
    LibraryConnections,
    Pdf,
    Telegram,
    /// Telegram & blogs with a linked Telegram account that never signs in.
    FeedsLinked,
    /// The feed page with a blog without posts and a long-quiet channel added.
    FeedsTroubled,
    /// 텔레 블로그 with synthetic blogs in several topics, before any download.
    FeedsTopics,
    Daily,
    Palette,
    Error,
    /// The dashboard with no 개선 메모 folder yet.
    NotesClean,
    /// The dashboard with a file where the 개선요청 folder should be.
    NotesBlocked,
    /// 테마 with the sample theme's companies open.
    ThemesDetail,
    /// 테마 before any prices arrived, after a failed read.
    ThemesFailed,
    /// 테마 showing earlier prices after a failed refresh.
    ThemesStale,
    /// A company tab of an invented domestic company with invented news.
    /// `Some(keep)` marks the news as failed to refresh, keeping the
    /// earlier list or not.
    CompanyNews(usize, Option<bool>),
    /// The research library's 증권사 리포트 with invented reports.
    /// `Some(keep)` marks the macro boards as failed to refresh, keeping
    /// the earlier lists or not.
    BrokerReports(Option<bool>),
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open(View),
    Click(&'static str),
    DoubleClick(&'static str),
    /// Press on the first label, drag over several frames and let go on the
    /// second, moved by the offset in points.
    Drag(&'static str, &'static str, f32),
    Hover(&'static str),
    Paste(&'static str),
    /// A Korean IME showing an unfinished syllable in the focused field.
    Compose(&'static str),
    /// The IME commits the syllable and the key arrives in the same frame,
    /// as Windows sends Enter typed mid-syllable.
    Commit(&'static str, eframe::egui::Key),
    Replace(&'static str),
    Chord(eframe::egui::Modifiers, eframe::egui::Key),
    Scroll(f32),
    ScrollAt(&'static str, f32),
    ScrollTo(&'static str),
    Restart,
}

impl Action {
    pub fn description(self) -> String {
        match self {
            Self::Open(_) => "앱 탐색 또는 등록된 테스트 상태 열기".into(),
            Self::Click(label) => format!("‘{label}’ 클릭"),
            Self::DoubleClick(label) => format!("‘{label}’ 더블클릭"),
            Self::Drag(from, to, _) => format!("‘{from}’을 ‘{to}’ 쪽으로 끌어 놓기"),
            Self::Hover(label) => format!("‘{label}’에 포인터 놓기"),
            Self::Paste(_) => "합성 텍스트 붙여넣기".into(),
            Self::Compose(_) => "한글 입력기로 조합 중인 글자 입력".into(),
            Self::Commit(_, key) => format!("조합 중인 글자를 확정하며 같은 순간 {key:?}"),
            Self::Replace(_) => "활성 입력란의 텍스트를 선택한 후 합성 값으로 바꾸기".into(),
            Self::Chord(modifiers, key) => {
                format!("{}{:?}", if modifiers.ctrl { "Ctrl+" } else { "" }, key)
            }
            Self::Scroll(y) => format!("본문 스크롤 {y}pt"),
            Self::ScrollAt(name, y) => format!("‘{name}’ 스크롤 {y}pt"),
            Self::ScrollTo(name) => format!("마우스 휠로 ‘{name}’까지 스크롤"),
            Self::Restart => "합성 작업 공간을 닫고 새 앱 인스턴스에서 다시 열기".into(),
        }
    }
}

#[derive(Clone)]
pub(super) struct Step {
    pub id: &'static str,
    pub action: Action,
    pub expect: Option<&'static str>,
    pub verify: Option<decision::Verify>,
}

pub(super) fn step(id: &'static str, action: Action, expect: &'static str) -> Step {
    Step {
        id,
        action,
        expect: Some(expect),
        verify: None,
    }
}

#[derive(Clone)]
pub(super) struct Case {
    pub id: String,
    pub menu: Menu,
    pub size: (u32, u32),
    pub font: u8,
    pub light: bool,
    pub section: &'static str,
    pub steps: Vec<Step>,
}

/// A synthetic article with long table cells, links, lists and a quote.
const WIDE_TABLE_ARTICLE: &str = "# 합성 메모리 가격 점검

## 1. 이번 주 결론

가상의 고정거래 가격은 분기 대비 올랐고 현물 가격은 숨을 고르고 있습니다. **세 가지 신호**를 함께 보아야 하며, 이 글의 모든 수치는 화면 점검을 위해 만든 합성 자료입니다. 자세한 근거는 [합성 자료 원문](https://example.com/a)에 있습니다.

| 품목 | 확인된 최신 가격과 변화 | 해석과 다음에 확인할 것 |
| --- | --- | --- |
| **서버용 메모리** | 가상 고정가 12.40달러, 전 분기 대비 +8.5%. 대형 고객의 장기 계약 비중이 늘어 분기 중 재협상 여지가 줄었습니다. [근거](https://example.com/b) | 재고 일수가 6주 아래로 내려가면 다음 분기에도 오름세가 이어질 수 있습니다. 반대로 설비 증설 발표가 겹치면 상승 폭이 줄어듭니다. |
| **모바일용 메모리** | 가상 고정가 5.10달러, 전 분기 대비 +2.1% | 신제품 출하 시점과 완성품 재고를 함께 확인합니다. |
| **낸드** | 가상 현물가 3.02달러, 전주 대비 -0.7%. 현물과 고정가의 차이가 벌어졌습니다. | 감산 유지 여부가 핵심입니다. |

표 다음 문단입니다. 앞의 표가 아무리 넓어도 이 문단은 제목과 같은 왼쪽 끝에서 시작해 같은 오른쪽 끝에서 줄을 바꿔야 하고, 화면 밖으로 나가는 글자가 없어야 합니다. 한 문단이 여러 줄로 이어질 때 줄 끝이 가지런한지도 함께 봅니다.

- **수요**: 데이터센터 투자 계획이 유지되는지, 주문이 앞당겨진 것은 아닌지 분기마다 나누어 확인합니다. 주문이 앞당겨졌다면 다음 분기 수요가 비게 됩니다.
- **공급**: 새 공정의 수율과 장비 반입 일정을 확인합니다.

> 가격이 오른다는 사실보다 왜 오르는지가 중요합니다. 수요가 늘어서인지, 공급이 줄어서인지에 따라 지속 기간이 달라집니다.

| 분기 | 매출 | 영업이익 | 이익률 |
| --- | ---: | ---: | ---: |
| 1분기 | 1,240 | 186 | 15.0% |
| 2분기 | 1,385 | 249 | 18.0% |
| 3분기 | 1,502 | 315 | 21.0% |

## 2. 다음 확인

다음 분기 계약 가격과 재고 일수를 함께 기록합니다.
";

pub(super) fn desk_material(width: u32) -> (&'static str, &'static str, &'static str) {
    match width {
        900 => (
            "자료 수집 검토 소형",
            "# 자료 수집 검토 소형\n\n가온소재 합성 공급망 현황입니다.",
            "자료 수집 검토 소형 검색 결과",
        ),
        1920 => (
            "자료 수집 검토 대형",
            "# 자료 수집 검토 대형\n\n가온소재 합성 공급망 현황입니다.",
            "자료 수집 검토 대형 검색 결과",
        ),
        _ => (
            "자료 수집 검토 표준",
            "# 자료 수집 검토 표준\n\n가온소재 합성 공급망 현황입니다.",
            "자료 수집 검토 표준 검색 결과",
        ),
    }
}

pub(super) fn build(config: &Config) -> Vec<Case> {
    use eframe::egui::{Key, Modifiers};
    use Action::*;
    let menus: Vec<_> = catalog()
        .into_iter()
        .filter(|menu| {
            config
                .selected
                .as_ref()
                .is_none_or(|ids| ids.contains(&menu.id))
        })
        .collect();
    let mut result = Vec::new();
    let mut add =
        |menu: &Menu, name: &str, size: (u32, u32), font: u8, light: bool, section, steps| {
            let id = format!(
                "{}-{name}-{}x{}-f{font}-{}",
                menu.id,
                size.0,
                size.1,
                if light { "light" } else { "dark" }
            );
            if !result.iter().any(|case: &Case| case.id == id) {
                result.push(Case {
                    id,
                    menu: menu.clone(),
                    size,
                    font,
                    light,
                    section,
                    steps,
                });
            }
        };
    let primary = config
        .sizes
        .iter()
        .copied()
        .find(|size| *size == (1440, 900))
        .unwrap_or(config.sizes[0]);
    let font = if config.fonts.contains(&20) {
        20
    } else {
        config.fonts[0]
    };
    let light = !config.dark;
    let main = |page| {
        vec![Step {
            id: "main",
            action: Open(View::Main(page)),
            expect: None,
            verify: None,
        }]
    };
    for menu in &menus {
        add(
            menu,
            "main",
            primary,
            font,
            light,
            "02_Main_Pages",
            main(menu.page),
        );
    }
    for menu in &menus {
        for size in &config.sizes {
            if *size == primary {
                continue;
            }
            let compact = size.0 <= 1024;
            if compact
                && *size != primary
                && config.profile == Profile::Standard
                && ![
                    "desk",
                    "telegram",
                    "global",
                    "library",
                    "research",
                    "settings",
                    "themes",
                    "watchlist",
                ]
                .contains(&menu.id.as_str())
            {
                continue;
            }
            add(
                menu,
                "main",
                *size,
                font,
                light,
                if *size == primary {
                    "02_Main_Pages"
                } else {
                    "05_Responsive"
                },
                main(menu.page),
            );
        }
        if config.dark && config.light {
            add(
                menu,
                "main",
                primary,
                font,
                true,
                "05_Responsive",
                main(menu.page),
            );
        }
    }
    for menu in &menus {
        let viewer = match menu.id.as_str() {
            "global" => Some(("검토용 일간 리서치", "저장된 리서치")),
            "telegram" => Some(("검토용 시장 요약", "저장된 리포트")),
            "library" => Some(("검토용 공급망 리포트", "리서치 라이브러리")),
            _ => None,
        };
        if let Some((title, list)) = viewer {
            let reading = |size: (u32, u32)| {
                let mut steps = vec![step("list", Open(View::Main(menu.page)), list)];
                if menu.id == "global" && size.1 <= 600 {
                    // Scroll only as far as needed: leftover wheel motion
                    // would carry into the reader opened by the next click.
                    steps.push(step("scroll-to-list", ScrollTo(title), title));
                }
                if menu.id == "library" && size.1 <= 600 {
                    // Earlier scenarios add reports above the sample one, so a
                    // short window finds it by name.
                    steps.push(step("search", Click("library-search"), list));
                    steps.push(step("searched", Paste("공급망 리포트"), title));
                }
                steps.push(step("reading", Click(title), "읽기 본문 제목"));
                steps
            };
            if config.dark && config.light {
                add(
                    menu,
                    "reader",
                    primary,
                    font,
                    true,
                    "05_Responsive",
                    reading(primary),
                );
            }
            for &size in &config.sizes {
                let sample = if size == primary {
                    config.fonts.clone()
                } else {
                    vec![font]
                };
                for f in sample {
                    add(
                        menu,
                        "reader",
                        size,
                        f,
                        light,
                        "05_Responsive",
                        reading(size),
                    );
                }
            }
        }
        if config.details {
            if let Some((title, list)) = viewer {
                add(
                    menu,
                    "reader-return",
                    primary,
                    font,
                    light,
                    "04_Interactions",
                    vec![
                        step("list", Open(View::Main(menu.page)), list),
                        step("reading", Click(title), "읽기 본문 제목"),
                        step("returned", Chord(Modifiers::NONE, Key::Escape), list),
                        step("reading-again", Click(title), "읽기 본문 제목"),
                        step("back-button", Click("‹ 목록"), list),
                    ],
                );
            }
        }
        if !config.details {
            if config.profile == Profile::Quick {
                if menu.id == "library" {
                    add(
                        menu,
                        "split",
                        primary,
                        font,
                        light,
                        "04_Interactions",
                        vec![
                            step("read", Open(View::Library), "읽기 본문 제목"),
                            step("more", Click("더보기"), "분할 화면"),
                            step("preview", Click("분할 화면"), "Markdown 원문"),
                        ],
                    );
                }
                if menu.id == "search" {
                    add(
                        menu,
                        "find-past-report",
                        primary,
                        font,
                        light,
                        "04_Interactions",
                        search_pdf(),
                    );
                }
            }
            continue;
        }
        let record = match menu.id.as_str() {
            "macro" => Some("설비 투자와 금리 점검"),
            "industry" => Some("첨단 소재 수요 점검"),
            "review" => Some("종목 리뷰 합성 분기 점검 8"),
            "thesis" => Some("검토용 재고 정상화 가설"),
            "note" => Some("공급망을 검토한 연구 노트"),
            _ => None,
        };
        if let Some(title) = record {
            let mut steps = if menu.id == "note" {
                vec![
                    step("list", Open(View::Main(menu.page)), "모든 자료"),
                    step("all-notes", Click("모든 자료"), "저장된 기록"),
                    // Below the fold of a short window once other scenarios
                    // have added notes.
                    step("note-visible", ScrollTo(title), title),
                ]
            } else if menu.id == "thesis" {
                vec![
                    step("list", Open(View::Main(menu.page)), "기록 검색"),
                    step("search", Click("기록 검색"), "기록 검색"),
                    step("filtered", Replace(title), title),
                ]
            } else {
                vec![step("list", Open(View::Main(menu.page)), title)]
            };
            steps.extend([
                step("reading", Click(title), "읽기 본문 제목"),
                step("returned", Chord(Modifiers::NONE, Key::Escape), title),
            ]);
            add(
                menu,
                "record-reader",
                primary,
                font,
                light,
                "04_Interactions",
                steps,
            );
        }
        if menu.id == "decision" {
            for &size in &config.sizes {
                add(
                    menu,
                    "engine-layout",
                    size,
                    font,
                    light,
                    "05_Responsive",
                    vec![
                        step("case", Open(View::DecisionCompass), "판단 나침반"),
                        step("compass-macro", Click("나침반 단계: 거시"), "금리 방향"),
                        step(
                            "compass-result",
                            Click("나침반 단계: 결과"),
                            "판정을 움직인 답",
                        ),
                        step("workbench", Click("상세 검토"), "상세 프로세스"),
                        step("diagram", Click("간결 보기"), "구간: 투자 가설 검증"),
                        step("group", Click("구간: 투자 가설 검증"), "단계: 투자 가설"),
                        step("detail", Click("상세 프로세스"), "단계: 투자 가설"),
                        step("list", Click("단계 목록"), "전체 검토 단계"),
                    ],
                );
                if matches!(size.0, 900 | 1440 | 3840) {
                    add(
                        menu,
                        "engine-risk-layout",
                        size,
                        font,
                        light,
                        "05_Responsive",
                        vec![
                            step("case", Open(View::DecisionSample), "공급망 투자 검토"),
                            step("diagram", Click("간결 보기"), "구간: 위험 검증"),
                            step("phase", Click("구간: 위험 검증"), "단계: 포트폴리오 위험"),
                            step("risk", Click("단계: 포트폴리오 위험"), "예정 종목 비중"),
                            step("status", Click("이 단계 상태"), "해당 없음"),
                            step("last-option", Click("해당 없음"), "해당 없음"),
                        ],
                    );
                }
                if matches!(size.0, 900 | 1440) && config.details {
                    add(
                        menu,
                        "engine-scroll-inputs",
                        size,
                        font,
                        light,
                        "05_Responsive",
                        vec![
                            step("company", Open(View::Company(8)), "새 투자 검토"),
                            step("create", Click("새 투자 검토"), "판단 나침반"),
                            step("workbench", Click("상세 검토"), "검토 제목"),
                            step("diagram", Click("간결 보기"), "구간: 투자 검토 시작"),
                            step(
                                "valuation-phase",
                                Click("구간: 투자 매력도 평가"),
                                "단계: 가치 평가·시나리오",
                            ),
                            step(
                                "valuation",
                                Click("단계: 가치 평가·시나리오"),
                                "기존 PER 평가 불러오기",
                            ),
                            step(
                                "scenario-exemption-visible",
                                ScrollTo("시나리오 해당 없음 사유"),
                                "시나리오 해당 없음 사유",
                            ),
                            step("model", Click("기존 PER 평가 불러오기"), "기업 가치 평가"),
                            step("multiple", Click("목표 PER"), "목표 PER"),
                            step("multiple-set", Replace("16.25"), "16.25"),
                            step("prediction-visible", ScrollTo("발행주식 수"), "발행주식 수"),
                            step(
                                "prediction",
                                Chord(Modifiers::NONE, Key::Tab),
                                "발행주식 수",
                            ),
                            step("price-visible", ScrollTo("현재 주가"), "현재 주가"),
                            step("price-focus", Chord(Modifiers::NONE, Key::Tab), "현재 주가"),
                            step("price-set", Replace("19000"), "19000"),
                            step(
                                "risk-phase",
                                Click("구간: 위험 검증"),
                                "단계: 포트폴리오 위험",
                            ),
                            step(
                                "portfolio",
                                Click("단계: 포트폴리오 위험"),
                                "예정 종목 비중",
                            ),
                            step("cash", Click("현재 현금 비중"), "현재 현금 비중"),
                            step("cash-set", Replace("9"), "현재 현금 비중"),
                            step(
                                "basis-visible",
                                ScrollTo("현재 비중의 합계 및 기준을 확인했습니다"),
                                "현재 비중의 합계 및 기준을 확인했습니다",
                            ),
                            step(
                                "basis-focus",
                                Chord(Modifiers::NONE, Key::Tab),
                                "현재 비중의 합계 및 기준을 확인했습니다",
                            ),
                            step(
                                "basis-confirmed",
                                Chord(Modifiers::NONE, Key::Space),
                                "현재 비중의 합계 및 기준을 확인했습니다",
                            ),
                        ],
                    );
                }
            }
        }
        if menu.id == "desk" {
            for &size in &config.sizes {
                let compact = size.0 < 1456;
                add(
                    menu,
                    "review-layout",
                    size,
                    font,
                    light,
                    "05_Responsive",
                    vec![
                        step(
                            "desk",
                            Open(View::DeskTop),
                            if compact {
                                "검토 현황"
                            } else {
                                "검토 패널 접기"
                            },
                        ),
                        // The work area starts below the market climate.
                        step(
                            "aligned",
                            Click("바로 가기: 오늘의 작업"),
                            "최신 투자 인텔리전스",
                        ),
                    ],
                );
                add(
                    menu,
                    "market-climate",
                    size,
                    font,
                    light,
                    "04_Interactions",
                    vec![
                        step("climate", Open(View::DeskTop), "시장 지표 새로 고침"),
                        step("rates", Click("바로 가기: 금리"), "미국 10년물"),
                        step("liquidity", Click("바로 가기: 유동성"), "VIX 변동성"),
                        step(
                            "industries",
                            Click("바로 가기: 업종·수급"),
                            "상승 · 하락 종목",
                        ),
                        step("top", Open(View::DeskTop), "시장 지표 새로 고침"),
                        step("work", Click("바로 가기: 오늘의 작업"), "미분석 리포트"),
                        step("refresh", Click("시장 지표 새로 고침"), "오늘의 투자 환경"),
                    ],
                );
                if matches!(size, (900, 600) | (1440, 900) | (1920, 1080)) {
                    let (title, markdown, search_result) = desk_material(size.0);
                    add(
                        menu,
                        "collect-find-review",
                        size,
                        font,
                        light,
                        "04_Interactions",
                        vec![
                            step("desk", Open(View::DeskTop), "자료 가져오기"),
                            step("collect", Click("자료 가져오기"), "자료 원문 입력"),
                            step("paste", Paste(markdown), "저장 위치"),
                            step("saved", Click("가져오기"), "읽기 본문 제목"),
                            step("list", Click("‹ 목록"), "리서치 라이브러리"),
                            step("back", Click("홈"), "자료 찾기"),
                            step("find", Click("자료 찾기"), "검색 및 명령"),
                            step("results", Paste(title), search_result),
                            step("read", Click(search_result), "읽기 본문 제목"),
                            step("choose", Click("검토에 연결"), "연결하고 열기"),
                            step("linked", Click("연결하고 열기"), "연결된 근거 1건"),
                            step("restored", Restart, "연결된 근거 1건"),
                            step(
                                "evidence-brief",
                                Click("연결한 근거 검토"),
                                "수동 근거 추가",
                            ),
                        ],
                    );
                }
                if compact {
                    add(
                        menu,
                        "review-drawer",
                        size,
                        font,
                        light,
                        "05_Responsive",
                        vec![
                            step("desk", Open(View::DeskTop), "검토 현황"),
                            step("drawer", Click("검토 현황"), "검토 패널 닫기"),
                            step(
                                "drawer-scrolled",
                                ScrollAt("진행 중 투자 검토", -700.),
                                "캘린더 열기",
                            ),
                            step(
                                "drawer-escape",
                                Chord(Modifiers::NONE, Key::Escape),
                                "검토 현황",
                            ),
                            step(
                                "drawer-keyboard",
                                Chord(Modifiers::NONE, Key::Enter),
                                "검토 패널 닫기",
                            ),
                            step("drawer-close", Click("검토 패널 닫기"), "검토 현황"),
                        ],
                    );
                }
                if config.dark && config.light && size == primary {
                    add(
                        menu,
                        "review-layout",
                        size,
                        font,
                        true,
                        "05_Responsive",
                        vec![
                            step(
                                "desk",
                                Open(View::DeskTop),
                                if compact {
                                    "검토 현황"
                                } else {
                                    "검토 패널 접기"
                                },
                            ),
                            step(
                                "aligned",
                                Click("바로 가기: 오늘의 작업"),
                                "최신 투자 인텔리전스",
                            ),
                        ],
                    );
                }
            }
            if let Some(size) = config
                .sizes
                .iter()
                .copied()
                .find(|size| size.0 == 1920)
                .or_else(|| config.sizes.iter().copied().find(|size| size.0 >= 1500))
            {
                add(
                    menu,
                    "review-empty",
                    size,
                    font,
                    light,
                    "04_Interactions",
                    vec![
                        step("desk", Open(View::DeskTop), "오늘의 투자 환경"),
                        step("empty", ScrollTo("캘린더 열기"), "등록된 일정이 없습니다."),
                    ],
                );
                add(
                    menu,
                    "review-routes",
                    size,
                    font,
                    light,
                    "04_Interactions",
                    vec![
                        step("desk", Open(View::DeskTop), "오늘의 투자 환경"),
                        step("focus-case", Click("검토 이어서 하기"), "예정 종목 비중"),
                        // Back lands where the button was pressed, so it is
                        // in view again whatever the window height.
                        step(
                            "desk-after-focus",
                            Chord(Modifiers::ALT, Key::ArrowLeft),
                            "검토 이어서 하기",
                        ),
                        step("risk-case", Click("위험 상세로 이동"), "예정 종목 비중"),
                        step(
                            "desk-before-catalog",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step(
                            "ongoing-filter",
                            Click("진행 검토 목록"),
                            "진행·조사·재검토",
                        ),
                        step(
                            "desk-before-report",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step("linked-report", Click("관련 리포트 열기"), "읽기 본문 제목"),
                        step("desk-before-event", Open(View::DeskTop), "오늘의 투자 환경"),
                        step(
                            "linked-event",
                            Click("일정 열기: 검토용 분기 보고서"),
                            "검토용 분기 보고서",
                        ),
                        step(
                            "desk-before-calendar",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step("calendar", Click("캘린더 열기"), "캘린더"),
                        step(
                            "desk-before-import",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step("material", Click("자료 가져오기"), "자료 가져오기"),
                        step(
                            "desk-before-thesis",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step("thesis", Click("새 투자 가설"), "투자 가설"),
                        step(
                            "desk-before-journal",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step("journal", Click("오늘의 일기"), "검토용 투자 일기"),
                        step(
                            "desk-before-decision",
                            Open(View::DeskTop),
                            "오늘의 투자 환경",
                        ),
                        step("new-decision", Click("새 투자 검토"), "판단 나침반"),
                    ],
                );
                add(
                    menu,
                    "review-dock-toggle",
                    size,
                    font,
                    light,
                    "04_Interactions",
                    vec![
                        step("desk", Open(View::DeskTop), "검토 패널 접기"),
                        step("dock-hidden", Click("검토 패널 접기"), "패널 고정"),
                        step("dock-restored", Click("패널 고정"), "검토 패널 접기"),
                    ],
                );
            }
        }
        let mut add_detail = |name, subpage: bool, steps| {
            add(
                menu,
                name,
                primary,
                font,
                light,
                if subpage {
                    "03_Subpages"
                } else {
                    "04_Interactions"
                },
                steps,
            );
        };
        match menu.id.as_str() {
            "desk" => {
                add_detail(
                    "reader-shell",
                    false,
                    vec![
                        step("open", Open(View::Main(Page::Dashboard)), "연구 데스크"),
                        step("global-body", Open(View::Daily), "읽기 본문 제목"),
                        step("telegram-body", Open(View::Telegram), "읽기 본문 제목"),
                        step("library-body", Open(View::Library), "읽기 본문 제목"),
                        step("global-return", Open(View::Daily), "읽기 본문 제목"),
                        step("return-list", Click("‹ 목록"), "저장된 리서치"),
                        step("settings", Open(View::Main(Page::Settings)), "설정"),
                        step("back", Click("이전 화면"), "저장된 리서치"),
                    ],
                );
                // 검증 필요 카드: 판정하지 않은 X 출처 자료 한 건.
                add_detail(
                    "verification-card",
                    false,
                    vec![
                        step("open", Open(View::Main(Page::Dashboard)), "연구 데스크"),
                        // Leftover wheel motion carries a scroll step past the
                        // card on short screens; a click scrolls to the button
                        // and waits for a still page.
                        step("hub", Click("자료 허브"), "대상을 고르세요"),
                    ],
                );
                add_detail(
                    "navigation",
                    false,
                    vec![
                        step("expanded", Open(View::Main(Page::Dashboard)), "연구 데스크"),
                        step("collapsed", Click("사이드바 접기"), "사이드바 펼치기"),
                        step("expanded-again", Click("사이드바 펼치기"), "사이드바 접기"),
                        step("command-palette", Open(View::Palette), "검색"),
                    ],
                );
                add_detail(
                    "error",
                    false,
                    vec![step("dialog", Open(View::Error), "검토용 오류")],
                );
                // The first Enter picks the top suggestion, the next one adds it.
                add_detail(
                    "add-dialog",
                    false,
                    vec![
                        step("open", Open(View::Main(Page::Dashboard)), "연구 데스크"),
                        step("menu", Click("＋ 새 기록 ▼"), "종목 추가"),
                        step("dialog", Click("종목 추가"), "종목명 또는 종목코드"),
                        // A one-frame click opens the dialog in the frame of its
                        // press, which takes the field's focus, so click it.
                        step("focus", Click("stock-add-search"), "종목명 또는 종목코드"),
                        // 삼성SDI, so the watchlist case that adds 삼성전기 later
                        // in the same run still finds it unlisted.
                        step("typed", Paste("삼성S"), "006400"),
                        // 삼성SDI is the top suggestion; the field is not yet full.
                        step("picked", Chord(Modifiers::NONE, Key::Enter), "삼성SDI"),
                        step(
                            "added",
                            Chord(Modifiers::NONE, Key::Enter),
                            "삼성SDI을(를) 관심 종목에 추가했습니다",
                        ),
                    ],
                );
                // F12 keeps the screen and a one-line note; the list moves it
                // to 완료 and back.
                add_detail(
                    "improvement-note",
                    false,
                    vec![
                        step("clean", Open(View::NotesClean), "연구 데스크"),
                        step(
                            "capture",
                            Chord(Modifiers::NONE, Key::F12),
                            "무엇을 고치면 좋을까요?",
                        ),
                        // The title moves the dialog off what it covers.
                        step(
                            "dragged",
                            Drag("개선 메모 옮기기", "개선 메모 옮기기", -240.),
                            "무엇을 고치면 좋을까요?",
                        ),
                        // A red box on the large picture gets number 1 and
                        // a line of its own.
                        step("marking", Click("사진에 표시하기"), "아직 상자가 없습니다"),
                        step(
                            "boxed",
                            Drag("표시할 사진", "표시 완료", 0.),
                            "1번에서 고칠 점",
                        ),
                        // The kind of change is chosen by name; its line
                        // then takes the keys.
                        step(
                            "kind",
                            Click("1번 위치·크기"),
                            "어디로, 얼마나 옮기거나 키울까요?",
                        ),
                        step("noted", Paste("정렬 버튼을 표 위로"), "정렬 버튼을 표 위로"),
                        step("marked", Click("표시 완료"), "표시 고치기"),
                        step("more", Click("더 구체적으로"), "이렇게 되면 완료"),
                        step("goal", Click("이렇게 되면 완료"), "이렇게 되면 완료"),
                        step(
                            "goal-typed",
                            Paste("정렬 버튼이 늘 보임"),
                            "정렬 버튼이 늘 보임",
                        ),
                        step(
                            "focus",
                            Click("improvement-memo"),
                            "무엇을 고치면 좋을까요?",
                        ),
                        step(
                            "typed",
                            Paste("정렬 버튼이 화면 밖으로 밀"),
                            "정렬 버튼이 화면 밖으로 밀",
                        ),
                        step("composing", Compose("림"), "표시 고치기"),
                        // Enter that ends the syllable saves the whole line.
                        step(
                            "saved",
                            Commit("림", Key::Enter),
                            "개선 메모를 저장했습니다",
                        ),
                        step("settings", Open(View::Settings(7)), "개선요청 1건"),
                        step("list", Click("목록 보기"), "표시 1곳"),
                        step("one", Click("이 지시서 복사"), "지시서를 복사했습니다"),
                        step("sheet", Click("지시서 복사"), "지시서를 복사했습니다"),
                        step("moved", Click("완료로 옮기기"), "개선요청이 없습니다"),
                        step("done", Click("완료 1"), "다시 요청으로"),
                        step(
                            "returned",
                            Click("다시 요청으로"),
                            "개선요청으로 옮겼습니다",
                        ),
                        step(
                            "closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "개선요청 1건",
                        ),
                    ],
                );
                // A file where the folder should be: the dialog keeps the
                // note and says why, and the list shows the read error.
                add_detail(
                    "improvement-blocked",
                    false,
                    vec![
                        step("blocked", Open(View::NotesBlocked), "연구 데스크"),
                        step(
                            "capture",
                            Chord(Modifiers::NONE, Key::F12),
                            "무엇을 고치면 좋을까요?",
                        ),
                        step(
                            "focus",
                            Click("improvement-memo"),
                            "무엇을 고치면 좋을까요?",
                        ),
                        step("typed", Paste("저장 오류 확인"), "저장 오류 확인"),
                        step(
                            "failed",
                            Chord(Modifiers::NONE, Key::Enter),
                            "저장하지 못했습니다",
                        ),
                        step(
                            "cancelled",
                            Chord(Modifiers::NONE, Key::Escape),
                            "개선 메모를 취소했습니다",
                        ),
                        step("settings", Open(View::Settings(7)), "개선요청 0건"),
                        step("list", Click("목록 보기"), "목록을 읽지 못했습니다"),
                        step(
                            "closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "개선요청 0건",
                        ),
                    ],
                );
            }
            "settings" => {
                for (index, stable_id, _) in crate::settings::audit_sections() {
                    if stable_id == "fonts" {
                        // The zoom steps, the font list and the View menu's
                        // quick controls, each back to where it started.
                        add_detail(
                            stable_id,
                            true,
                            vec![
                                step("section", Open(View::Settings(index)), "화면 크기"),
                                step("zoom-in", Click("화면 크게"), "105%"),
                                step(
                                    "zoom-reset",
                                    Chord(Modifiers::COMMAND, Key::Num0),
                                    "화면 크기 100%",
                                ),
                                step("list-row", ScrollTo("화면 글꼴"), "화면 글꼴"),
                                step("list", Click("화면 글꼴"), "Pretendard (기본)"),
                                step(
                                    "list-closed",
                                    Chord(Modifiers::NONE, Key::Escape),
                                    "화면 글꼴",
                                ),
                                step("view-menu", Click("보기 ▼"), "글꼴과 크기 설정…"),
                                // Closed again: the menu stays open across
                                // scenarios and would cover the next page.
                                step(
                                    "view-closed",
                                    Chord(Modifiers::NONE, Key::Escape),
                                    "화면 크기",
                                ),
                            ],
                        );
                        continue;
                    }
                    add_detail(
                        stable_id,
                        true,
                        vec![Step {
                            id: "section",
                            action: Open(View::Settings(index)),
                            expect: None,
                            verify: None,
                        }],
                    );
                }
            }
            "portfolio" => add_detail(
                "holding",
                true,
                vec![
                    step(
                        "positions",
                        Open(View::Main(Page::Stocks(true))),
                        "포트폴리오 요약",
                    ),
                    step("company", Open(View::Company(0)), "가온소재"),
                ],
            ),
            "watchlist" => {
                for (tab, name) in [
                    (0, "overview"),
                    (1, "research"),
                    (2, "theses"),
                    (3, "financials"),
                    (4, "quotes"),
                    (5, "notes"),
                    (6, "history"),
                    (7, "reports"),
                    (8, "decisions"),
                    (9, "journal"),
                    (10, "valuation"),
                    (11, "scenarios"),
                    (crate::stock_news_view::NEWS_TAB, "news-foreign"),
                    (crate::stock_news_view::FILINGS_TAB, "filings-foreign"),
                    (crate::stock_news_view::REPORTS_TAB, "reports-foreign"),
                    (crate::hub::view::STOCK_TAB, "hub"),
                ] {
                    // A short window scrolls the board tabs past the header,
                    // so those tabs are checked by their own label.
                    let expect = match tab {
                        5 => "연구 · Markdown",
                        7 => "리포트 · PDF & Markdown",
                        // The audit company has no KRX code.
                        crate::stock_news_view::NEWS_TAB => "해외 종목 뉴스는 아직 받지 않습니다",
                        crate::stock_news_view::FILINGS_TAB => {
                            "해외 종목 공시는 아직 받지 않습니다"
                        }
                        crate::stock_news_view::REPORTS_TAB => {
                            "해외 종목 리포트는 아직 받지 않습니다"
                        }
                        // The hub list of the audit stock; its synthetic X post
                        // is dated 2024 and sits below the newer records.
                        crate::hub::view::STOCK_TAB => "AI 검토용 복사",
                        _ => "가온소재",
                    };
                    add_detail(
                        name,
                        true,
                        vec![step("company", Open(View::Company(tab)), expect)],
                    );
                }
                // 리서치 허브 행 메뉴의 두 도구: 표를 추적 지표로, 연결 제안.
                let hub = crate::hub::view::STOCK_TAB;
                let find = |steps: &mut Vec<_>| {
                    // 앞 시나리오의 검색어가 남아 있을 수 있어 늘 보이는 머리를 기대한다.
                    steps.push(step("hub", Open(View::Company(hub)), "모든 자료"));
                    steps.push(step("search", Click("hub-search"), "모든 자료"));
                    steps.push(step("searched", Replace("합성 지표 표"), "합성 지표 표"));
                    steps.push(step("menu", Click("자료 메뉴"), "표를 추적 지표로…"));
                };
                let mut table_steps = Vec::new();
                find(&mut table_steps);
                table_steps.push(step("table", Click("표를 추적 지표로…"), "값 열"));
                // 낮은 창에서도 확인 체크와 저장 버튼까지 닿아야 한다.
                table_steps.push(step(
                    "confirm",
                    Click("열 · 단위 · 날짜를 확인했습니다"),
                    "2건 저장",
                ));
                add_detail("hub-table", true, table_steps);
                let mut suggest_steps = Vec::new();
                find(&mut suggest_steps);
                suggest_steps.push(step(
                    "suggest",
                    Click("연결 제안…"),
                    "산업 자동화 검토 기업 12",
                ));
                add_detail("hub-suggest", true, suggest_steps);
                // A short window starts the tab below the fold, so each list
                // is scrolled into view before it is checked.
                let news = crate::stock_news_view::NEWS_TAB;
                add_detail(
                    "news",
                    true,
                    vec![
                        step("news", Open(View::CompanyNews(news, None)), "뉴스 4건"),
                        step(
                            "list",
                            ScrollTo("새솔정밀, 가상 협동로봇 감속기 공급 계약 체결"),
                            "새솔정밀, 가상 협동로봇 감속기 공급 계약 체결",
                        ),
                        step(
                            "named",
                            Click("제목에 종목명 있는 것만"),
                            "[가상 특징주] 새솔정밀 장중 신고가",
                        ),
                        // 공시 is a tab of its own.
                        step(
                            "filings",
                            Click("공시"),
                            "새솔정밀 단일판매ㆍ공급계약체결(가상)",
                        ),
                        step(
                            "reader",
                            Click("새솔정밀 단일판매ㆍ공급계약체결(가상)"),
                            "계약금액 · 12,000,000,000원",
                        ),
                        // Only the list has the count.
                        step("back", Chord(Modifiers::NONE, Key::Escape), "공시 3건"),
                    ],
                );
                add_detail(
                    "news-reports",
                    true,
                    vec![
                        step("news", Open(View::CompanyNews(news, None)), "뉴스 4건"),
                        step(
                            "reports",
                            Click("증권사 리포트"),
                            "새솔정밀, 가상 수주가 이끄는 이익 개선",
                        ),
                        step(
                            "reader",
                            Click("새솔정밀, 가상 수주가 이끄는 이익 개선"),
                            "목표주가",
                        ),
                        step("back", Chord(Modifiers::NONE, Key::Escape), "리포트 3건"),
                    ],
                );
                // The cards open the right column of a wide overview (from
                // 1440 with the side panel open). A narrow one puts them
                // below the chart, in the little room a short window leaves
                // under the tabs, where the wheel steps of `ScrollTo`
                // overshoot; `overview` covers that one.
                if primary.0 >= 1440 && primary.1 > 600 {
                    add_detail(
                        "news-card",
                        true,
                        vec![
                            step(
                                "overview",
                                Open(View::CompanyNews(0, None)),
                                "새솔정밀, 가상 협동로봇 감속기 공급 계약 체결",
                            ),
                            step(
                                "all",
                                Click("뉴스 탭에서 모두 보기 →"),
                                "제목에 종목명 있는 것만",
                            ),
                            step("back", Click("개요"), "뉴스 탭에서 모두 보기 →"),
                            step(
                                "filing",
                                Click("새솔정밀 단일판매ㆍ공급계약체결(가상)"),
                                "‹ 공시 목록",
                            ),
                            // The overview keeps the scroll each click
                            // left it at, so the item just opened shows.
                            step(
                                "overview-again",
                                Click("개요"),
                                "새솔정밀 단일판매ㆍ공급계약체결(가상)",
                            ),
                            step(
                                "report",
                                Click("새솔정밀, 가상 수주가 이끄는 이익 개선"),
                                "목표주가",
                            ),
                            // Each card's link shows its tab's list, even
                            // with a filing or report left open there; a
                            // click scrolls a link out of view back to it.
                            step(
                                "overview-reports",
                                Click("개요"),
                                "새솔정밀, 가상 수주가 이끄는 이익 개선",
                            ),
                            step(
                                "reports-all",
                                Click("증권사 리포트 탭에서 모두 보기 →"),
                                "리포트 3건",
                            ),
                            step(
                                "overview-filings",
                                Click("개요"),
                                "새솔정밀, 가상 수주가 이끄는 이익 개선",
                            ),
                            step("filings-all", Click("공시 탭에서 모두 보기 →"), "공시 3건"),
                        ],
                    );
                }
                add_detail(
                    "news-failed",
                    false,
                    vec![
                        step(
                            "failed-open",
                            Open(View::CompanyNews(news, Some(false))),
                            "새로고침",
                        ),
                        step("failed", ScrollTo("다시 시도"), "뉴스를 받지 못했습니다"),
                        // The page stays where the card above left it.
                        step(
                            "stale",
                            Open(View::CompanyNews(news, Some(true))),
                            "새로 받지 못했습니다",
                        ),
                    ],
                );
                add_detail(
                    "comment",
                    false,
                    vec![
                        step("company", Open(View::Company(0)), "내 코멘트"),
                        step("focus", Click("stock-comment"), "자동 저장"),
                        step(
                            "typed",
                            Paste("수주 확인 전까지 관망"),
                            "수주 확인 전까지 관망",
                        ),
                        step("saved", Click("내 코멘트"), "저장됨"),
                    ],
                );
                add_detail(
                    "report-search",
                    false,
                    vec![
                        step("reports", Open(View::Company(7)), "검토용 공급망 리포트"),
                        step(
                            "search",
                            Click("stock-report-search"),
                            "검토용 공급망 리포트",
                        ),
                        step("no-match", Paste("없는 검색어"), "검색 결과가 없습니다"),
                        step("cleared", Click("지우기"), "검토용 공급망 리포트"),
                    ],
                );
                add_detail(
                    "list-add",
                    false,
                    vec![
                        step(
                            "list",
                            Open(View::Main(Page::Stocks(false))),
                            "업종별로 고르기",
                        ),
                        step("search", Click("company-list-add"), "＋ 종목 추가"),
                        step("typed", Paste("삼성전"), "005930 · KOSPI"),
                        step(
                            "added",
                            Click("추가 삼성전자"),
                            "삼성전자를 관심 종목에 추가했습니다",
                        ),
                        step(
                            "added-more",
                            Click("추가 삼성전기"),
                            "삼성전기를 관심 종목에",
                        ),
                        step(
                            "closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "업종별로 고르기",
                        ),
                        step("category-new", Click("＋ 분류"), "분류 이름"),
                        step("category-typed", Paste("반도"), "category-name"),
                        // Enter typed while the last syllable is still composing.
                        step("category-composing", Compose("체"), "category-name"),
                        step(
                            "category-created",
                            Commit("체", Key::Enter),
                            "반도체 분류에 담긴 종목이 없습니다",
                        ),
                        step("category-search", Click("company-list-add"), "담을 분류"),
                        step("category-typed-company", Paste("SK하"), "000660"),
                        step("category-composing-company", Compose("이"), "000660"),
                        // A part of the name and Enter adds the top suggestion.
                        step(
                            "category-added",
                            Commit("이", Key::Enter),
                            "관심 종목 · 반도체에 추가했습니다",
                        ),
                        step("all", Click("전체"), "SK하이닉스"),
                        step("many-search", Click("company-list-add"), "＋ 종목 추가"),
                        step(
                            "many-typed",
                            Paste("035420, 005380, 없는회사"),
                            "종목을 찾았습니다",
                        ),
                        step(
                            "many-added",
                            Chord(Modifiers::NONE, Key::Enter),
                            "종목 2개를 관심 종목에 추가했습니다",
                        ),
                        step("sorted", Click("등락률"), "내 순서로"),
                        step("own-order", Click("내 순서로"), "순서를 바꿉니다"),
                        step("row-hover", Hover("해솔인프라"), "순서를 바꿉니다"),
                        step("second-new", Click("＋ 분류"), "분류 이름"),
                        step("second-taken", Paste("반도체"), "category-name"),
                        step(
                            "second-error",
                            Chord(Modifiers::NONE, Key::Enter),
                            "같은 이름의 분류가 있습니다",
                        ),
                        step("second-typed", Replace("2차전지"), "category-name"),
                        step(
                            "second-created",
                            Chord(Modifiers::NONE, Key::Enter),
                            "2차전지 분류에 담긴 종목이 없습니다",
                        ),
                        step("rename", DoubleClick("2차전지"), "category-name"),
                        step("rename-typed", Paste("배터리"), "category-name"),
                        step(
                            "renamed",
                            Chord(Modifiers::NONE, Key::Enter),
                            "2차전지 분류 이름을 배터리로 바꿨습니다",
                        ),
                        step(
                            "moved",
                            Drag("배터리", "반도체", -24.),
                            "배터리 분류를 1번째로 옮겼습니다",
                        ),
                        step("cancel-new", Click("＋ 분류"), "분류 이름"),
                        step("cancelled", Chord(Modifiers::NONE, Key::Escape), "＋ 분류"),
                    ],
                );
                add_detail(
                    "list-edit",
                    false,
                    vec![
                        step(
                            "list",
                            Open(View::Main(Page::Stocks(false))),
                            "업종별로 고르기",
                        ),
                        step("all", Click("전체"), "편집"),
                        step("edit", Click("편집"), "전체 선택"),
                        step("picked", Click("산업 자동화 검토 기업 12"), "1개 선택"),
                        step(
                            "copied",
                            Click("보유 종목에도 담기"),
                            "보유 종목에도 담았습니다",
                        ),
                        step("done", Click("완료"), "편집"),
                        step("browse", Click("업종별로 고르기"), "업종을 고르고"),
                        step("filter", Click("industry-search"), "업종 검색"),
                        step("filtered", Paste("반도체"), "반도체 제조업"),
                        step("industry", Click("반도체 제조업"), "DB하이텍"),
                        step("ticked", Click("DB하이텍"), "1개 선택"),
                        step("browse-added", Click("선택 종목 추가"), "추가했습니다"),
                        step("manual", Click("목록에 없는 종목 직접 입력"), "거래소"),
                        step(
                            "manual-closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "업종별로 고르기",
                        ),
                        // The watched DB하이텍 goes on holdings too.
                        step(
                            "holdings",
                            Open(View::Main(Page::Stocks(true))),
                            "포트폴리오 요약",
                        ),
                        // Past the portfolio summary to the list's add field.
                        step("holdings-list", Scroll(-380.), "＋ 종목 추가"),
                        step("holdings-search", Click("company-list-add"), "＋ 종목 추가"),
                        step("holdings-typed", Paste("DB하이텍"), "관심 종목에 있음"),
                        step(
                            "holdings-added",
                            Click("추가 DB하이텍"),
                            "DB하이텍을 보유 종목에 추가했습니다",
                        ),
                        step(
                            "holdings-closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "업종별로 고르기",
                        ),
                        // Back to the top for the scenarios after this one.
                        step("holdings-top", Scroll(1200.), "포트폴리오 요약"),
                    ],
                );
                add_detail(
                    "company-manage",
                    false,
                    vec![
                        step("company", Open(View::Company(0)), "내 코멘트"),
                        step("manage", Click("종목 관리"), "관심 종목으로 옮기기"),
                        step("edit", Click("종목 정보 편집"), "IR 페이지"),
                        step(
                            "edit-closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "내 코멘트",
                        ),
                    ],
                );
                add_detail(
                    "company-menus",
                    false,
                    vec![
                        step("company", Open(View::Company(0)), "내 코멘트"),
                        step("add-menu", Click("＋ 기록 ▼"), "최근 리뷰 복제"),
                        step(
                            "add-closed",
                            Chord(Modifiers::NONE, Key::Escape),
                            "내 코멘트",
                        ),
                        step("tools-menu", Click("분석 도구 ▼"), "리뷰 비교"),
                        step("valuation", Click("PER 가치 평가"), "입력값 초기화"),
                    ],
                );
                add_detail(
                    "report-analysis",
                    false,
                    vec![
                        step("reports", Open(View::Company(7)), "검토용 공급망 리포트"),
                        step("read", Click("검토용 공급망 리포트"), "분석 편집"),
                        step("edit", Click("분석 편집"), "미리보기 끄기"),
                        step("cancel", Click("취소"), "분석 편집"),
                        step("button-reader", Click("전체 화면"), "‹ 목록"),
                        step("button-back", Click("‹ 목록"), "분석 편집"),
                        step(
                            "new",
                            Click("＋ 리포트 올리기"),
                            "첫 # 제목이 리포트 제목이 됩니다",
                        ),
                        step(
                            "pasted",
                            Paste("# 합성 종목 메모\n\n수주 잔고를 확인합니다."),
                            "합성 종목 메모",
                        ),
                        step("saved", Click("저장"), "저장했습니다"),
                    ],
                );
                add_detail(
                    "review-compare",
                    false,
                    vec![
                        step("company", Open(View::Company(0)), "내 코멘트"),
                        step("tools-menu", Click("분석 도구 ▼"), "리뷰 비교"),
                        step("compare", Click("리뷰 비교"), "첫 번째 시점 고르기"),
                        step(
                            "first-list",
                            Click("첫 번째 시점 고르기"),
                            "첫 번째 시점 · 1번째 리뷰",
                        ),
                        step("first", Click("첫 번째 시점 · 1번째 리뷰"), "리뷰 열기"),
                        step(
                            "second-list",
                            Click("두 번째 시점 고르기"),
                            "두 번째 시점 · 2번째 리뷰",
                        ),
                        step("second", Click("두 번째 시점 · 2번째 리뷰"), "숫자의 변화"),
                        step("text", ScrollTo("구간 이동 ▼"), "글의 변화"),
                    ],
                );
                // Ctrl+V on the tab, outside any field, starts a new report.
                add_detail(
                    "report-paste",
                    false,
                    vec![
                        step("reports", Open(View::Company(7)), "＋ 리포트 올리기"),
                        step(
                            "pasted",
                            Paste("# 합성 붙여넣기 리포트\n\n출하 일정을 확인합니다."),
                            "첫 # 제목이 리포트 제목이 됩니다",
                        ),
                        step("saved", Click("저장"), "합성 붙여넣기 리포트"),
                    ],
                );
                add_detail(
                    "research-note",
                    false,
                    vec![
                        step("research", Open(View::Company(5)), "연구 글"),
                        step("new", Click("＋ 글 올리기"), "Ctrl+S 저장"),
                        step(
                            "pasted",
                            Paste("# 합성 연구 메모\n\n고객사 증설 일정을 정리합니다."),
                            "합성 연구 메모",
                        ),
                        step("saved", Click("저장"), "저장했습니다"),
                        step("reader", Click("전체 화면"), "‹ 목록"),
                        step("back", Click("‹ 목록"), "합성 연구 메모"),
                    ],
                );
                // A post with a chart shows a hint and the chart reader button
                // instead of the chart's JSON.
                add_detail(
                    "chart-note",
                    false,
                    vec![
                        step("research", Open(View::Company(5)), "＋ 글 올리기"),
                        step("new", Click("＋ 글 올리기"), "Ctrl+S 저장"),
                        step(
                            "pasted",
                            Paste(
                                "# 합성 차트 메모\n\n분기 매출입니다.\n\n```echart\n{xAxis: {data: ['1Q', '2Q',]}, yAxis: {}, series: [{type: 'bar', data: [3, 5]}]}\n```\n",
                            ),
                            "합성 차트 메모",
                        ),
                        step("saved", Click("저장"), "차트와 함께 읽기"),
                        step("reader", Click("차트와 함께 읽기"), "‹ 목록"),
                        step("back", Click("‹ 목록"), "차트와 함께 읽기"),
                    ],
                );
            }
            "research" => {
                add_detail(
                    "article",
                    true,
                    vec![
                        step(
                            "list",
                            Open(View::Main(Page::Research)),
                            "설비 투자와 금리 점검",
                        ),
                        step("read", Click("설비 투자와 금리 점검"), "Markdown 복사"),
                    ],
                );
                // An article whose table is wider than a page: the text after
                // it keeps the column, at every width, size and zoom.
                add_detail(
                    "wide-table",
                    true,
                    vec![
                        step("list", Open(View::Main(Page::Research)), "＋ 글 올리기"),
                        step("new", Click("＋ 글 올리기"), "Ctrl+S 저장"),
                        step("pasted", Paste(WIDE_TABLE_ARTICLE), "합성 메모리 가격 점검"),
                        step("saved", Click("저장"), "저장했습니다"),
                        step("settings", Click("읽기 설정"), "읽기 설정 패널"),
                        step("full-width", Click("본문 너비 가득"), "본문 너비"),
                        step("narrow", Click("본문 너비 좁게"), "본문 너비"),
                        step("normal", Click("본문 너비 보통"), "본문 너비"),
                        step("zoom", Click("화면 크게"), "105%"),
                        step(
                            "zoom-reset",
                            Chord(Modifiers::COMMAND, Key::Num0),
                            "화면 크기 100%",
                        ),
                        step("larger", Click("본문 글자 크게 · Ctrl+="), "읽기 설정 패널"),
                        step(
                            "size-reset",
                            Click("본문 글자 기본 크기로"),
                            "읽기 설정 패널",
                        ),
                        step("closed", Click("읽기 설정 닫기"), "Markdown 복사"),
                        step("reader", Click("전체 화면"), "‹ 목록"),
                        step("back", Click("‹ 목록"), "Markdown 복사"),
                    ],
                );
                // The label before an industry article opens the names the app
                // already knows; the one picked stands before the title.
                add_detail(
                    "topics",
                    true,
                    vec![
                        step("list", Open(View::Main(Page::Research)), "매크로 분석글"),
                        step("industry", Click("산업 테마"), "첨단 소재 수요 점검"),
                        step(
                            "picker",
                            Click("산업 · 테마: 첨단 소재 수요 점검"),
                            "산업 · 테마 지정",
                        ),
                        step("typed", Paste("없는 이름"), "찾는 이름이 없습니다"),
                        step("searched", Replace("첨단"), "첨단 소재"),
                        step("picked", Chord(Modifiers::NONE, Key::Enter), "첨단 소재 ×"),
                        step(
                            "saved",
                            Click("산업 · 테마 저장"),
                            "산업 · 테마를 저장했습니다",
                        ),
                    ],
                );
                // Searching runs first, while narrow windows still show the
                // list; the two saves after it leave an article open.
                add_detail(
                    "no-match",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Research)), "매크로 분석글"),
                        step("focus", Click("md-board-search"), "매크로 분석글"),
                        step("typed", Paste("없는 검색어"), "검색 결과가 없습니다"),
                        step("cleared", Click("검색어 지우기"), "설비 투자와 금리 점검"),
                    ],
                );
                add_detail(
                    "new-article",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Research)), "＋ 글 올리기"),
                        step("new", Click("＋ 글 올리기"), "Ctrl+S 저장"),
                        step(
                            "pasted",
                            Paste("# 합성 매크로 점검\n\n## 금리\n테스트용 금리 시나리오입니다."),
                            "합성 매크로 점검",
                        ),
                        step("saved", Click("저장"), "저장했습니다"),
                    ],
                );
                add_detail(
                    "broker-reports",
                    true,
                    vec![
                        step(
                            "all",
                            Open(View::BrokerReports(None)),
                            "가상 11월 물가: 근원 압력은 여전",
                        ),
                        step("board", Click("채권분석"), "가상 채권 데일리"),
                        step(
                            "industry",
                            Click("산업분석"),
                            "가상 반도체 업황: 재고 조정의 끝",
                        ),
                        step(
                            "company",
                            Click("종목분석"),
                            "가상전자, 메모리 가격 반등의 첫 신호",
                        ),
                        step(
                            "reader",
                            Click("가상전자, 메모리 가격 반등의 첫 신호"),
                            "종목 화면 열기",
                        ),
                        step("back", Chord(Modifiers::NONE, Key::Escape), "종목분석"),
                    ],
                );
                // The library's four parts sit in the top bar; the tab open,
                // clicked again, closes the report read on it.
                add_detail(
                    "tabs",
                    true,
                    vec![
                        step("reports", Open(View::BrokerReports(None)), "채권분석"),
                        step("reader", Click("가상 채권 데일리"), "‹ 목록"),
                        step("tab-again", Click("증권사 리포트"), "채권분석"),
                        step("archive", Click("리포트 보관함"), "＋ 리포트 올리기"),
                        step("reports-again", Click("증권사 리포트"), "채권분석"),
                        // The page title, not the list heading: a narrow
                        // window shows the open article in the list's place.
                        step("macro", Click("매크로"), "매크로 분석"),
                        step("industry", Click("산업 테마"), "산업 테마 분석"),
                    ],
                );
                add_detail(
                    "broker-search",
                    false,
                    vec![
                        step("list", Open(View::BrokerReports(None)), "채권분석"),
                        step("focus", Click("broker-search"), "채권분석"),
                        step("typed", Paste("없는 검색어"), "찾는 리포트가 없습니다"),
                    ],
                );
                add_detail(
                    "broker-failed",
                    false,
                    vec![
                        step(
                            "failed",
                            Open(View::BrokerReports(Some(false))),
                            "리포트를 받지 못했습니다",
                        ),
                        step(
                            "stale",
                            Open(View::BrokerReports(Some(true))),
                            "새로 받지 못했습니다",
                        ),
                    ],
                );
                // Ctrl+V on the board, outside any field, opens a new article.
                add_detail(
                    "paste-article",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Research)), "＋ 글 올리기"),
                        step(
                            "pasted",
                            Paste("# 합성 붙여넣기 점검\n\n## 환율\n테스트용 환율 메모입니다."),
                            "Ctrl+S 저장",
                        ),
                        step("saved", Click("저장"), "합성 붙여넣기 점검"),
                    ],
                );
            }
            "journal" => {
                // Entries sit under month headings such as 2026년 12월.
                let month: &'static str = Box::leak(
                    chrono::Local::now()
                        .format("%Y년 %-m월")
                        .to_string()
                        .into_boxed_str(),
                );
                add_detail(
                    "months",
                    true,
                    vec![step("list", Open(View::Main(menu.page)), month)],
                );
                add_detail(
                    "new-entry",
                    false,
                    vec![
                        step(
                            "list",
                            Open(View::Main(Page::Documents(Kind::Journal))),
                            "투자 일기",
                        ),
                        step("draft", Click("＋ 새 일기"), "기록 제목 입력"),
                        step("title-focus", Click("기록 제목 입력"), "기록 제목 입력"),
                        step(
                            "title-entered",
                            Paste("검토에서 새로 작성한 투자 기록"),
                            "검토에서 새로 작성한 투자 기록",
                        ),
                        step(
                            "saved",
                            Chord(Modifiers::CTRL, Key::S),
                            "검토에서 새로 작성한 투자 기록",
                        ),
                    ],
                );
                add_detail(
                    "edit",
                    false,
                    vec![
                        step("list", Open(View::Main(menu.page)), "검토용 투자 일기"),
                        step("editor", Click("검토용 투자 일기"), "기록 제목 입력"),
                        step("body-focus", Click("기록 본문 입력"), "기록 본문 입력"),
                        step(
                            "updated",
                            Replace("투자 일기 편집 저장 검증"),
                            "투자 일기 편집 저장 검증",
                        ),
                        step(
                            "saved",
                            Chord(Modifiers::CTRL, Key::S),
                            "투자 일기 편집 저장 검증",
                        ),
                        step("returned", Click("‹ 목록"), "검토용 투자 일기"),
                        step(
                            "reopened",
                            Click("검토용 투자 일기"),
                            "투자 일기 편집 저장 검증",
                        ),
                    ],
                );
                add_detail(
                    "delete",
                    false,
                    vec![
                        step("list", Open(View::Main(menu.page)), "검토용 투자 일기"),
                        step("confirmation", Click("검토용 투자 일기 삭제"), "삭제 확인"),
                        step("cancel", Click("취소"), "투자 일기"),
                    ],
                );
            }
            "decision" => {
                add_detail(
                    "assessment",
                    true,
                    vec![step("record", Open(View::Decision), "판단")],
                );
                for (name, steps) in decision::plans() {
                    add_detail(name, false, steps);
                }
            }
            "note" => {
                add_detail(
                    "empty",
                    false,
                    vec![step(
                        "empty",
                        Open(View::RecordEmpty),
                        "표시할 기록이 없습니다",
                    )],
                );
                // Research notes keep the import window with a destination picker.
                add_detail(
                    "material-import",
                    false,
                    vec![
                        step(
                            "list",
                            Open(View::Main(Page::Documents(Kind::Note))),
                            "자료 및 연구 노트",
                        ),
                        step("modal", Click("자료 가져오기"), "자료 원문 입력"),
                        step("focus", Click("자료 원문 입력"), "자료 원문 입력"),
                        step(
                            "paste",
                            Paste("# 합성 가져오기 기록\n\n## 확인 항목\n재고가 감소했습니다."),
                            "합성 가져오기 기록",
                        ),
                        step("save", Click("가져오기"), "합성 가져오기 기록"),
                    ],
                );
            }
            "library" => {
                add_detail(
                    "pdf",
                    true,
                    vec![step("pdf-reader", Open(View::Pdf), "원본 PDF")],
                );
                add_detail(
                    "related",
                    true,
                    vec![step("linked-items", Open(View::LibraryConnections), "관련")],
                );
                add_detail(
                    "toolbar-tooltip",
                    false,
                    vec![
                        step("read", Open(View::Library), "검토용 공급망 리포트"),
                        step("hover", Hover("‹ 목록"), "목록으로 돌아가기"),
                    ],
                );
                add_detail(
                    "outline-scroll",
                    false,
                    vec![
                        step("read", Open(View::Library), "목차 항목"),
                        step(
                            "outline-lower",
                            ScrollAt("목차 항목", -1200.),
                            "분기별 추가 근거 12",
                        ),
                        step(
                            "outline-item",
                            ScrollTo("분기별 추가 근거 14"),
                            "분기별 추가 근거 14",
                        ),
                        step(
                            "section-selected",
                            Click("분기별 추가 근거 14"),
                            "본문 절 · 분기별 추가 근거 14",
                        ),
                    ],
                );
                add_detail(
                    "reading-tools",
                    false,
                    vec![
                        step("read", Open(View::Library), "검토용 공급망 리포트"),
                        step("find", Chord(Modifiers::CTRL, Key::F), "본문 검색 입력"),
                        step("focus", Click("본문 검색 입력"), "본문 검색 입력"),
                        step("query", Paste("재고"), "재고"),
                        step("scrolled", Scroll(-520.), "본문 검색 입력"),
                    ],
                );
                add_detail(
                    "split",
                    false,
                    vec![
                        // The reader may reopen at the position saved by the
                        // previous scenario's scroll, so wait for its toolbar.
                        step("read", Open(View::Library), "더보기"),
                        step("more", Click("더보기"), "분할 화면"),
                        step("preview", Click("분할 화면"), "Markdown 편집"),
                    ],
                );
                add_detail(
                    "fullscreen",
                    false,
                    vec![
                        step("before", Open(View::Library), "검토용 공급망 리포트"),
                        step(
                            "outline-lower",
                            ScrollAt("목차 항목", -1200.),
                            "분기별 추가 근거 12",
                        ),
                        step(
                            "outline",
                            ScrollTo("분기별 추가 근거 9"),
                            "분기별 추가 근거 9",
                        ),
                        step(
                            "mid-section",
                            Click("분기별 추가 근거 9"),
                            "현재 목차 항목 · 분기별 추가 근거 9",
                        ),
                        step("active", Click("전체 화면"), "전체 화면 끝내기"),
                        step(
                            "after",
                            Chord(Modifiers::NONE, Key::Escape),
                            "현재 목차 항목 · 분기별 추가 근거 9",
                        ),
                    ],
                );
                add_detail("material-version", false, vec![
                    step("list", Open(View::Main(Page::Library)), "리서치 라이브러리"),
                    step("modal", Click("＋ 리포트 올리기"), "자료 원문 입력"),
                    step("focus", Click("자료 원문 입력"), "자료 원문 입력"),
                    step("paste", Paste("# 합성 버전 검증 보고서\n\n## 수급 가정 업데이트\n합성 문서의 개정 내용을 확인합니다."), "수급 가정 업데이트"),
                    step("duplicate", Click("올리기"), "새 버전 등록"),
                    step("revision", Click("새 버전 등록"), "수급 가정 업데이트"),
                ]);
            }
            "telegram" => {
                add_detail(
                    "register-markdown",
                    false,
                    vec![
                        step("start", Open(View::Main(Page::Telegram)), "저장된 리포트"),
                        step(
                            "paste",
                            Paste("# 새 검토 리포트\n\n## 근거\n합성 Markdown 검토 초안입니다."),
                            "분석 리포트 추가",
                        ),
                        step("saved", Click("저장"), "새 검토 리포트"),
                    ],
                );
                add_detail(
                    "outline",
                    false,
                    // 목차 표시 is on the post bar at both sizes.
                    vec![
                        step("open", Open(View::Telegram), "목차"),
                        step("hide", Click("목차 표시"), "읽기 본문 제목"),
                        step("show", Click("목차 표시"), "현재 목차 항목"),
                    ],
                );
                add_detail(
                    "archive",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Telegram)), "저장된 리포트"),
                        step("author-filter", Click("모든 작성자"), "합성 리서치 팀"),
                        step(
                            "cancel-filter",
                            Chord(Modifiers::NONE, Key::Escape),
                            "저장된 리포트",
                        ),
                        // The column captions sort, as on every report list.
                        step("sort", Click("제목 정렬"), "제목 ↑"),
                        step("detail", Open(View::Telegram), "검토용 시장 요약"),
                    ],
                );
            }
            "feeds" => {
                add_detail(
                    "read-post",
                    true,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step("read", Click("반도체 수출 잠정치"), "원문 열기"),
                        // The same reading tools as every post: full screen
                        // opens the full-window reader, its button leaves it.
                        step("full", Click("전체 화면"), "전체 화면 끝내기"),
                        step("full-back", Click("전체 화면 끝내기"), "원문 열기"),
                        // Back in the list at the same place, with the post just read in view.
                        step("back", Click("‹ 목록"), "반도체 수출 잠정치"),
                    ],
                );
                // A 개선 메모 taken over the account form paints its fields
                // black and keeps the typed API hash out of the note.
                add_detail(
                    "improvement-secret",
                    false,
                    vec![
                        step("clean", Open(View::NotesClean), "연구 데스크"),
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step("link", Click("텔레그램 연결"), "my.telegram.org"),
                        step("focus", Click("API hash"), "my.telegram.org"),
                        step(
                            "typed",
                            Paste("f00dfeedcafebeef0123456789abcdef"),
                            "f00dfeedcafebeef0123456789abcdef",
                        ),
                        step(
                            "capture",
                            Chord(Modifiers::NONE, Key::F12),
                            "무엇을 고치면 좋을까요?",
                        ),
                        // A box's line with the key in it is saved without it.
                        step("marking", Click("사진에 표시하기"), "아직 상자가 없습니다"),
                        step(
                            "boxed",
                            Drag("표시할 사진", "표시 완료", 0.),
                            "1번에서 고칠 점",
                        ),
                        step(
                            "noted",
                            Paste("f00dfeedcafebeef0123456789abcdef 칸이 좁아요"),
                            "칸이 좁아요",
                        ),
                        step("marked", Click("표시 완료"), "표시 고치기"),
                        step("memo", Click("improvement-memo"), "무엇을 고치면 좋을까요?"),
                        step(
                            "typed-memo",
                            Paste("연결 안내가 길어요"),
                            "연결 안내가 길어요",
                        ),
                        Step {
                            id: "saved",
                            action: Chord(Modifiers::NONE, Key::Enter),
                            expect: Some("개선 메모를 저장했습니다"),
                            verify: Some(decision::Verify::Note(
                                "f00dfeedcafebeef0123456789abcdef",
                            )),
                        },
                    ],
                );
                add_detail(
                    "source-and-form",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step("source", Click("검토용 가치투자 노트"), "블로그 열기"),
                        step("form", Click("＋ 구독 추가"), "비공개 채널과 로그인이"),
                        step("blog", Click("네이버 블로그"), "블로그의 RSS로 최근 글을"),
                    ],
                );
                add_detail(
                    "topics",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step("macro", Click("거시·시황"), "거시·시황 최근 글"),
                        step(
                            "topic",
                            Click("기업분석·가치투자"),
                            "기업분석·가치투자 최근 글",
                        ),
                        step("source", Click("검토용 가치투자 노트"), "블로그 열기"),
                        step("menu", Click("분류 바꾸기"), "자동 분류로 되돌리기"),
                        step("close", Chord(Modifiers::NONE, Key::Escape), "블로그 열기"),
                        // A topic tab with nothing left after the kind filter says so.
                        step(
                            "empty",
                            Click("텔레그램 채널 1"),
                            "이 분류에 구독이 없습니다.",
                        ),
                    ],
                );
                add_detail(
                    "bundled",
                    false,
                    vec![
                        step("bundled", Open(View::FeedsTopics), "최근 글"),
                        // Wide windows fold a heading; narrow ones, without headings, pick a topic.
                        if primary.0 < 1024 {
                            step("fold", Click("바이오·헬스케어"), "바이오·헬스케어 최근 글")
                        } else {
                            step("fold", Click("반도체·IT 묶음"), "바이오·헬스케어 묶음")
                        },
                        step("every", Click("전체"), "최근 글"),
                        // Among many sources, one is found by its name.
                        step("find", Click("feed-source-search"), "구독 찾기"),
                        step(
                            "found",
                            Paste("바이오 3"),
                            "검토용 바이오·헬스케어 블로그 3",
                        ),
                    ],
                );
                add_detail(
                    "bulk-and-link",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step("form", Click("＋ 구독 추가"), "비공개 채널과 로그인이"),
                        step("blog", Click("네이버 블로그"), "블로그의 RSS로 최근 글을"),
                        step("focus", Click("채널 또는 블로그 주소"), "블로그의 RSS로 최근 글을"),
                        step(
                            "pasted",
                            Paste("https://blog.naver.com/alpha_notes\nhttps://blog.naver.com/beta_notes"),
                            "주소 2개",
                        ),
                        // The audit worker never reaches the network, so both come back unchecked.
                        step("followed", Click("구독"), "확인하지 못한 2개는"),
                        step("link", Click("텔레그램 연결"), "my.telegram.org"),
                    ],
                );
                add_detail(
                    "search-and-new",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step("focus", Click("feed-search"), "최근 글"),
                        step(
                            "search",
                            Paste("배당"),
                            "배당 성장주 점검: 현금흐름과 배당성향",
                        ),
                        step(
                            "new",
                            Click("새 글 3"),
                            "배당 성장주 점검: 현금흐름과 배당성향",
                        ),
                        step(
                            "read",
                            Click("모두 읽음"),
                            "새 글 중에 ‘배당’이(가) 들어간 글이 없습니다.",
                        ),
                        step(
                            "all",
                            Click("모든 글 보기"),
                            "배당 성장주 점검: 현금흐름과 배당성향",
                        ),
                    ],
                );
                // Posts kept for later, those naming the user's stocks, and a favourite source.
                add_detail(
                    "shelves",
                    true,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        step(
                            "row",
                            ScrollTo("미국 10년물 금리 4.1% 하회"),
                            "미국 10년물 금리 4.1% 하회",
                        ),
                        step("keep", Click("책갈피"), "나중에 읽기에 담았습니다"),
                        step("later", Click("나중에 읽기"), "미국 10년물 금리 4.1% 하회"),
                        step("mine", Click("내 종목 글"), "내 종목 전체"),
                        step(
                            "stock",
                            Click("가온소재"),
                            "배당 성장주 점검: 현금흐름과 배당성향",
                        ),
                        // A narrow window lists the sources beside 모든 글 only.
                        step("sources", Click("모든 글"), "최근 글"),
                        step("source", Click("검토용 가치투자 노트"), "블로그 열기"),
                        step("pin", Click("즐겨찾기에 추가"), "블로그 열기"),
                        step("pinned", Click("즐겨찾기"), "즐겨찾기 구독의 글"),
                        step("all", Click("모든 글"), "최근 글"),
                        step("titles", Click("제목만"), "미국 10년물 금리 4.1% 하회"),
                        step("menu", Click("글 메뉴"), "원문 주소 복사"),
                    ],
                );
                add_detail(
                    "read-on",
                    false,
                    vec![
                        step("list", Open(View::Main(Page::Feeds)), "최근 글"),
                        // J opens the newest post, then the reader steps through the list.
                        step("first", Chord(Modifiers::NONE, Key::J), "원문 열기"),
                        step("next", Click("↓ 다음 글"), "반도체 수출 잠정치"),
                        step(
                            "back",
                            Chord(Modifiers::NONE, Key::K),
                            "미국 10년물 금리 4.1% 하회",
                        ),
                        step("list-again", Chord(Modifiers::NONE, Key::Escape), "최근 글"),
                    ],
                );
                add_detail(
                    "look-after",
                    false,
                    vec![
                        step("troubled", Open(View::FeedsTroubled), "검토용 빈 블로그"),
                        step("open", Click("확인이 필요한 구독"), "올라온 글이 없음"),
                        step("ask", Click("모두 구독 해제…"), "정말 해제할까요?"),
                        step(
                            "drop",
                            Click("모두 구독 해제 확인"),
                            "6개월 넘게 새 글 없음",
                        ),
                        step("posts", Chord(Modifiers::NONE, Key::Escape), "최근 글"),
                    ],
                );
                add_detail(
                    "linked-account",
                    false,
                    vec![
                        step("linked", Open(View::FeedsLinked), "최근 글"),
                        step("account", Click("텔레그램 계정"), "연결됨 · 검토용 계정"),
                        step("unlink", Click("연결 해제…"), "연결을 해제할까요?"),
                    ],
                );
            }
            "letters" => {
                // The bundled letters open side by side; a memo written under a
                // paragraph is still there after the program opens again, in
                // 내 메모, and goes to the journal from there.
                add_detail(
                    "memo",
                    true,
                    vec![
                        step(
                            "shelf",
                            Open(View::Main(Page::Letters)),
                            "버크셔 해서웨이 주주 서한",
                        ),
                        step("read", Click("처음부터 읽기"), "1977년 서한"),
                        step("next", Click("다음 해 ›"), "1978년 서한"),
                        step("pen", Click("문단 메모 2"), "저장하고 닫기"),
                        step(
                            "write",
                            Paste("가상 메모: 회계보다 사업의 실적을 본다"),
                            "가상 메모",
                        ),
                        step("save", Click("저장하고 닫기"), "눌러서 고치기"),
                        step("restart", Restart, "투자 서한"),
                        step(
                            "notes",
                            Open(View::Main(Page::LetterNotes)),
                            "가상 메모: 회계보다 사업의 실적을 본다",
                        ),
                        step("journal", Click("투자 일기로"), "1978년 서한에서"),
                    ],
                );
                add_detail(
                    "modes-search",
                    false,
                    vec![
                        step(
                            "shelf",
                            Open(View::Main(Page::Letters)),
                            "버크셔 해서웨이 주주 서한",
                        ),
                        step("read", Click("처음부터 읽기"), "1977년 서한"),
                        step("original", Click("원문만"), "1977년 서한"),
                        step("translation", Click("번역만"), "1977년 서한"),
                        // The same reading tools as every post, full screen included.
                        step("full", Click("전체 화면"), "전체 화면 끝내기"),
                        step("full-back", Click("전체 화면 끝내기"), "원문만"),
                        step("field", Click("letters-search"), "1977년 서한"),
                        step("search", Paste("float"), "곳에서 찾음"),
                        step(
                            "import",
                            Open(View::Main(Page::Letters)),
                            "＋ 서한 가져오기",
                        ),
                        step("dialog", Click("＋ 서한 가져오기"), "파일 고르기…"),
                    ],
                );
            }
            "themes" => {
                add_detail(
                    "open-theme",
                    true,
                    vec![
                        step("tiles", Open(View::Main(Page::Themes)), "가상 로봇 부품"),
                        step("open", Click("가상 로봇 부품"), "한빛로보틱스"),
                        step("sort", Click("등락률 ▼"), "등락률 ▲"),
                        step("add", Click("아라비전 + 관심"), "관심 종목에 추가했습니다"),
                        step("saved", Click("닫기"), "✓ 관심"),
                        step("back", Chord(Modifiers::NONE, Key::Escape), "테마별 등락률"),
                    ],
                );
                // A company in a theme opens its page without the watchlist,
                // which only takes it when asked.
                add_detail(
                    "open-company",
                    false,
                    vec![
                        step("tiles", Open(View::Main(Page::Themes)), "가상 로봇 부품"),
                        step("open", Click("가상 로봇 부품"), "새솔정밀"),
                        step("page", Click("새솔정밀"), "‹ 가상 로봇 부품"),
                        // The reason left the row for the company's page.
                        step(
                            "reason",
                            ScrollTo("가상 설명: 새솔정밀의 연습용 편입 사유"),
                            "테마 편입 사유 · NAVER 증권",
                        ),
                        step("watch", Click("종목 화면 + 관심"), "관심 종목에 담았습니다"),
                        step("back", Click("‹ 가상 로봇 부품"), "✓ 관심"),
                    ],
                );
                add_detail(
                    "whole-market",
                    false,
                    vec![
                        step("tiles", Open(View::Main(Page::Themes)), "가상 로봇 부품"),
                        // Largest first, so the top rows show at every size.
                        step("market", Click("전체 종목 12"), "다온기계"),
                        step("focus", Click("종목명 · 코드 · 업종으로 찾기"), "다온기계"),
                        step("search", Paste("라온"), "라온게임즈"),
                        step("page", Click("라온게임즈"), "‹ 전체 종목"),
                        step("back", Click("‹ 전체 종목"), "라온게임즈"),
                        // The search is kept on return; the field needs focus again.
                        step("refocus", Click("라온"), "라온게임즈"),
                        step("none", Paste("없는"), "들어간 종목이 없습니다"),
                        // The industry is searched too, and shown beside the name
                        // or under it when the window is narrow.
                        step("by-industry", Replace("자동차부품"), "바름제어"),
                    ],
                );
                add_detail(
                    "industry-and-search",
                    false,
                    vec![
                        step("tiles", Open(View::Main(Page::Themes)), "가상 로봇 부품"),
                        step("industry", Click("업종 8"), "가상 자동차부품"),
                        step("focus", Click("이름으로 찾기"), "가상 자동차부품"),
                        step("search", Paste("반도"), "가상 반도체"),
                        step("none", Paste("없는"), "들어간 이름이 없습니다"),
                    ],
                );
                // An article started on a theme carries it, and the theme
                // then leads back to the articles on it.
                add_detail(
                    "own-articles",
                    false,
                    vec![
                        step("tiles", Open(View::Main(Page::Themes)), "가상 로봇 부품"),
                        step("open", Click("가상 로봇 부품"), "＋ 분석글 올리기"),
                        step("draft", Click("＋ 분석글 올리기"), "Ctrl+S 저장"),
                        step(
                            "pasted",
                            Paste("# 로봇 부품 수요 점검\n\n합성 본문입니다."),
                            "로봇 부품 수요 점검",
                        ),
                        step("saved", Chord(Modifiers::CTRL, Key::S), "Markdown 복사"),
                        step(
                            "tiles-again",
                            Open(View::Main(Page::Themes)),
                            "가상 로봇 부품",
                        ),
                        step("open-again", Click("가상 로봇 부품"), "내 분석글 1건"),
                        step("listed", Click("내 분석글 1건"), "테마 화면 열기"),
                        step("source", Click("테마 화면 열기"), "한빛로보틱스"),
                    ],
                );
                add_detail(
                    "leader",
                    false,
                    vec![
                        step("tiles", Open(View::Main(Page::Themes)), "가상 로봇 부품"),
                        step("weakest", Click("가상 수소 연료전지 −7.20%"), "테마 목록"),
                        // Nothing was received for this theme and the audit has no network.
                        step("waiting", Click("‹ 테마 목록"), "테마별 등락률"),
                    ],
                );
                add_detail(
                    "failed",
                    false,
                    vec![step(
                        "failed",
                        Open(View::ThemesFailed),
                        "테마 시세를 받지 못했습니다",
                    )],
                );
                add_detail(
                    "stale",
                    false,
                    vec![
                        step("stale", Open(View::ThemesStale), "새로 받지 못했습니다"),
                        step("detail", Open(View::ThemesDetail), "한빛로보틱스"),
                    ],
                );
            }
            "search" => {
                // The empty page lists recent records and commands; the
                // results column used to be one row high on wide windows.
                // Added first so it runs before the report search, whose
                // query the page keeps.
                add_detail(
                    "suggestions",
                    false,
                    vec![
                        step("open", Open(View::Main(Page::Search)), "빠른 자료 수집"),
                        // Ctrl+K over this page keeps the typing in the
                        // palette; the page used to take the focus.
                        step("palette", Open(View::Palette), "명령, 종목 또는 문서 검색"),
                        step("typed", Paste("검토용 공급망 리포트"), "검색 및 명령"),
                        step("leave", Open(View::Main(Page::Dashboard)), "연구 데스크"),
                    ],
                );
                add_detail("find-past-report", false, search_pdf());
            }
            "thesis" => add_detail(
                "status",
                true,
                vec![step("list", Open(View::Main(menu.page)), "검증 중")],
            ),
            "collections" => add_detail(
                "empty",
                true,
                vec![
                    step("open", Open(View::Main(menu.page)), "첫 연구 컬렉션 만들기"),
                    // The header button sat past the window's right edge
                    // while the page kept a fixed 1250-point width.
                    step("create", Click("＋ 새 컬렉션"), "컬렉션 이름"),
                ],
            ),
            "global" => {
                add_detail("markdown-import", false, vec![
                    step("start", Open(View::Main(Page::Intelligence)), "저장된 리서치"),
                    step("pasted", Paste("# 새 글로벌 리서치 검토\n\n## 공급망\n테스트용 재고 시나리오입니다."), "전체 저장"),
                    step("saved", Click("전체 저장"), "건 저장했습니다"),
                ]);
                add_detail(
                    "edit-report",
                    false,
                    vec![
                        step("read", Open(View::Daily), "검토용 일간 리서치"),
                        step("more", Click("더보기"), "분할 화면"),
                        step("split", Click("분할 화면"), "미리보기"),
                    ],
                );
                // 승인 대기 자료 and the tools share 연구 도구; its way back
                // and the tab 글로벌 인텔리전스 both lead to 일간 리서치.
                // 자료 허브: 대상 고르기, 산업 · 주제, 출처별 기록.
                add_detail(
                    "research-hub",
                    true,
                    vec![
                        step(
                            "start",
                            Open(View::Main(Page::Intelligence)),
                            "저장된 리서치",
                        ),
                        step("menu", Click("더보기"), "연구 도구"),
                        step("tools", Click("연구 도구"), "자료 허브"),
                        step("hub", Click("자료 허브"), "대상을 고르세요"),
                        step("topics", Click("산업 · 주제"), "출처별 기록"),
                        step("sources", Click("출처별 기록"), "표본이 적음"),
                        step("companies", Click("기업"), "출처별 기록"),
                        step("back", Click("‹ 일간 리서치"), "저장된 리서치"),
                    ],
                );
                add_detail(
                    "research-tools",
                    true,
                    vec![
                        step(
                            "start",
                            Open(View::Main(Page::Intelligence)),
                            "저장된 리서치",
                        ),
                        step("menu", Click("더보기"), "연구 도구"),
                        step("tools", Click("연구 도구"), "근거 타임라인"),
                        step("inbox", Click("승인 대기 자료"), "받은 리서치"),
                        step("tool", Click("근거 타임라인"), "실적·핵심 지표 전망"),
                        step("tab-back", Click("글로벌 인텔리전스"), "저장된 리서치"),
                        step("menu-again", Click("더보기"), "승인 대기 자료"),
                        step("inbox-direct", Click("승인 대기 자료"), "받은 리서치"),
                        step("back", Click("‹ 일간 리서치"), "저장된 리서치"),
                    ],
                );
            }
            _ => {}
        }
        if let Some((view, editor)) = match menu.id.as_str() {
            "global" => Some((View::Daily, "편집 중 · 초안은 이 기기에 저장")),
            "telegram" => Some((View::Telegram, "분석 리포트 수정")),
            "library" => Some((View::Library, "Markdown 편집")),
            _ => None,
        } {
            let mut link_steps = vec![
                step("read", Open(view), "검토에 연결"),
                step("choose", Click("검토에 연결"), "투자 검토에 연결"),
                step("direction", Click("반대 근거"), "연결하고 열기"),
            ];
            if menu.id == "library" {
                link_steps.extend([
                    step("cases", Click("대상 투자 검토"), "공급망 투자 검토"),
                    step("existing", Click("공급망 투자 검토"), "연결하고 열기"),
                ]);
            }
            let result = if menu.id == "library" {
                "찬반 근거"
            } else {
                "검토 제목"
            };
            link_steps.extend([
                step("linked", Click("연결하고 열기"), result),
                step("restored", Restart, result),
            ]);
            add_detail("connect-to-review", false, link_steps);
            // Telegram opens its editor at once; the others the upload window.
            let (create, composer) = match menu.id.as_str() {
                "telegram" => ("＋ 글 올리기", "분석 리포트 추가"),
                "library" => ("＋ 리포트 올리기", "자료 원문 입력"),
                _ => ("＋ 글 올리기", "자료 원문 입력"),
            };
            add_detail(
                "post-actions",
                false,
                vec![
                    step("list", Open(View::Main(menu.page)), menu.page.label(false)),
                    step("create", Click(create), composer),
                    step("cancel-new", Click("취소"), menu.page.label(false)),
                    step("article", Open(view), "읽기 본문 제목"),
                    step("edit-direct", Click("편집"), editor),
                    step("cancel-edit", Click("취소"), "읽기 본문 제목"),
                    step("delete-more", Click("더보기"), "삭제"),
                    step("delete-direct", Click("삭제"), "삭제 확인"),
                    step("cancel-delete", Click("취소"), "읽기 본문 제목"),
                ],
            );
        }
        if let Some((view, title)) = match menu.id.as_str() {
            "global" => Some((View::Daily, "검토용 일간 리서치")),
            "telegram" => Some((View::Telegram, "검토용 시장 요약")),
            _ => None,
        } {
            add_detail(
                "post-delete-undo",
                false,
                vec![
                    step("article", Open(view), "읽기 본문 제목"),
                    step("more", Click("더보기"), "삭제"),
                    step("confirm", Click("삭제"), "삭제 확인"),
                    step("deleted", Click("삭제 확정"), "삭제 취소"),
                    step("undone", Click("삭제 취소"), "복구했습니다."),
                    step("post-visible", ScrollTo(title), title),
                    step("reading-restored", Click(title), "읽기 본문 제목"),
                ],
            );
        }
        for &size in &config.sizes {
            if !matches!(size, (900, 600) | (1440, 900)) {
                continue;
            }
            use View::*;
            let reader = |view| vec![step("read", Open(view), "읽기 본문 제목")];
            let variants = match menu.id.as_str() {
                "library" => vec![
                    ("reader", reader(Library), "읽기 본문 제목"),
                    ("pdf", vec![step("pdf", Open(Pdf), "원본 PDF")], "원본 PDF"),
                    (
                        "split",
                        vec![
                            step("read", Open(Library), "읽기 본문 제목"),
                            step("more", Click("더보기"), "분할 화면"),
                            step("split", Click("분할 화면"), "Markdown 편집"),
                        ],
                        "Markdown 편집",
                    ),
                    (
                        "fullscreen",
                        vec![
                            step("read", Open(Library), "읽기 본문 제목"),
                            step("more", Click("더보기"), "전체 화면"),
                            step("active", Click("전체 화면"), "읽기 본문 제목"),
                        ],
                        "읽기 본문 제목",
                    ),
                ],
                "global" => vec![
                    ("reader", reader(Daily), "읽기 본문 제목"),
                    (
                        "split",
                        vec![
                            step("read", Open(Daily), "읽기 본문 제목"),
                            step("more", Click("더보기"), "분할 화면"),
                            step("split", Click("분할 화면"), "미리보기"),
                        ],
                        "미리보기",
                    ),
                ],
                "telegram" => vec![
                    ("reader", reader(Telegram), "읽기 본문 제목"),
                    (
                        "split",
                        vec![
                            step("read", Open(Telegram), "읽기 본문 제목"),
                            step("more", Click("더보기"), "분할 화면"),
                            step("split", Click("분할 화면"), "분석 리포트 수정"),
                        ],
                        "분석 리포트 수정",
                    ),
                ],
                _ => Vec::new(),
            };
            for (mode, mut steps, reading) in variants {
                if matches!(mode, "reader" | "pdf" | "fullscreen") {
                    let mut actions = steps.clone();
                    actions.extend([
                        step("actions-open", Click("더보기"), "리포트 도구 패널"),
                        step(
                            "actions-escape",
                            Chord(Modifiers::NONE, Key::Escape),
                            reading,
                        ),
                        step("actions-reopen", Click("더보기"), "리포트 도구 패널"),
                        step("actions-toggle", Click("더보기"), reading),
                    ]);
                    if mode == "fullscreen" {
                        actions.push(step(
                            "windowed",
                            Chord(Modifiers::NONE, Key::Escape),
                            reading,
                        ));
                    }
                    add(
                        menu,
                        &format!("reader-actions-{mode}"),
                        size,
                        font,
                        light,
                        "04_Interactions",
                        actions,
                    );
                }
                steps.extend([
                    step("settings-open", Click("읽기 설정"), "읽기 설정 패널"),
                    step("settings-width", Click("본문 너비 가득"), "본문 너비"),
                    step("settings-theme", Click("읽기 테마 세피아"), "읽기 테마"),
                    step("settings-scale", Click("그래프 크기 크게"), "그래프 크기"),
                    step("settings-table", Click("표 여백 넓게"), "표 여백"),
                    step("settings-scroll", ScrollTo("표 여백 넓게"), "표 여백"),
                    step(
                        "settings-escape",
                        Chord(Modifiers::NONE, Key::Escape),
                        reading,
                    ),
                    step("settings-reopen", Click("읽기 설정"), "읽기 설정 패널"),
                    step("settings-close", Click("읽기 설정 닫기"), reading),
                ]);
                if mode == "fullscreen" {
                    steps.push(step(
                        "windowed",
                        Chord(Modifiers::NONE, Key::Escape),
                        reading,
                    ));
                }
                add(
                    menu,
                    &format!("reading-settings-{mode}"),
                    size,
                    font,
                    light,
                    "04_Interactions",
                    steps,
                );
            }
        }
    }
    result.sort_by_key(|case| match case.section {
        "02_Main_Pages" => 0,
        "04_Interactions" => 1,
        "03_Subpages" => 2,
        _ => 3,
    });
    result
}

fn search_pdf() -> Vec<Step> {
    use Action::{Click, Open, Paste};
    vec![
        step(
            "search-open",
            Open(View::Palette),
            "명령, 종목 또는 문서 검색",
        ),
        step(
            "search-query",
            Paste("검토용 공급망 리포트"),
            "검토용 공급망 리포트 검색 결과",
        ),
        step(
            "result",
            Click("검토용 공급망 리포트 검색 결과"),
            "읽기 본문 제목",
        ),
        step("report-more", Click("더보기"), "원본 PDF"),
        step("linked-pdf", Click("원본 PDF"), "원본 PDF"),
    ]
}

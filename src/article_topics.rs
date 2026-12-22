//! 산업 분석글의 산업 · 테마 · 종목 분류. 새 분류를 만들지 않고 앱에 이미 있는
//! 것을 고른다: 테마 화면의 업종과 테마, 종목 정보에 적은 산업, 관심 · 보유 종목
//! 목록의 분류. 고른 이름은 글(`Document::topics`)에 저장되므로 버전 이력, 휴지통,
//! 백업을 그대로 따른다.
//!
//! 제목과 본문에서 찾은 후보는 추천으로만 보인다. 고르기 전에는 저장하지 않는다.

use crate::{
    app::{Atlas, Page},
    domain::{Stock, Topic, TopicSource},
    hub::{items::Target, suggest},
    library::view::job,
    md_board::Slot,
    page_kit, theme,
    themes::Board,
};
use anyhow::Result;
use eframe::egui::{self, vec2, RichText, Sense};
use rusqlite::Connection;
use std::sync::Arc;

/// 글 하나에 붙일 수 있는 수.
pub const MAX_TOPICS: usize = 8;
const MAX_HINTS: usize = 8;

/// 목록을 좁히는 기준.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// 아무것도 붙이지 않은 글
    Unsorted,
    One(Topic),
}

impl Pick {
    pub(crate) fn key(&self) -> &'static str {
        match self {
            Self::Unsorted => "",
            Self::One(topic) => topic.source.key(),
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Unsorted => "",
            Self::One(topic) => &topic.name,
        }
    }

    pub(crate) fn label(&self, en: bool) -> &str {
        match self {
            Self::Unsorted => t(en, "미지정", "Not set"),
            Self::One(topic) => &topic.name,
        }
    }
}

fn t<'a>(en: bool, ko: &'a str, english: &'a str) -> &'a str {
    if en {
        english
    } else {
        ko
    }
}

pub(crate) fn source_label(source: TopicSource, en: bool) -> &'static str {
    match (source, en) {
        (TopicSource::Industry, false) => "산업",
        (TopicSource::Industry, true) => "Industries",
        (TopicSource::Theme, false) => "테마",
        (TopicSource::Theme, true) => "Themes",
        (TopicSource::Category, false) => "종목 분류",
        (TopicSource::Category, true) => "Stock categories",
    }
}

// ---------------------------------------------------------------------------
// 건수

/// 산업 분석글이 분류마다 몇 건인지.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub total: usize,
    pub unsorted: usize,
    /// 출처, 건수 많은 순, 이름 순.
    pub topics: Vec<(Topic, usize)>,
}

impl Counts {
    pub fn of(&self, topic: &Topic) -> usize {
        self.topics
            .iter()
            .find(|(known, _)| known == topic)
            .map_or(0, |(_, count)| *count)
    }
}

pub fn count(conn: &Connection) -> Result<Counts> {
    let (total, unsorted) = conn.query_row(
        "SELECT count(*),coalesce(sum(coalesce(json_array_length(json,'$.topics'),0)=0),0)
         FROM documents WHERE kind='industry' AND deleted=0",
        [],
        |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)? as usize)),
    )?;
    let mut stmt = conn.prepare(
        "SELECT json_extract(t.value,'$.source'),json_extract(t.value,'$.name'),
                max(json_extract(t.value,'$.no')),count(DISTINCT d.id)
         FROM documents d, json_each(d.json,'$.topics') t
         WHERE d.kind='industry' AND d.deleted=0 GROUP BY 1,2",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<u32>>(2)?,
            r.get::<_, i64>(3)? as usize,
        ))
    })?;
    let mut topics = Vec::new();
    for row in rows {
        let (key, name, no, count) = row?;
        if let Some(source) = TopicSource::ALL.into_iter().find(|s| s.key() == key) {
            topics.push((Topic { source, name, no }, count));
        }
    }
    topics.sort_by(|(a, x), (b, y)| {
        a.source
            .cmp(&b.source)
            .then(y.cmp(x))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(Counts {
        total,
        unsorted,
        topics,
    })
}

/// 화면이 함께 쓰는 건수. 글이 바뀌면 `changed`로 다시 읽게 한다.
#[derive(Default)]
pub(crate) struct Index {
    fresh: bool,
    request: u64,
    counts: Option<Arc<Counts>>,
}

impl Index {
    pub(crate) fn changed(&mut self) {
        self.fresh = false;
    }
}

/// 마지막으로 읽은 건수. 낡았으면 뒤에서 다시 읽는다.
pub(crate) fn counts(a: &mut Atlas) -> Option<Arc<Counts>> {
    if !a.topic_index.fresh {
        a.topic_index.fresh = true;
        a.topic_index.request += 1;
        let request = a.topic_index.request;
        job(
            a,
            |db| Ok(count(&db.conn).map_err(|e| e.to_string())),
            move |a, result| {
                if a.topic_index.request == request {
                    if let Ok(counts) = result {
                        a.topic_index.counts = Some(Arc::new(counts));
                    }
                }
            },
        );
    }
    a.topic_index.counts.clone()
}

// ---------------------------------------------------------------------------
// 후보와 추천

/// 앱에 있는 산업 · 테마 · 종목 분류 전부, 출처와 이름 순.
fn catalog(a: &mut Atlas) -> Vec<Topic> {
    let mut all: Vec<Topic> = Vec::new();
    for (board, source) in [
        (Board::Industry, TopicSource::Industry),
        (Board::Theme, TopicSource::Theme),
    ] {
        if let Some(list) = a.themes.list(board).data {
            all.extend(list.groups.iter().map(|group| Topic {
                source,
                name: group.name.clone(),
                no: Some(group.no),
            }));
        }
    }
    let mut own = |source, name: &str| {
        let name = name.trim();
        if !name.is_empty() {
            let topic = Topic {
                source,
                name: name.to_owned(),
                no: None,
            };
            if !all.contains(&topic) {
                all.push(topic);
            }
        }
    };
    for stock in a.stocks.iter().filter(|stock| !stock.deleted) {
        own(TopicSource::Industry, &stock.industry);
    }
    for name in crate::stock_category::names(a) {
        own(TopicSource::Category, &name);
    }
    all.sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.name.cmp(&b.name)));
    all
}

/// 여러 이름에 두루 쓰여 단서가 되지 않는 낱말.
const GENERIC: &[&str] = &[
    "관련주",
    "대표주",
    "주도주",
    "수혜주",
    "관련",
    "테마",
    "기타",
    "종목",
    "부품",
    "장비",
    "소재",
    "제품",
    "생산",
    "서비스",
    "업체",
    "용품",
    "기기",
    "사업",
    "기술",
    "전문",
    "국내",
    "해외",
    "플랫폼",
    "시스템",
    "유통",
    "제조",
    "판매",
    "개발",
    "투자",
    "국가",
    "기업",
    "산업",
    "회사",
];

/// 이름에서 단서가 되는 낱말: `반도체와반도체장비` → 반도체와반도체장비 · 반도체 · 반도체장비.
fn clues(name: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |word: &str| {
        let word = word.trim().to_lowercase();
        let long = word.chars().count() >= 2;
        if long && !GENERIC.contains(&word.as_str()) && !found.contains(&word) {
            found.push(word);
        }
    };
    for word in name.split(|c: char| !c.is_alphanumeric()) {
        add(word);
        for (at, joint) in word.match_indices(['와', '과']) {
            let (left, right) = (&word[..at], &word[at + joint.len()..]);
            if left.chars().count() >= 2 && right.chars().count() >= 2 {
                add(left);
                add(right);
            }
        }
    }
    found
}

/// `word`가 나오는 횟수. 영문 · 숫자로 시작하거나 끝나는 낱말은 다른 낱말의
/// 일부(`AI`와 `SAID`)일 때 세지 않는다.
fn occurrences(text: &str, word: &str) -> usize {
    let edge = |c: Option<char>, own: Option<char>| {
        !(own.is_some_and(|c| c.is_ascii_alphanumeric())
            && c.is_some_and(|c| c.is_ascii_alphanumeric()))
    };
    text.match_indices(word)
        .filter(|(at, _)| {
            edge(text[..*at].chars().next_back(), word.chars().next())
                && edge(
                    text[at + word.len()..].chars().next(),
                    word.chars().next_back(),
                )
        })
        .count()
}

/// 추천 하나와 왜 추천하는지.
#[derive(Clone, Debug, PartialEq)]
struct Hint {
    topic: Topic,
    why: String,
}

/// 글에 나온 종목이 속한 분류와, 이름의 낱말이 글에 나온 분류를 추천한다.
/// 제목에 나오거나 본문에 두 번 넘게 나온 것만 고른다.
fn hints(
    title: &str,
    body: &str,
    all: &[Topic],
    stocks: &[Stock],
    industry_of: impl Fn(&str) -> Option<String>,
    en: bool,
) -> Vec<Hint> {
    let mut found: Vec<(usize, Hint)> = Vec::new();
    let mut add = |score: usize, topic: &Topic, why: String| match found
        .iter_mut()
        .find(|(_, hint)| hint.topic == *topic)
    {
        Some((best, hint)) if score > *best => {
            *best = score;
            hint.why = why;
        }
        Some(_) => {}
        None => found.push((
            score,
            Hint {
                topic: topic.clone(),
                why,
            },
        )),
    };
    let known: Vec<suggest::Known> = stocks
        .iter()
        .filter(|stock| !stock.deleted)
        .map(|stock| suggest::Known {
            target: Target::Stock(stock.id.clone()),
            name: stock.name.clone(),
            ticker: stock.ticker.clone(),
            exchange: stock.exchange.clone(),
            aliases: std::iter::once(stock.english_name.as_str())
                .chain(stock.aliases.split(','))
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
        })
        .collect();
    let body: String = body.chars().take(suggest::MAX_TEXT).collect();
    let text = format!("{title}\n{body}");
    let titled = suggest::suggest(title, &known, &[]);
    for company in suggest::suggest(&text, &known, &[]) {
        let Target::Stock(id) = &company.target else {
            continue;
        };
        let Some(stock) = stocks.iter().find(|stock| &stock.id == id) else {
            continue;
        };
        let in_title = titled.iter().any(|t| t.target == company.target);
        let times = occurrences(&text, &stock.name);
        if !in_title && times < 2 {
            continue;
        }
        let score = if in_title { 1000 } else { 100 + times.min(50) };
        let mut belongs: Vec<(TopicSource, String)> = Vec::new();
        belongs.extend(industry_of(&stock.ticker).map(|name| (TopicSource::Industry, name)));
        belongs.push((TopicSource::Industry, stock.industry.trim().to_owned()));
        belongs.extend(
            crate::stock_category::places(stock)
                .into_iter()
                .map(|place| (TopicSource::Category, place.category)),
        );
        for (source, name) in belongs {
            if let Some(topic) = all.iter().find(|t| t.source == source && t.name == name) {
                let why = if en {
                    format!("{} is in it", stock.name)
                } else {
                    format!("글에 나온 {} 종목이 속함", stock.name)
                };
                add(score, topic, why);
            }
        }
    }
    let (title, body) = (title.to_lowercase(), body.to_lowercase());
    for topic in all {
        for clue in clues(&topic.name) {
            let head = occurrences(&title, &clue);
            // 같은 낱말이 끝없이 나오는 긴 글에서도 제목이 앞선다.
            let times = occurrences(&body, &clue);
            if head == 0 && times < 2 {
                continue;
            }
            let long = clue.chars().count().min(20);
            let score = head.min(1) * 500 + times.min(50) + long;
            let why = match (head > 0, en) {
                (true, false) => format!("제목에 ‘{clue}’"),
                (false, false) => format!("본문에 ‘{clue}’ {times}번"),
                (true, true) => format!("“{clue}” in the title"),
                (false, true) => format!("“{clue}” {times} times in the text"),
            };
            add(score, topic, why);
        }
    }
    found.sort_by(|(x, a), (y, b)| y.cmp(x).then_with(|| a.topic.name.cmp(&b.topic.name)));
    found.truncate(MAX_HINTS);
    found.into_iter().map(|(_, hint)| hint).collect()
}

// ---------------------------------------------------------------------------
// 고르는 창

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum For {
    /// 편집 중인 글
    Draft,
    /// 저장된 글
    Article(String),
}

pub(crate) struct Picker {
    target: For,
    title: String,
    /// 추천에 쓸 본문. 목록에서 열면 읽어 오는 동안 `None`이다.
    body: Option<String>,
    chosen: Vec<Topic>,
    query: String,
    focus: bool,
    pub(crate) saving: bool,
    pub(crate) error: Option<String>,
    /// 후보 수가 바뀔 때만 다시 계산한 추천.
    hints: Option<(usize, Vec<Hint>)>,
}

impl Picker {
    pub(crate) fn new(
        target: For,
        title: String,
        chosen: Vec<Topic>,
        body: Option<String>,
    ) -> Self {
        Self {
            target,
            title,
            body,
            chosen,
            query: String::new(),
            focus: true,
            saving: false,
            error: None,
            hints: None,
        }
    }

    /// 목록에서 연 글의 본문이 왔다.
    pub(crate) fn loaded(&mut self, id: &str, body: String) {
        if self.target == For::Article(id.to_owned()) {
            self.body = Some(body);
            self.hints = None;
        }
    }

    fn toggle(&mut self, topic: &Topic, en: bool) {
        self.error = None;
        if let Some(at) = self.chosen.iter().position(|t| t == topic) {
            self.chosen.remove(at);
        } else if self.chosen.len() >= MAX_TOPICS {
            self.error = Some(if en {
                format!("An article takes up to {MAX_TOPICS}.")
            } else {
                format!("글 하나에 {MAX_TOPICS}개까지 붙일 수 있습니다.")
            });
        } else {
            self.chosen.push(topic.clone());
        }
    }
}

pub(crate) enum Outcome {
    Open,
    Cancel,
    Save(For, Vec<Topic>),
}

/// 산업 · 테마를 고르는 창. 이름을 누르면 붙고 다시 누르면 빠진다.
pub(crate) fn window(a: &mut Atlas, ctx: &egui::Context, p: &mut Picker) -> Outcome {
    let en = a.prefs.english;
    let all = catalog(a);
    let industry = a.themes.list(Board::Industry);
    let themes = a.themes.list(Board::Theme);
    let loading = industry.loading || themes.loading;
    let missing = industry.data.is_none() || themes.data.is_none();
    if let Some(body) = &p.body {
        if p.hints.as_ref().is_none_or(|(n, _)| *n != all.len()) {
            let industries = a.themes.known_industries();
            let found = hints(
                &p.title,
                body,
                &all,
                &a.stocks,
                |code| industries.as_ref()?.of(code.trim()).map(str::to_owned),
                en,
            );
            p.hints = Some((all.len(), found));
        }
    }
    let ime = a.desk.ime_preedit;
    let screen = ctx.screen_rect();
    let width = (screen.width() - 48.).clamp(300., 760.);
    let mut outcome = Outcome::Open;
    let mut retry = false;
    let modal = egui::Modal::new(egui::Id::new("article-topics")).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(theme::headline(
            t(en, "산업 · 테마 지정", "Set industries and themes"),
            21.,
        ));
        let title = if p.title.trim().is_empty() {
            t(en, "제목 없는 글", "Untitled")
        } else {
            p.title.trim()
        };
        ui.add(egui::Label::new(RichText::new(title).weak()).truncate());
        ui.add_space(8.);
        chosen_row(ui, p, en);
        ui.add_space(8.);
        let id = egui::Id::new("article-topics-search");
        let enter = crate::stock_suggest::take_enter(ui, id, ime);
        let field = page_kit::search(
            ui,
            &mut p.query,
            t(
                en,
                "산업 · 테마 · 종목 분류 이름으로 찾기",
                "Find an industry, theme or category",
            ),
            id,
            0.,
        );
        crate::ui_audit::mark(ui, &field, "article-topics-search", "text_input");
        if std::mem::take(&mut p.focus) {
            field.request_focus();
        }
        let needle = p.query.trim().to_lowercase();
        let shown: Vec<&Topic> = all
            .iter()
            .filter(|topic| needle.is_empty() || topic.name.to_lowercase().contains(&needle))
            .collect();
        if enter && !needle.is_empty() {
            // 이름이 꼭 같은 것, 앞이 같은 것, 들어 있는 것 순서로 고른다.
            let best = shown.iter().min_by_key(|topic| {
                let name = topic.name.to_lowercase();
                (name != needle, !name.starts_with(&needle), name.len())
            });
            if let Some(topic) = best {
                if !p.chosen.contains(topic) {
                    p.toggle(topic, en);
                }
                p.query.clear();
            }
            p.focus = true;
        }
        ui.add_space(6.);
        let height = (screen.height() - 330.).clamp(140., 520.);
        egui::ScrollArea::vertical()
            .id_salt("article-topics-list")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if needle.is_empty() {
                    recommended(ui, p, en);
                }
                for source in TopicSource::ALL {
                    let part: Vec<&&Topic> =
                        shown.iter().filter(|topic| topic.source == source).collect();
                    if part.is_empty() {
                        continue;
                    }
                    ui.add_space(6.);
                    ui.label(
                        RichText::new(format!("{} {}", source_label(source, en), part.len()))
                            .strong(),
                    );
                    ui.add_space(2.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6., 6.);
                        for topic in part {
                            let on = p.chosen.contains(topic);
                            if choice(ui, topic, on, "") {
                                p.toggle(topic, en);
                            }
                        }
                    });
                }
                if shown.is_empty() && !(missing && loading) {
                    page_kit::list_empty(
                        ui,
                        t(en, "찾는 이름이 없습니다", "No match"),
                        t(
                            en,
                            "테마 화면의 업종 · 테마와 종목 목록의 분류에서 찾습니다. 새 분류는 종목 화면의 ＋ 분류로 만드세요.",
                            "Names come from the Themes page and the categories on your stock lists.",
                        ),
                    );
                }
                if missing {
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        if loading {
                            ui.spinner();
                            ui.weak(t(
                                en,
                                "테마 화면의 업종 · 테마 이름을 받는 중입니다",
                                "Reading the names on the Themes page",
                            ));
                        } else {
                            ui.weak(t(
                                en,
                                "업종 · 테마 이름을 아직 받지 못했습니다.",
                                "The industry and theme names are not here yet.",
                            ));
                            retry = ui.button(t(en, "다시 받기", "Try again")).clicked();
                        }
                    });
                }
            });
        if let Some(error) = &p.error {
            ui.add_space(4.);
            ui.add(
                egui::Label::new(RichText::new(error).color(ui.visuals().error_fg_color)).wrap(),
            );
        }
        ui.add_space(10.);
        ui.horizontal(|ui| {
            let label = match (&p.target, en) {
                (For::Draft, false) => "적용",
                (For::Draft, true) => "Apply",
                (For::Article(_), false) => "저장",
                (For::Article(_), true) => "Save",
            };
            let save = ui.add_enabled(!p.saving, theme::primary_button(ui, label));
            crate::ui_audit::mark(ui, &save, "산업 · 테마 저장", "button");
            if save.clicked() {
                outcome = Outcome::Save(p.target.clone(), p.chosen.clone());
            }
            if ui
                .add_enabled(!p.saving, egui::Button::new(t(en, "취소", "Cancel")))
                .clicked()
            {
                outcome = Outcome::Cancel;
            }
            if p.saving {
                ui.spinner();
            }
        });
    });
    if modal.should_close() && !p.saving && !matches!(outcome, Outcome::Save(..)) {
        outcome = Outcome::Cancel;
    }
    if retry {
        a.themes.refresh();
    }
    outcome
}

fn chosen_row(ui: &mut egui::Ui, p: &mut Picker, en: bool) {
    let mut drop = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        if p.chosen.is_empty() {
            ui.weak(t(
                en,
                "아래에서 이름을 누르면 글 앞에 붙습니다. 먼저 고른 것이 앞에 섭니다.",
                "Press a name below to put it before the article. The first one leads.",
            ));
        }
        for topic in &p.chosen {
            let colors = page_kit::industry_colors(ui.visuals(), &topic.name);
            let pill = pill(ui, &format!("{} ×", topic.name), 260., 13., colors)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(t(en, "누르면 뺍니다", "Press to take it off"));
            if pill.clicked() {
                drop = Some(topic.clone());
            }
        }
    });
    if let Some(topic) = drop {
        p.toggle(&topic, en);
    }
}

fn recommended(ui: &mut egui::Ui, p: &mut Picker, en: bool) {
    let list = match &p.hints {
        Some((_, list)) if !list.is_empty() => list.clone(),
        _ => return,
    };
    ui.label(RichText::new(t(en, "이 글에 어울리는 추천", "Suggested for this article")).strong());
    ui.add_space(2.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        for hint in &list {
            let on = p.chosen.contains(&hint.topic);
            let why = format!("{} · {}", source_label(hint.topic.source, en), hint.why);
            if choice(ui, &hint.topic, on, &why) {
                p.toggle(&hint.topic, en);
            }
        }
    });
    ui.add_space(4.);
}

/// 켜고 끄는 이름 하나. `why`가 있으면 이름 뒤에 흐리게 붙인다.
fn choice(ui: &mut egui::Ui, topic: &Topic, on: bool, why: &str) -> bool {
    let visuals = ui.visuals().clone();
    let mut text = egui::text::LayoutJob::default();
    let ink = if on {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    text.append(
        &topic.name,
        0.,
        egui::TextFormat::simple(egui::FontId::proportional(13.5), ink),
    );
    if !why.is_empty() {
        text.append(
            why,
            8.,
            egui::TextFormat::simple(egui::FontId::proportional(11.5), visuals.weak_text_color()),
        );
    }
    let (fill, line) = if on {
        (
            theme::tint(visuals.window_fill, visuals.hyperlink_color, 0.16),
            visuals.hyperlink_color,
        )
    } else {
        (visuals.faint_bg_color, visuals.window_stroke.color)
    };
    let response = ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(egui::Stroke::new(1_f32, line))
            .corner_radius(9),
    );
    // 추천과 아래 목록에 같은 이름이 함께 있을 수 있다.
    let label = if why.is_empty() {
        topic.name.clone()
    } else {
        format!("추천: {}", topic.name)
    };
    crate::ui_audit::mark_scrolled(ui, &response, &label, "toggle");
    response.clicked()
}

// ---------------------------------------------------------------------------
// 글 앞의 이름표와 왼쪽 분류

/// 한 줄 이름표. `width`를 넘으면 …로 줄이고 이름은 말풍선으로 보인다.
pub(crate) fn pill(
    ui: &mut egui::Ui,
    text: &str,
    width: f32,
    size: f32,
    (tile, ink): (egui::Color32, egui::Color32),
) -> egui::Response {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), theme::title_font(size), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((width - 16.).max(20.));
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    let cut = galley.elided;
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(16., 6.), Sense::click());
    ui.painter().rect(
        rect,
        6.,
        tile,
        egui::Stroke::new(1_f32, theme::tint(tile, ink, 0.18)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + vec2(8., 3.), galley, ink);
    if cut {
        response.on_hover_text(text)
    } else {
        response
    }
}

/// 목록에서 글 앞에 서는 칸: 이름표 둘까지와 나머지 수, 없으면 지정 안내.
pub(crate) fn lead(ui: &mut egui::Ui, topics: &[Topic], width: f32, en: bool) {
    ui.spacing_mut().item_spacing.y = 4.;
    if topics.is_empty() {
        let weak = ui.visuals().weak_text_color();
        let colors = (egui::Color32::TRANSPARENT, weak);
        pill(
            ui,
            t(en, "＋ 산업 · 테마", "＋ Industry"),
            width,
            12.,
            colors,
        );
        return;
    }
    for topic in topics.iter().take(2) {
        let colors = page_kit::industry_colors(ui.visuals(), &topic.name);
        pill(ui, &topic.name, width, 13., colors);
    }
    if topics.len() > 2 {
        ui.add(
            egui::Label::new(
                RichText::new(format!("+{}", topics.len() - 2))
                    .small()
                    .weak(),
            )
            .selectable(false),
        );
    }
}

/// 왼쪽 분류 열. 누른 것이 있으면 돌려준다(`None`은 전체).
pub(crate) fn rail(
    ui: &mut egui::Ui,
    counts: &Counts,
    pick: Option<&Pick>,
    en: bool,
) -> Option<Option<Pick>> {
    let mut clicked = None;
    if entry(ui, t(en, "전체", "All"), counts.total, pick.is_none()) {
        clicked = Some(None);
    }
    for source in TopicSource::ALL {
        let part: Vec<&(Topic, usize)> = counts
            .topics
            .iter()
            .filter(|(topic, _)| topic.source == source)
            .collect();
        if part.is_empty() {
            continue;
        }
        ui.add_space(10.);
        ui.label(RichText::new(source_label(source, en)).small().weak());
        for (topic, count) in part {
            let one = Pick::One(topic.clone());
            if entry(ui, &topic.name, *count, pick == Some(&one)) {
                clicked = Some(Some(one));
            }
        }
    }
    if counts.unsorted > 0 {
        ui.add_space(10.);
        let on = pick == Some(&Pick::Unsorted);
        if entry(ui, Pick::Unsorted.label(en), counts.unsorted, on) {
            clicked = Some(Some(Pick::Unsorted));
        }
    }
    clicked
}

fn entry(ui: &mut egui::Ui, label: &str, count: usize, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    let visuals = ui.visuals().clone();
    let fill = if on {
        theme::tint(visuals.window_fill, visuals.hyperlink_color, 0.16)
    } else if response.hovered() {
        theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045)
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7., fill);
    let ink = if on {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    let number = ui.painter().text(
        rect.right_center() - vec2(10., 0.),
        egui::Align2::RIGHT_CENTER,
        count,
        egui::FontId::proportional(12.),
        visuals.weak_text_color(),
    );
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        egui::FontId::proportional(14.),
        ink,
    );
    job.wrap =
        egui::text::TextWrapping::truncate_at_width((number.left() - rect.left() - 18.).max(20.));
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    let cut = galley.elided;
    ui.painter().galley(
        egui::pos2(rect.left() + 10., rect.center().y - galley.size().y / 2.),
        galley,
        ink,
    );
    let mut response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if cut {
        response = response.on_hover_text(label);
    }
    crate::ui_audit::mark_scrolled(ui, &response, &format!("분류: {label}"), "tab");
    response.clicked()
}

// ---------------------------------------------------------------------------
// 다른 화면과의 연결

/// 분류의 원래 화면을 연다: 테마 화면의 묶음, 또는 종목 목록의 분류 탭.
pub(crate) fn open_source(a: &mut Atlas, topic: &Topic) {
    match topic.source {
        TopicSource::Industry => {
            crate::themes_view::open_group(a, Board::Industry, &topic.name, topic.no);
        }
        TopicSource::Theme => {
            crate::themes_view::open_group(a, Board::Theme, &topic.name, topic.no);
        }
        TopicSource::Category => {
            let on = |held: bool| {
                a.stocks.iter().any(|stock| {
                    !stock.deleted && crate::stock_category::in_tab(stock, held, Some(&topic.name))
                })
            };
            // 보유에만 있는 분류는 보유 목록에서 연다.
            let held = on(true) && !on(false);
            a.navigate(Page::Stocks(held));
            a.prefs.layout.company_lists[usize::from(held)].show_category(&topic.name);
        }
    }
}

/// 종목 분류의 이름이 바뀌거나 없어지면 글에 붙은 이름도 따라간다.
pub(crate) fn category_changed(a: &mut Atlas, old: &str, new: Option<String>) {
    let old = old.to_owned();
    job(
        a,
        move |db| {
            Ok(db
                .replace_topic(TopicSource::Category, &old, new.as_deref())
                .map_err(|e| e.to_string()))
        },
        |a, result| match result {
            Ok(0) => {}
            Ok(_) => crate::md_board::topics_changed(a, Slot::Research),
            Err(error) => a.error = Some(error),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Filter, database::Database, domain::Document, domain::Kind};

    fn topic(source: TopicSource, name: &str) -> Topic {
        Topic {
            source,
            name: name.into(),
            no: None,
        }
    }

    fn article(title: &str, topics: Vec<Topic>) -> Document {
        let mut doc = Document::new(Kind::Industry);
        doc.title = title.into();
        doc.body = "본문".into();
        doc.topics = topics;
        doc
    }

    #[test]
    fn articles_count_and_filter_by_topic_and_the_name_is_searched() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(dir.path()).unwrap();
        let chips = Topic {
            no: Some(278),
            ..topic(TopicSource::Industry, "반도체")
        };
        let memory = topic(TopicSource::Theme, "반도체");
        for doc in [
            article("하나", vec![chips.clone(), memory.clone()]),
            article("둘", vec![chips.clone()]),
            article("셋", vec![]),
        ] {
            db.save_document(&doc, "시험").unwrap();
        }
        let mut other = Document::new(Kind::Macro);
        other.title = "매크로".into();
        db.save_document(&other, "시험").unwrap();
        let counts = count(&db.conn).unwrap();
        assert_eq!((counts.total, counts.unsorted), (3, 1));
        assert_eq!(counts.of(&chips), 2);
        assert_eq!(counts.of(&memory), 1);
        assert_eq!(counts.topics[0].0.no, Some(278));
        let titles = |topic: Option<Pick>, query: &str| {
            let filter = Filter {
                kind: Some(Kind::Industry),
                topic,
                query: query.into(),
                ..Filter::default()
            };
            let mut titles: Vec<String> = db
                .list_view(&filter, None)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect();
            titles.sort();
            titles
        };
        assert_eq!(titles(Some(Pick::One(chips)), ""), ["둘", "하나"]);
        assert_eq!(titles(Some(Pick::One(memory)), ""), ["하나"]);
        assert_eq!(titles(Some(Pick::Unsorted), ""), ["셋"]);
        assert_eq!(titles(None, "").len(), 3);
        assert_eq!(titles(None, "반도체"), ["둘", "하나"]);
        // 저장 필드의 이름은 검색에 걸리지 않는다.
        assert!(titles(None, "\"source\"").is_empty());
    }

    #[test]
    fn setting_topics_keeps_the_text_the_order_and_a_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(dir.path()).unwrap();
        let doc = article("글", vec![]);
        db.save_document(&doc, "시험").unwrap();
        let picked = vec![
            topic(TopicSource::Theme, "HBM"),
            topic(TopicSource::Category, "메모리"),
        ];
        let saved = db.set_topics(&doc.id, picked.clone()).unwrap();
        assert_eq!(saved.topics, picked);
        assert_eq!((&saved.body, &saved.updated), (&doc.body, &doc.updated));
        drop(db);
        let mut db = Database::open(dir.path()).unwrap();
        assert_eq!(db.document(&doc.id).unwrap().topics, picked);
        let versions: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM document_versions WHERE document_id=?1",
                [&doc.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(versions, 2);
        // 종목 분류의 이름을 바꾸면 따라가고, 같은 이름의 테마는 그대로다.
        assert_eq!(
            db.replace_topic(TopicSource::Category, "메모리", Some("HBM"))
                .unwrap(),
            1
        );
        let names: Vec<String> = db
            .document(&doc.id)
            .unwrap()
            .topics
            .iter()
            .map(|t| format!("{} {}", t.source.key(), t.name))
            .collect();
        assert_eq!(names, ["theme HBM", "category HBM"]);
        db.replace_topic(TopicSource::Category, "hbm", None)
            .unwrap();
        assert_eq!(db.document(&doc.id).unwrap().topics.len(), 1);
    }

    #[test]
    fn an_article_without_topics_is_stored_as_before_and_old_ones_open() {
        let json = serde_json::to_string(&article("글", vec![])).unwrap();
        assert!(!json.contains("topics"));
        let old: Document = serde_json::from_str(&json).unwrap();
        assert!(old.topics.is_empty());
    }

    #[test]
    fn hints_come_from_names_and_companies_in_the_text_and_leave_out_the_rest() {
        let all = [
            topic(TopicSource::Industry, "반도체와반도체장비"),
            topic(TopicSource::Industry, "전기장비"),
            topic(TopicSource::Industry, "미디어"),
            topic(TopicSource::Theme, "HBM(고대역폭메모리)"),
            topic(TopicSource::Theme, "AI 챗봇"),
            topic(TopicSource::Theme, "여행 관련주"),
            topic(TopicSource::Category, "내 성장주"),
        ];
        let stocks = [Stock {
            id: "n".into(),
            name: "넷플릭스".into(),
            industry: "미디어".into(),
            category: "내 성장주".into(),
            ..Stock::default()
        }];
        let names = |title: &str, body: &str| -> Vec<String> {
            hints(title, body, &all, &stocks, |_| None, false)
                .into_iter()
                .map(|hint| hint.topic.name)
                .collect()
        };
        assert_eq!(
            names("넷플릭스 실적분석과 전망", "가입자"),
            ["내 성장주", "미디어"]
        );
        let memory = names("반도체 업황", "HBM 수요가 늘고 HBM 가격도 올랐다.");
        assert_eq!(memory, ["반도체와반도체장비", "HBM(고대역폭메모리)"]);
        // 한 번 스친 낱말, 흔한 낱말, 다른 낱말의 일부는 추천하지 않는다.
        assert!(names("분기 점검", "장비 장비 관련주 관련주. HBM. SAID PAID").is_empty());
    }
}

//! 채널·블로그: 구독한 공개 텔레그램 채널과 네이버 블로그의 글을 읽는 수집함 화면.
use crate::{
    app::{Atlas, Page},
    feeds::{Failure, Platform, Post, Source, Trouble},
    feeds_link::Stage,
    feeds_topics::Topic,
    page_kit, theme,
};
use chrono::{DateTime, Utc};
use eframe::egui::{self, pos2, vec2, Align, Layout, Rect, RichText, Sense, Stroke};
use std::path::{Path, PathBuf};

fn t(en: bool, ko: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        ko
    }
}

/// Posts listed before "더 보기".
const PAGE: usize = 40;

/// What the page lists: every post, or one of the shelves above the subscriptions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Section {
    #[default]
    All,
    /// Posts that name a stock on the watchlist or among the holdings.
    Mine,
    /// Posts kept to read later.
    Saved,
    /// Posts of the favourite sources.
    Pinned,
}

impl Section {
    fn label(self, en: bool) -> &'static str {
        match self {
            Self::All => t(en, "모든 글", "All posts"),
            Self::Mine => t(en, "내 종목 글", "My stocks"),
            Self::Saved => t(en, "나중에 읽기", "Read later"),
            Self::Pinned => t(en, "즐겨찾기", "Favourites"),
        }
    }

    /// Whether a row of the source list names a shelf.
    fn shelf(name: &str) -> bool {
        [Self::Mine, Self::Saved, Self::Pinned]
            .iter()
            .any(|shelf| name == shelf.label(false) || name == shelf.label(true))
    }
}

/// What the page is showing and typing, kept for the session.
pub(crate) struct View {
    form: bool,
    platform: Platform,
    input: String,
    invalid: bool,
    focus: bool,
    /// Post open in the reader: (source key, post id).
    reader: Option<(String, String)>,
    /// Topic headings of the source list the user turned from their usual state: folded, or
    /// unfolded once there are so many sources that they start folded.
    folded: Vec<Topic>,
    /// Source waiting for the remove confirmation.
    remove: Option<String>,
    shown: usize,
    /// Source being checked from the form; selected once it is added.
    pending: Option<String>,
    /// The Telegram account card is open.
    link: bool,
    api_id: String,
    api_hash: String,
    phone: String,
    code: String,
    secret: String,
    /// The account values could not be read.
    link_invalid: bool,
    /// Asking to confirm unlinking the account.
    unlink: bool,
    /// What the last file put into the form, or why it could not be read.
    file_note: Option<String>,
    /// The finished bulk add has put its failed addresses back into the form.
    bulk_shown: bool,
    /// Scroll the bulk summary into view once, when it first appears.
    reveal_bulk: bool,
    /// Scroll the account card into view once, when it is opened.
    reveal_link: bool,
    /// Posts of the shown sources, newest first, with what they were sorted for; sorting
    /// thousands of posts every frame would slow the page.
    order: Option<Order>,
    /// Words the post list is searched for.
    query: String,
    /// Put the keyboard in the search box on the next frame (Ctrl+F).
    find: bool,
    /// The list of sources that may need looking after is shown in place of the posts.
    health: bool,
    /// Asking to confirm unfollowing every source with this trouble.
    drop: Option<Trouble>,
    /// What the last export wrote, or why it failed, and whether it worked.
    export_note: Option<(String, bool)>,
    section: Section,
    /// The stock 내 종목 글 is narrowed to.
    stock: Option<String>,
    /// Posts naming the user's stocks.
    mentions: crate::feeds_stocks::Mentions,
    /// Words the source list is searched for.
    find_source: String,
    /// The favourites' heading is folded.
    pinned_folded: bool,
    /// Place in the list of the post read last, for reading on after the list lost it.
    at: usize,
    /// Goes up on every visit, so each one starts at the top of the lists.
    visit: u64,
}

/// The shown posts in order. Each entry is (index in `sources`, slot in `feeds`, post index);
/// both hold what was sorted, so an entry stays valid while newer downloads wait for the
/// next sort.
struct Order {
    key: OrderKey,
    at: std::time::Instant,
    sources: Vec<Source>,
    feeds: Vec<std::sync::Arc<crate::feeds::Feed>>,
    /// The newest posts in order; only as many as the list can show before "더 보기".
    entries: Vec<(usize, usize, usize)>,
    /// Every shown post, counted.
    total: usize,
}

/// While downloads keep arriving, the list is sorted again at most this often.
const RESORT: std::time::Duration = std::time::Duration::from_millis(400);

/// What the sorted post list depends on.
#[derive(Clone, PartialEq)]
struct OrderKey {
    generation: u64,
    sources: usize,
    filter: usize,
    topic: Option<Topic>,
    selected: Option<String>,
    query: String,
    fresh: bool,
    section: Section,
    stock: Option<String>,
    /// Goes up when other posts name the user's stocks; 0 where that does not matter.
    mentions: u64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            form: false,
            platform: Platform::Telegram,
            input: String::new(),
            invalid: false,
            focus: false,
            reader: None,
            folded: Vec::new(),
            remove: None,
            shown: PAGE,
            pending: None,
            link: false,
            api_id: String::new(),
            api_hash: String::new(),
            phone: String::new(),
            code: String::new(),
            secret: String::new(),
            link_invalid: false,
            unlink: false,
            file_note: None,
            bulk_shown: false,
            reveal_bulk: false,
            reveal_link: false,
            order: None,
            query: String::new(),
            find: false,
            health: false,
            drop: None,
            export_note: None,
            section: Section::All,
            stock: None,
            mentions: Default::default(),
            find_source: String::new(),
            pinned_folded: false,
            at: 0,
            visit: 0,
        }
    }
}

impl View {
    /// Coming back to the page closes the form and any pending confirmation.
    pub(crate) fn enter(&mut self) {
        self.form = false;
        self.invalid = false;
        self.remove = None;
        self.unlink = false;
        self.shown = PAGE;
        self.drop = None;
        self.health = false;
        self.export_note = None;
        self.section = Section::All;
        self.stock = None;
        self.find_source.clear();
        self.visit += 1;
        // A new visit starts new marks, so posts listed as new are sorted again.
        self.order = None;
    }
}

/// Starts an audit scenario from the plain list of every source.
#[cfg(feature = "ui-audit")]
pub(crate) fn reset(a: &mut Atlas) {
    let visit = a.feed_view.visit + 1;
    a.feed_view = View {
        visit,
        ..View::default()
    };
    a.prefs.feeds.saved.clear();
    a.prefs.feeds.read.clear();
    a.prefs.feeds.titles_only = false;
    a.prefs.feeds.order = 0;
    a.feeds.add_error = None;
    a.feeds.bulk = None;
    a.feed_link.install(false);
    a.prefs.feeds.filter = 0;
    a.prefs.feeds.topic = None;
    a.prefs.feeds.selected = None;
    a.prefs.feeds.fresh_only = false;
    let sample = crate::feeds::sample(Utc::now());
    // Every scenario starts with the fixture's new posts, whatever an earlier one marked read.
    a.feeds.marks = sample
        .iter()
        .map(|(source, _)| (source.key(), source.seen))
        .collect();
    // Only the fixture's sources: one scenario's additions do not crowd the next.
    let fixture: Vec<String> = sample.iter().map(|(source, _)| source.key()).collect();
    a.prefs
        .feeds
        .sources
        .retain(|source| fixture.contains(&source.key()));
    for source in &mut a.prefs.feeds.sources {
        source.pinned = false;
    }
}

/// Adds a blog without posts and a channel quiet for a year, for the list of troubles.
#[cfg(feature = "ui-audit")]
pub(crate) fn add_troubled(a: &mut Atlas) {
    use crate::feeds::Feed;
    let now = Utc::now();
    let empty = Source {
        platform: Platform::Naver,
        handle: "sample_empty".into(),
        title: "검토용 빈 블로그".into(),
        topic: Some(Topic::Value),
        chosen: true,
        ..Source::default()
    };
    let quiet = Source {
        platform: Platform::Telegram,
        handle: "sample_quiet".into(),
        title: "검토용 쉬는 채널".into(),
        topic: Some(Topic::Macro),
        chosen: true,
        ..Source::default()
    };
    let quiet_feed = Feed {
        title: quiet.title.clone(),
        posts: vec![Post {
            id: "1".into(),
            url: "https://t.me/sample_quiet/1".into(),
            time: Some(now - chrono::Duration::days(400)),
            text: "지난해 마지막 공지".into(),
            ..Post::default()
        }],
        fetched: Some(now),
        ..Feed::default()
    };
    let empty_feed = Feed {
        title: empty.title.clone(),
        fetched: Some(now),
        ..Feed::default()
    };
    a.feeds.install(vec![
        (empty.clone(), empty_feed),
        (quiet.clone(), quiet_feed),
    ]);
    let keys = [empty.key(), quiet.key()];
    a.prefs.feeds.dismissed.retain(|key| !keys.contains(key));
    a.prefs.feeds.sources.extend([empty, quiet]);
}

enum Action {
    ToggleForm,
    Submit,
    Refresh,
    Filter(usize),
    /// Show one topic, or every topic.
    Topic(Option<Topic>),
    /// File a source under a topic chosen by hand.
    SetTopic(String, Topic),
    /// Hand a source back to automatic judging.
    AutoTopic(String),
    /// Fold or unfold a topic's heading in the source list.
    Fold(Topic),
    /// Fold every topic heading, or unfold them all.
    FoldAll(bool),
    Select(Option<String>),
    /// Show every post or one of the shelves.
    Section(Section),
    /// Narrow 내 종목 글 to one stock, or show them all.
    Stock(Option<String>),
    /// Leave for a stock's screen.
    OpenStock(String),
    /// Keep a post to read later, or let go of it.
    Later(String, String),
    /// Mark one post read without opening it.
    Seen(String, String),
    Copy(String),
    /// Add a source to the favourites, or take it out.
    Pin(String),
    FoldPinned,
    FindSource(String),
    /// Order of the source list (`Preferences::order`).
    Arrange(u32),
    TitlesOnly(bool),
    /// Search the posts for these words.
    Query(String),
    /// Show only the posts new on this visit, or every post.
    FreshOnly(bool),
    /// Clear the new marks of the sources shown.
    MarkRead,
    /// Open the next post in the list, or the one before.
    Step(bool),
    /// Show the sources that may need looking after in place of the posts, or go back.
    Health(bool),
    /// Ask to unfollow every source with this trouble, or stop asking.
    AskDrop(Option<Trouble>),
    /// Unfollow every source with this trouble.
    Drop(Trouble),
    /// Save the subscriptions as a list file.
    Export,
    ClearExport,
    Read(String, String),
    Close,
    Url(String),
    Save(String, String),
    /// Read the open post in the full-window reader.
    FullScreen(String, String),
    AskRemove(String),
    Remove(String),
    KeepSource,
    More,
    ClearErrors,
    ClearBulk,
    PickFile,
    Files(Vec<PathBuf>),
    ToggleLink,
    OpenLink,
    LinkStart,
    LinkCode,
    LinkPassword,
    LinkCancel,
    ClearLinkProblem,
    LinkSync,
    AskUnlink(bool),
    Unlink,
}

/// "3분 전", "어제" style time.
fn ago(time: DateTime<Utc>, en: bool) -> String {
    let minutes = (Utc::now() - time).num_minutes().max(0);
    match minutes {
        0 => t(en, "방금", "just now").into(),
        1..=59 if en => format!("{minutes}m ago"),
        1..=59 => format!("{minutes}분 전"),
        60..=1439 if en => format!("{}h ago", minutes / 60),
        60..=1439 => format!("{}시간 전", minutes / 60),
        1440..=10079 if en => format!("{}d ago", minutes / 1440),
        1440..=10079 => format!("{}일 전", minutes / 1440),
        _ => time
            .with_timezone(&chrono::Local)
            .format("%Y.%m.%d")
            .to_string(),
    }
}

fn platform_short(platform: Platform, en: bool) -> &'static str {
    match platform {
        Platform::Telegram => t(en, "텔레그램", "Telegram"),
        Platform::Naver => t(en, "네이버 블로그", "Naver blog"),
    }
}

/// Where this visit's new posts start for a source: posts after it show as new. `None` when
/// the source has never been shown, so none of its posts count as new.
fn mark(a: &Atlas, source: &Source) -> Option<DateTime<Utc>> {
    a.feeds
        .marks
        .get(&source.key())
        .copied()
        .unwrap_or(source.seen)
}

/// Posts newer than the mark this visit started from and not opened yet, so the counts stay
/// put while the list is looked over (the stored mark moves on as soon as posts are shown).
fn new_posts(a: &Atlas, source: &Source) -> usize {
    let Some(mark) = mark(a, source) else {
        return 0;
    };
    let key = source.key();
    let read = a.prefs.feeds.read.get(&key);
    // Posts are kept newest first, so counting stops at the first one already seen.
    a.feeds.feeds.get(&key).map_or(0, |feed| {
        feed.posts
            .iter()
            .take_while(|post| post.time.is_some_and(|time| time > mark))
            .filter(|post| read.is_none_or(|read| !read.contains(&post.id)))
            .count()
    })
}

/// Whether a post shows as new: after this visit's mark and not opened.
fn is_new(a: &Atlas, source: &Source, post: &Post) -> bool {
    mark(a, source)
        .zip(post.time)
        .is_some_and(|(mark, time)| time > mark)
        && !a.prefs.feeds.is_read(&source.key(), &post.id)
}

/// The new posts of the shown sources that name one of the user's stocks.
fn new_mentions(a: &Atlas) -> usize {
    a.prefs
        .feeds
        .sources
        .iter()
        .filter(|source| visible(source, a.prefs.feeds.filter, a.prefs.feeds.topic))
        .filter_map(|source| Some((source, a.feed_view.mentions.of(&source.key())?)))
        .map(|(source, (feed, hits))| {
            hits.iter()
                .filter_map(|(post, _)| feed.posts.get(*post as usize))
                .filter(|post| is_new(a, source, post))
                .count()
        })
        .sum()
}

fn matches_filter(source: &Source, filter: usize) -> bool {
    match filter {
        1 => source.platform == Platform::Telegram,
        2 => source.platform == Platform::Naver,
        _ => true,
    }
}

/// The topic a source is listed under; one not judged yet is unsorted.
fn topic_of(source: &Source) -> Topic {
    source.topic.unwrap_or(Topic::Unsorted)
}

/// Whether the platform filter and the chosen topic both let the source through.
fn visible(source: &Source, filter: usize, topic: Option<Topic>) -> bool {
    matches_filter(source, filter) && topic.is_none_or(|topic| topic_of(source) == topic)
}

/// Rounded tile with the source's first letter; the colour tells the platform
/// (blue for Telegram, green for Naver, both from the record-kind palette).
fn tile(ui: &mut egui::Ui, source: &Source, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let kind = match source.platform {
        Platform::Telegram => crate::domain::Kind::Journal,
        Platform::Naver => crate::domain::Kind::Thesis,
    };
    let colors = theme::kind_colors(kind, ui.visuals().dark_mode);
    page_kit::letter_tile(ui, rect, source.name(), colors);
}

/// Small accent pill with a count of new posts.
fn badge(ui: &mut egui::Ui, count: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(badge_width(ui, count), 18.), Sense::hover());
    paint_badge(ui, rect, count);
}

fn badge_text(count: usize) -> String {
    if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    }
}

fn badge_width(ui: &egui::Ui, count: usize) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        badge_text(count),
        theme::title_font(11.),
        egui::Color32::PLACEHOLDER,
    );
    (galley.size().x + 12.).max(20.)
}

fn paint_badge(ui: &egui::Ui, rect: Rect, count: usize) {
    let fill = ui.visuals().hyperlink_color;
    let ink = theme::ink_on(fill);
    let galley = ui
        .painter()
        .layout_no_wrap(badge_text(count), theme::title_font(11.), ink);
    ui.painter().rect_filled(rect, rect.height() / 2., fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, ink);
}

/// New-post count on the 텔레 블로그 row of the sidebar: a pill in the open sidebar,
/// a dot on the icon when only icons show.
pub(crate) fn hub_badge(a: &Atlas, ui: &egui::Ui, row: Rect) {
    let on_page = on_page(a);
    let total: usize = a
        .prefs
        .feeds
        .sources
        .iter()
        .map(|s| {
            // On the page the counts follow its marks, which hold still while posts are read.
            if on_page {
                new_posts(a, s)
            } else {
                s.unread(a.feeds.feeds.get(&s.key()).map(|feed| &**feed))
            }
        })
        .sum();
    if total == 0 {
        return;
    }
    if row.width() < 88. {
        let spot = row.center() + vec2(8., -7.);
        ui.painter()
            .circle_filled(spot, 3.5, ui.visuals().hyperlink_color);
        return;
    }
    let width = badge_width(ui, total);
    let right = row.right() - 8.;
    let pill = Rect::from_min_max(
        pos2(right - width, row.center().y - 9.),
        pos2(right, row.center().y + 9.),
    );
    paint_badge(ui, pill, total);
}

pub(crate) fn show(a: &mut Atlas, ui: &mut egui::Ui) {
    ui.set_max_width(ui.available_width().min(1480.));
    let en = a.prefs.english;
    let ctx = ui.ctx().clone();
    // A source that finished checking appears in the list: close the form and show it.
    if a.feed_view.form && a.feeds.adding.is_none() && a.feeds.add_error.is_none() {
        if let Some(added) = a.feed_view.pending.take() {
            if a.prefs.feeds.sources.iter().any(|s| s.key() == added) {
                a.feed_view.form = false;
                a.feed_view.input.clear();
                a.prefs.feeds.filter = 0;
                a.prefs.feeds.selected = Some(added);
                a.persist();
            }
        }
    }
    // A finished bulk add leaves only the addresses that failed in the form.
    if let Some(bulk) = a.feeds.bulk.as_ref().filter(|bulk| bulk.finished()) {
        if !a.feed_view.bulk_shown {
            a.feed_view.bulk_shown = true;
            a.feed_view.reveal_bulk = true;
            a.feed_view.input = bulk
                .failed
                .iter()
                .map(|(source, _)| {
                    let topic = source.topic.filter(|_| source.chosen);
                    address_line(source.platform, &source.handle, topic)
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
    }
    // Signed in: the form values are no longer needed.
    if a.feed_link.account.is_some() {
        let view = &mut a.feed_view;
        for field in [
            &mut view.api_hash,
            &mut view.phone,
            &mut view.code,
            &mut view.secret,
        ] {
            field.clear();
        }
    }
    mark_seen(a);
    let generation = a.feeds.generation;
    if a.feed_view
        .mentions
        .update(&a.stocks, &a.feeds.feeds, generation)
    {
        ctx.request_repaint();
    }
    sort_posts(a, &ctx);
    if std::mem::take(&mut a.feed_view.find) {
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(SEARCH)));
    }
    let mut actions = Vec::new();
    // An open post takes the page, as on every other menu.
    if let Some((source, post)) = open_post(a) {
        let task = (source.key(), post.id.clone());
        if source.platform == Platform::Naver
            && post.body.is_none()
            && !a.feeds.reading.contains(&task)
            && !a.feeds.body_errors.contains_key(&task)
        {
            a.feeds.read_body(&ctx, &source, &post.id);
        }
        if a.prefs.feeds.keep_body(&task.0, &post) {
            a.persist();
        }
        reader(a, ui, &source, &post, &mut actions);
        for action in actions {
            apply(a, &ctx, action);
        }
        return;
    }
    a.feed_view.reader = None;

    let title = t(en, "텔레 블로그", "Telegram & blogs");
    let overline = t(
        en,
        "텔레그램 채널 · 네이버 블로그",
        "Telegram channels · Naver blogs",
    );
    let note = t(
        en,
        "구독한 공개 텔레그램 채널과 네이버 블로그의 새 글을 한곳에서 읽습니다.",
        "Read new posts from the public Telegram channels and Naver blogs you follow.",
    );
    let loading = !a.feeds.loading.is_empty();
    let has_sources = !a.prefs.feeds.sources.is_empty();
    let linked = a.feed_link.account.is_some();
    page_kit::header(ui, overline, title, note, |ui| {
        if theme::primary(ui, t(en, "＋ 구독 추가", "＋ Follow")).clicked() {
            actions.push(Action::ToggleForm);
        }
        let account = if linked {
            t(en, "텔레그램 계정", "Telegram account")
        } else {
            t(en, "텔레그램 연결", "Link Telegram")
        };
        let link = ui.button(account);
        crate::ui_audit::mark(ui, &link, account, "button");
        if link.clicked() {
            actions.push(Action::ToggleLink);
        }
        let refresh = ui.add_enabled(
            has_sources && !loading,
            egui::Button::new(t(en, "새 글 확인", "Check now")),
        );
        crate::ui_audit::mark(ui, &refresh, t(en, "새 글 확인", "Check now"), "button");
        if refresh.clicked() {
            actions.push(Action::Refresh);
        }
    });
    ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);

    // With no card open the remove confirmation and the filter stay above the scrolled lists.
    // An open card scrolls with them, so a short window can still reach all of it.
    let cards = a.feed_view.link || a.feed_link.busy() || a.feed_view.form || !has_sources;
    // The source list sits beside the posts from this width; narrower, its chips go above them.
    let wide = ui.available_width() >= 900.;
    if !cards {
        above_lists(a, ui, has_sources, &mut actions);
    }
    let view = &a.feed_view;
    // Another list starts at its top; the same one keeps its place while a post is read.
    let place = egui::Id::new((
        view.visit,
        view.section,
        view.stock.clone(),
        view.health,
        view.query.trim().to_owned(),
        a.prefs.feeds.selected.clone(),
        a.prefs.feeds.filter,
        a.prefs.feeds.topic.map(|topic| topic.label(false)),
        a.prefs.feeds.fresh_only,
    ));
    let side = 280.;
    if wide && has_sources && !cards {
        // Hundreds of sources: the list and the posts each scroll on their own.
        let width = ui.available_width() - side - page_kit::GAP;
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = page_kit::GAP;
            ui.allocate_ui_with_layout(vec2(side, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(side);
                sources_panel(a, ui, true, &mut actions);
            });
            ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                content(a, ui, Some(place), &mut actions);
            });
        });
    } else {
        let output = egui::ScrollArea::vertical()
            .id_salt(("feeds-scroll", place))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if cards {
                    above_lists(a, ui, has_sources, &mut actions);
                }
                if !has_sources {
                    return;
                }
                if wide {
                    let width = ui.available_width() - side - page_kit::GAP;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = page_kit::GAP;
                        ui.allocate_ui_with_layout(
                            vec2(side, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(side);
                                sources_panel(a, ui, false, &mut actions);
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(width, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(width);
                                content(a, ui, None, &mut actions);
                            },
                        );
                    });
                } else {
                    // A search or the sources to look after take the room of the chips.
                    if !a.feed_view.health && a.feed_view.query.trim().is_empty() {
                        source_chips(a, ui, &mut actions);
                        ui.add_space(10.);
                    }
                    content(a, ui, None, &mut actions);
                }
            });
        page_kit::settle_scroll(&ctx, &output);
    }
    for action in actions {
        apply(a, &ctx, action);
    }
}

/// The rows of a panel, scrolled on their own when the panel has a height to keep to.
fn rows<R>(
    ui: &mut egui::Ui,
    salt: Option<egui::Id>,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let Some(salt) = salt else {
        return contents(ui);
    };
    // The bar runs in the panel's margin, clear of the rows.
    let gutter = 12.;
    let area = ui.available_rect_before_wrap();
    let mut wider = area;
    wider.max.x += gutter;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(wider));
    let output = egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, true])
        .show(&mut child, |ui| {
            ui.set_width(area.width());
            contents(ui)
        });
    let used = Rect::from_min_size(area.min, vec2(area.width(), output.inner_rect.height()));
    ui.advance_cursor_after_rect(used);
    page_kit::settle_scroll(ui.ctx(), &output);
    output.inner
}

/// The post open in the reader: from its source's posts, else the copy kept to read later.
fn open_post(a: &Atlas) -> Option<(Source, Post)> {
    let (key, id) = a.feed_view.reader.as_ref()?;
    find_post(a, key, id)
}

fn find_post(a: &Atlas, key: &str, id: &str) -> Option<(Source, Post)> {
    let kept = a.prefs.feeds.kept(key, id);
    let source = a
        .prefs
        .feeds
        .sources
        .iter()
        .find(|source| source.key() == key)
        .or(kept.map(|kept| &kept.source))?;
    let cached = a
        .feeds
        .feeds
        .get(key)
        .and_then(|feed| feed.posts.iter().find(|post| post.id == id));
    let mut post = cached.or(kept.map(|kept| &kept.post))?.clone();
    if post.body.is_none() {
        post.body = a
            .feeds
            .bodies
            .get(&(key.to_owned(), id.to_owned()))
            .cloned();
    }
    Some((source.clone(), post))
}

/// Whether the feed page is the one on screen.
fn on_page(a: &Atlas) -> bool {
    a.prefs.page == Page::Feeds && a.active_stock.is_none()
}

/// Ctrl+F on the page: back to the post list with the keyboard in its search box.
pub(crate) fn find(a: &mut Atlas) -> bool {
    if !on_page(a) || a.prefs.feeds.sources.is_empty() {
        return false;
    }
    a.feed_view.reader = None;
    a.feed_view.health = false;
    a.feed_view.find = true;
    true
}

/// Reading keys as in other feed readers: J the next post, K the one before, V the original
/// in the browser, S read later, Esc back to the list. Typing in a box, an open menu or a dialog keeps them.
pub(crate) fn keys(a: &mut Atlas, ctx: &egui::Context) {
    if !on_page(a)
        // An open 읽기 설정 or 더보기 takes Esc first.
        || a.desk.reading_settings
        || crate::document_viewer::reader_actions_open(ctx)
        || a.palette
        || a.desk.quick
        || a.desk.ime_preedit
        || ctx.wants_keyboard_input()
        || ctx.memory(|memory| memory.any_popup_open())
    {
        return;
    }
    let plain = egui::Modifiers::NONE;
    let (next, previous, original, later, escape) = ctx.input_mut(|input| {
        (
            input.consume_key(plain, egui::Key::J),
            input.consume_key(plain, egui::Key::K),
            input.consume_key(plain, egui::Key::V),
            input.consume_key(plain, egui::Key::S),
            (a.feed_view.reader.is_some() || a.feed_view.health)
                && input.consume_key(plain, egui::Key::Escape),
        )
    });
    if escape {
        a.feed_view.reader = None;
        a.feed_view.health = false;
        a.feed_view.drop = None;
    }
    if next || previous {
        apply(a, ctx, Action::Step(next));
    }
    if original {
        let url = open_post(a).map(|(_, post)| post.url);
        if let Some(url) = url {
            apply(a, ctx, Action::Url(url));
        }
    }
    if let Some((key, id)) = a.feed_view.reader.clone().filter(|_| later) {
        apply(a, ctx, Action::Later(key, id));
    }
}

/// Records that the posts now on screen were seen, keeping this visit's "새 글" marks.
fn mark_seen(a: &mut Atlas) {
    // A shelf shows only some of a source's posts, so the others stay new.
    let section = a.feed_view.section;
    if matches!(section, Section::Mine | Section::Saved) {
        return;
    }
    let filter = a.prefs.feeds.filter;
    let topic = a.prefs.feeds.topic;
    let selected = a.prefs.feeds.selected.clone();
    let mut changed = false;
    for source in a.prefs.feeds.sources.iter_mut() {
        let key = source.key();
        let shown = match &selected {
            Some(selected) => *selected == key,
            None => visible(source, filter, topic) && (section != Section::Pinned || source.pinned),
        };
        let Some(feed) = a.feeds.feeds.get(&key).filter(|_| shown) else {
            continue;
        };
        a.feeds.marks.entry(key).or_insert(source.seen);
        // Posts are kept newest first.
        let newest = feed.posts.iter().find_map(|post| post.time);
        if newest.is_some() && newest > source.seen {
            source.seen = newest;
            changed = true;
        }
    }
    if changed {
        a.persist();
    }
}

/// The sources whose posts the list shows: the one picked, else every one the filters let through.
fn shown_sources(a: &Atlas) -> Vec<usize> {
    let prefs = &a.prefs.feeds;
    if let Some(key) = &prefs.selected {
        if let Some(index) = prefs.sources.iter().position(|s| s.key() == *key) {
            return vec![index];
        }
    }
    (0..prefs.sources.len())
        .filter(|index| {
            let source = &prefs.sources[*index];
            visible(source, prefs.filter, prefs.topic)
                && (a.feed_view.section != Section::Pinned || source.pinned)
        })
        .collect()
}

/// Sorts the shown posts newest first, only when posts, sources or filters changed. New
/// downloads alone re-sort at most every [`RESORT`], so a refresh of hundreds of sources does
/// not sort on every frame.
fn sort_posts(a: &mut Atlas, ctx: &egui::Context) {
    let prefs = &a.prefs.feeds;
    let key = OrderKey {
        generation: a.feeds.generation,
        sources: prefs.sources.len(),
        filter: prefs.filter,
        topic: prefs.topic,
        selected: prefs.selected.clone(),
        query: a.feed_view.query.trim().to_owned(),
        fresh: prefs.fresh_only && a.feed_view.section != Section::Saved,
        section: a.feed_view.section,
        stock: a.feed_view.stock.clone(),
        mentions: if a.feed_view.section == Section::Mine {
            a.feed_view.mentions.version
        } else {
            0
        },
    };
    if let Some(order) = &a.feed_view.order {
        // "더 보기" past the sorted posts needs a longer list.
        let short = order.entries.len() < order.total.min(a.feed_view.shown.max(PAGE));
        if order.key == key && !short {
            return;
        }
        let only_posts = OrderKey {
            generation: key.generation,
            mentions: key.mentions,
            ..order.key.clone()
        } == key;
        let wait = RESORT.saturating_sub(order.at.elapsed());
        if only_posts && !short && !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return;
        }
    }
    let words = crate::feeds::search_words(&key.query);
    if key.section == Section::Saved {
        a.feed_view.order = Some(kept_order(a, key, &words));
        return;
    }
    let mine = (key.section == Section::Mine).then_some(&a.feed_view.mentions);
    let stock = key.stock.as_ref().and_then(|id| {
        let names = &a.feed_view.mentions.names.stocks;
        names.iter().position(|(known, _)| known == id)
    });
    let mut sources = Vec::new();
    let mut feeds = Vec::new();
    // (newest first, source, slot, post), both numbered alike: the time as a number keeps the entries small.
    let mut entries: Vec<(std::cmp::Reverse<i64>, u32, u32, u32)> = Vec::new();
    for index in shown_sources(a) {
        let source = &prefs.sources[index];
        let source_key = source.key();
        let Some(feed) = a.feeds.feeds.get(&source_key) else {
            continue;
        };
        let hits = mine.map(|mentions| mentions.of(&source_key));
        // Only posts after this visit's mark, when the list shows new posts alone.
        let since = key.fresh.then(|| mark(a, source));
        if since == Some(None) {
            continue;
        }
        let read = prefs.read.get(&source_key).filter(|_| key.fresh);
        let named = |post: usize| {
            // Posts downloaded a moment ago wait for the next look at their names.
            hits.is_none_or(|hits| {
                hits.is_some_and(|(known, hits)| {
                    std::sync::Arc::ptr_eq(known, feed)
                        && hits
                            .binary_search_by_key(&(post as u32), |(index, _)| *index)
                            .is_ok_and(|at| {
                                stock.is_none_or(|stock| hits[at].1.contains(&(stock as u16)))
                            })
                })
            })
        };
        let slot = feeds.len() as u32;
        let before = entries.len();
        let name = source.name();
        entries.extend(
            feed.posts
                .iter()
                .enumerate()
                .filter(|(post, item)| {
                    named(*post)
                        && read.is_none_or(|read| !read.contains(&item.id))
                        && since
                            .flatten()
                            .is_none_or(|mark| item.time.is_some_and(|time| time > mark))
                        && item.matches(name, &words)
                })
                .map(|(post, item)| {
                    let time = item.time.map_or(i64::MIN, |time| time.timestamp_millis());
                    (std::cmp::Reverse(time), slot, slot, post as u32)
                }),
        );
        if entries.len() > before {
            feeds.push(std::sync::Arc::clone(feed));
            sources.push(source.clone());
        }
    }
    // Only the posts the list can show are put in order; the rest are only counted.
    let total = entries.len();
    let wanted = a.feed_view.shown.max(PAGE) + PAGE;
    if entries.len() > wanted {
        entries.select_nth_unstable(wanted);
        entries.truncate(wanted);
    }
    entries.sort_unstable();
    a.feed_view.order = Some(Order {
        key,
        at: std::time::Instant::now(),
        sources,
        feeds,
        entries: entries
            .into_iter()
            .map(|(_, source, slot, post)| (source as usize, slot as usize, post as usize))
            .collect(),
        total,
    });
}

/// The posts kept to read later that the filters let through, latest kept first.
fn kept_order(a: &Atlas, key: OrderKey, words: &[String]) -> Order {
    let mut sources = Vec::new();
    let mut posts = Vec::new();
    for kept in &a.prefs.feeds.saved {
        // A followed source shows the name and topic it has now.
        let known = kept.source.key();
        let source = a
            .prefs
            .feeds
            .sources
            .iter()
            .find(|source| source.key() == known)
            .unwrap_or(&kept.source);
        if visible(source, key.filter, key.topic) && kept.post.matches(source.name(), words) {
            sources.push(source.clone());
            posts.push(kept.post.clone());
        }
    }
    let total = posts.len();
    Order {
        key,
        at: std::time::Instant::now(),
        sources,
        feeds: vec![std::sync::Arc::new(crate::feeds::Feed {
            posts,
            ..Default::default()
        })],
        entries: (0..total).map(|index| (index, 0, index)).collect(),
        total,
    }
}

/// The address as it is written back into the form, after its topic when the list chose one.
fn address_line(platform: Platform, handle: &str, topic: Option<Topic>) -> String {
    let address = match platform {
        Platform::Telegram => format!("https://t.me/{handle}"),
        Platform::Naver => format!("https://blog.naver.com/{handle}"),
    };
    match topic {
        Some(topic) => format!("{},{address}", topic.label(false)),
        None => address,
    }
}

/// Largest file read for addresses.
const FILE_LIMIT: u64 = 4 * 1024 * 1024;

/// Addresses in a text, CSV, OPML or HTML file, with the topic of `분류,주소,이름` lines.
/// Korean CSV files saved as EUC-KR also read.
fn file_addresses(
    path: &Path,
    platform: Platform,
) -> std::io::Result<Vec<(Platform, String, Option<Topic>)>> {
    let size = std::fs::metadata(path)?.len();
    if size > FILE_LIMIT {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file too large",
        ));
    }
    let bytes = std::fs::read(path)?;
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => encoding_rs::EUC_KR.decode(error.as_bytes()).0.into_owned(),
    };
    Ok(crate::feeds::extract_listed(&text, platform))
}

fn failure_short(failure: Failure, en: bool) -> &'static str {
    match failure {
        Failure::Network => t(en, "연결 실패", "could not connect"),
        Failure::Missing => t(en, "찾을 수 없음", "not found"),
    }
}

fn weak_note(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .small()
                .color(ui.visuals().weak_text_color()),
        )
        .wrap(),
    );
}

fn add_card(a: &mut Atlas, ui: &mut egui::Ui, has_sources: bool, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let linked = a.feed_link.account.is_some();
    let feeds = &a.feeds;
    let view = &mut a.feed_view;
    let bulk = feeds.bulk.as_ref();
    let checking = feeds.adding.is_some() || bulk.is_some_and(|bulk| !bulk.finished());
    theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(22, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline(
                    if has_sources {
                        t(en, "구독 추가", "Follow channels or blogs")
                    } else {
                        t(en, "첫 구독을 추가하세요", "Follow your first channel or blog")
                    },
                    19.,
                ));
                if has_sources {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button(t(en, "닫기", "Close")).clicked() {
                            actions.push(Action::ToggleForm);
                        }
                    });
                }
            });
            ui.add(
                egui::Label::new(
                    RichText::new(t(
                        en,
                        "공개된 텔레그램 채널과 네이버 블로그를 구독할 수 있습니다. 비공개 채널과 로그인이 필요한 글은 볼 수 없습니다.",
                        "Public Telegram channels and Naver blogs can be followed. Private channels and posts behind a login cannot be read.",
                    ))
                    .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            ui.add_space(8.);
            let index = usize::from(view.platform == Platform::Naver);
            if let Some(chosen) = page_kit::segmented(
                ui,
                &[t(en, "텔레그램 채널", "Telegram channel"), t(en, "네이버 블로그", "Naver blog")],
                index,
            ) {
                view.platform = if chosen == 1 {
                    Platform::Naver
                } else {
                    Platform::Telegram
                };
                view.invalid = false;
                view.focus = true;
                actions.push(Action::ClearErrors);
            }
            ui.add_space(8.);
            if view.platform == Platform::Telegram && !linked {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t(
                            en,
                            "구독 중인 채널을 한꺼번에 불러오려면",
                            "To bring in every channel you already follow,",
                        ))
                        .color(ui.visuals().weak_text_color()),
                    );
                    let open = ui.link(t(en, "텔레그램 계정 연결 →", "link your Telegram account →"));
                    crate::ui_audit::mark_scrolled(
                        ui,
                        &open,
                        t(en, "텔레그램 계정 연결", "Link your Telegram account"),
                        "button",
                    );
                    if open.clicked() {
                        actions.push(Action::OpenLink);
                    }
                });
                ui.add_space(4.);
            }
            let hint = match view.platform {
                Platform::Telegram => t(
                    en,
                    "t.me/채널이름 또는 @채널이름\n여러 채널은 줄을 바꿔 붙여 넣으세요",
                    "t.me/name or @name\nOne per line for several channels",
                ),
                Platform::Naver => t(
                    en,
                    "https://blog.naver.com/아이디 또는 아이디\n여러 블로그는 줄을 바꾸거나 쉼표로 구분해 붙여 넣으세요\n분류를 정하려면 한 줄에 분류,주소,이름 (예: 거시·시황,https://blog.naver.com/아이디,이름)",
                    "https://blog.naver.com/id or id\nSeveral blogs: one per line or separated by commas\nTo choose topics: topic,address,name on each line",
                ),
            };
            let field = ui.add_enabled(
                !checking,
                egui::TextEdit::multiline(&mut view.input)
                    .hint_text(hint)
                    .margin(vec2(10., 7.))
                    .desired_rows(if view.platform == Platform::Naver { 4 } else { 3 })
                    .desired_width(f32::INFINITY),
            );
            crate::ui_audit::mark_scrolled(
                ui,
                &field,
                t(en, "채널 또는 블로그 주소", "Channel or blog addresses"),
                "text_input",
            );
            if std::mem::take(&mut view.focus) {
                field.request_focus();
                field.scroll_to_me(None);
            }
            if field.changed() {
                view.invalid = false;
                view.file_note = None;
                actions.push(Action::ClearErrors);
            }
            let submit = field.has_focus()
                && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
            let count = crate::feeds::extract(&view.input, view.platform).len();
            ui.add_space(6.);
            ui.horizontal(|ui| {
                let file = ui.add_enabled(
                    !checking,
                    egui::Button::new(t(en, "파일에서 불러오기…", "From a file…")),
                );
                crate::ui_audit::mark_scrolled(
                    ui,
                    &file,
                    t(en, "파일에서 불러오기", "From a file"),
                    "button",
                );
                if file.clicked() {
                    actions.push(Action::PickFile);
                }
                if has_sources {
                    let label = t(en, "내 구독 목록 저장…", "Save my list…");
                    let export = ui.button(label).on_hover_text(t(
                        en,
                        "지금 구독을 분류,주소,이름 CSV로 저장합니다. 이 파일을 다시 불러오면 같은 분류로 구독합니다.",
                        "Saves your subscriptions as topic,address,name CSV, which this form reads back.",
                    ));
                    crate::ui_audit::mark_scrolled(ui, &export, label, "button");
                    if export.clicked() {
                        actions.push(Action::Export);
                    }
                }
                if count > 1 {
                    ui.weak(if en {
                        format!("{count} addresses")
                    } else {
                        format!("주소 {count}개")
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(2.);
                    let label = if count > 1 {
                        if en {
                            format!("Follow {count}")
                        } else {
                            format!("{count}개 구독")
                        }
                    } else {
                        t(en, "구독", "Follow").to_owned()
                    };
                    let ready = !checking && !view.input.trim().is_empty();
                    let button = ui.add_enabled(ready, theme::primary_button(ui, &label));
                    crate::ui_audit::mark_scrolled(ui, &button, t(en, "구독", "Follow"), "button");
                    if ready && (submit || button.clicked()) {
                        actions.push(Action::Submit);
                    }
                    if checking {
                        match bulk.filter(|bulk| !bulk.finished()) {
                            Some(bulk) => ui.weak(if en {
                                format!("Checking {}/{}…", bulk.done + 1, bulk.total)
                            } else {
                                format!("확인 중… {}/{}", bulk.done + 1, bulk.total)
                            }),
                            None => ui.weak(t(en, "확인 중…", "Checking…")),
                        };
                        ui.spinner();
                    }
                });
            });
            ui.add_space(2.);
            weak_note(
                ui,
                match view.platform {
                    Platform::Telegram => t(
                        en,
                        "웹 미리보기(t.me/s/…)가 열리는 공개 채널을 구독합니다. 초대 링크(t.me/+…)는 쓸 수 없습니다. 주소 목록 파일을 이 창에 끌어다 놓아도 됩니다.",
                        "Public channels with a web preview (t.me/s/…) can be followed; invite links (t.me/+…) cannot. You can also drop a file with addresses on this window.",
                    ),
                    Platform::Naver => t(
                        en,
                        "텍스트·CSV·OPML·HTML 파일을 고르거나 이 창에 끌어다 놓으면 그 안의 블로그 주소를 모두 찾아 넣습니다. 블로그의 RSS로 최근 글을 받습니다. 분류,주소,이름 줄은 그 분류로 구독하고, 이미 구독 중이면 분류만 바꿉니다. 분류가 없거나 모르는 이름이면 블로그 이름과 최근 글을 보고 자동으로 나눕니다.",
                        "Choose or drop a text, CSV, OPML or HTML file to collect every blog address in it. Recent posts come from each blog's RSS. Lines of topic,address,name follow under that topic, and only change the topic of a blog already followed. Without a known topic, the blog's name and recent posts decide it.",
                    ),
                },
            );
            if let Some(note) = &view.file_note {
                ui.add_space(2.);
                ui.label(RichText::new(note).small().color(ui.visuals().hyperlink_color));
            }
            if let Some(bulk) = bulk.filter(|bulk| bulk.finished() && bulk.total + bulk.known > 0) {
                ui.add_space(6.);
                let summary = ui.scope(|ui| {
                    // Only the parts that happened, so a run where nothing was added does not open with "0".
                    let mut parts = Vec::new();
                    if !bulk.added.is_empty() {
                        parts.push(if en {
                            format!("Followed {}.", bulk.added.len())
                        } else {
                            format!("{}개를 구독했습니다.", bulk.added.len())
                        });
                    }
                    let kept = bulk.known - bulk.retopic;
                    if bulk.retopic > 0 {
                        parts.push(if en {
                            format!("Changed only the topic of {} already followed.", bulk.retopic)
                        } else {
                            format!("이미 구독 중인 {}개는 분류만 바꿨습니다.", bulk.retopic)
                        });
                    }
                    if kept > 0 {
                        parts.push(if en {
                            format!("{kept} already followed.")
                        } else {
                            format!("이미 구독 중인 {kept}개는 그대로 두었습니다.")
                        });
                    }
                    if !bulk.failed.is_empty() {
                        parts.push(if en {
                            format!("{} could not be added and stay in the box above.", bulk.failed.len())
                        } else {
                            format!("확인하지 못한 {}개는 위 칸에 남겨 두었습니다.", bulk.failed.len())
                        });
                    }
                    let text = parts.join(" ");
                    let tone = if bulk.failed.is_empty() {
                        ui.visuals().hyperlink_color
                    } else {
                        ui.visuals().error_fg_color
                    };
                    if page_kit::banner(ui, &text, tone, t(en, "닫기", "Dismiss")) {
                        actions.push(Action::ClearBulk);
                    }
                    for (source, failure) in bulk.failed.iter().take(8) {
                        weak_note(
                            ui,
                            &format!("• {} — {}", source.address(), failure_short(*failure, en)),
                        );
                    }
                    if bulk.failed.len() > 8 {
                        weak_note(
                            ui,
                            &if en {
                                format!("and {} more", bulk.failed.len() - 8)
                            } else {
                                format!("외 {}개", bulk.failed.len() - 8)
                            },
                        );
                    }
                            });
                if std::mem::take(&mut view.reveal_bulk) {
                    summary.response.scroll_to_me(None);
                }
            }
            let error = if view.invalid {
                Some(t(
                    en,
                    "주소를 찾지 못했습니다. 텔레그램은 t.me/ 뒤의 채널 이름(영문·숫자·밑줄 4~32자), 네이버 블로그는 blog.naver.com/ 뒤의 아이디를 넣으세요. 아이디만 쓸 때는 한 줄에 하나씩 넣습니다.",
                    "No address found. For Telegram use the name after t.me/ (4–32 letters, digits or underscores); for Naver the ID after blog.naver.com/. Put bare IDs one per line.",
                ))
            } else {
                feeds
                    .add_error
                    .map(|(platform, failure)| failure.message(platform, en))
            };
            if let Some(error) = error {
                ui.add_space(4.);
                if page_kit::banner(ui, error, ui.visuals().error_fg_color, t(en, "닫기", "Dismiss")) {
                    view.invalid = false;
                    actions.push(Action::ClearErrors);
                }
            }
        });
}

/// Signing in to Telegram and the linked account's status.
fn link_card(a: &mut Atlas, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let positive = theme::palette(a.prefs.layout.theme).positive;
    let link = &a.feed_link;
    let view = &mut a.feed_view;
    let weak = ui.visuals().weak_text_color();
    let card = theme::panel(ui)
        .inner_margin(egui::Margin::symmetric(22, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::headline(
                    if link.account.is_some() {
                        t(en, "텔레그램 계정", "Telegram account")
                    } else {
                        t(en, "텔레그램 계정 연결", "Link your Telegram account")
                    },
                    19.,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button(t(en, "닫기", "Close")).clicked() {
                        actions.push(Action::ToggleLink);
                    }
                });
            });
            match &link.stage {
                Stage::Off => link_form(view, en, ui, actions),
                Stage::Starting => {
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t(
                            en,
                            "텔레그램에 로그인 코드를 요청하는 중…",
                            "Asking Telegram for a login code…",
                        ));
                        if ui.button(t(en, "취소", "Cancel")).clicked() {
                            actions.push(Action::LinkCancel);
                        }
                    });
                }
                Stage::Code => {
                    ui.add_space(4.);
                    ui.add(
                        egui::Label::new(
                            RichText::new(t(
                                en,
                                "텔레그램이 로그인 코드를 보냈습니다. 휴대전화나 컴퓨터의 텔레그램 앱에서 ‘Telegram’ 대화에 온 코드를 입력하세요.",
                                "Telegram sent a login code. Enter the code from the ‘Telegram’ chat in your Telegram app.",
                            ))
                            .color(weak),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.);
                    secret_row(&mut view.code, false, en, ui, actions);
                }
                Stage::Password(hint) => {
                    ui.add_space(4.);
                    let text = match hint {
                        Some(hint) if en => format!(
                            "This account uses two-step verification. Enter its password (hint: {hint})."
                        ),
                        Some(hint) => {
                            format!("2단계 인증을 쓰는 계정입니다. 비밀번호를 입력하세요 (힌트: {hint}).")
                        }
                        None => t(
                            en,
                            "2단계 인증을 쓰는 계정입니다. 비밀번호를 입력하세요.",
                            "This account uses two-step verification. Enter its password.",
                        )
                        .to_owned(),
                    };
                    ui.add(egui::Label::new(RichText::new(text).color(weak)).wrap());
                    ui.add_space(6.);
                    secret_row(&mut view.secret, true, en, ui, actions);
                }
                Stage::Syncing => {
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t(
                            en,
                            "구독 중인 채널을 불러오는 중…",
                            "Reading the channels you follow…",
                        ));
                    });
                }
                Stage::Linked => linked_status(link, view, positive, en, ui, actions),
            }
            if let Some(problem) = &link.problem {
                ui.add_space(6.);
                let message = problem.message(en);
                if page_kit::banner(
                    ui,
                    &message,
                    ui.visuals().error_fg_color,
                    t(en, "닫기", "Dismiss"),
                ) {
                    actions.push(Action::ClearLinkProblem);
                }
            }
        });
    if std::mem::take(&mut view.reveal_link) {
        card.response.scroll_to_me(Some(Align::Min));
    }
}

/// The login code or two-step password with its buttons.
fn secret_row(
    text: &mut String,
    password: bool,
    en: bool,
    ui: &mut egui::Ui,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        let label = if password {
            t(en, "2단계 인증 비밀번호", "Two-step password")
        } else {
            t(en, "로그인 코드", "Login code")
        };
        let field = ui.add(
            theme::field(text)
                .password(password)
                .hint_text(label)
                .desired_width(if password { 240. } else { 140. }),
        );
        crate::ui_audit::mark_scrolled(ui, &field, label, "text_input");
        crate::improvement_notes_view::mark_secret(ui, &field);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !text.trim().is_empty();
        let go = ui.add_enabled(
            ready,
            theme::primary_button(
                ui,
                if password {
                    t(en, "확인", "Confirm")
                } else {
                    t(en, "로그인", "Sign in")
                },
            ),
        );
        if ready && (enter || go.clicked()) {
            actions.push(if password {
                Action::LinkPassword
            } else {
                Action::LinkCode
            });
        }
        if ui.button(t(en, "처음부터", "Start over")).clicked() {
            actions.push(Action::LinkCancel);
        }
    });
}

/// What is typed into the account link's fields, for 개선 메모 to keep out
/// of what it saves.
pub(crate) fn typed_secrets(view: &View) -> Vec<String> {
    [
        &view.api_id,
        &view.api_hash,
        &view.phone,
        &view.code,
        &view.secret,
    ]
    .into_iter()
    .filter(|value| !value.trim().is_empty())
    .cloned()
    .collect()
}

/// The values a sign-in starts from: API ID, API hash (from my.telegram.org) and phone.
fn link_values(view: &View) -> Option<(i32, String, String)> {
    let id = view
        .api_id
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0)?;
    let hash = view.api_hash.trim();
    let hash_ok = hash.len() == 32 && hash.chars().all(|c| c.is_ascii_hexdigit());
    let digits: String = view
        .phone
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '.'))
        .collect();
    let number = digits.strip_prefix('+').unwrap_or(&digits);
    let phone_ok = (8..=15).contains(&number.len()) && number.chars().all(|c| c.is_ascii_digit());
    (hash_ok && phone_ok).then(|| (id, hash.to_ascii_lowercase(), format!("+{number}")))
}

fn link_form(view: &mut View, en: bool, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let weak = ui.visuals().weak_text_color();
    ui.add(
        egui::Label::new(
            RichText::new(t(
                en,
                "내 텔레그램 계정으로 로그인해 구독 중인 공개 채널을 한꺼번에 불러옵니다. 연결해 두면 6시간마다 새로 구독한 채널을 더합니다. 로그인 정보는 이 컴퓨터의 데이터 폴더에만 저장되고 백업에는 들어가지 않으며, 전화번호와 API hash는 저장하지 않습니다.",
                "Sign in with your Telegram account to bring in every public channel you follow; while linked, newly followed channels are added every 6 hours. The login stays in this computer's data folder and out of backups; the phone number and API hash are not saved.",
            ))
            .color(weak),
        )
        .wrap(),
    );
    ui.add_space(10.);
    ui.label(theme::headline(
        t(en, "1. API 값 받기", "1. Get the API values"),
        14.,
    ));
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(t(
                en,
                "my.telegram.org에 로그인한 뒤 API development tools에서 앱을 하나 만들고 App api_id와 App api_hash를 복사해 넣습니다.",
                "Sign in at my.telegram.org, create an app under API development tools and copy its App api_id and App api_hash.",
            ))
            .color(weak),
        );
        let open = ui.link(t(en, "my.telegram.org 열기 ↗", "Open my.telegram.org ↗"));
        crate::ui_audit::mark_scrolled(ui, &open, "my.telegram.org", "button");
        if open.clicked() {
            actions.push(Action::Url("https://my.telegram.org/apps".into()));
        }
    });
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        for (label, text, width, hint) in [
            ("API ID", &mut view.api_id, 120., "1234567"),
            (
                "API hash",
                &mut view.api_hash,
                300.,
                "0123456789abcdef0123456789abcdef",
            ),
        ] {
            ui.label(label);
            let field = ui.add(theme::field(text).hint_text(hint).desired_width(width));
            crate::ui_audit::mark_scrolled(ui, &field, label, "text_input");
            crate::improvement_notes_view::mark_secret(ui, &field);
            if field.changed() {
                view.link_invalid = false;
            }
            ui.add_space(8.);
        }
    });
    ui.add_space(8.);
    ui.label(theme::headline(
        t(en, "2. 휴대전화 번호", "2. Phone number"),
        14.,
    ));
    ui.horizontal_wrapped(|ui| {
        let label = t(en, "휴대전화 번호", "Phone number");
        let field = ui.add(
            theme::field(&mut view.phone)
                .hint_text("+82 10 1234 5678")
                .desired_width(220.),
        );
        crate::ui_audit::mark_scrolled(ui, &field, label, "text_input");
        crate::improvement_notes_view::mark_secret(ui, &field);
        if field.changed() {
            view.link_invalid = false;
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let filled = [&view.api_id, &view.api_hash, &view.phone]
            .iter()
            .all(|value| !value.trim().is_empty());
        let label = t(en, "로그인 코드 받기", "Send login code");
        let start = ui.add_enabled(filled, theme::primary_button(ui, label));
        crate::ui_audit::mark_scrolled(ui, &start, label, "button");
        if filled && (enter || start.clicked()) {
            actions.push(Action::LinkStart);
        }
    });
    ui.add_space(2.);
    weak_note(
        ui,
        t(
            en,
            "국가 번호를 붙여 입력하세요. 로그인 코드는 텔레그램 앱으로 옵니다.",
            "Include the country code. The login code arrives in your Telegram app.",
        ),
    );
    if view.link_invalid {
        ui.add_space(4.);
        if page_kit::banner(
            ui,
            t(
                en,
                "값을 확인하세요. API ID는 숫자, API hash는 32자리 영문·숫자이며 전화번호는 국가 번호를 붙여 8~15자리로 입력합니다.",
                "Check the values: the API ID is a number, the API hash has 32 letters and digits, and the phone number has 8–15 digits with the country code.",
            ),
            ui.visuals().error_fg_color,
            t(en, "닫기", "Dismiss"),
        ) {
            view.link_invalid = false;
        }
    }
}

fn linked_status(
    link: &crate::feeds_link::Link,
    view: &mut View,
    positive: egui::Color32,
    en: bool,
    ui: &mut egui::Ui,
    actions: &mut Vec<Action>,
) {
    let Some(account) = &link.account else {
        return;
    };
    let weak = ui.visuals().weak_text_color();
    ui.add_space(6.);
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4., positive);
        let name = if account.name.trim().is_empty() {
            t(en, "연결됨", "Linked").to_owned()
        } else if en {
            format!("Linked · {}", account.name)
        } else {
            format!("연결됨 · {}", account.name)
        };
        ui.label(theme::headline(&name, 15.));
    });
    let mut lines = Vec::new();
    if let Some(time) = account.synced {
        lines.push(if en {
            format!(
                "Checked {} · {} public channels followed.",
                ago(time, en),
                account.channels
            )
        } else {
            format!(
                "{} 확인 · 구독 중인 공개 채널 {}개",
                ago(time, en),
                account.channels
            )
        });
    }
    match link.added {
        Some(0) => lines.push(
            t(
                en,
                "새로 구독할 채널은 없었습니다.",
                "No new channels to follow.",
            )
            .to_owned(),
        ),
        Some(added) => lines.push(if en {
            format!("{added} new channels were followed.")
        } else {
            format!("새 채널 {added}개를 구독했습니다.")
        }),
        None => {}
    }
    if account.private > 0 {
        lines.push(if en {
            format!(
                "{} channels without a public address cannot be read on the web and were left out.",
                account.private
            )
        } else {
            format!(
                "공개 주소가 없는 비공개 채널 {}개는 웹 미리보기로 읽을 수 없어 제외했습니다.",
                account.private
            )
        });
    }
    lines.push(
        t(
            en,
            "6시간마다 새로 구독한 채널을 확인합니다. 여기서 구독을 해제한 채널은 다시 더하지 않습니다.",
            "Newly followed channels are checked every 6 hours. Channels unfollowed here are not added again.",
        )
        .to_owned(),
    );
    for line in lines {
        ui.add(egui::Label::new(RichText::new(line).color(weak)).wrap());
    }
    ui.add_space(8.);
    if view.unlink {
        ui.add(
            egui::Label::new(t(
                en,
                "연결을 해제할까요? 이 컴퓨터의 로그인 정보를 지우고 텔레그램에서도 이 로그인을 끝냅니다. 구독 목록은 그대로 남습니다.",
                "Unlink the account? The login is removed from this computer and ended at Telegram. Followed channels stay.",
            ))
            .wrap(),
        );
        ui.horizontal(|ui| {
            let tone = ui.visuals().error_fg_color;
            let confirm = ui.add(egui::Button::new(
                RichText::new(t(en, "연결 해제", "Unlink")).color(tone),
            ));
            crate::ui_audit::mark_scrolled(ui, &confirm, t(en, "연결 해제", "Unlink"), "button");
            if confirm.clicked() {
                actions.push(Action::Unlink);
            }
            if ui.button(t(en, "취소", "Cancel")).clicked() {
                actions.push(Action::AskUnlink(false));
            }
        });
    } else {
        ui.horizontal(|ui| {
            let label = t(en, "지금 불러오기", "Check now");
            let sync = ui.add_enabled(!link.busy(), egui::Button::new(label));
            crate::ui_audit::mark_scrolled(ui, &sync, label, "button");
            if sync.clicked() {
                actions.push(Action::LinkSync);
            }
            let label = t(en, "연결 해제…", "Unlink…");
            let unlink = ui.button(label);
            crate::ui_audit::mark_scrolled(ui, &unlink, label, "button");
            if unlink.clicked() {
                actions.push(Action::AskUnlink(true));
            }
        });
    }
}

/// The cards, the remove confirmation and the filter, in that order above the lists.
fn above_lists(a: &mut Atlas, ui: &mut egui::Ui, has_sources: bool, actions: &mut Vec<Action>) {
    if a.feed_view.link || a.feed_link.busy() {
        link_card(a, ui, actions);
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    }
    if a.feed_view.form || !has_sources {
        add_card(a, ui, has_sources, actions);
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
        // Files dropped on the window while the form is open fill it with their addresses.
        let dropped: Vec<PathBuf> = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            actions.push(Action::Files(dropped));
        }
    }
    if let Some((note, ok)) = a.feed_view.export_note.clone() {
        let tone = if ok {
            ui.visuals().hyperlink_color
        } else {
            ui.visuals().error_fg_color
        };
        if page_kit::banner(ui, &note, tone, t(a.prefs.english, "닫기", "Close")) {
            actions.push(Action::ClearExport);
        }
        ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
    }
    if has_sources {
        if let Some(key) = a.feed_view.remove.clone() {
            confirm_remove(a, ui, &key, actions);
            ui.add_space(page_kit::GAP - ui.spacing().item_spacing.y);
        }
        filter_bar(a, ui, actions);
        ui.add_space(10.);
    }
}

fn confirm_remove(a: &Atlas, ui: &mut egui::Ui, key: &str, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let Some(source) = a.prefs.feeds.sources.iter().find(|s| s.key() == key) else {
        actions.push(Action::KeepSource);
        return;
    };
    let tone = ui.visuals().error_fg_color;
    let visuals = ui.visuals().clone();
    let imported = source.platform == Platform::Telegram && a.feed_link.account.is_some();
    egui::Frame::new()
        .fill(theme::tint(visuals.window_fill, tone, 0.08))
        .stroke(Stroke::new(
            1_f32,
            theme::tint(visuals.window_stroke.color, tone, 0.35),
        ))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let mut text = if en {
                    format!(
                        "Unfollow “{}”? Its saved posts are removed from this computer.",
                        source.name()
                    )
                } else {
                    format!(
                        "‘{}’ 구독을 해제할까요? 이 컴퓨터에 받아 둔 글도 지워집니다.",
                        source.name()
                    )
                };
                if imported {
                    text += t(
                        en,
                        " 텔레그램 계정에서 다시 불러오지 않습니다.",
                        " It will not come back from the Telegram account.",
                    );
                }
                ui.label(text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t(en, "취소", "Cancel")).clicked() {
                        actions.push(Action::KeepSource);
                    }
                    let remove = ui.add(egui::Button::new(
                        RichText::new(t(en, "구독 해제", "Unfollow")).color(tone),
                    ));
                    crate::ui_audit::mark_scrolled(
                        ui,
                        &remove,
                        t(en, "구독 해제", "Unfollow"),
                        "button",
                    );
                    if remove.clicked() {
                        actions.push(Action::Remove(key.to_owned()));
                    }
                });
            });
        });
}

/// One tab per topic that has sources under the platform filter, with its count.
fn topic_tabs(a: &Atlas, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let prefs = &a.prefs.feeds;
    let mut counts = [0_usize; Topic::ALL.len()];
    let mut total = 0;
    for source in prefs
        .sources
        .iter()
        .filter(|s| matches_filter(s, prefs.filter))
    {
        total += 1;
        if let Some(slot) = Topic::ALL
            .iter()
            .position(|topic| *topic == topic_of(source))
        {
            counts[slot] += 1;
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        let all = page_kit::tab_pill(ui, t(en, "전체", "All"), total, prefs.topic.is_none())
            .on_hover_text(t(
                en,
                "분류는 블로그 · 채널 이름과 최근 글의 제목 · 게시판 · 태그를 보고 이 PC에서 자동으로 붙습니다. 구독을 오른쪽 클릭해 바꿀 수 있습니다.",
                "Topics come from each source's name and the titles, boards and tags of its recent posts, judged on this computer. Right-click a source to change it.",
            ));
        if all.clicked() {
            actions.push(Action::Topic(None));
        }
        for (topic, count) in Topic::ALL.into_iter().zip(counts) {
            let on = prefs.topic == Some(topic);
            if count == 0 && !on {
                continue;
            }
            if page_kit::tab_pill(ui, topic.label(en), count, on).clicked() {
                actions.push(Action::Topic(Some(topic)));
            }
        }
    });
}

fn filter_bar(a: &Atlas, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let sources = &a.prefs.feeds.sources;
    let count = |platform: Option<Platform>| {
        sources
            .iter()
            .filter(|s| platform.is_none_or(|p| s.platform == p))
            .count()
    };
    let labels = [
        format!("{} {}", t(en, "전체", "All"), count(None)),
        format!(
            "{} {}",
            t(en, "텔레그램 채널", "Telegram"),
            count(Some(Platform::Telegram))
        ),
        format!(
            "{} {}",
            t(en, "네이버 블로그", "Naver blogs"),
            count(Some(Platform::Naver))
        ),
    ];
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    ui.horizontal(|ui| {
        if let Some(chosen) = page_kit::segmented(ui, &labels, a.prefs.feeds.filter.min(2)) {
            actions.push(Action::Filter(chosen));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Keep clear of the floating scroll bar.
            ui.add_space(8.);
            if !a.feeds.loading.is_empty() {
                // Hundreds of sources take a while: say how far the check has come.
                let round = a.feeds.round.max(a.feeds.loading.len());
                let done = round - a.feeds.loading.len();
                ui.weak(if round > 1 {
                    if en {
                        format!("Checking for posts… {done}/{round}")
                    } else {
                        format!("새 글 확인 중… {done}/{round}")
                    }
                } else {
                    t(en, "새 글 확인 중…", "Checking for posts…").to_owned()
                });
                ui.spinner();
            } else if let Some(time) = a
                .prefs
                .feeds
                .sources
                .iter()
                .filter_map(|s| a.feeds.feeds.get(&s.key())?.fetched)
                .max()
            {
                ui.weak(if en {
                    format!("Checked {}", ago(time, en))
                } else {
                    format!("{} 확인", ago(time, en))
                })
                .on_hover_text(t(
                    en,
                    "앱이 열려 있는 동안 30분마다 새 글을 확인합니다.",
                    "New posts are checked every 30 minutes while the app is open.",
                ));
            }
        });
    });
    ui.add_space(8.);
    topic_tabs(a, ui, actions);
}

/// Followed sources before the list gets a search box of its own.
const FIND_FROM: usize = 12;
/// Past this many sources the wide list starts with its topics folded.
const OPEN_ROWS: usize = 40;

/// The shelves above the subscriptions, each with its new posts: those with something in them.
fn shelves(a: &Atlas) -> Vec<(Section, usize)> {
    let prefs = &a.prefs.feeds;
    let mut out = Vec::new();
    if !a.feed_view.mentions.names.stocks.is_empty() {
        out.push((Section::Mine, new_mentions(a)));
    }
    out.push((Section::Saved, 0));
    if prefs.sources.iter().any(|source| source.pinned) {
        let unread = prefs
            .sources
            .iter()
            .filter(|s| s.pinned && visible(s, prefs.filter, prefs.topic))
            .map(|s| new_posts(a, s))
            .sum();
        out.push((Section::Pinned, unread));
    }
    out
}

fn shelf_hint(section: Section, en: bool) -> &'static str {
    match section {
        Section::Mine => t(
            en,
            "관심 · 보유 종목의 이름이나 종목 코드가 나온 글입니다. 이 PC에서 찾습니다.",
            "Posts naming a stock on your watchlist or holdings, found on this computer.",
        ),
        Section::Saved => t(
            en,
            "책갈피를 누른 글입니다. 구독을 해제해도 남습니다.",
            "Posts you bookmarked. They stay even after unfollowing.",
        ),
        _ => t(
            en,
            "즐겨찾기한 구독의 글만 봅니다.",
            "Posts of your favourite sources only.",
        ),
    }
}

fn sources_panel(a: &Atlas, ui: &mut egui::Ui, own: bool, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let filter = a.prefs.feeds.filter;
    let topic = a.prefs.feeds.topic;
    let view = &a.feed_view;
    let mut visible: Vec<&Source> = a
        .prefs
        .feeds
        .sources
        .iter()
        .filter(|s| visible(s, filter, topic))
        .collect();
    match a.prefs.feeds.order {
        1 => visible.sort_by_cached_key(|s| std::cmp::Reverse(new_posts(a, s))),
        2 => visible.sort_by_cached_key(|s| s.name().to_lowercase()),
        _ => {}
    }
    let count = visible.len().to_string();
    let troubles = troubled(a).len();
    let mut menu_actions = Vec::new();
    page_kit::list(
        ui,
        t(en, "구독", "Following"),
        Some(&count),
        |ui| {
            let menu = ui.menu_button("⋯", |ui| {
                list_menu(
                    ui,
                    en,
                    topic.is_none(),
                    a.prefs.feeds.order,
                    &mut menu_actions,
                );
            });
            crate::ui_audit::mark_scrolled(
                ui,
                &menu.response,
                t(en, "구독 목록 메뉴", "Subscription menu"),
                "button",
            );
        },
        |ui| {
            ui.add_space(4.);
            let unread: usize = visible.iter().map(|s| new_posts(a, s)).sum();
            let all = match (topic, filter) {
                (Some(topic), _) => {
                    if en {
                        format!("All in {}", topic.label(en))
                    } else {
                        format!("{} 전체 글", topic.label(en))
                    }
                }
                (None, 1) => t(en, "모든 채널의 글", "All channel posts").to_owned(),
                (None, 2) => t(en, "모든 블로그의 글", "All blog posts").to_owned(),
                (None, _) => t(en, "모든 글", "All posts").to_owned(),
            };
            let health = view.health;
            let top = a.prefs.feeds.selected.is_none() && !health;
            if source_row(
                ui,
                None,
                &all,
                "",
                top && view.section == Section::All,
                unread,
                None,
                false,
            )
            .clicked()
            {
                actions.push(Action::Select(None));
            }
            for (section, unread) in shelves(a) {
                let on = top && view.section == section;
                let row = shelf_row(ui, section, section.label(en), on, unread);
                let kept = a.prefs.feeds.saved.len();
                if section == Section::Saved && kept > 0 {
                    ui.painter().text(
                        row.rect.right_center() - vec2(8., 0.),
                        egui::Align2::RIGHT_CENTER,
                        kept,
                        egui::FontId::proportional(12.),
                        ui.visuals().weak_text_color(),
                    );
                }
                if row.on_hover_text(shelf_hint(section, en)).clicked() {
                    actions.push(Action::Section(section));
                }
            }
            if troubles > 0 || health {
                let label = if en {
                    format!("To look after · {troubles}")
                } else {
                    format!("확인이 필요한 구독 · {troubles}")
                };
                // No error dot: blogs that are only quiet are not a fault.
                let row = source_row(ui, None, &label, "", health, 0, None, false);
                // The same name as the narrow window's chip, whatever the count.
                crate::ui_audit::mark_scrolled(
                    ui,
                    &row,
                    t(en, "확인이 필요한 구독", "Sources to look after"),
                    "navigation_button",
                );
                let row = row.on_hover_text(t(
                    en,
                    "글을 받지 못했거나, 글이 없거나, 오래 쉬는 구독을 모아 정리합니다.",
                    "Sources that fail, have no posts or are long quiet, to tidy up.",
                ));
                if row.clicked() {
                    actions.push(Action::Health(!health));
                }
            }
            let finding = find_box(a, ui, visible.len(), actions);
            let salt = own.then(|| egui::Id::new(("feeds-sources", view.visit, filter, &finding)));
            rows(ui, salt, |ui| {
                if visible.is_empty() {
                    ui.add_space(6.);
                    ui.weak(if topic.is_some() {
                        t(
                            en,
                            "이 분류에 구독이 없습니다.",
                            "Nothing followed under this topic.",
                        )
                    } else {
                        t(
                            en,
                            "이 종류의 구독이 없습니다.",
                            "Nothing followed here yet.",
                        )
                    });
                    return;
                }
                // Sources found by name, or those of one topic, need no headings.
                if !finding.is_empty() || topic.is_some() {
                    let found: Vec<&Source> = visible
                        .into_iter()
                        .filter(|source| named(source, &finding))
                        .collect();
                    if found.is_empty() {
                        ui.add_space(6.);
                        ui.weak(t(
                            en,
                            "이름이나 주소가 맞는 구독이 없습니다.",
                            "No source has that name or address.",
                        ));
                    }
                    for source in found {
                        page_kit::rule(ui);
                        source_entry(a, ui, source, actions);
                    }
                    return;
                }
                let pinned: Vec<&Source> = visible.iter().copied().filter(|s| s.pinned).collect();
                if !pinned.is_empty() {
                    ui.add_space(8.);
                    let unread = pinned.iter().map(|s| new_posts(a, s)).sum();
                    let label = t(en, "즐겨찾기한 구독", "Favourite sources");
                    if group_header(ui, label, pinned.len(), unread, view.pinned_folded).clicked() {
                        actions.push(Action::FoldPinned);
                    }
                    if !view.pinned_folded {
                        for source in pinned {
                            page_kit::rule(ui);
                            source_entry(a, ui, source, actions);
                        }
                    }
                }
                // With every topic shown, each topic's sources sit under its own heading.
                let many = many_sources(a);
                for (group, members) in topic_groups(&visible) {
                    let folded = view.folded.contains(&group) != many;
                    ui.add_space(8.);
                    if topic_heading(a, ui, group, &members, folded, actions) {
                        continue;
                    }
                    for source in members {
                        page_kit::rule(ui);
                        source_entry(a, ui, source, actions);
                    }
                }
            });
        },
    );
    actions.extend(menu_actions);
}

/// Whether there are so many sources that the wide list starts folded.
fn many_sources(a: &Atlas) -> bool {
    a.prefs.feeds.sources.len() > OPEN_ROWS
}

/// Whether a source's name or address holds the words typed over the list.
fn named(source: &Source, words: &str) -> bool {
    let (name, address) = (source.name().to_lowercase(), source.address());
    words
        .to_lowercase()
        .split_whitespace()
        .all(|word| name.contains(word) || address.contains(word))
}

/// The box that finds a source among many. Returns what is typed in it.
fn find_box(a: &Atlas, ui: &mut egui::Ui, count: usize, actions: &mut Vec<Action>) -> String {
    let mut words = a.feed_view.find_source.clone();
    if count <= FIND_FROM && words.is_empty() {
        return words;
    }
    ui.add_space(6.);
    ui.horizontal(|ui| {
        let hint = t(a.prefs.english, "구독 찾기", "Find a source");
        let id = egui::Id::new("feed-source-search");
        let field = page_kit::search(ui, &mut words, hint, id, 24.);
        crate::ui_audit::mark_scrolled(ui, &field, "feed-source-search", "text_input");
        if field.changed() {
            actions.push(Action::FindSource(words.clone()));
        }
    });
    words.trim().to_owned()
}

/// One of the shelves over the subscriptions, with its own mark.
fn shelf_row(
    ui: &mut egui::Ui,
    section: Section,
    name: &str,
    selected: bool,
    unread: usize,
) -> egui::Response {
    let row = source_row(ui, None, name, "", selected, unread, None, false);
    let center = pos2(row.rect.left() + 19., row.rect.center().y);
    let visuals = ui.visuals();
    let ink = if selected {
        visuals.hyperlink_color
    } else {
        visuals.weak_text_color()
    };
    shelf_mark(ui.painter(), section, center, ink);
    row
}

/// A bookmark, a star or a rising line, painted: the bundled fonts draw them unevenly.
fn shelf_mark(painter: &egui::Painter, section: Section, center: egui::Pos2, ink: egui::Color32) {
    let stroke = Stroke::new(1.5_f32, ink);
    match section {
        Section::Saved => bookmark(painter, center, 6., ink, false),
        Section::Pinned => star(painter, center, 7., ink, false),
        _ => {
            painter.line(
                vec![
                    center + vec2(-7., 4.),
                    center + vec2(-2., -1.),
                    center + vec2(1.5, 2.),
                    center + vec2(7., -4.),
                ],
                stroke,
            );
        }
    }
}

fn bookmark(
    painter: &egui::Painter,
    center: egui::Pos2,
    half: f32,
    ink: egui::Color32,
    full: bool,
) {
    let wide = half * 0.75;
    let corner = |x: f32, y: f32| center + vec2(x * wide, y * half);
    if full {
        for side in [-1., 1.] {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    corner(0., -1.),
                    corner(side, -1.),
                    corner(side, 1.),
                    corner(0., 0.35),
                ],
                ink,
                Stroke::NONE,
            ));
        }
    }
    painter.add(egui::Shape::closed_line(
        vec![
            corner(-1., -1.),
            corner(1., -1.),
            corner(1., 1.),
            corner(0., 0.35),
            corner(-1., 1.),
        ],
        Stroke::new(1.4_f32, ink),
    ));
}

fn star(painter: &egui::Painter, center: egui::Pos2, size: f32, ink: egui::Color32, full: bool) {
    let point = |index: usize| {
        let angle = std::f32::consts::PI * (index as f32 / 5. - 0.5);
        let reach = if index.is_multiple_of(2) {
            size
        } else {
            size * 0.45
        };
        center + vec2(angle.cos(), angle.sin()) * reach
    };
    if full {
        // Five points and the middle, each convex.
        for tip in 0..5 {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    center,
                    point((tip * 2 + 9) % 10),
                    point(tip * 2),
                    point(tip * 2 + 1),
                ],
                ink,
                Stroke::NONE,
            ));
        }
    }
    painter.add(egui::Shape::closed_line(
        (0..10).map(point).collect(),
        Stroke::new(1.3_f32, ink),
    ));
}

/// The subscription list's menu: save it as a file, fold or unfold every topic.
fn list_menu(ui: &mut egui::Ui, en: bool, grouped: bool, order: u32, actions: &mut Vec<Action>) {
    ui.set_min_width(200.);
    for (index, label) in [
        t(en, "추가한 순서로", "In the order added"),
        t(en, "새 글 많은 순으로", "Most new posts first"),
        t(en, "이름순으로", "By name"),
    ]
    .into_iter()
    .enumerate()
    {
        let index = index as u32;
        let item = ui.selectable_label(order == index, label);
        crate::ui_audit::mark_scrolled(ui, &item, label, "menu_item");
        if item.clicked() {
            actions.push(Action::Arrange(index));
            ui.close_menu();
        }
    }
    ui.separator();
    let export = t(en, "구독 목록 파일로 저장…", "Save the list as a file…");
    let item = ui.button(export).on_hover_text(t(
        en,
        "분류,주소,이름 CSV로 저장합니다. 구독 추가의 파일 불러오기로 다른 PC에서도 같은 분류로 구독할 수 있습니다.",
        "Saves topic,address,name lines as CSV; From a file in Follow reads it back with the same topics.",
    ));
    crate::ui_audit::mark_scrolled(ui, &item, export, "menu_item");
    if item.clicked() {
        actions.push(Action::Export);
        ui.close_menu();
    }
    if grouped {
        ui.separator();
        if ui
            .button(t(en, "분류 묶음 모두 접기", "Fold every topic"))
            .clicked()
        {
            actions.push(Action::FoldAll(true));
            ui.close_menu();
        }
        if ui
            .button(t(en, "분류 묶음 모두 펼치기", "Unfold every topic"))
            .clicked()
        {
            actions.push(Action::FoldAll(false));
            ui.close_menu();
        }
    }
}

/// Sources grouped by topic, in the order of the topic tabs; topics without any are left out.
fn topic_groups<'s>(sources: &[&'s Source]) -> Vec<(Topic, Vec<&'s Source>)> {
    let mut groups: Vec<(Topic, Vec<&Source>)> = Topic::ALL
        .into_iter()
        .map(|topic| (topic, Vec::new()))
        .collect();
    for source in sources {
        if let Some((_, members)) = groups
            .iter_mut()
            .find(|(topic, _)| *topic == topic_of(source))
        {
            members.push(source);
        }
    }
    groups.retain(|(_, members)| !members.is_empty());
    groups
}

/// A topic's heading over its sources: folds them on a click, and offers the topic's tab on a
/// right click. Returns whether the sources stay folded.
fn topic_heading(
    a: &Atlas,
    ui: &mut egui::Ui,
    group: Topic,
    members: &[&Source],
    folded: bool,
    actions: &mut Vec<Action>,
) -> bool {
    let en = a.prefs.english;
    let unread = members.iter().map(|s| new_posts(a, s)).sum();
    let header = group_header(ui, group.label(en), members.len(), unread, folded).on_hover_text(t(
        en,
        "눌러서 접고 펼칩니다. 이 분류의 글만 보려면 위 분류 탭이나 오른쪽 클릭 메뉴를 쓰세요.",
        "Click to fold or unfold. To read only this topic, use its tab above or the right-click menu.",
    ));
    if header.clicked() {
        actions.push(Action::Fold(group));
    }
    header.context_menu(|ui| {
        if ui
            .button(t(en, "이 분류만 보기", "Show only this topic"))
            .clicked()
        {
            actions.push(Action::Topic(Some(group)));
            ui.close_menu();
        }
    });
    folded
}

/// One source in the wide source list.
fn source_entry(a: &Atlas, ui: &mut egui::Ui, source: &Source, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let key = source.key();
    let selected = a.prefs.feeds.selected.as_deref() == Some(key.as_str());
    let response = source_row(
        ui,
        Some(source),
        source.name(),
        &source.address(),
        selected,
        new_posts(a, source),
        a.feeds.errors.get(&key).copied(),
        a.feeds.loading.contains(&key),
    );
    if response.clicked() {
        actions.push(Action::Select(Some(key)));
    }
    response.context_menu(|ui| source_menu(ui, source, en, actions));
}

/// A topic's heading in the source list, with how many sources and new posts it holds.
fn group_header(
    ui: &mut egui::Ui,
    label: &str,
    count: usize,
    unread: usize,
    folded: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, !folded, label)
    });
    crate::ui_audit::mark_scrolled(ui, &response, &format!("{label} 묶음"), "button");
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(
            rect.expand2(vec2(6., 0.)),
            7.,
            theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045),
        );
    }
    // A painted arrow: the bundled fonts lack the small triangles.
    let center = pos2(rect.left() + 9., rect.center().y);
    let arrow = if folded {
        vec![
            center + vec2(-2.5, -4.5),
            center + vec2(3.5, 0.),
            center + vec2(-2.5, 4.5),
        ]
    } else {
        vec![
            center + vec2(-4.5, -2.5),
            center + vec2(4.5, -2.5),
            center + vec2(0., 3.5),
        ]
    };
    painter.add(egui::Shape::convex_polygon(
        arrow,
        visuals.weak_text_color(),
        Stroke::NONE,
    ));
    let name = painter.layout_no_wrap(
        label.to_owned(),
        theme::title_font(13.),
        visuals.strong_text_color(),
    );
    let left = pos2(rect.left() + 22., rect.center().y - name.size().y / 2.);
    let after = left.x + name.size().x + 6.;
    painter.galley(left, name, visuals.strong_text_color());
    let number = painter.layout_no_wrap(
        count.to_string(),
        egui::FontId::proportional(12.),
        visuals.weak_text_color(),
    );
    painter.galley(
        pos2(after, rect.center().y - number.size().y / 2.),
        number,
        visuals.weak_text_color(),
    );
    if unread > 0 {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(4., 0.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        badge(&mut child, unread);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn source_menu(ui: &mut egui::Ui, source: &Source, en: bool, actions: &mut Vec<Action>) {
    if ui
        .button(match source.platform {
            Platform::Telegram => t(en, "텔레그램에서 채널 열기", "Open channel on the web"),
            Platform::Naver => t(en, "브라우저에서 블로그 열기", "Open blog in browser"),
        })
        .clicked()
    {
        actions.push(Action::Url(source.home()));
        ui.close_menu();
    }
    let label = if en {
        format!("Topic: {}", topic_of(source).label(en))
    } else {
        format!("분류: {}", topic_of(source).label(en))
    };
    ui.menu_button(label, |ui| topic_choices(ui, source, en, actions));
    let pin = if source.pinned {
        t(en, "즐겨찾기에서 빼기", "Remove from favourites")
    } else {
        t(en, "즐겨찾기에 추가", "Add to favourites")
    };
    let item = ui.button(pin);
    crate::ui_audit::mark_scrolled(ui, &item, pin, "menu_item");
    if item.clicked() {
        actions.push(Action::Pin(source.key()));
        ui.close_menu();
    }
    if ui.button(t(en, "구독 해제…", "Unfollow…")).clicked() {
        actions.push(Action::AskRemove(source.key()));
        ui.close_menu();
    }
}

/// The topics to file a source under, and the way back to automatic judging.
fn topic_choices(ui: &mut egui::Ui, source: &Source, en: bool, actions: &mut Vec<Action>) {
    ui.set_min_width(220.);
    let current = topic_of(source);
    for topic in Topic::ALL {
        let item = ui.selectable_label(current == topic, topic.label(en));
        crate::ui_audit::mark_scrolled(ui, &item, topic.label(en), "menu_item");
        if item.clicked() {
            actions.push(Action::SetTopic(source.key(), topic));
            ui.close_menu();
        }
    }
    ui.separator();
    let label = t(en, "자동 분류로 되돌리기", "Back to automatic");
    let reset = ui.add_enabled(source.chosen, egui::Button::new(label));
    crate::ui_audit::mark_scrolled(ui, &reset, label, "button");
    if reset.clicked() {
        actions.push(Action::AutoTopic(source.key()));
        ui.close_menu();
    }
    ui.add(
        egui::Label::new(
            RichText::new(if source.chosen {
                t(
                    en,
                    "직접 정한 분류입니다. 자동 분류가 바꾸지 않습니다.",
                    "Chosen by you: automatic judging leaves it alone.",
                )
            } else {
                t(
                    en,
                    "이름과 최근 글을 보고 자동으로 붙인 분류입니다.",
                    "Judged from the name and recent posts.",
                )
            })
            .small()
            .color(ui.visuals().weak_text_color()),
        )
        .wrap(),
    );
}

/// One entry of the source list. The whole row is clickable.
#[allow(clippy::too_many_arguments)]
fn source_row(
    ui: &mut egui::Ui,
    source: Option<&Source>,
    name: &str,
    address: &str,
    selected: bool,
    unread: usize,
    error: Option<Failure>,
    loading: bool,
) -> egui::Response {
    let height = if address.is_empty() { 34. } else { 46. };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    // Hundreds of sources: rows scrolled out of view only keep their place.
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    let band = rect.expand2(vec2(6., 1.));
    if selected {
        painter.rect_filled(band, 7., visuals.selection.bg_fill.gamma_multiply(0.55));
        painter.rect_filled(
            Rect::from_min_size(
                band.left_top() + vec2(0., 8.),
                vec2(3., band.height() - 16.),
            ),
            1.5,
            visuals.hyperlink_color,
        );
    } else if ui.rect_contains_pointer(band) {
        painter.rect_filled(
            band,
            7.,
            theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045),
        );
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(4., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 10.;
    match source {
        Some(source) => tile(&mut child, source, 30.),
        // The shelves put their own mark here.
        None if Section::shelf(name) => {
            child.allocate_exact_size(vec2(30., 22.), Sense::hover());
        }
        None => {
            let (dot, _) = child.allocate_exact_size(vec2(30., 22.), Sense::hover());
            let ink = visuals.weak_text_color();
            for row in 0..3 {
                let y = dot.top() + 5. + row as f32 * 6.;
                child.painter().hline(
                    dot.left() + 7.0..=dot.right() - 7.,
                    y,
                    Stroke::new(1.5_f32, ink),
                );
            }
        }
    }
    let right = 44.;
    let width = (child.available_width() - right).max(40.);
    child.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 1.;
        ui.add_space(if address.is_empty() { 8. } else { 5. });
        let ink = if selected {
            visuals.strong_text_color()
        } else {
            visuals.text_color()
        };
        // Labels stay unselectable so a click anywhere on the row selects the source.
        ui.add(
            egui::Label::new(theme::headline(name, 14.).color(ink))
                .selectable(false)
                .truncate(),
        );
        if !address.is_empty() {
            ui.add(
                egui::Label::new(
                    RichText::new(address)
                        .small()
                        .color(visuals.weak_text_color()),
                )
                .selectable(false)
                .truncate(),
            );
        }
    });
    child.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if loading {
            ui.spinner();
        } else if error.is_some() {
            let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 4., visuals.error_fg_color);
        } else if unread > 0 {
            badge(ui, unread);
        }
    });
    crate::ui_audit::mark_scrolled(ui, &response, name, "navigation_button");
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Chips shown in a narrow window before the rest are summed up.
const CHIPS: usize = 40;
/// Up to this many sources, a narrow window lists every one; past it, those of a topic, those
/// found by name, and the one picked.
const OPEN_CHIPS: usize = 12;

/// Narrow windows: the sources become a wrapping row of chips.
fn source_chips(a: &Atlas, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let filter = a.prefs.feeds.filter;
    let topic = a.prefs.feeds.topic;
    let selected = a.prefs.feeds.selected.as_deref();
    let shown: Vec<&Source> = a
        .prefs
        .feeds
        .sources
        .iter()
        .filter(|s| visible(s, filter, topic))
        .collect();
    let chip = |ui: &mut egui::Ui, source: &Source, actions: &mut Vec<Action>| {
        let key = source.key();
        let unread = new_posts(a, source);
        let label = if unread > 0 {
            format!("{} · {unread}", source.name())
        } else {
            source.name().to_owned()
        };
        let chip = ui.selectable_label(selected == Some(key.as_str()), label.as_str());
        crate::ui_audit::mark_scrolled(ui, &chip, source.name(), "tab");
        if chip.clicked() {
            actions.push(Action::Select(Some(key)));
        }
        chip.context_menu(|ui| source_menu(ui, source, en, actions));
    };
    // The picked source stays among the chips even past the limit.
    let mut drawn = 0;
    let mut room = |source: &Source| {
        let on = selected == Some(source.key().as_str());
        let fits = drawn < CHIPS || on;
        if fits {
            drawn += 1;
        }
        fits
    };
    let mut left_out = 0;
    let health = a.feed_view.health;
    let troubles = troubled(a).len();
    ui.horizontal_wrapped(|ui| {
        let section = a.feed_view.section;
        let top = selected.is_none() && !health;
        let all = ui.selectable_label(
            top && section == Section::All,
            t(en, "모든 글", "All posts"),
        );
        crate::ui_audit::mark_scrolled(ui, &all, t(en, "모든 글", "All posts"), "tab");
        if all.clicked() {
            actions.push(Action::Select(None));
        }
        for (shelf, unread) in shelves(a) {
            let count = if shelf == Section::Saved {
                a.prefs.feeds.saved.len()
            } else {
                unread
            };
            let label = if count > 0 {
                format!("{} · {count}", shelf.label(en))
            } else {
                shelf.label(en).to_owned()
            };
            let chip = ui
                .selectable_label(top && section == shelf, label)
                .on_hover_text(shelf_hint(shelf, en));
            crate::ui_audit::mark_scrolled(ui, &chip, shelf.label(en), "tab");
            if chip.clicked() {
                actions.push(Action::Section(shelf));
            }
        }
        if troubles > 0 || health {
            let label = if en {
                format!("To look after · {troubles}")
            } else {
                format!("확인 필요 · {troubles}")
            };
            let chip = ui.selectable_label(health, label);
            crate::ui_audit::mark_scrolled(
                ui,
                &chip,
                t(en, "확인이 필요한 구독", "Sources to look after"),
                "tab",
            );
            if chip.clicked() {
                actions.push(Action::Health(!health));
            }
        }
    });
    let finding = find_box(a, ui, shown.len(), actions);
    // Many sources of every topic stay behind the topic tabs and the search box, so the posts
    // start near the top.
    // The shelves gather posts of every source, so their lists come without the sources.
    let shelf = a.feed_view.section != Section::All && selected.is_none();
    if !finding.is_empty()
        || !shelf && (topic.is_some() || selected.is_some() || shown.len() <= OPEN_CHIPS)
    {
        let every = finding.is_empty() && topic.is_none() && shown.len() > OPEN_CHIPS;
        ui.horizontal_wrapped(|ui| {
            for source in shown.iter().filter(|source| named(source, &finding)) {
                if every && selected != Some(source.key().as_str()) {
                    continue;
                }
                if room(source) {
                    chip(ui, source, actions);
                } else {
                    left_out += 1;
                }
            }
        });
    }
    if left_out > 0 {
        ui.weak(if en {
            format!("and {left_out} more · pick a topic above")
        } else {
            format!("외 {left_out}곳 · 위에서 분류를 고르세요")
        });
    }
}

/// The post list, or the sources to look after. `own` names the scroll area its rows get
/// when the panel keeps to the window's height.
fn content(a: &Atlas, ui: &mut egui::Ui, own: Option<egui::Id>, actions: &mut Vec<Action>) {
    if a.feed_view.health {
        health(a, ui, own, actions);
    } else {
        posts(a, ui, own, actions);
    }
}

/// Sources that may need looking after, by trouble: unfollow a whole group after one
/// confirmation, or each on its own. Failed downloads are only retried, as they often pass.
fn health(a: &Atlas, ui: &mut egui::Ui, own: Option<egui::Id>, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let found = troubled(a);
    let count = found.len().to_string();
    let mut close = false;
    page_kit::list(
        ui,
        t(en, "확인이 필요한 구독", "Sources to look after"),
        Some(&count),
        |ui| {
            let back = ui
                .button(t(en, "‹ 글 목록", "‹ Posts"))
                .on_hover_text("Esc");
            crate::ui_audit::mark_scrolled(ui, &back, t(en, "글 목록", "Posts"), "button");
            close = back.clicked();
        },
        |ui| {
            weak_note(
                ui,
                t(
                    en,
                    "글을 받지 못했거나, 올라온 글이 없거나, 6개월 넘게 새 글이 없는 구독입니다. 구독을 해제하면 이 컴퓨터에 받아 둔 글만 지워지고 블로그 · 채널에는 아무 일도 생기지 않습니다.",
                    "Sources that could not be read, have no posts, or have been quiet for six months. Unfollowing only removes the posts kept on this computer; nothing happens to the blog or channel.",
                ),
            );
            ui.add_space(6.);
            if found.is_empty() {
                ui.add_space(6.);
                ui.weak(t(
                    en,
                    "정리할 구독이 없습니다.",
                    "Nothing needs looking after.",
                ));
                ui.add_space(6.);
                return;
            }
            rows(ui, own, |ui| {
                for trouble in Trouble::ALL {
                    let members: Vec<&Source> = found
                        .iter()
                        .filter(|(kind, _)| *kind == trouble)
                        .map(|(_, source)| *source)
                        .collect();
                    if members.is_empty() {
                        continue;
                    }
                    ui.add_space(10.);
                    trouble_heading(a, ui, trouble, members.len(), actions);
                    for source in members {
                        page_kit::rule(ui);
                        trouble_row(a, ui, source, actions);
                    }
                }
            });
        },
    );
    if close {
        actions.push(Action::Health(false));
    }
}

/// A trouble's heading: its name and count, then what can be done for all of them.
fn trouble_heading(
    a: &Atlas,
    ui: &mut egui::Ui,
    trouble: Trouble,
    count: usize,
    actions: &mut Vec<Action>,
) {
    let en = a.prefs.english;
    let asking = a.feed_view.drop == Some(trouble);
    ui.horizontal_wrapped(|ui| {
        let tone = match trouble {
            Trouble::Network | Trouble::Quiet => ui.visuals().warn_fg_color,
            Trouble::Missing | Trouble::Empty => ui.visuals().error_fg_color,
        };
        page_kit::status(ui, trouble.label(en), tone);
        ui.weak(if en {
            format!("{count}")
        } else {
            format!("{count}곳")
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(2.);
            if trouble == Trouble::Network {
                let retry = ui.button(t(en, "다시 시도", "Retry"));
                crate::ui_audit::mark_scrolled(ui, &retry, t(en, "다시 시도", "Retry"), "button");
                if retry.clicked() {
                    actions.push(Action::Refresh);
                }
                return;
            }
            if asking {
                if ui.button(t(en, "취소", "Cancel")).clicked() {
                    actions.push(Action::AskDrop(None));
                }
                let tone = ui.visuals().error_fg_color;
                let label = if en {
                    format!("Unfollow {count}")
                } else {
                    format!("{count}곳 구독 해제")
                };
                let confirm = ui.add(egui::Button::new(RichText::new(label).color(tone)));
                crate::ui_audit::mark_scrolled(
                    ui,
                    &confirm,
                    t(en, "모두 구독 해제 확인", "Confirm unfollow all"),
                    "button",
                );
                if confirm.clicked() {
                    actions.push(Action::Drop(trouble));
                }
                ui.weak(t(en, "정말 해제할까요?", "Unfollow them all?"));
            } else {
                let label = t(en, "모두 구독 해제…", "Unfollow all…");
                let ask = ui.button(label);
                crate::ui_audit::mark_scrolled(ui, &ask, label, "button");
                if ask.clicked() {
                    actions.push(Action::AskDrop(Some(trouble)));
                }
            }
        });
    });
}

/// One source in the list of troubles: its name opens its posts, and it can be unfollowed alone.
fn trouble_row(a: &Atlas, ui: &mut egui::Ui, source: &Source, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let key = source.key();
    let feed = a.feeds.feeds.get(&key);
    let mut line = source.address();
    if let Some(time) = feed.and_then(|feed| feed.posts.iter().filter_map(|p| p.time).max()) {
        line.push_str(&if en {
            format!(" · last post {}", ago(time, en))
        } else {
            format!(" · 마지막 글 {}", ago(time, en))
        });
    }
    page_kit::row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        tile(ui, source, 26.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            let name = ui
                .add(
                    egui::Label::new(theme::headline(source.name(), 14.))
                        .truncate()
                        .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(t(en, "이 구독의 글 보기", "Show this source's posts"));
            crate::ui_audit::mark_scrolled(ui, &name, source.name(), "link");
            if name.clicked() {
                actions.push(Action::Select(Some(key.clone())));
            }
            ui.add(
                egui::Label::new(
                    RichText::new(line)
                        .small()
                        .color(ui.visuals().weak_text_color()),
                )
                .truncate(),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(2.);
            if ui.small_button(t(en, "구독 해제…", "Unfollow…")).clicked() {
                actions.push(Action::AskRemove(key.clone()));
            }
            if ui.small_button(t(en, "열기 ↗", "Open ↗")).clicked() {
                actions.push(Action::Url(source.home()));
            }
        });
    });
}

/// The name of the list on screen, for its title.
fn list_title(a: &Atlas, selected: Option<&Source>, en: bool) -> String {
    if let Some(source) = selected {
        return source.name().to_owned();
    }
    let section = a.feed_view.section;
    match (section, a.prefs.feeds.topic) {
        (Section::All, Some(topic)) if en => format!("Latest in {}", topic.label(en)),
        (Section::All, Some(topic)) => format!("{} 최근 글", topic.label(en)),
        (Section::All, None) => match a.prefs.feeds.filter {
            1 => t(en, "텔레그램 채널의 최근 글", "Latest from channels"),
            2 => t(en, "네이버 블로그의 최근 글", "Latest from blogs"),
            _ => t(en, "최근 글", "Latest posts"),
        }
        .to_owned(),
        (_, Some(topic)) => format!("{} · {}", section.label(en), topic.label(en)),
        (Section::Pinned, None) => t(en, "즐겨찾기 구독의 글", "Latest from favourites").to_owned(),
        (_, None) => section.label(en).to_owned(),
    }
}

/// Why the list is empty: a short title and what to do about it.
fn nothing(a: &Atlas, ui: &mut egui::Ui, sources: &[&Source], actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let query = a.feed_view.query.trim();
    let section = a.feed_view.section;
    let loading = sources.iter().any(|s| a.feeds.loading.contains(&s.key()));
    let say = |ui: &mut egui::Ui, title: &str, note: &str| page_kit::list_empty(ui, title, note);
    if a.prefs.feeds.fresh_only && section != Section::Saved {
        let title = match (query.is_empty(), en) {
            (true, false) => "이번에 들어온 뒤로 새 글이 없습니다.".to_owned(),
            (true, true) => "Nothing new since this visit began.".to_owned(),
            (false, false) => format!("새 글 중에 ‘{query}’이(가) 들어간 글이 없습니다."),
            (false, true) => format!("No new post mentions “{query}”."),
        };
        say(ui, &title, "");
        let label = t(en, "모든 글 보기", "Show all posts");
        let all = ui.link(label);
        crate::ui_audit::mark_scrolled(ui, &all, label, "link");
        if all.clicked() {
            actions.push(Action::FreshOnly(false));
        }
    } else if !query.is_empty() {
        let title = if en {
            format!("No downloaded post mentions “{query}”.")
        } else {
            format!("‘{query}’이(가) 들어간 글이 없습니다.")
        };
        say(
            ui,
            &title,
            t(
                en,
                "받아 둔 글에서만 찾습니다.",
                "Only posts already fetched are searched.",
            ),
        );
    } else if section == Section::Saved {
        say(
            ui,
            t(
                en,
                "나중에 읽을 글이 없습니다",
                "Nothing kept to read later",
            ),
            t(
                en,
                "글 오른쪽의 책갈피를 누르거나 읽는 중에 S를 누르면 여기에 모입니다.",
                "Press the bookmark beside a post, or S while reading, to keep it here.",
            ),
        );
    } else if section == Section::Mine {
        say(
            ui,
            t(
                en,
                "내 종목이 나온 글이 없습니다",
                "No post names your stocks",
            ),
            t(
                en,
                "관심 · 보유 종목의 이름이나 종목 코드가 받아 둔 글에 나오면 여기에 모입니다.",
                "Posts that name a stock on your watchlist or holdings appear here.",
            ),
        );
    } else if loading {
        ui.add_space(10.);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak(t(en, "글을 받아 오는 중입니다…", "Fetching posts…"));
        });
    } else if sources.is_empty() && a.prefs.feeds.topic.is_some() {
        // The narrow layout has no source list to say why nothing shows.
        say(
            ui,
            t(
                en,
                "이 분류에 구독이 없습니다.",
                "Nothing followed under this topic.",
            ),
            t(
                en,
                "위에서 다른 분류나 종류를 고르세요.",
                "Pick another topic or kind above.",
            ),
        );
    } else {
        say(
            ui,
            t(en, "아직 받은 글이 없습니다", "No posts yet"),
            t(
                en,
                "새 글 확인을 누르거나 잠시 뒤에 다시 열어 보세요.",
                "Press Check now or come back later.",
            ),
        );
    }
    ui.add_space(6.);
}

/// 내 종목 글: the stocks named, most posts first, to narrow the list to one.
fn stock_tabs(a: &Atlas, ui: &mut egui::Ui, sources: &[&Source], actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let mentions = &a.feed_view.mentions;
    let mut counts = vec![0_usize; mentions.names.stocks.len()];
    let mut total = 0;
    for source in sources {
        for (_, stocks) in mentions
            .of(&source.key())
            .into_iter()
            .flat_map(|(_, hits)| hits)
        {
            total += 1;
            for stock in stocks {
                counts[usize::from(*stock)] += 1;
            }
        }
    }
    let chosen = a.feed_view.stock.as_deref();
    let mut order: Vec<usize> = (0..counts.len())
        .filter(|index| {
            counts[*index] > 0 || chosen == Some(mentions.names.stocks[*index].0.as_str())
        })
        .collect();
    if order.is_empty() {
        return;
    }
    order.sort_by_key(|index| std::cmp::Reverse(counts[*index]));
    ui.add_space(2.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        let all = t(en, "내 종목 전체", "All my stocks");
        if page_kit::tab_pill(ui, all, total, chosen.is_none()).clicked() {
            actions.push(Action::Stock(None));
        }
        for index in order {
            let (id, name) = &mentions.names.stocks[index];
            let on = chosen == Some(id.as_str());
            if page_kit::tab_pill(ui, name, counts[index], on).clicked() {
                actions.push(Action::Stock((!on).then(|| id.clone())));
            }
        }
    });
}

fn posts(a: &Atlas, ui: &mut egui::Ui, own: Option<egui::Id>, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let section = a.feed_view.section;
    let all = &a.prefs.feeds.sources;
    let selected = a
        .prefs
        .feeds
        .selected
        .as_ref()
        .and_then(|key| all.iter().find(|s| s.key() == *key));
    let sources: Vec<&Source> = shown_sources(a)
        .into_iter()
        .map(|index| &all[index])
        .collect();
    // Sorted once per change in `sort_posts`; only the rows on screen are looked up.
    let sorted = a.feed_view.order.as_ref();
    let total = sorted.map_or(0, |order| order.total);
    let title = list_title(a, selected, en);
    let count = page_kit::count(total, false, en);
    let mut picked = Vec::new();
    page_kit::list(
        ui,
        &title,
        Some(&count),
        |ui| {
            if let Some(source) = selected {
                source_tools(ui, source, en, &mut picked);
            }
        },
        |ui| {
            if let Some(source) = selected {
                let feed = a.feeds.feeds.get(&source.key());
                let about = feed.map_or("", |feed| feed.description.as_str());
                ui.weak(format!(
                    "{} · {}",
                    platform_short(source.platform, en),
                    source.address()
                ));
                if !about.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(about.lines().next().unwrap_or(""))
                                .color(ui.visuals().weak_text_color()),
                        )
                        .truncate(),
                    );
                }
            }
            if section != Section::Saved {
                failures(a, ui, selected, &sources, actions);
            }
            ui.add_space(6.);
            let unread: usize = if section == Section::Mine {
                new_mentions(a)
            } else {
                sources.iter().map(|s| new_posts(a, s)).sum()
            };
            list_tools(a, ui, unread, actions);
            if section == Section::Mine {
                stock_tabs(a, ui, &sources, actions);
            }
            ui.add_space(6.);
            let Some(order) = sorted.filter(|order| !order.entries.is_empty()) else {
                nothing(a, ui, &sources, actions);
                return;
            };
            rows(ui, own, |ui| {
                let shown = a.feed_view.shown.max(PAGE);
                let today = chrono::Local::now().date_naive();
                let look = RowLook {
                    source: selected.is_none(),
                    topic: selected.is_none() && a.prefs.feeds.topic.is_none(),
                    titles: a.prefs.feeds.titles_only,
                };
                ui.spacing_mut().item_spacing.y = 2.;
                let mut group = None;
                for (index, (source, slot, post)) in order.entries.iter().take(shown).enumerate() {
                    let found = order.sources.get(*source).zip(
                        order
                            .feeds
                            .get(*slot)
                            .and_then(|feed| feed.posts.get(*post)),
                    );
                    let Some((source, post)) = found else {
                        continue;
                    };
                    // Posts sit under 오늘 · 어제 · 최근 7일 · 이전 headings; the kept ones are
                    // in the order they were kept.
                    let day = if section == Section::Saved {
                        4
                    } else {
                        day_group(post.time, today)
                    };
                    if group != Some(day) {
                        group = Some(day);
                        if day < 4 {
                            ui.add_space(if index == 0 { 2. } else { 14. });
                            let weak = ui.visuals().weak_text_color();
                            ui.label(theme::overline(ui, day_label(day, en)).color(weak));
                            ui.add_space(2.);
                        }
                    } else {
                        page_kit::rule(ui);
                    }
                    post_row(a, ui, source, post, look, actions);
                }
                if total > shown {
                    ui.add_space(8.);
                    ui.vertical_centered(|ui| {
                        let more = ui.button(if en {
                            format!("Show more ({} left)", total - shown)
                        } else {
                            format!("이전 글 더 보기 ({}개 남음)", total - shown)
                        });
                        if more.clicked() {
                            actions.push(Action::More);
                        }
                    });
                }
            });
        },
    );
    actions.extend(picked);
}

/// What can be done with the source shown alone, right of its name.
fn source_tools(ui: &mut egui::Ui, source: &Source, en: bool, picked: &mut Vec<Action>) {
    let open = ui.button(match source.platform {
        Platform::Telegram => t(en, "채널 열기 ↗", "Open channel ↗"),
        Platform::Naver => t(en, "블로그 열기 ↗", "Open blog ↗"),
    });
    crate::ui_audit::mark_scrolled(ui, &open, t(en, "채널 열기", "Open channel"), "button");
    if open.clicked() {
        picked.push(Action::Url(source.home()));
    }
    // The topic sits next to the source's name, so it can be changed where it shows.
    let label = format!("{} ▼", topic_of(source).label(en));
    let menu = ui.menu_button(label, |ui| topic_choices(ui, source, en, picked));
    crate::ui_audit::mark_scrolled(
        ui,
        &menu.response,
        t(en, "분류 바꾸기", "Change topic"),
        "button",
    );
    menu.response.on_hover_text(if source.chosen {
        t(en, "직접 정한 분류", "Topic chosen by you")
    } else {
        t(
            en,
            "자동으로 붙인 분류 · 눌러서 바꾸기",
            "Judged automatically · click to change",
        )
    });
    let hint = if source.pinned {
        t(en, "즐겨찾기에서 빼기", "Remove from favourites")
    } else {
        t(en, "즐겨찾기에 추가", "Add to favourites")
    };
    let pin = mark_button(ui, vec2(30., 28.), source.pinned, |painter, center, ink| {
        star(painter, center, 7.5, ink, source.pinned);
    });
    crate::ui_audit::mark_scrolled(ui, &pin, hint, "button");
    if pin.on_hover_text(hint).clicked() {
        picked.push(Action::Pin(source.key()));
    }
}

/// A quiet button with a painted mark: accent while on, weak until the pointer is over it.
fn mark_button(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    on: bool,
    draw: impl FnOnce(&egui::Painter, egui::Pos2, egui::Color32),
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let visuals = ui.visuals();
    let ink = if on {
        visuals.hyperlink_color
    } else if response.hovered() || response.has_focus() {
        visuals.strong_text_color()
    } else {
        visuals.weak_text_color()
    };
    if response.hovered() || response.has_focus() {
        let fill = theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.08);
        ui.painter().rect_filled(rect, 6., fill);
    }
    draw(ui.painter(), rect.center(), ink);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Sources whose posts could not be checked. One source says so in a banner; among many it is
/// a quiet line, as a few of hundreds fail at any time.
fn failures(
    a: &Atlas,
    ui: &mut egui::Ui,
    selected: Option<&Source>,
    sources: &[&Source],
    actions: &mut Vec<Action>,
) {
    let en = a.prefs.english;
    let failed: Vec<Failure> = sources
        .iter()
        .filter_map(|s| a.feeds.errors.get(&s.key()).copied())
        .collect();
    let Some(first) = failed.first() else {
        return;
    };
    ui.add_space(4.);
    let retry = t(en, "다시 시도", "Retry");
    let every = failed.len() == sources.len();
    if let Some(platform) = selected
        .map(|source| source.platform)
        .or_else(|| every.then(|| sources[0].platform))
    {
        let text = first.message(platform, en);
        if page_kit::banner(ui, text, ui.visuals().error_fg_color, retry) {
            actions.push(Action::Refresh);
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        weak_note(
            ui,
            &if en {
                format!(
                    "{} sources could not be checked; their saved posts are shown.",
                    failed.len()
                )
            } else {
                format!(
                    "구독 {}곳은 새 글을 확인하지 못해 저장된 글을 보여 줍니다.",
                    failed.len()
                )
            },
        );
        let again = ui.link(RichText::new(retry).small());
        crate::ui_audit::mark_scrolled(ui, &again, retry, "link");
        if again.clicked() {
            actions.push(Action::Refresh);
        }
    });
}

/// The search box, the switch between every post and the new ones, and 모두 읽음, above
/// the post list.
fn list_tools(a: &Atlas, ui: &mut egui::Ui, unread: usize, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let fresh = a.prefs.feeds.fresh_only;
    let kept = a.feed_view.section == Section::Saved;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let fresh_label = if en {
            format!("New {unread}")
        } else {
            format!("새 글 {unread}")
        };
        let all_label = t(en, "모든 글", "All");
        if !kept {
            if let Some(chosen) =
                page_kit::segmented(ui, &[all_label, &fresh_label], usize::from(fresh))
            {
                actions.push(Action::FreshOnly(chosen == 1));
            }
        }
        let mut query = a.feed_view.query.clone();
        let hint = t(
            en,
            "글 검색 · 제목, 본문, 이름 (Ctrl+F)",
            "Search posts · title, text, name (Ctrl+F)",
        );
        // Room is left for 제목만 and 모두 읽음 on the right.
        let room = if kept { 80. } else { 170. };
        let field = page_kit::search(ui, &mut query, hint, egui::Id::new(SEARCH), room);
        crate::ui_audit::mark_scrolled(ui, &field, "feed-search", "text_input");
        if field.changed() {
            actions.push(Action::Query(query.clone()));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Keep clear of the floating scroll bar.
            ui.add_space(2.);
            if !kept {
                let label = t(en, "모두 읽음", "Mark all read");
                let read = ui
                    .add_enabled(unread > 0, egui::Button::new(label))
                    .on_hover_text(t(
                        en,
                        "지금 보이는 글의 새 글 표시를 모두 지웁니다.",
                        "Clears the New marks of the posts shown.",
                    ));
                crate::ui_audit::mark_scrolled(ui, &read, label, "button");
                if read.clicked() {
                    actions.push(Action::MarkRead);
                }
            }
            let titles = a.prefs.feeds.titles_only;
            let label = t(en, "제목만", "Titles");
            let dense = ui
                .add(
                    egui::Button::new(label)
                        .selected(titles)
                        .corner_radius(ui.visuals().widgets.inactive.corner_radius),
                )
                .on_hover_text(t(
                    en,
                    "요약 없이 한 줄에 글 하나씩 봅니다.",
                    "One line for each post, without excerpts.",
                ));
            crate::ui_audit::mark_scrolled(ui, &dense, label, "button");
            if dense.clicked() {
                actions.push(Action::TitlesOnly(!titles));
            }
        });
    });
}

/// Id of the post search box, so Ctrl+F can put the keyboard in it.
const SEARCH: &str = "feed-search";

/// Which heading a post sits under in the list: 0 today, 1 yesterday, 2 the last seven days,
/// 3 earlier (and posts without a date).
fn day_group(time: Option<DateTime<Utc>>, today: chrono::NaiveDate) -> u8 {
    let Some(time) = time else {
        return 3;
    };
    match (today - time.with_timezone(&chrono::Local).date_naive()).num_days() {
        ..=0 => 0,
        1 => 1,
        2..=6 => 2,
        _ => 3,
    }
}

fn day_label(group: u8, en: bool) -> &'static str {
    match group {
        0 => t(en, "오늘", "Today"),
        1 => t(en, "어제", "Yesterday"),
        2 => t(en, "최근 7일", "This week"),
        _ => t(en, "이전", "Earlier"),
    }
}

fn meta_line(
    source: &Source,
    post: &Post,
    with_source: bool,
    with_topic: bool,
    with_time: bool,
    en: bool,
) -> String {
    let mut parts = Vec::new();
    if with_source {
        parts.push(source.name().to_owned());
    }
    // Posts of every topic read together say which topic each comes from.
    if with_topic {
        parts.push(topic_of(source).label(en).to_owned());
    }
    if let Some(time) = post.time.filter(|_| with_time) {
        parts.push(ago(time, en));
    }
    if !post.category.is_empty() {
        parts.push(post.category.clone());
    }
    if !post.views.is_empty() {
        parts.push(if en {
            format!("{} views", post.views)
        } else {
            format!("조회 {}", post.views)
        });
    }
    if post.media > 0 {
        parts.push(if en {
            format!("{} media", post.media)
        } else {
            format!("사진·영상 {}", post.media)
        });
    }
    if !post.forwarded.is_empty() {
        parts.push(if en {
            format!("Forwarded from {}", post.forwarded)
        } else {
            format!("{}에서 전달", post.forwarded)
        });
    }
    parts.join(" · ")
}

/// What a row of the post list shows besides the title.
#[derive(Clone, Copy)]
struct RowLook {
    source: bool,
    topic: bool,
    /// The title alone, on one line.
    titles: bool,
}

/// Text cut to `lines` lines of `width`, with an ellipsis.
fn clipped(ui: &egui::Ui, mut job: egui::text::LayoutJob, width: f32, lines: usize) -> Galley {
    job.wrap = egui::text::TextWrapping {
        max_width: width.max(40.),
        max_rows: lines,
        break_anywhere: lines == 1,
        overflow_character: Some('…'),
    };
    ui.fonts(|fonts| fonts.layout_job(job))
}

type Galley = std::sync::Arc<egui::Galley>;

/// A post in the list: the whole row opens it. The title comes first, then where it is from,
/// two lines of its text, and the user's stocks it names. Time, bookmark and menu sit right.
fn post_row(
    a: &Atlas,
    ui: &mut egui::Ui,
    source: &Source,
    post: &Post,
    look: RowLook,
    actions: &mut Vec<Action>,
) {
    let en = a.prefs.english;
    let key = source.key();
    let fresh = is_new(a, source, post);
    let read = a.prefs.feeds.is_read(&key, &post.id);
    let kept = a.prefs.feeds.kept(&key, &post.id).is_some();
    let visuals = ui.visuals().clone();
    let weak = visuals.weak_text_color();
    let simple = egui::TextFormat::simple;
    let small = egui::TextStyle::Small.resolve(ui.style());

    let full = ui.available_width();
    // A row out of view only takes its room, without laying its text out again.
    let body = egui::TextStyle::Body.resolve(ui.style());
    let known = egui::Id::new((
        "feed-row",
        (&key, &post.id, post.text.len(), post.title.len()),
        (look.titles, look.source, look.topic),
        [full, small.size, body.size, ui.ctx().pixels_per_point()].map(f32::to_bits),
        a.feed_view.mentions.version,
    ));
    if let Some(height) = ui.data(|data| data.get_temp::<f32>(known)) {
        let room = Rect::from_min_size(ui.cursor().min, vec2(full, height));
        if !ui.is_rect_visible(room) {
            let (_, response) = ui.allocate_exact_size(room.size(), Sense::click());
            crate::ui_audit::mark_scrolled(ui, &response, &post.headline(), "link");
            return;
        }
    }
    let (tile_size, gap) = if look.titles { (22., 10.) } else { (30., 12.) };
    let side = 104.;
    let left = tile_size + gap;
    let headline = post.headline();
    let name = if headline.is_empty() {
        t(en, "(사진·영상)", "(Media)").to_owned()
    } else {
        headline.clone()
    };
    // A post already opened steps back.
    let title_ink = if read {
        weak
    } else {
        visuals.strong_text_color()
    };
    let mut details = egui::text::LayoutJob::default();
    if fresh {
        details.append(
            t(en, "새 글", "New"),
            0.,
            simple(small.clone(), visuals.hyperlink_color),
        );
    }
    let line = if look.titles {
        if look.source {
            source.name().to_owned()
        } else {
            String::new()
        }
    } else {
        meta_line(source, post, look.source, look.topic, false, en)
    };
    if !line.is_empty() {
        let lead = if fresh { " · " } else { "" };
        details.append(&format!("{lead}{line}"), 0., simple(small.clone(), weak));
    }
    let title_job = egui::text::LayoutJob::single_section(
        name,
        simple(
            theme::title_font(if look.titles { 14.5 } else { 16. }),
            title_ink,
        ),
    );

    let room = full - left - side - 16.;
    let (title, meta, excerpt, height);
    if look.titles {
        meta = clipped(ui, details, (room * 0.34).min(260.), 1);
        title = clipped(ui, title_job, room - meta.size().x - 16., 1);
        excerpt = None;
        height = 38.;
    } else {
        title = clipped(ui, title_job, room, 2);
        meta = clipped(ui, details, room, 1);
        let text: String = post.excerpt().chars().take(400).collect();
        excerpt = (!text.is_empty()).then(|| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let ink = if read {
                weak
            } else {
                visuals.text_color().gamma_multiply(0.8)
            };
            let job = egui::text::LayoutJob::single_section(text, simple(font, ink));
            clipped(ui, job, room, 2)
        });
        height = 0.;
    }
    let stocks = if look.titles {
        Vec::new()
    } else {
        a.feed_view.mentions.names.find(post)
    };
    let preview = post
        .preview
        .as_ref()
        .filter(|preview| !look.titles && !preview.url.is_empty());
    let extras = !stocks.is_empty() || preview.is_some();
    let height = if look.titles {
        height
    } else {
        let text = excerpt.as_ref().map_or(0., |text| text.size().y + 6.);
        let chips = if extras { 32. } else { 0. };
        (12. + title.size().y + 4. + meta.size().y + text + chips + 12.).max(64.)
    };

    ui.data_mut(|data| data.insert_temp(known, height));
    let (rect, response) = ui.allocate_exact_size(vec2(full, height), Sense::click());
    crate::ui_audit::mark_scrolled(ui, &response, &headline, "link");
    if !ui.is_rect_visible(rect) {
        return;
    }
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, headline.clone()));
    let over = ui.rect_contains_pointer(rect);
    if over || response.has_focus() {
        ui.painter().rect_filled(
            rect.expand2(vec2(8., 0.)),
            7.,
            theme::tint(visuals.window_fill, visuals.strong_text_color(), 0.045),
        );
    }
    let kind = match source.platform {
        Platform::Telegram => crate::domain::Kind::Journal,
        Platform::Naver => crate::domain::Kind::Thesis,
    };
    let top = if look.titles {
        rect.center().y - tile_size / 2.
    } else {
        rect.top() + 14.
    };
    let tile = Rect::from_min_size(pos2(rect.left(), top), vec2(tile_size, tile_size));
    page_kit::letter_tile(
        ui,
        tile,
        source.name(),
        theme::kind_colors(kind, visuals.dark_mode),
    );

    let painter = ui.painter();
    let x = rect.left() + left;
    let right = rect.right() - side;
    let mut y = rect.top() + 12.;
    if look.titles {
        let at = pos2(x, rect.center().y - title.size().y / 2.);
        let after = at.x + title.size().x + 12.;
        painter.galley(at, title, title_ink);
        painter.galley(
            pos2(after, rect.center().y - meta.size().y / 2.),
            meta,
            weak,
        );
    } else {
        for (galley, space) in [
            Some((title, 4.)),
            Some((meta, 6.)),
            excerpt.map(|text| (text, 6.)),
        ]
        .into_iter()
        .flatten()
        {
            let size = galley.size().y;
            painter.galley(pos2(x, y), galley, weak);
            y += size + space;
        }
    }
    if extras {
        let area = Rect::from_min_max(pos2(x, y + 2.), pos2(right - 16., y + 28.));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 6.;
        stock_chips(a, &mut child, &stocks, 4, actions);
        if let Some(preview) = preview {
            let label = [preview.site.as_str(), preview.title.as_str()]
                .into_iter()
                .filter(|part| !part.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let label = if label.is_empty() {
                &preview.url
            } else {
                &label
            };
            let link = child
                .add(
                    egui::Label::new(RichText::new(format!("↗ {label}")).small().color(weak))
                        .truncate()
                        .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&preview.url);
            if link.clicked() {
                actions.push(Action::Url(preview.url.clone()));
            }
        }
    }

    // Time over the bookmark and the menu; on one line when only titles show.
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(if look.titles {
                Rect::from_min_max(pos2(right - 6., rect.top()), rect.max)
            } else {
                Rect::from_min_max(
                    pos2(right, rect.top() + 34.),
                    pos2(rect.right(), rect.top() + 62.),
                )
            })
            .layout(Layout::right_to_left(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 2.;
    let menu = t(en, "글 메뉴", "Post menu");
    let more = child
        .menu_button(RichText::new("⋯").color(weak), |ui| {
            post_menu(ui, source, post, fresh, kept, en, actions);
        })
        .response;
    crate::ui_audit::mark_scrolled(&child, &more, menu, "button");
    let hint = if kept {
        t(en, "나중에 읽기에서 빼기", "Remove from Read later")
    } else {
        t(en, "나중에 읽기", "Read later")
    };
    let later = mark_button(&mut child, vec2(26., 26.), kept, |painter, center, ink| {
        bookmark(painter, center, 6., ink, kept);
    });
    let label = t(en, "책갈피", "Bookmark");
    crate::ui_audit::mark_scrolled(&child, &later, label, "button");
    later.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, kept, label));
    if later.on_hover_text(hint).clicked() {
        actions.push(Action::Later(key.clone(), post.id.clone()));
    }
    if let Some(time) = post.time {
        let at = if look.titles {
            pos2(child.min_rect().left() - 6., rect.center().y)
        } else {
            pos2(rect.right() - 4., rect.top() + 22.)
        };
        ui.painter().text(
            at,
            egui::Align2::RIGHT_CENTER,
            if look.titles {
                short_ago(time, en)
            } else {
                ago(time, en)
            },
            small,
            weak,
        );
    }
    if response.clicked() {
        actions.push(Action::Read(key, post.id.clone()));
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .context_menu(|ui| post_menu(ui, source, post, fresh, kept, en, actions));
}

/// `ago` for the narrow slot of a one-line row: a date without its year.
fn short_ago(time: DateTime<Utc>, en: bool) -> String {
    if (Utc::now() - time).num_days() < 7 {
        return ago(time, en);
    }
    time.with_timezone(&chrono::Local)
        .format("%m.%d")
        .to_string()
}

/// Everything a post can do, on its ⋯ and on a right click.
fn post_menu(
    ui: &mut egui::Ui,
    source: &Source,
    post: &Post,
    fresh: bool,
    kept: bool,
    en: bool,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(180.);
    let (key, id) = (source.key(), post.id.clone());
    let mut item = |ui: &mut egui::Ui, label: &str, action: Action| {
        let button = ui.button(label);
        crate::ui_audit::mark_scrolled(ui, &button, label, "menu_item");
        if button.clicked() {
            actions.push(action);
            ui.close_menu();
        }
    };
    let later = if kept {
        t(en, "나중에 읽기에서 빼기", "Remove from Read later")
    } else {
        t(en, "나중에 읽기에 담기", "Keep to read later")
    };
    item(
        ui,
        t(en, "읽기", "Read"),
        Action::Read(key.clone(), id.clone()),
    );
    item(
        ui,
        t(en, "원문 열기 ↗", "Open original ↗"),
        Action::Url(post.url.clone()),
    );
    ui.separator();
    item(ui, later, Action::Later(key.clone(), id.clone()));
    item(
        ui,
        t(en, "자료로 보관", "Save as research"),
        Action::Save(key.clone(), id.clone()),
    );
    item(
        ui,
        t(en, "원문 주소 복사", "Copy address"),
        Action::Copy(post.url.clone()),
    );
    ui.separator();
    if fresh {
        item(
            ui,
            t(en, "읽음으로 표시", "Mark as read"),
            Action::Seen(key.clone(), id),
        );
    }
    item(
        ui,
        t(en, "이 구독의 글만 보기", "Only this source"),
        Action::Select(Some(key)),
    );
}

/// The user's stocks a post names; each opens the stock's screen.
fn stock_chips(
    a: &Atlas,
    ui: &mut egui::Ui,
    stocks: &[u16],
    most: usize,
    actions: &mut Vec<Action>,
) {
    let en = a.prefs.english;
    let names = &a.feed_view.mentions.names.stocks;
    let accent = ui.visuals().hyperlink_color;
    let fill = theme::tint(ui.visuals().window_fill, accent, 0.12);
    for (id, name) in stocks
        .iter()
        .take(most)
        .filter_map(|slot| names.get(usize::from(*slot)))
    {
        let chip = ui
            .add(
                egui::Button::new(RichText::new(name).small().color(accent))
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .corner_radius(6)
                    .min_size(vec2(0., 22.)),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(t(en, "종목 화면 열기", "Open the stock"));
        crate::ui_audit::mark_scrolled(ui, &chip, &format!("{name} 종목"), "button");
        if chip.clicked() {
            actions.push(Action::OpenStock(id.clone()));
        }
    }
    if stocks.len() > most {
        ui.label(
            RichText::new(format!("+{}", stocks.len() - most))
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    }
}

fn preview_card(ui: &mut egui::Ui, preview: &crate::feeds::Preview, actions: &mut Vec<Action>) {
    let visuals = ui.visuals().clone();
    let response = egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(Stroke::new(1_f32, visuals.window_stroke.color))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(760.));
            ui.spacing_mut().item_spacing.y = 2.;
            if !preview.site.is_empty() {
                ui.label(theme::overline(ui, &preview.site).color(visuals.hyperlink_color));
            }
            if !preview.title.is_empty() {
                ui.add(egui::Label::new(theme::headline(&preview.title, 14.)).wrap());
            }
            if !preview.description.is_empty() {
                let text: String = preview.description.chars().take(600).collect();
                ui.add(
                    egui::Label::new(RichText::new(text).small().color(visuals.weak_text_color()))
                        .wrap(),
                );
            }
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if !preview.url.is_empty() {
        let response = response.on_hover_text(&preview.url);
        if response.clicked() {
            actions.push(Action::Url(preview.url.clone()));
        }
    }
}

fn reader(a: &Atlas, ui: &mut egui::Ui, source: &Source, post: &Post, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let key = source.key();
    let task = (key.clone(), post.id.clone());
    let kept = a.prefs.feeds.kept(&key, &post.id).is_some();
    let next = neighbour(a, true);
    crate::reading_tools::card(ui, |ui| {
        let spacing = ui.spacing().item_spacing;
        use crate::reading_tools::{Action as Tool, Bar};
        let mut bar = Bar::new("feed-post");
        bar.back = Some((
            t(en, "‹ 목록", "‹ Posts"),
            t(en, "목록으로 (Esc)", "Back to the list (Esc)"),
        ));
        // Read on through the list without going back to it, as in other feed readers.
        bar.actions = vec![
            Tool::new(t(en, "원문 열기 ↗", "Open original ↗"))
                .hint(t(
                    en,
                    "원문을 브라우저에서 엽니다 · V",
                    "Open the original in the browser · V",
                ))
                .main(),
            Tool::new(t(en, "↑ 이전 글", "↑ Previous"))
                .hint("K")
                .enabled(neighbour(a, false).is_some()),
            Tool::new(t(en, "↓ 다음 글", "↓ Next"))
                .hint("J")
                .enabled(next.is_some()),
            Tool::new(if kept {
                t(en, "✓ 나중에 읽기", "✓ Read later")
            } else {
                t(en, "나중에 읽기", "Read later")
            })
            .hint(if kept {
                t(
                    en,
                    "나중에 읽기에서 뺍니다 · S",
                    "Remove from Read later · S",
                )
            } else {
                t(en, "나중에 읽기에 담습니다 · S", "Keep to read later · S")
            })
            .mark(t(en, "나중에 읽기", "Read later")),
            Tool::new(t(en, "자료로 보관", "Save as research")).hint(t(
                en,
                "이 글을 수집함 자료로 보관합니다",
                "Keep this post as research",
            )),
        ];
        let picked = crate::reading_tools::bar(ui, actions, bar, |_, _| {}, |_, _| {});
        if picked.back {
            actions.push(Action::Close);
        }
        match picked.action {
            Some(0) => actions.push(Action::Url(post.url.clone())),
            Some(1) => actions.push(Action::Step(false)),
            Some(2) => actions.push(Action::Step(true)),
            Some(3) => actions.push(Action::Later(key.clone(), post.id.clone())),
            Some(_) => actions.push(Action::Save(key.clone(), post.id.clone())),
            None => {}
        }
        if picked.fullscreen {
            actions.push(Action::FullScreen(key.clone(), post.id.clone()));
        }
        let reading = page_kit::Reading::of(&a.prefs.layout);
        // The bar stays while the text scrolls, as on every post screen.
        let output = egui::ScrollArea::vertical()
            .id_salt(("feed-article", &key, &post.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
        ui.spacing_mut().item_spacing = spacing;
        page_kit::reading_column(ui, reading.column(), |ui| {
            egui::Frame::new()
                .inner_margin(page_kit::article_margin())
                .show(ui, |ui| {
            let measure = ui.available_width();
            ui.allocate_ui_with_layout(vec2(measure, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(measure);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    tile(ui, source, 34.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        ui.label(theme::headline(source.name(), 14.));
                        let mut line = format!(
                            "{} · {}",
                            platform_short(source.platform, en),
                            source.address()
                        );
                        if let Some(time) = post.time {
                            line.push_str(&format!(
                                " · {}",
                                time.with_timezone(&chrono::Local).format("%Y.%m.%d %H:%M")
                            ));
                        }
                        ui.label(RichText::new(line).small().color(ui.visuals().weak_text_color()));
                    });
                });
                ui.add_space(14.);
                let headline = post.headline();
                if !headline.is_empty() {
                    ui.add(egui::Label::new(theme::headline(&headline, reading.display())).wrap());
                    ui.add_space(10.);
                }
                let meta = meta_line(source, post, false, false, true, en);
                if !meta.is_empty() || !post.tags.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        if !meta.is_empty() {
                            page_kit::meta(ui, &meta);
                        }
                        for tag in &post.tags {
                            page_kit::chip(ui, &format!("#{tag}"));
                        }
                    });
                }
                let stocks = a.feed_view.mentions.names.find(post);
                if !stocks.is_empty() {
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        page_kit::meta(ui, t(en, "내 종목", "My stocks"));
                        stock_chips(a, ui, &stocks, 12, actions);
                    });
                }
                ui.add_space(18.);
                page_kit::rule(ui);
                ui.add_space(22.);
                let text = |ui: &mut egui::Ui, text: &str| page_kit::prose(ui, reading, text);
                match (&post.body, source.platform) {
                    (Some(body), _) => text(ui, body),
                    (None, Platform::Telegram) => {
                        // The headline already shows a short first line.
                        let body = post.rest();
                        if !body.is_empty() {
                            text(ui, body);
                        }
                    }
                    (None, Platform::Naver) => {
                        if !post.text.is_empty() {
                            text(ui, &format!("{}…", post.text));
                        }
                        ui.add_space(8.);
                        if a.feeds.reading.contains(&task) {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.weak(t(en, "본문을 불러오는 중…", "Loading the full post…"));
                            });
                        } else if let Some(failure) = a.feeds.body_errors.get(&task) {
                            let message = match failure {
                                Failure::Network => failure.message(source.platform, en),
                                Failure::Missing => t(
                                    en,
                                    "본문을 읽지 못했습니다. 원문 열기로 블로그에서 읽어 주세요.",
                                    "Could not read the full post. Use Open original to read it on the blog.",
                                ),
                            };
                            if page_kit::banner(
                                ui,
                                message,
                                ui.visuals().error_fg_color,
                                t(en, "원문 열기", "Open original"),
                            ) {
                                actions.push(Action::Url(post.url.clone()));
                            }
                        }
                    }
                }
                if let Some(preview) = &post.preview {
                    ui.add_space(12.);
                    preview_card(ui, preview, actions);
                }
                if post.media > 0 {
                    ui.add_space(10.);
                    ui.weak(if en {
                        format!(
                            "{} photo(s) or video(s) are not loaded here. Open the original to see them.",
                            post.media
                        )
                    } else {
                        format!(
                            "사진·영상 {}개는 불러오지 않습니다. 원문에서 확인하세요.",
                            post.media
                        )
                    });
                }
                if let Some((_, (key, id))) = &next {
                    next_post(a, ui, key, id, actions);
                }
            });
                });
        });
            });
        page_kit::settle_scroll(ui.ctx(), &output);
    });
}

/// The post that comes next, at the end of the text: reading on needs no way back to the bar.
fn next_post(a: &Atlas, ui: &mut egui::Ui, key: &str, id: &str, actions: &mut Vec<Action>) {
    let en = a.prefs.english;
    let Some((source, post)) = find_post(a, key, id) else {
        return;
    };
    ui.add_space(30.);
    page_kit::rule(ui);
    ui.add_space(14.);
    let headline = post.headline();
    let name = if headline.is_empty() {
        t(en, "(사진·영상)", "(Media)")
    } else {
        &headline
    };
    let weak = ui.visuals().weak_text_color();
    ui.label(theme::overline(ui, t(en, "다음 글", "Next")).color(weak));
    let title = page_kit::link_title(ui, name, 17., "J", "next-post");
    if title.clicked() {
        actions.push(Action::Step(true));
    }
    let line = meta_line(&source, &post, true, false, true, en);
    ui.label(RichText::new(line).small().color(weak));
}

/// After a filter changes: drop the picked source if the filters now hide it.
fn keep_selection(a: &mut Atlas) {
    let prefs = &a.prefs.feeds;
    let keep = prefs
        .selected
        .as_ref()
        .and_then(|key| prefs.sources.iter().find(|s| s.key() == *key))
        .is_some_and(|s| visible(s, prefs.filter, prefs.topic));
    if !keep {
        a.prefs.feeds.selected = None;
    }
    a.feed_view.reader = None;
    a.feed_view.health = false;
    a.feed_view.shown = PAGE;
    a.persist();
}

/// Unfollows a source: its cached posts go, and a Telegram import or the bundled list does not
/// bring it back. The caller saves the preferences.
fn unfollow(a: &mut Atlas, key: &str) {
    a.prefs.feeds.sources.retain(|s| s.key() != key);
    if !a.prefs.feeds.dismissed.iter().any(|known| known == key) {
        a.prefs.feeds.dismissed.push(key.to_owned());
    }
    if a.prefs.feeds.selected.as_deref() == Some(key) {
        a.prefs.feeds.selected = None;
    }
    if a.feed_view.reader.as_ref().is_some_and(|(k, _)| k == key) {
        a.feed_view.reader = None;
    }
    if a.feed_view.remove.as_deref() == Some(key) {
        a.feed_view.remove = None;
    }
    a.prefs.feeds.read.remove(key);
    a.feeds.forget(key);
}

/// Every followed source with a trouble, by trouble; quiet ones longest quiet first, the
/// others by name.
fn troubled(a: &Atlas) -> Vec<(Trouble, &Source)> {
    let now = Utc::now();
    let mut found: Vec<(Trouble, Option<DateTime<Utc>>, &Source)> = a
        .prefs
        .feeds
        .sources
        .iter()
        .filter_map(|source| {
            let key = source.key();
            let feed = a.feeds.feeds.get(&key).map(|feed| &**feed);
            let trouble = crate::feeds::trouble(feed, a.feeds.errors.get(&key).copied(), now)?;
            let newest = feed.and_then(|feed| feed.posts.iter().filter_map(|p| p.time).max());
            Some((trouble, newest, source))
        })
        .collect();
    found.sort_by(|x, y| {
        x.0.cmp(&y.0)
            .then_with(|| match x.0 {
                Trouble::Quiet => x.1.cmp(&y.1),
                _ => std::cmp::Ordering::Equal,
            })
            .then_with(|| x.2.name().cmp(y.2.name()))
    });
    found
        .into_iter()
        .map(|(trouble, _, source)| (trouble, source))
        .collect()
}

/// The post before or after the open one in the list, with its place in the list.
fn neighbour(a: &Atlas, forward: bool) -> Option<(usize, (String, String))> {
    let order = a.feed_view.order.as_ref()?;
    let sources = &order.sources;
    let entry = |index: usize| {
        let (source, slot, post) = *order.entries.get(index)?;
        let post = order.feeds.get(slot)?.posts.get(post)?;
        Some((sources.get(source)?.key(), post.id.clone()))
    };
    let next = match &a.feed_view.reader {
        // From the list, J opens the first post.
        None if forward => 0,
        None => return None,
        Some(open) => {
            let place = order.entries.iter().position(|(source, slot, post)| {
                let post = order
                    .feeds
                    .get(*slot)
                    .and_then(|feed| feed.posts.get(*post));
                post.is_some_and(|post| post.id == open.1)
                    && sources
                        .get(*source)
                        .is_some_and(|source| source.key() == open.0)
            });
            match (place, forward) {
                (Some(at), true) => at + 1,
                (Some(at), false) => at.checked_sub(1)?,
                // A post marked read or let go of has left the list: the next took its place.
                (None, true) => a.feed_view.at,
                (None, false) => a.feed_view.at.checked_sub(1)?,
            }
        }
    };
    entry(next).map(|found| (next, found))
}

/// Opens a post, which reads it. The list behind stays as it is, so reading on keeps its place.
fn open_reader(a: &mut Atlas, open: (String, String), at: usize) {
    if a.prefs.feeds.mark_read(&open.0, &open.1) {
        a.persist();
    }
    a.feed_view.at = at;
    a.feed_view.reader = Some(open);
}

fn apply(a: &mut Atlas, ctx: &egui::Context, action: Action) {
    match action {
        Action::ToggleForm => {
            let view = &mut a.feed_view;
            view.form = !view.form;
            view.focus = view.form;
            view.invalid = false;
            view.file_note = None;
            a.feeds.add_error = None;
            if a.feeds.bulk.as_ref().is_some_and(|bulk| bulk.finished()) {
                a.feeds.bulk = None;
            }
        }
        Action::Submit => {
            let view = &mut a.feed_view;
            let found = crate::feeds::extract_listed(&view.input, view.platform);
            if found.is_empty() {
                view.invalid = true;
                return;
            }
            view.file_note = None;
            let listed: Vec<Source> = found
                .into_iter()
                .map(|(platform, handle, topic)| Source {
                    platform,
                    handle,
                    topic,
                    chosen: topic.is_some(),
                    ..Source::default()
                })
                .collect();
            // Following again by hand lets a later Telegram import keep it too.
            let keys: Vec<String> = listed.iter().map(Source::key).collect();
            a.prefs.feeds.dismissed.retain(|key| !keys.contains(key));
            // A list's topic is the user's choice: one already followed only changes topic.
            let mut fresh = Vec::new();
            let mut known = 0;
            let mut retopic = 0;
            for source in listed {
                let key = source.key();
                match a.prefs.feeds.sources.iter_mut().find(|s| s.key() == key) {
                    Some(followed) => {
                        known += 1;
                        if let Some(topic) = source.topic {
                            followed.topic = Some(topic);
                            followed.chosen = true;
                            retopic += 1;
                        }
                    }
                    None => fresh.push(source),
                }
            }
            if retopic > 0 {
                a.feeds.touch();
                a.feed_view.order = None;
            }
            let view = &mut a.feed_view;
            if keys.len() > 1 {
                view.pending = None;
                view.bulk_shown = false;
                a.feeds.add_many(ctx, fresh, known, retopic);
                a.persist();
                return;
            }
            a.feeds.bulk = None;
            let key = keys[0].clone();
            let Some(source) = fresh.pop() else {
                // Already followed: show it.
                view.form = false;
                view.input.clear();
                view.reader = None;
                a.prefs.feeds.filter = 0;
                a.prefs.feeds.topic = None;
                a.prefs.feeds.selected = Some(key);
                a.persist();
                return;
            };
            view.platform = source.platform;
            view.pending = Some(key);
            view.form = true;
            a.feeds.add(ctx, source);
        }
        Action::Refresh => a.feeds.refresh(),
        Action::Filter(filter) => {
            a.prefs.feeds.filter = filter;
            keep_selection(a);
        }
        Action::Topic(topic) => {
            a.prefs.feeds.topic = topic;
            keep_selection(a);
        }
        Action::FoldAll(fold) => {
            a.feed_view.pinned_folded = fold;
            // Among many sources the list holds the unfolded ones.
            a.feed_view.folded = if fold != many_sources(a) {
                Topic::ALL.to_vec()
            } else {
                Vec::new()
            };
        }
        Action::Query(query) => {
            a.feed_view.query = query;
            a.feed_view.shown = PAGE;
        }
        Action::FreshOnly(fresh) => {
            a.prefs.feeds.fresh_only = fresh;
            a.feed_view.shown = PAGE;
            a.persist();
        }
        Action::MarkRead if a.feed_view.section == Section::Mine => {
            // Only the posts naming the stocks are read; the sources' others stay new.
            let mut read = Vec::new();
            for index in shown_sources(a) {
                let source = &a.prefs.feeds.sources[index];
                let key = source.key();
                if let Some((feed, hits)) = a.feed_view.mentions.of(&key) {
                    let posts = hits
                        .iter()
                        .filter_map(|(at, _)| feed.posts.get(*at as usize));
                    read.extend(
                        posts
                            .filter(|post| is_new(a, source, post))
                            .map(|post| (key.clone(), post.id.clone())),
                    );
                }
            }
            for (key, id) in read {
                a.prefs.feeds.mark_read(&key, &id);
            }
            a.feed_view.order = None;
            a.persist();
        }
        Action::MarkRead => {
            for index in shown_sources(a) {
                let source = &a.prefs.feeds.sources[index];
                a.feeds.marks.insert(source.key(), source.seen);
            }
            a.feed_view.order = None;
        }
        Action::Step(forward) => {
            if let Some((index, open)) = neighbour(a, forward) {
                open_reader(a, open, index);
                a.feed_view.health = false;
                // The list behind keeps the post in reach when the reader closes.
                while a.feed_view.shown <= index {
                    a.feed_view.shown += PAGE;
                }
            }
        }
        Action::Health(show) => {
            a.feed_view.health = show;
            a.feed_view.drop = None;
            if show {
                a.feed_view.section = Section::All;
                a.feed_view.reader = None;
                a.prefs.feeds.selected = None;
                a.persist();
            }
        }
        Action::AskDrop(trouble) => a.feed_view.drop = trouble,
        Action::Drop(trouble) => {
            let keys: Vec<String> = troubled(a)
                .into_iter()
                .filter(|(found, _)| *found == trouble)
                .map(|(_, source)| source.key())
                .collect();
            for key in &keys {
                unfollow(a, key);
            }
            a.feed_view.drop = None;
            a.persist();
        }
        Action::Export => {
            let en = a.prefs.english;
            let picked = rfd::FileDialog::new()
                .set_file_name(t(en, "구독 목록.csv", "subscriptions.csv"))
                .add_filter("CSV", &["csv", "txt"])
                .save_file();
            if let Some(path) = picked {
                let text = crate::feeds::export_list(&a.prefs.feeds.sources);
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let count = a.prefs.feeds.sources.len();
                a.feed_view.export_note = Some(match std::fs::write(&path, text) {
                    Ok(()) if en => (format!("Saved {count} subscriptions to {name}."), true),
                    Ok(()) => (format!("구독 {count}곳을 {name}에 저장했습니다."), true),
                    Err(_) if en => (format!("Could not write {name}."), false),
                    Err(_) => (format!("{name}에 저장하지 못했습니다."), false),
                });
            }
        }
        Action::ClearExport => a.feed_view.export_note = None,
        Action::Fold(topic) => {
            let folded = &mut a.feed_view.folded;
            if let Some(index) = folded.iter().position(|known| *known == topic) {
                folded.remove(index);
            } else {
                folded.push(topic);
            }
        }
        Action::SetTopic(key, topic) => {
            if let Some(source) = a.prefs.feeds.sources.iter_mut().find(|s| s.key() == key) {
                source.topic = Some(topic);
                source.chosen = true;
                a.feeds.touch();
                // A topic picked by hand shows in the list at once, not at the next re-sort.
                a.feed_view.order = None;
                // The open source moves to its new topic, and the tab goes with it.
                let prefs = &mut a.prefs.feeds;
                if prefs.selected.as_deref() == Some(key.as_str())
                    && prefs.topic.is_some_and(|shown| shown != topic)
                {
                    prefs.topic = Some(topic);
                }
                a.persist();
            }
        }
        Action::AutoTopic(key) => {
            if let Some(source) = a.prefs.feeds.sources.iter_mut().find(|s| s.key() == key) {
                a.feeds.rejudge(source);
                a.feed_view.order = None;
                a.persist();
            }
        }
        Action::Select(key) => {
            // A source picked in the sidebar shows even if the filters hide it.
            let hidden = key
                .as_ref()
                .and_then(|key| a.prefs.feeds.sources.iter().find(|s| s.key() == *key))
                .map(|s| {
                    (
                        matches_filter(s, a.prefs.feeds.filter),
                        visible(s, 0, a.prefs.feeds.topic),
                    )
                });
            if let Some((platform, topic)) = hidden {
                if !platform {
                    a.prefs.feeds.filter = 0;
                }
                if !topic {
                    a.prefs.feeds.topic = None;
                }
            }
            a.prefs.feeds.selected = key;
            a.feed_view.section = Section::All;
            a.feed_view.reader = None;
            a.feed_view.health = false;
            a.feed_view.shown = PAGE;
            a.persist();
        }
        Action::Section(section) => {
            a.prefs.feeds.selected = None;
            let view = &mut a.feed_view;
            view.section = section;
            view.stock = None;
            view.reader = None;
            view.health = false;
            view.shown = PAGE;
            a.persist();
        }
        Action::Stock(stock) => {
            a.feed_view.stock = stock;
            a.feed_view.shown = PAGE;
        }
        Action::OpenStock(id) => crate::workspace::open_stock(a, &id),
        Action::Later(key, id) => {
            let Some((source, post)) = find_post(a, &key, &id) else {
                return;
            };
            let kept = a.prefs.feeds.toggle_saved(&source, &post);
            a.status = if kept {
                a.t("나중에 읽기에 담았습니다", "Kept to read later")
            } else {
                a.t("나중에 읽기에서 뺐습니다", "Removed from Read later")
            }
            .into();
            if a.feed_view.section == Section::Saved {
                a.feed_view.order = None;
            }
            a.persist();
        }
        Action::Seen(key, id) => {
            if a.prefs.feeds.mark_read(&key, &id) {
                a.persist();
            }
        }
        Action::Copy(text) => {
            ctx.copy_text(text);
            a.status = a.t("주소를 복사했습니다", "Address copied").into();
        }
        Action::Pin(key) => {
            if let Some(source) = a.prefs.feeds.sources.iter_mut().find(|s| s.key() == key) {
                source.pinned = !source.pinned;
                a.feed_view.order = None;
                let any = a.prefs.feeds.sources.iter().any(|source| source.pinned);
                if !any && a.feed_view.section == Section::Pinned {
                    a.feed_view.section = Section::All;
                }
                a.persist();
            }
        }
        Action::FoldPinned => a.feed_view.pinned_folded = !a.feed_view.pinned_folded,
        Action::FindSource(words) => a.feed_view.find_source = words,
        Action::Arrange(order) => {
            a.prefs.feeds.order = order;
            a.persist();
        }
        Action::TitlesOnly(titles) => {
            a.prefs.feeds.titles_only = titles;
            a.persist();
        }
        Action::Read(key, id) => {
            let at = a.feed_view.order.as_ref().and_then(|order| {
                order.entries.iter().position(|(source, slot, post)| {
                    order.feeds[*slot].posts[*post].id == id && order.sources[*source].key() == key
                })
            });
            open_reader(a, (key, id), at.unwrap_or(0));
        }
        Action::Close => a.feed_view.reader = None,
        Action::Url(url) => {
            if url.starts_with("https://") {
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
        Action::Save(key, id) => {
            let Some((source, post)) = find_post(a, &key, &id) else {
                return;
            };
            let text = post.markdown(&source);
            let telegram = source.platform == Platform::Telegram;
            crate::import_material::open_text(a, text, telegram);
        }
        Action::FullScreen(key, id) => {
            let Some((source, post)) = find_post(a, &key, &id) else {
                return;
            };
            let body = match (&post.body, source.platform) {
                (Some(body), _) => body.as_str(),
                (None, Platform::Telegram) => post.rest(),
                (None, Platform::Naver) => post.text.as_str(),
            };
            let mut byline = source.name().to_owned();
            if let Some(time) = post.time {
                byline.push_str(&format!(
                    " · {}",
                    time.with_timezone(&chrono::Local).format("%Y.%m.%d %H:%M")
                ));
            }
            let opening = crate::md_reader::Opening {
                source: crate::md_reader::Source::Text(format!("feed:{key}:{id}")),
                title: post.headline(),
                byline,
                overline: platform_short(source.platform, a.prefs.english).to_owned(),
                text: crate::reading_tools::plain_markdown(body),
                pdf: None,
                images: Vec::new(),
            };
            crate::md_reader::open(a, ctx, opening);
        }
        Action::AskRemove(key) => a.feed_view.remove = Some(key),
        Action::KeepSource => a.feed_view.remove = None,
        Action::Remove(key) => {
            unfollow(a, &key);
            a.feed_view.remove = None;
            a.persist();
        }
        Action::More => a.feed_view.shown += PAGE,
        Action::ClearErrors => a.feeds.add_error = None,
        Action::ClearBulk => a.feeds.bulk = None,
        Action::PickFile => {
            let picked = rfd::FileDialog::new()
                .add_filter(
                    if a.prefs.english {
                        "Address lists"
                    } else {
                        "주소 목록"
                    },
                    &[
                        "txt", "csv", "tsv", "opml", "xml", "html", "htm", "md", "json",
                    ],
                )
                .pick_file();
            if let Some(path) = picked {
                apply(a, ctx, Action::Files(vec![path]));
            }
        }
        Action::Files(paths) => {
            let en = a.prefs.english;
            let view = &mut a.feed_view;
            let mut found = Vec::new();
            let mut unreadable = Vec::new();
            for path in &paths {
                match file_addresses(path, view.platform) {
                    Ok(items) => found.extend(items),
                    Err(_) => unreadable.push(
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    ),
                }
            }
            let mut present = crate::feeds::extract(&view.input, view.platform);
            let mut added = 0;
            for (platform, handle, topic) in found {
                let item = (platform, handle);
                if present.contains(&item) {
                    continue;
                }
                if !view.input.trim().is_empty() && !view.input.ends_with('\n') {
                    view.input.push('\n');
                }
                view.input.push_str(&address_line(item.0, &item.1, topic));
                present.push(item);
                added += 1;
            }
            view.invalid = false;
            a.feeds.add_error = None;
            view.file_note = Some(if !unreadable.is_empty() {
                if en {
                    format!(
                        "Could not read {} (text files up to 4 MB).",
                        unreadable.join(", ")
                    )
                } else {
                    format!(
                        "{}을(를) 읽지 못했습니다 (4MB 이하의 텍스트 파일).",
                        unreadable.join(", ")
                    )
                }
            } else if added == 0 {
                t(
                    en,
                    "파일에서 새 주소를 찾지 못했습니다.",
                    "No new addresses in the file.",
                )
                .to_owned()
            } else if en {
                format!("Added {added} addresses from the file. Check them, then press Follow.")
            } else {
                format!("파일에서 주소 {added}개를 넣었습니다. 확인한 뒤 구독을 누르세요.")
            });
        }
        Action::ToggleLink => {
            let view = &mut a.feed_view;
            view.link = !view.link;
            view.reveal_link = view.link;
            view.unlink = false;
            view.link_invalid = false;
            if !view.link {
                a.feed_link.cancel();
            }
        }
        Action::OpenLink => {
            a.feed_view.link = true;
            a.feed_view.reveal_link = true;
        }
        Action::LinkStart => match link_values(&a.feed_view) {
            Some((id, hash, phone)) => {
                a.feed_view.link_invalid = false;
                a.feed_link.start(ctx, id, hash, phone);
            }
            None => a.feed_view.link_invalid = true,
        },
        Action::LinkCode => {
            let code = std::mem::take(&mut a.feed_view.code);
            a.feed_link.code(&code);
        }
        Action::LinkPassword => {
            let secret = std::mem::take(&mut a.feed_view.secret);
            a.feed_link.password(secret);
        }
        Action::LinkCancel => a.feed_link.cancel(),
        Action::ClearLinkProblem => a.feed_link.problem = None,
        Action::LinkSync => a.feed_link.sync(ctx),
        Action::AskUnlink(ask) => a.feed_view.unlink = ask,
        Action::Unlink => {
            a.feed_view.unlink = false;
            a.feed_link.unlink();
        }
    }
}

/// Whether every fetched post has been searched for the user's stocks. For the bench.
#[cfg(test)]
pub(crate) fn scanned(a: &mut Atlas) -> bool {
    let generation = a.feeds.generation;
    !a.feed_view
        .mentions
        .update(&a.stocks, &a.feeds.feeds, generation)
}

/// Opens the list as far as a number of rows. For the bench.
#[cfg(test)]
pub(crate) fn show_rows(a: &mut Atlas, rows: usize) {
    a.feed_view.shown = rows;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_times_read_naturally() {
        let now = Utc::now();
        assert_eq!(ago(now, false), "방금");
        assert_eq!(ago(now - chrono::Duration::minutes(5), false), "5분 전");
        assert_eq!(ago(now - chrono::Duration::hours(3), false), "3시간 전");
        assert_eq!(ago(now - chrono::Duration::days(2), false), "2일 전");
        assert_eq!(ago(now - chrono::Duration::hours(3), true), "3h ago");
        let old = now - chrono::Duration::days(40);
        assert_eq!(
            ago(old, false),
            old.with_timezone(&chrono::Local)
                .format("%Y.%m.%d")
                .to_string()
        );
    }

    #[test]
    fn account_values_are_checked_before_signing_in() {
        let mut view = View {
            api_id: " 1234567 ".into(),
            api_hash: "0123456789ABCDEF0123456789abcdef".into(),
            phone: "+82 10-1234-5678".into(),
            ..View::default()
        };
        assert_eq!(
            link_values(&view),
            Some((
                1234567,
                "0123456789abcdef0123456789abcdef".into(),
                "+821012345678".into()
            ))
        );
        view.api_hash.pop();
        assert_eq!(link_values(&view), None);
        view.api_hash.push('f');
        view.api_id = "abc".into();
        assert_eq!(link_values(&view), None);
        view.api_id = "1".into();
        view.phone = "010".into();
        assert_eq!(link_values(&view), None);
    }

    #[test]
    fn file_addresses_read_utf8_and_euc_kr_lists() {
        let folder = tempfile::tempdir().expect("folder");
        let opml = folder.path().join("blogs.opml");
        std::fs::write(
            &opml,
            r#"<opml><body><outline text="가치" xmlUrl="https://rss.blog.naver.com/value_note.xml"/><outline htmlUrl="https://blog.naver.com/macro_kr"/></body></opml>"#,
        )
        .expect("write");
        assert_eq!(
            file_addresses(&opml, Platform::Naver).expect("read"),
            vec![
                (Platform::Naver, "value_note".to_owned(), None),
                (Platform::Naver, "macro_kr".to_owned(), None)
            ]
        );
        let csv = folder.path().join("blogs.csv");
        let (bytes, _, _) = encoding_rs::EUC_KR.encode(
            "이름,주소\n가치 노트,https://blog.naver.com/value_note\n거시·시황,https://blog.naver.com/macro_kr,매크로 노트\n",
        );
        std::fs::write(&csv, bytes).expect("write");
        assert_eq!(
            file_addresses(&csv, Platform::Naver).expect("read"),
            vec![
                (Platform::Naver, "value_note".to_owned(), None),
                (Platform::Naver, "macro_kr".to_owned(), Some(Topic::Macro))
            ]
        );
        assert_eq!(
            address_line(Platform::Telegram, "macro", None),
            "https://t.me/macro"
        );
        // The form keeps a list's topic, so following from it files the blog there.
        let line = address_line(Platform::Naver, "macro_kr", Some(Topic::Macro));
        assert_eq!(line, "거시·시황,https://blog.naver.com/macro_kr");
        assert_eq!(
            crate::feeds::extract_listed(&line, Platform::Naver),
            vec![(Platform::Naver, "macro_kr".to_owned(), Some(Topic::Macro))]
        );
    }

    #[test]
    fn filters_split_channels_and_blogs() {
        let samples = crate::feeds::sample(Utc::now());
        let (channel, blog) = (&samples[0].0, &samples[1].0);
        assert!(matches_filter(channel, 0) && matches_filter(blog, 0));
        assert!(matches_filter(channel, 1) && !matches_filter(blog, 1));
        assert!(!matches_filter(channel, 2) && matches_filter(blog, 2));
    }

    #[test]
    fn a_topic_list_only_retopics_followed_blogs_and_choices_survive_reopening() {
        use crate::{database::Database, feeds_topics::RULES};
        use eframe::App;
        let dir = tempfile::tempdir().expect("folder");
        let ctx = egui::Context::default();
        let open = || {
            Atlas::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                Database::open(dir.path()).expect("database"),
            )
        };
        let mut a = open();
        a.prefs.feeds.sources.push(Source {
            platform: Platform::Naver,
            handle: "homes".into(),
            title: "검토용 부동산 노트".into(),
            topic: Some(Topic::RealEstate),
            judged: RULES,
            ..Source::default()
        });
        let key = a.prefs.feeds.sources[0].key();
        a.feed_view.platform = Platform::Naver;
        a.feed_view.input = "거시·시황,https://blog.naver.com/homes,검토용 부동산 노트".into();
        apply(&mut a, &ctx, Action::Submit);
        let source = &a.prefs.feeds.sources[0];
        assert_eq!(
            a.prefs.feeds.sources.len(),
            1,
            "a followed blog is not added again"
        );
        assert_eq!((source.topic, source.chosen), (Some(Topic::Macro), true));
        assert_eq!(a.prefs.feeds.selected.as_deref(), Some(key.as_str()));
        // Showing one topic, then filing the open blog elsewhere: the tab follows it.
        apply(&mut a, &ctx, Action::Topic(Some(Topic::Macro)));
        assert_eq!(a.prefs.feeds.selected.as_deref(), Some(key.as_str()));
        apply(&mut a, &ctx, Action::SetTopic(key.clone(), Topic::Bio));
        assert_eq!(a.prefs.feeds.topic, Some(Topic::Bio));
        apply(&mut a, &ctx, Action::Topic(Some(Topic::Macro)));
        assert_eq!(
            a.prefs.feeds.selected, None,
            "a hidden blog is no longer picked"
        );
        a.on_exit(None);

        let mut again = open();
        let source = &again.prefs.feeds.sources[0];
        assert_eq!((source.topic, source.chosen), (Some(Topic::Bio), true));
        assert_eq!(again.prefs.feeds.topic, Some(Topic::Macro));
        // Back to automatic: with no posts yet it waits for the next download.
        apply(&mut again, &ctx, Action::AutoTopic(key));
        let source = &again.prefs.feeds.sources[0];
        assert_eq!((source.chosen, source.judged), (false, 0));
        again.on_exit(None);
    }

    #[test]
    fn sources_group_under_their_topics_in_tab_order_and_fold() {
        let blog = |handle: &str, topic: Option<Topic>| Source {
            platform: Platform::Naver,
            handle: handle.into(),
            title: format!("{handle} 노트"),
            topic,
            ..Source::default()
        };
        let sources = [
            blog("macro_a", Some(Topic::Macro)),
            blog("chips", Some(Topic::Semiconductor)),
            blog("macro_b", Some(Topic::Macro)),
            blog("unjudged", None),
        ];
        let refs: Vec<&Source> = sources.iter().collect();
        let groups: Vec<(Topic, Vec<&str>)> = topic_groups(&refs)
            .into_iter()
            .map(|(topic, members)| (topic, members.iter().map(|s| s.handle.as_str()).collect()))
            .collect();
        assert_eq!(
            groups,
            vec![
                (Topic::Semiconductor, vec!["chips"]),
                (Topic::Macro, vec!["macro_a", "macro_b"]),
                (Topic::Unsorted, vec!["unjudged"]),
            ]
        );
        // Posts of every topic read together name their topic; one topic's posts do not.
        let post = Post::default();
        assert_eq!(
            meta_line(&sources[0], &post, true, true, true, false),
            "macro_a 노트 · 거시·시황"
        );
        assert_eq!(
            meta_line(&sources[0], &post, true, false, true, false),
            "macro_a 노트"
        );

        let dir = tempfile::tempdir().expect("folder");
        let ctx = egui::Context::default();
        let mut a = Atlas::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            crate::database::Database::open(dir.path()).expect("database"),
        );
        apply(&mut a, &ctx, Action::Fold(Topic::Macro));
        apply(&mut a, &ctx, Action::Fold(Topic::Bio));
        apply(&mut a, &ctx, Action::Fold(Topic::Macro));
        assert_eq!(a.feed_view.folded, vec![Topic::Bio]);
    }

    #[test]
    fn posts_sit_under_day_headings() {
        let today = chrono::Local::now().date_naive();
        let at = |days: i64| Some(Utc::now() - chrono::Duration::days(days));
        assert_eq!(day_group(at(0), today), 0);
        assert_eq!(day_group(at(1), today), 1);
        assert_eq!(day_group(at(4), today), 2);
        assert_eq!(day_group(at(30), today), 3);
        assert_eq!(day_group(None, today), 3);
        assert_eq!(day_label(1, false), "어제");
    }

    #[test]
    fn search_new_posts_reading_on_and_tidying_work_on_the_shown_posts() {
        let dir = tempfile::tempdir().expect("folder");
        let ctx = egui::Context::default();
        let mut a = Atlas::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            crate::database::Database::open(dir.path()).expect("database"),
        );
        let now = Utc::now();
        let hours = |h: i64| Some(now - chrono::Duration::hours(h));
        let post = |id: &str, title: &str, h: i64| Post {
            id: id.into(),
            title: title.into(),
            url: format!("https://blog.naver.com/x/{id}"),
            time: hours(h),
            ..Post::default()
        };
        let source = |handle: &str, seen: i64| Source {
            platform: Platform::Naver,
            handle: handle.into(),
            title: format!("{handle} 노트"),
            seen: hours(seen),
            topic: Some(Topic::Semiconductor),
            chosen: true,
            ..Source::default()
        };
        a.prefs.feeds.sources = vec![source("chips", 5), source("quiet", 1), source("empty", 1)];
        let feed = |posts: Vec<Post>| {
            std::sync::Arc::new(crate::feeds::Feed {
                posts,
                fetched: Some(now),
                ..crate::feeds::Feed::default()
            })
        };
        // Newest first, as kept: two posts after `chips` was last seen.
        a.feeds.feeds.insert(
            "naver-chips".into(),
            feed(vec![
                post("c3", "HBM 증설", 2),
                post("c2", "파운드리 가동률", 3),
                post("c1", "장비 수주", 30),
            ]),
        );
        a.feeds.feeds.insert(
            "naver-quiet".into(),
            feed(vec![post("q1", "오래전 글", 24 * 400)]),
        );
        a.feeds.feeds.insert("naver-empty".into(), feed(Vec::new()));
        let shown = |a: &mut Atlas| {
            mark_seen(a);
            sort_posts(a, &ctx);
            let order = a.feed_view.order.as_ref().expect("sorted");
            let ids: Vec<String> = order
                .entries
                .iter()
                .map(|(_, slot, post)| order.feeds[*slot].posts[*post].id.clone())
                .collect();
            (order.total, ids)
        };
        assert_eq!(shown(&mut a).1, ["c3", "c2", "c1", "q1"]);

        // Every word must be found, in either case; the source's name counts too.
        apply(&mut a, &ctx, Action::Query("hbm".into()));
        assert_eq!(shown(&mut a), (1, vec!["c3".to_owned()]));
        apply(&mut a, &ctx, Action::Query("quiet 오래전".into()));
        assert_eq!(shown(&mut a).1, ["q1"]);
        apply(&mut a, &ctx, Action::Query("없는 말".into()));
        assert_eq!(shown(&mut a).0, 0);
        apply(&mut a, &ctx, Action::Query(String::new()));

        // Only the posts new on this visit, and none once they are marked read.
        apply(&mut a, &ctx, Action::FreshOnly(true));
        assert!(a.prefs.feeds.fresh_only);
        assert_eq!(shown(&mut a).1, ["c3", "c2"]);
        assert_eq!(new_posts(&a, &a.prefs.feeds.sources[0]), 2);
        apply(&mut a, &ctx, Action::MarkRead);
        assert_eq!(shown(&mut a).0, 0);
        assert_eq!(new_posts(&a, &a.prefs.feeds.sources[0]), 0);
        apply(&mut a, &ctx, Action::FreshOnly(false));
        shown(&mut a);

        // J from the list opens the first post; J and K read on through the list.
        apply(&mut a, &ctx, Action::Step(false));
        assert_eq!(a.feed_view.reader, None);
        apply(&mut a, &ctx, Action::Step(true));
        assert_eq!(
            a.feed_view.reader,
            Some(("naver-chips".into(), "c3".into()))
        );
        apply(&mut a, &ctx, Action::Step(true));
        apply(&mut a, &ctx, Action::Step(true));
        assert_eq!(
            a.feed_view.reader,
            Some(("naver-chips".into(), "c1".into()))
        );
        apply(&mut a, &ctx, Action::Step(false));
        assert_eq!(
            a.feed_view.reader,
            Some(("naver-chips".into(), "c2".into()))
        );
        apply(&mut a, &ctx, Action::Step(true));
        apply(&mut a, &ctx, Action::Step(true));
        apply(&mut a, &ctx, Action::Step(true));
        assert_eq!(
            a.feed_view.reader,
            Some(("naver-quiet".into(), "q1".into()))
        );
        // Ctrl+F on the page goes back to the list with the keyboard in its search box.
        a.prefs.page = Page::Feeds;
        assert!(find(&mut a));
        assert!(a.feed_view.reader.is_none() && a.feed_view.find);

        // The sources to look after, by trouble; unfollowing a group keeps them out.
        let troubles: Vec<(Trouble, String)> = troubled(&a)
            .into_iter()
            .map(|(trouble, source)| (trouble, source.handle.clone()))
            .collect();
        assert_eq!(
            troubles,
            [
                (Trouble::Empty, "empty".into()),
                (Trouble::Quiet, "quiet".into())
            ]
        );
        apply(&mut a, &ctx, Action::Health(true));
        assert!(a.feed_view.health && a.feed_view.reader.is_none());
        apply(&mut a, &ctx, Action::AskDrop(Some(Trouble::Empty)));
        apply(&mut a, &ctx, Action::Drop(Trouble::Empty));
        let left: Vec<&str> = a
            .prefs
            .feeds
            .sources
            .iter()
            .map(|s| s.handle.as_str())
            .collect();
        assert_eq!(left, ["chips", "quiet"]);
        assert!(a.prefs.feeds.dismissed.contains(&"naver-empty".to_owned()));
        assert_eq!(a.feed_view.drop, None);
        // Picking a source leaves the list of troubles.
        apply(&mut a, &ctx, Action::Select(Some("naver-quiet".into())));
        assert!(!a.feed_view.health);
        apply(&mut a, &ctx, Action::FoldAll(true));
        assert_eq!(a.feed_view.folded.len(), Topic::ALL.len());
        apply(&mut a, &ctx, Action::FoldAll(false));
        assert!(a.feed_view.folded.is_empty());
    }

    #[test]
    fn kept_favourite_and_own_stock_posts_have_lists_of_their_own() {
        let dir = tempfile::tempdir().expect("folder");
        let ctx = egui::Context::default();
        let mut a = Atlas::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            crate::database::Database::open(dir.path()).expect("database"),
        );
        a.stocks = vec![crate::domain::Stock {
            id: "gaon".into(),
            name: "가온소재".into(),
            ..Default::default()
        }];
        let samples = crate::feeds::sample(Utc::now());
        for (source, feed) in samples {
            a.feeds
                .feeds
                .insert(source.key(), std::sync::Arc::new(feed));
            a.prefs.feeds.sources.push(source);
        }
        let shown = |a: &mut Atlas| {
            mark_seen(a);
            a.feed_view
                .mentions
                .update(&a.stocks, &a.feeds.feeds, a.feeds.generation);
            sort_posts(a, &ctx);
            let order = a.feed_view.order.as_ref().expect("sorted");
            order
                .entries
                .iter()
                .map(|(_, slot, post)| order.feeds[*slot].posts[*post].id.clone())
                .collect::<Vec<_>>()
        };
        let (channel, blog) = ("telegram-sample_macro", "naver-sample_value");
        assert_eq!(shown(&mut a).len(), 5);
        assert_eq!(new_posts(&a, &a.prefs.feeds.sources[0]), 2);

        // Opening a post reads it: it is no longer new, and the list keeps its place.
        apply(&mut a, &ctx, Action::Read(channel.into(), "1204".into()));
        assert_eq!(new_posts(&a, &a.prefs.feeds.sources[0]), 1);
        apply(&mut a, &ctx, Action::Close);
        apply(&mut a, &ctx, Action::FreshOnly(true));
        assert_eq!(shown(&mut a), ["1203", "224500000002"]);
        // Reading on among the new posts goes on, though each leaves the list once read.
        apply(&mut a, &ctx, Action::Step(true));
        a.feed_view.order = None;
        assert_eq!(shown(&mut a), ["224500000002"]);
        apply(&mut a, &ctx, Action::Step(true));
        assert_eq!(
            a.feed_view.reader,
            Some((blog.into(), "224500000002".into()))
        );
        apply(&mut a, &ctx, Action::Close);
        apply(&mut a, &ctx, Action::FreshOnly(false));

        // The user's stock is named in one post.
        apply(&mut a, &ctx, Action::Section(Section::Mine));
        assert_eq!(shown(&mut a), ["224500000002"]);
        apply(&mut a, &ctx, Action::Stock(Some("gaon".into())));
        assert_eq!(shown(&mut a), ["224500000002"]);

        // Kept posts come latest kept first and stay after their source is unfollowed.
        apply(&mut a, &ctx, Action::Later(channel.into(), "1199".into()));
        apply(
            &mut a,
            &ctx,
            Action::Later(blog.into(), "224500000001".into()),
        );
        apply(&mut a, &ctx, Action::Remove(channel.into()));
        apply(&mut a, &ctx, Action::Section(Section::Saved));
        assert_eq!(shown(&mut a), ["224500000001", "1199"]);
        apply(&mut a, &ctx, Action::Read(channel.into(), "1199".into()));
        assert!(open_post(&a).is_some());
        apply(&mut a, &ctx, Action::Later(channel.into(), "1199".into()));
        assert_eq!(shown(&mut a), ["224500000001"]);
        assert!(open_post(&a).is_none());

        // Favourites: the last one taken out leaves the shelf.
        apply(&mut a, &ctx, Action::Pin(blog.into()));
        apply(&mut a, &ctx, Action::Section(Section::Pinned));
        assert_eq!(shown(&mut a).len(), 2);
        apply(&mut a, &ctx, Action::Pin(blog.into()));
        assert_eq!(a.feed_view.section, Section::All);

        let source = &a.prefs.feeds.sources[0];
        assert!(named(source, "가치 노트") && named(source, "SAMPLE_") && !named(source, "매크로"));
        assert_eq!(
            (badge_text(99), badge_text(100)),
            ("99".into(), "99+".into())
        );
    }
}

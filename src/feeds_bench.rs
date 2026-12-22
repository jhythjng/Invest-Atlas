//! 구독 660곳 규모 측정 (가짜 데이터, 네트워크 없음).
//!
//! `cargo test --release --lib feeds_bench -- --ignored --nocapture --test-threads 1`
//! 시작할 때 저장된 글 읽기, 텔레 블로그 화면 그리기, 30분마다 새 글 확인을 잽니다.
use crate::{
    app::{Atlas, Page, Preferences},
    database::Database,
    feeds::{Failure, Feed, Platform, Post, Source},
};
use chrono::{DateTime, Duration as Span, Utc};
use eframe::{egui, App};
use std::time::{Duration, Instant};

const SOURCES: usize = 660;
/// 네이버 RSS 한 번에 오는 글 수와 비슷하게. 오래 쓰면 구독마다 200개까지 쌓이므로
/// `FEEDS_BENCH_POSTS=200`으로도 잰다.
fn posts() -> usize {
    std::env::var("FEEDS_BENCH_POSTS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(50)
}
/// 가짜 다운로드 한 번에 걸리는 시간.
const LATENCY: Duration = Duration::from_millis(20);

const WORDS: [&str; 12] = [
    "반도체 메모리 업황 점검",
    "바이오 임상 결과 정리",
    "2차전지 양극재 수요",
    "전력기기 수주 동향",
    "조선 철강 업황",
    "화장품 수출 데이터",
    "아파트 분양 일정",
    "FOMC 금리와 환율",
    "미국주식 실적 시즌",
    "기업분석 밸류에이션",
    "주말 여행 맛집",
    "이번 주 메모",
];

fn handle(index: usize) -> String {
    format!("qa_blog_{index:03}")
}

fn fake_feed(index: usize, now: DateTime<Utc>, posts: usize) -> Feed {
    let title = format!("검토용 블로그 {index:03}");
    Feed {
        title: title.clone(),
        description: "검토용 합성 블로그".into(),
        fetched: Some(now),
        posts: (0..posts)
            .map(|n| Post {
                id: format!("2245{index:03}{n:05}"),
                url: format!("https://blog.naver.com/{}/2245{index:03}{n:05}", handle(index)),
                time: Some(now - Span::minutes((n * 97 + index) as i64)),
                title: format!("{} {n}", WORDS[(index + n) % WORDS.len()]),
                text: "검토용 합성 본문입니다. 최근 실적과 업황을 정리하고 다음 분기에 확인할 지표를 적었습니다. 숫자는 모두 가짜입니다".into(),
                category: WORDS[index % WORDS.len()].split(' ').next().unwrap_or("").into(),
                tags: vec!["검토".into(), "합성".into()],
                media: n % 3,
                ..Post::default()
            })
            .collect(),
    }
}

fn fake_fetch(platform: Platform, handle: &str) -> Result<Feed, Failure> {
    std::thread::sleep(LATENCY);
    let index = handle
        .trim_start_matches("qa_blog_")
        .parse()
        .map_err(|_| Failure::Missing)?;
    assert_eq!(platform, Platform::Naver);
    Ok(fake_feed(index, Utc::now(), 50))
}

fn input() -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440., 900.),
        )),
        ..Default::default()
    }
}

fn ms(duration: Duration) -> String {
    format!("{:.1}ms", duration.as_secs_f64() * 1000.)
}

struct Frames(Vec<Duration>);

impl Frames {
    fn summary(&mut self) -> String {
        self.0.sort();
        let total: Duration = self.0.iter().sum();
        format!(
            "{} frames, median {}, max {}, total {}",
            self.0.len(),
            ms(self.0[self.0.len() / 2]),
            ms(*self.0.last().unwrap()),
            ms(total)
        )
    }
}

#[test]
#[ignore = "measurement; run with --ignored --nocapture"]
fn six_hundred_sixty_sources() {
    let dir = tempfile::tempdir().unwrap();
    let now = Utc::now();
    let cache = dir.path().join("cache/feeds-v1");
    std::fs::create_dir_all(&cache).unwrap();
    let mut prefs = Preferences::default();
    for index in 0..SOURCES {
        let feed = fake_feed(index, now, posts());
        prefs.feeds.sources.push(Source {
            platform: Platform::Naver,
            handle: handle(index),
            title: feed.title.clone(),
            added: Some(now - Span::days(30)),
            seen: Some(now - Span::hours(6)),
            ..Source::default()
        });
        std::fs::write(
            cache.join(format!("naver-{}.json", handle(index))),
            serde_json::to_vec(&feed).unwrap(),
        )
        .unwrap();
    }
    prefs.page = Page::Feeds;
    let db = Database::open(dir.path()).unwrap();
    db.set_setting("preferences", &serde_json::to_string(&prefs).unwrap())
        .unwrap();

    let ctx = egui::Context::default();
    let started = Instant::now();
    let mut app = Atlas::new(&eframe::CreationContext::_new_kittest(ctx.clone()), db);
    let opened = started.elapsed();
    app.feeds.fetcher = fake_fetch;
    let mut frame = eframe::Frame::_new_kittest();
    let mut run = |app: &mut Atlas| {
        let time = Instant::now();
        let _ = ctx.run(input(), |ctx| app.update(ctx, &mut frame));
        time.elapsed()
    };

    // 1. 시작: 저장된 글을 모두 읽을 때까지.
    let mut startup = Frames(Vec::new());
    let limit = Instant::now() + Duration::from_secs(60);
    while app.restoring || app.feeds.feeds.len() < SOURCES {
        startup.0.push(run(&mut app));
        assert!(Instant::now() < limit, "cache did not load");
        std::thread::sleep(Duration::from_millis(1));
    }
    let loaded = started.elapsed();
    println!(
        "[startup] {SOURCES} sources × {} posts · Atlas::new {} · all caches in memory after {} · {}",
        posts(),
        ms(opened),
        ms(loaded),
        startup.summary()
    );
    assert!(
        app.feeds.loading.is_empty(),
        "fresh caches must not be fetched"
    );

    // 목록 정렬은 글만 바뀌면 400ms에 한 번이므로, 모든 글이 들어간 뒤에 잰다.
    std::thread::sleep(Duration::from_millis(450));
    // 내 종목 40개의 이름을 모든 글에서 찾는다. 한 프레임에 조금씩 나눠 한다.
    app.stocks = (0..40)
        .map(|index| crate::domain::Stock {
            name: match index {
                0 => "양극재".into(),
                1 => "화장품".into(),
                _ => format!("검토기업{index}"),
            },
            ..Default::default()
        })
        .collect();
    let mut scan = Frames(Vec::new());
    let started = Instant::now();
    loop {
        scan.0.push(run(&mut app));
        if crate::feeds_view::scanned(&mut app) {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "scan did not finish"
        );
    }
    println!(
        "[mentions] 40 stocks · done after {} · {}",
        ms(started.elapsed()),
        scan.summary()
    );

    // 2. 화면: 텔레 블로그 전체 목록을 그대로 그린다.
    let mut render = Frames(Vec::new());
    for _ in 0..40 {
        render.0.push(run(&mut app));
    }
    println!("[render] feeds page, all sources · {}", render.summary());

    crate::feeds_view::show_rows(&mut app, 1200);
    let mut long = Frames(Vec::new());
    for _ in 0..40 {
        long.0.push(run(&mut app));
    }
    println!("[render] 1200 rows opened · {}", long.summary());
    crate::feeds_view::show_rows(&mut app, 0);

    // 3. 30분마다 새 글 확인: 모두 오래된 것으로 보고 한 번에 확인한다.
    app.feeds.refresh();
    let mut refresh = Frames(Vec::new());
    let started = Instant::now();
    let limit = started + Duration::from_secs(120);
    refresh.0.push(run(&mut app));
    while !app.feeds.loading.is_empty() {
        refresh.0.push(run(&mut app));
        assert!(Instant::now() < limit, "refresh did not finish");
        std::thread::sleep(Duration::from_millis(4));
    }
    let finished = started.elapsed();
    println!(
        "[refresh] {SOURCES} sources × {} latency, done after {} · {}",
        ms(LATENCY),
        ms(finished),
        refresh.summary()
    );
    app.on_exit(None);
}

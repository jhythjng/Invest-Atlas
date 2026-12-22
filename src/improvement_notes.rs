//! 개선 메모: a screenshot and a one-line note about something to fix in the
//! app, kept as plain files in the data folder (`개선 메모/개선요청` and
//! `개선 메모/완료`) so they can be read and handed over outside the app.
//!
//! Each note is one folder holding `메모.md` and, when the capture worked,
//! `화면.png`. Red numbered boxes drawn on the picture add `화면-표시.png`
//! and a `## 표시` section with one line to change per number, each saying
//! what kind of change it is and which element it means. Nothing here
//! keeps a password or key: the screenshot arrives with the secret fields
//! already painted black, and every text that is written goes through
//! [`redact`] first.

use anyhow::Context as _;
use eframe::egui::{Color32, ColorImage, Rect};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const FOLDER: &str = "개선 메모";
const IMAGE: &str = "화면.png";
const MARKED: &str = "화면-표시.png";
const NOTE: &str = "메모.md";
const HIDDEN: &str = "[가림]";
const ERRORS: &str = "## 최근 오류";
const MARKS: &str = "## 표시";
const REQUEST: &str = "## 요청 내용";
const NOW: &str = "- 지금 불편한 점: ";
const GOAL: &str = "- 완료 기준: ";
const NOTHING: &str = "(할 일 없음)";
/// The most boxes one picture takes.
pub(crate) const MAX_MARKS: usize = 20;
/// The red of the boxes, in the app and on the saved picture.
pub(crate) const RED: Color32 = Color32::from_rgb(230, 40, 40);

/// The two folders a note moves between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Bin {
    #[default]
    Open,
    Done,
}

impl Bin {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Open => "개선요청",
            Self::Done => "완료",
        }
    }

    /// `완료로`, `개선요청으로`: the folder with its direction particle.
    pub(crate) fn towards(self) -> &'static str {
        match self {
            Self::Open => "개선요청으로",
            Self::Done => "완료로",
        }
    }

    pub(crate) fn other(self) -> Self {
        match self {
            Self::Open => Self::Done,
            Self::Done => Self::Open,
        }
    }

    pub(crate) fn dir(self, root: &Path) -> PathBuf {
        root.join(FOLDER).join(self.name())
    }
}

/// What is written for one note. The text fields are redacted again when
/// they are written, so a caller cannot leak a secret by forgetting to.
#[derive(Clone, Debug)]
pub(crate) struct Draft {
    pub memo: String,
    pub screen: String,
    pub when: chrono::DateTime<chrono::Local>,
    /// Recent errors, oldest first, each already prefixed with its time.
    pub errors: Vec<String>,
    /// App version, window size, theme and the like, one item each.
    pub details: Vec<String>,
    /// The screen with its secret fields already painted black.
    pub image: Option<Arc<ColorImage>>,
    /// Values typed into secret fields at the time of the capture.
    pub secrets: Vec<String>,
    /// Red boxes drawn on the picture, numbered from 1 in this order.
    pub marks: Vec<Mark>,
    /// Pixels of the picture per point of the window.
    pub scale: f32,
    /// What is wrong now, and what must be true once it is fixed. Both may
    /// be left empty.
    pub problem: String,
    pub goal: String,
}

/// The kind of change a box asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Text,
    Add,
    Move,
    Look,
    Remove,
    Bug,
}

impl Ask {
    pub(crate) const ALL: [Self; 6] = [
        Self::Text,
        Self::Add,
        Self::Move,
        Self::Look,
        Self::Remove,
        Self::Bug,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Text => "글자 바꾸기",
            Self::Add => "기능 추가",
            Self::Move => "위치·크기",
            Self::Look => "모양",
            Self::Remove => "없애기",
            Self::Bug => "오류",
        }
    }

    /// What to write in the box's line for this kind of change.
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Text => "덧붙일 말 (선택)",
            Self::Add => "누르면 무엇이 되면 좋을까요?",
            Self::Move => "어디로, 얼마나 옮기거나 키울까요?",
            Self::Look => "색 · 굵기 · 간격을 어떻게 바꿀까요?",
            Self::Remove => "덧붙일 말 (선택)",
            Self::Bug => "무엇을 했고, 어떻게 되어야 하나요?",
        }
    }
}

/// A red box on the picture and what to change there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    /// Where the box is, in points from the window's top left corner.
    pub rect: Rect,
    /// What to change there, in one line.
    pub note: String,
    /// The words painted inside the box when the picture was taken.
    pub words: Vec<String>,
    pub ask: Option<Ask>,
    /// The element that was pressed to make the box, such as `버튼 ‘산업’`.
    pub target: String,
    /// For [`Ask::Text`]: the words now and the words wanted.
    pub from: String,
    pub to: String,
}

impl Mark {
    pub(crate) fn new(rect: Rect) -> Self {
        Self {
            rect,
            note: String::new(),
            words: Vec::new(),
            ask: None,
            target: String::new(),
            from: String::new(),
            to: String::new(),
        }
    }

    /// The instruction in one line without the kind: the new words, the
    /// note, or for a removal the kind itself. Empty when nothing says what
    /// to do.
    pub(crate) fn wish(&self) -> String {
        let note = one_line(&self.note);
        let (from, to) = (one_line(&self.from), one_line(&self.to));
        let main = match self.ask {
            Some(Ask::Text) if !to.is_empty() && from.is_empty() => format!("‘{to}’(으)로"),
            Some(Ask::Text) if !to.is_empty() => format!("‘{from}’ → ‘{to}’"),
            Some(Ask::Remove) if note.is_empty() => "이 부분을 없애기".into(),
            _ => String::new(),
        };
        match (main.is_empty(), note.is_empty()) {
            (true, _) => note,
            (false, true) => main,
            (false, false) => format!("{main} · {note}"),
        }
    }
}

/// One saved note as the list shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub folder: PathBuf,
    pub memo: String,
    pub screen: String,
    pub when: String,
    pub errors: usize,
    pub image: bool,
    /// Boxes counted in the `## 표시` section.
    pub marks: usize,
    /// `화면-표시.png` is there.
    pub marked: bool,
    /// Boxes that do not say what to do.
    pub blank: usize,
    /// The kinds of change asked for, in the order they appear.
    pub asks: Vec<&'static str>,
    pub goal: String,
}

impl Entry {
    pub(crate) fn image_path(&self) -> PathBuf {
        self.folder.join(IMAGE)
    }

    /// The picture to open: the one with the boxes when there is one.
    pub(crate) fn shown_path(&self) -> PathBuf {
        if self.marked {
            self.folder.join(MARKED)
        } else {
            self.image_path()
        }
    }
}

/// Writes the note into `개선요청` and returns its folder. The files go into
/// a hidden folder first and are renamed into place, so the list never
/// shows a half-written note.
pub(crate) fn save(root: &Path, draft: &Draft) -> anyhow::Result<PathBuf> {
    let bin = Bin::Open.dir(root);
    std::fs::create_dir_all(&bin)
        .with_context(|| format!("{} 폴더를 만들 수 없습니다", Bin::Open.name()))?;
    let home = home();
    let clean = |text: &str| redact(text, &draft.secrets, home.as_deref());
    let memo = one_line(&clean(&draft.memo));
    let screen = one_line(&clean(&draft.screen));
    let staging = tempfile::Builder::new()
        .prefix(".작성 중-")
        .tempdir_in(&bin)
        .context("임시 폴더를 만들 수 없습니다")?;
    if let Some(image) = &draft.image {
        write_png(&staging.path().join(IMAGE), image).context("화면 사진을 저장할 수 없습니다")?;
    }
    // The boxes go on a copy, so the plain picture stays as it was taken.
    let marked = draft.image.as_ref().filter(|_| !draft.marks.is_empty());
    if let Some(image) = marked {
        let mut copy = (**image).clone();
        burn(&mut copy, &draft.marks, draft.scale);
        write_png(&staging.path().join(MARKED), &copy)
            .context("표시한 화면을 저장할 수 없습니다")?;
    }
    let mut text = format!(
        "# {}\n\n- 화면: {}\n- 시각: {}\n",
        if memo.is_empty() {
            "(메모 없음)"
        } else {
            &memo
        },
        screen,
        draft.when.format("%Y-%m-%d %H:%M:%S")
    );
    for detail in &draft.details {
        text.push_str(&format!("- {}\n", one_line(&clean(detail))));
    }
    let problem = one_line(&clean(&draft.problem));
    let goal = one_line(&clean(&draft.goal));
    if !problem.is_empty() || !goal.is_empty() {
        text.push_str(&format!("\n{REQUEST}\n\n"));
        for (label, line) in [(NOW, &problem), (GOAL, &goal)] {
            if !line.is_empty() {
                text.push_str(&format!("{label}{line}\n"));
            }
        }
    }
    text.push_str(&format!("\n{ERRORS}\n\n"));
    if draft.errors.is_empty() {
        text.push_str("없음\n");
    }
    for error in &draft.errors {
        text.push_str(&format!("- {}\n", one_line(&clean(error))));
    }
    if !draft.marks.is_empty() {
        text.push_str(&format!("\n{MARKS}\n\n빨간 상자 {}곳", draft.marks.len()));
        if marked.is_some() {
            text.push_str(&format!(" · 표시한 화면: {MARKED}"));
        }
        text.push_str(". 위치는 창 왼쪽 위에서 잰 pt입니다.\n\n");
        for (index, mark) in draft.marks.iter().enumerate() {
            let mut note = one_line(&clean(&mark.wish()));
            if note.is_empty() {
                note = NOTHING.into();
            }
            if let Some(ask) = mark.ask {
                note = format!("[{}] {note}", ask.label());
            }
            let rect = mark.rect;
            text.push_str(&format!(
                "{}. {}\n   - 위치: x {:.0}, y {:.0}, 너비 {:.0}, 높이 {:.0}\n",
                index + 1,
                note,
                rect.left(),
                rect.top(),
                rect.width(),
                rect.height()
            ));
            let target = one_line(&clean(&mark.target));
            if !target.is_empty() {
                text.push_str(&format!("   - 고른 요소: {target}\n"));
            }
            let words = box_words(&mark.words, &clean);
            if !words.is_empty() {
                text.push_str(&format!("   - 상자 안 글자: {words}\n"));
            }
        }
    }
    if draft.image.is_some() {
        if marked.is_some() {
            text.push_str(&format!("\n![표시한 화면]({MARKED})\n"));
        }
        text.push_str(&format!("\n![화면]({IMAGE})\n"));
    } else {
        text.push_str("\n화면 사진 없음\n");
    }
    std::fs::write(staging.path().join(NOTE), text).context("메모를 저장할 수 없습니다")?;
    let name = folder_name(&draft.when, &screen, &memo);
    let target = free_path(&bin, &name);
    let staged = staging.keep();
    if let Err(error) = std::fs::rename(&staged, &target) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(error).context("메모 폴더 이름을 정할 수 없습니다");
    }
    Ok(target)
}

/// The words in a box as one short line: each once, at most 12 and about
/// 200 characters.
fn box_words(words: &[String], clean: &dyn Fn(&str) -> String) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut length = 0;
    for word in words {
        let word: String = one_line(&clean(word)).chars().take(40).collect();
        if word.is_empty() || kept.contains(&word) {
            continue;
        }
        length += word.chars().count();
        if kept.len() >= 12 || (length > 200 && !kept.is_empty()) {
            break;
        }
        kept.push(word);
    }
    kept.join(" · ")
}

fn write_png(path: &Path, image: &ColorImage) -> anyhow::Result<()> {
    let [width, height] = image.size;
    let bytes: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    let buffer = image::RgbaImage::from_raw(width as u32, height as u32, bytes)
        .context("화면 크기가 맞지 않습니다")?;
    buffer.save_with_format(path, image::ImageFormat::Png)?;
    Ok(())
}

/// The notes in one folder, newest first. A missing folder is an empty list.
pub(crate) fn list(root: &Path, bin: Bin) -> anyhow::Result<Vec<Entry>> {
    let dir = bin.dir(root);
    let read = match std::fs::read_dir(&dir) {
        Ok(read) => read,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("{} 폴더를 읽을 수 없습니다", bin.name()))
        }
    };
    let mut entries = Vec::new();
    for item in read {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !item.file_type()?.is_dir() {
            continue;
        }
        let folder = item.path();
        let text = std::fs::read_to_string(folder.join(NOTE)).unwrap_or_default();
        let mut entry = parse(&text);
        if entry.memo.is_empty() {
            entry.memo = name.clone();
        }
        entry.image = folder.join(IMAGE).is_file();
        entry.marked = folder.join(MARKED).is_file();
        entry.folder = folder;
        entries.push((name, entry));
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(entries.into_iter().map(|(_, entry)| entry).collect())
}

fn parse(text: &str) -> Entry {
    let mut entry = Entry {
        folder: PathBuf::new(),
        memo: String::new(),
        screen: String::new(),
        when: String::new(),
        errors: 0,
        image: false,
        marks: 0,
        marked: false,
        blank: 0,
        asks: Vec::new(),
        goal: String::new(),
    };
    // `## 최근 오류` counts its items, `## 표시` its numbered boxes; a
    // section this version does not know is passed over.
    let mut section = "";
    for line in text.lines() {
        if let Some(memo) = line.strip_prefix("# ") {
            if entry.memo.is_empty() {
                entry.memo = memo.trim().to_owned();
            }
        } else if line.starts_with("## ") {
            section = match line.trim() {
                ERRORS => ERRORS,
                MARKS => MARKS,
                REQUEST => REQUEST,
                _ => "",
            };
        } else if section == ERRORS {
            entry.errors += usize::from(line.starts_with("- "));
        } else if section == MARKS {
            if let Some(text) = numbered(line) {
                entry.marks += 1;
                entry.blank += usize::from(text.ends_with(NOTHING));
                let ask = Ask::ALL
                    .into_iter()
                    .map(Ask::label)
                    .find(|label| text.starts_with(&format!("[{label}]")));
                if let Some(ask) = ask.filter(|ask| !entry.asks.contains(ask)) {
                    entry.asks.push(ask);
                }
            }
        } else if section == REQUEST {
            if let Some(goal) = line.strip_prefix(GOAL) {
                entry.goal = goal.trim().to_owned();
            }
        } else if let Some(screen) = line.strip_prefix("- 화면: ") {
            entry.screen = screen.trim().to_owned();
        } else if let Some(when) = line.strip_prefix("- 시각: ") {
            entry.when = when.trim().to_owned();
        }
    }
    entry
}

/// `3. 할 일`: the text of a numbered item at the start of the line.
fn numbered(line: &str) -> Option<&str> {
    line.split_once(". ")
        .filter(|(number, _)| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
        .map(|(_, text)| text)
}

/// One Markdown text that hands every note in `entries` over at once: each
/// note's 메모.md under its number, its pictures named by their place in
/// the data folder. Nothing outside the data folder is named, and the text
/// is redacted again.
pub(crate) fn instructions(
    bin: Bin,
    entries: &[Entry],
    now: chrono::DateTime<chrono::Local>,
) -> String {
    let mut text = format!(
        "# Investment Atlas 개선 지시서\n\n{} {}건 · {} 기준. 번호마다 화면 한 곳의 고칠 점입니다. ‘표시’의 번호는 사진의 빨간 상자 번호이고, [ ] 안은 바꾸는 종류, ‘고른 요소’와 ‘상자 안 글자’는 화면에서 찾을 단서입니다. ‘완료 기준’이 있으면 그 상태가 되어야 끝난 것입니다. 사진은 데이터 폴더의 `{FOLDER}/{}/` 아래 각 메모 폴더에 있습니다.\n",
        bin.name(),
        entries.len(),
        now.format("%Y-%m-%d %H:%M"),
        bin.name()
    );
    for (index, entry) in entries.iter().enumerate() {
        let name = entry
            .folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let place = format!("{FOLDER}/{}/{name}", bin.name());
        text.push_str(&format!(
            "\n## {}. {}\n\n- 폴더: `{place}`\n",
            index + 1,
            entry.memo
        ));
        let note = std::fs::read_to_string(entry.folder.join(NOTE)).unwrap_or_default();
        let mut title = true;
        for line in note.lines() {
            if title && line.starts_with("# ") {
                title = false;
            } else if let Some(heading) = line.strip_prefix("## ") {
                text.push_str(&format!("### {heading}\n"));
            } else if line.starts_with("![") {
                let file = line
                    .split_once("](")
                    .and_then(|(_, rest)| rest.strip_suffix(')'))
                    .unwrap_or_default();
                text.push_str(&format!("- 사진: `{place}/{file}`\n"));
            } else {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    // Ends with one line per note to tick off, so none is passed over.
    text.push_str("\n## 확인 목록\n\n");
    for (index, entry) in entries.iter().enumerate() {
        text.push_str(&format!("- [ ] {}. {}", index + 1, entry.memo));
        if entry.marks > 0 {
            text.push_str(&format!(" · 표시 {}곳", entry.marks));
        }
        if !entry.goal.is_empty() {
            text.push_str(&format!(" · 완료 기준: {}", entry.goal));
        }
        text.push('\n');
    }
    redact(&text, &[], home().as_deref())
}

/// Moves a note's folder into the other bin and returns where it went. A
/// note with the same name already there gets a number after its name.
pub(crate) fn move_note(root: &Path, folder: &Path, to: Bin) -> anyhow::Result<PathBuf> {
    let name = folder
        .file_name()
        .context("메모 폴더를 찾을 수 없습니다")?
        .to_string_lossy()
        .into_owned();
    anyhow::ensure!(
        folder.parent() == Some(to.other().dir(root).as_path()),
        "{} 폴더의 메모가 아닙니다",
        to.other().name()
    );
    anyhow::ensure!(
        folder.is_dir(),
        "메모 폴더가 없습니다. 목록을 새로 읽어 주세요."
    );
    let dir = to.dir(root);
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("{} 폴더를 만들 수 없습니다", to.name()))?;
    let target = free_path(&dir, &name);
    std::fs::rename(folder, &target)
        .with_context(|| format!("{} 옮기지 못했습니다", to.towards()))?;
    Ok(target)
}

/// A path in `dir` that is not taken yet: `name`, then `name (2)` and so on.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let mut path = dir.join(name);
    let mut number = 2;
    while path.exists() {
        path = dir.join(format!("{name} ({number})"));
        number += 1;
    }
    path
}

/// `2026-12-11 1430 관심 종목 - 정렬이 풀림` with what Windows refuses in a
/// file name taken out and the memo cut short.
pub(crate) fn folder_name(
    when: &chrono::DateTime<chrono::Local>,
    screen: &str,
    memo: &str,
) -> String {
    let screen = file_safe(screen, 24);
    let memo = file_safe(memo, 40);
    let mut name = when.format("%Y-%m-%d %H%M").to_string();
    if !screen.is_empty() {
        name.push(' ');
        name.push_str(&screen);
    }
    if !memo.is_empty() {
        name.push_str(if screen.is_empty() { " " } else { " - " });
        name.push_str(&memo);
    }
    name
}

fn file_safe(text: &str, limit: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let mut joined = words.join(" ");
    if joined.chars().count() > limit {
        joined = joined.chars().take(limit).collect::<String>();
        joined = joined.trim_end().to_owned();
        joined.push('…');
    }
    joined.trim_end_matches(['.', ' ']).to_owned()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The user's home folder as it would appear in a path, if it is known.
pub(crate) fn home() -> Option<String> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(variable)
        .ok()
        .map(|home| home.trim_end_matches(['/', '\\']).to_owned())
        .filter(|home| home.len() > 3)
}

/// Words after which a `=` or `:` is followed by a secret.
const KEYS: [&str; 13] = [
    "password",
    "passwd",
    "pwd",
    "비밀번호",
    "token",
    "api_hash",
    "api_key",
    "apikey",
    "secret",
    "authorization",
    "인증키",
    "인증 키",
    "auth_key",
];

/// Takes passwords, keys and the home folder out of a text: the values
/// typed into secret fields, whatever follows `password=` and similar
/// words, `Bearer` tokens, bot tokens and long runs of hex or mixed-case
/// letters and digits that read as keys.
pub(crate) fn redact(text: &str, secrets: &[String], home: Option<&str>) -> String {
    let mut text = text.to_owned();
    let mut known: Vec<String> = Vec::new();
    for secret in secrets {
        let secret = secret.trim();
        if secret.chars().count() >= 4 {
            known.push(secret.to_owned());
        }
        let digits: String = secret.chars().filter(char::is_ascii_digit).collect();
        if digits.len() >= 8 && digits.len() < secret.len() {
            known.push(digits);
        }
    }
    known.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    for secret in &known {
        text = replace_ignoring_case(&text, secret, HIDDEN);
    }
    if let Some(home) = home.filter(|home| !home.is_empty()) {
        let label = if cfg!(windows) { "%USERPROFILE%" } else { "~" };
        text = replace_ignoring_case(&text, home, label);
        let other = if home.contains('\\') {
            home.replace('\\', "/")
        } else {
            home.replace('/', "\\")
        };
        text = replace_ignoring_case(&text, &other, label);
    }
    text = after_keys(&text);
    tokens(&text)
}

fn replace_ignoring_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if rest
            .get(..needle.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(needle))
        {
            out.push_str(with);
            at += needle.len();
        } else {
            let c = rest.chars().next().unwrap_or_default();
            out.push(c);
            at += c.len_utf8().max(1);
        }
    }
    out
}

/// `password=abc`, `"token": "abc"`, `비밀번호: abc` and `Bearer abc`.
fn after_keys(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    'scan: while at < text.len() {
        let rest = &text[at..];
        for key in KEYS {
            let Some(start) = rest.get(..key.len()) else {
                continue;
            };
            if !start.eq_ignore_ascii_case(key) {
                continue;
            }
            let after = &rest[key.len()..];
            let gap = after.len() - after.trim_start_matches([' ', '\t', '"', '\'']).len();
            let Some(sign) = after[gap..]
                .chars()
                .next()
                .filter(|c| matches!(c, '=' | ':'))
            else {
                continue;
            };
            let value_at = gap + sign.len_utf8();
            let value_rest = &after[value_at..];
            let mut lead =
                value_rest.len() - value_rest.trim_start_matches([' ', '\t', '"', '\'']).len();
            // `Authorization: Bearer abc` keeps the scheme and hides the token.
            if value_rest[lead..]
                .get(..7)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("bearer "))
            {
                lead += 7;
            }
            let value = value_end(&value_rest[lead..]);
            if value == 0 {
                continue;
            }
            out.push_str(start);
            out.push_str(&after[..value_at + lead]);
            out.push_str(HIDDEN);
            at += key.len() + value_at + lead + value;
            continue 'scan;
        }
        if rest
            .get(..7)
            .is_some_and(|start| start.eq_ignore_ascii_case("bearer "))
        {
            let value = value_end(rest[7..].trim_start());
            if value > 0 {
                let lead = rest[7..].len() - rest[7..].trim_start().len();
                out.push_str(&rest[..7 + lead]);
                out.push_str(HIDDEN);
                at += 7 + lead + value;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        at += c.len_utf8().max(1);
    }
    out
}

/// Length in bytes of a value that runs to the next space or delimiter.
fn value_end(text: &str) -> usize {
    // Hidden already; anything stuck to it is still part of the value.
    if let Some(rest) = text.strip_prefix(HIDDEN) {
        return HIDDEN.len() + value_end(rest);
    }
    text.find(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | '&' | ')' | '}' | ']' | '>')
    })
    .unwrap_or(text.len())
}

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=')
}

/// Hides runs that read as keys: 32 or more hex digits, 32 or more
/// characters mixing upper case, lower case and digits, and bot tokens
/// (`123456789:` followed by 30 or more characters).
fn tokens(text: &str) -> String {
    let mut parts: Vec<(bool, &str)> = Vec::new();
    let mut start = 0;
    let mut kind = None;
    for (at, c) in text.char_indices() {
        let run = key_char(c);
        if kind.is_some_and(|previous| previous != run) {
            parts.push((kind.unwrap_or_default(), &text[start..at]));
            start = at;
        }
        kind = Some(run);
    }
    if let Some(run) = kind {
        parts.push((run, &text[start..]));
    }
    let looks_like_key = |run: &str| {
        let hex = run.len() >= 32 && run.chars().all(|c| c.is_ascii_hexdigit());
        let mixed = run.len() >= 32
            && run.chars().any(|c| c.is_ascii_uppercase())
            && run.chars().any(|c| c.is_ascii_lowercase())
            && run.chars().any(|c| c.is_ascii_digit());
        hex || mixed
    };
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < parts.len() {
        let (run, part) = parts[index];
        let bot = run
            && part.len() >= 6
            && part.chars().all(|c| c.is_ascii_digit())
            && parts.get(index + 1).is_some_and(|(_, sep)| *sep == ":")
            && parts
                .get(index + 2)
                .is_some_and(|(next, rest)| *next && rest.len() >= 30);
        if bot {
            out.push_str(HIDDEN);
            index += 3;
            continue;
        }
        if run && looks_like_key(part) {
            out.push_str(HIDDEN);
        } else {
            out.push_str(part);
        }
        index += 1;
    }
    out
}

/// Paints the marked rectangles (in points) black in a screenshot taken at
/// `pixels_per_point`, with a small margin so no edge of a value shows.
pub(crate) fn blackout(image: &mut ColorImage, rects: &[Rect], pixels_per_point: f32) {
    let [width, height] = image.size;
    for rect in rects {
        let rect = rect.expand(3.);
        let scale =
            |value: f32, limit: usize| ((value * pixels_per_point).max(0.) as usize).min(limit);
        let (left, right) = (
            scale(rect.left().floor(), width),
            scale(rect.right().ceil(), width),
        );
        let (top, bottom) = (
            scale(rect.top().floor(), height),
            scale(rect.bottom().ceil(), height),
        );
        for y in top..bottom {
            for x in left..right {
                image.pixels[y * width + x] = Color32::BLACK;
            }
        }
    }
}

/// 3×5 dots for the digits on the boxes' number tabs, a row per item, the
/// left dot in the high bit.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// Fills a rectangle of pixels, the part of it inside the image.
fn fill(image: &mut ColorImage, x: (i64, i64), y: (i64, i64), color: Color32) {
    let [width, height] = image.size;
    let clamp = |value: i64, limit: usize| value.clamp(0, limit as i64) as usize;
    for row in clamp(y.0, height)..clamp(y.1, height) {
        for column in clamp(x.0, width)..clamp(x.1, width) {
            image.pixels[row * width + column] = color;
        }
    }
}

/// Draws the boxes into a picture taken at `pixels_per_point`: a red line
/// just outside each box, so nothing in it is covered, and its number in
/// white on a red tab above its top left corner, or inside it when the box
/// touches the top of the picture.
pub(crate) fn burn(image: &mut ColorImage, marks: &[Mark], pixels_per_point: f32) {
    let [width, height] = image.size;
    let (width, height) = (width as i64, height as i64);
    let line = (2. * pixels_per_point).round().max(2.) as i64;
    let dot = (2. * pixels_per_point).round().max(2.) as i64;
    let pixels = |value: f32| (value * pixels_per_point).round() as i64;
    for (index, mark) in marks.iter().enumerate() {
        let (left, top) = (pixels(mark.rect.left()), pixels(mark.rect.top()));
        let (right, bottom) = (pixels(mark.rect.right()), pixels(mark.rect.bottom()));
        fill(image, (left - line, right + line), (top - line, top), RED);
        fill(
            image,
            (left - line, right + line),
            (bottom, bottom + line),
            RED,
        );
        fill(image, (left - line, left), (top, bottom), RED);
        fill(image, (right, right + line), (top, bottom), RED);
        let number: Vec<usize> = (index + 1)
            .to_string()
            .bytes()
            .map(|digit| usize::from(digit - b'0'))
            .collect();
        let tab_width = number.len() as i64 * 4 * dot + 3 * dot;
        let tab_height = 9 * dot;
        let tab_left = (left - line).min(width - tab_width).max(0);
        let above = top - line - tab_height;
        let tab_top = if above >= 0 { above } else { top }
            .min(height - tab_height)
            .max(0);
        fill(
            image,
            (tab_left, tab_left + tab_width),
            (tab_top, tab_top + tab_height),
            RED,
        );
        for (place, digit) in number.into_iter().enumerate() {
            let x = tab_left + 2 * dot + place as i64 * 4 * dot;
            for (row, bits) in DIGITS[digit].iter().enumerate() {
                for column in 0..3 {
                    if bits >> (2 - column) & 1 == 1 {
                        let (x, y) = (x + column * dot, tab_top + 2 * dot + row as i64 * dot);
                        fill(image, (x, x + dot), (y, y + dot), Color32::WHITE);
                    }
                }
            }
        }
    }
}

/// Counts of notes in each bin, for the settings row and the list switch.
pub(crate) fn counts(root: &Path) -> (usize, usize) {
    let count = |bin: Bin| {
        std::fs::read_dir(bin.dir(root))
            .map(|read| {
                read.flatten()
                    .filter(|item| {
                        !item.file_name().to_string_lossy().starts_with('.')
                            && item.file_type().is_ok_and(|kind| kind.is_dir())
                    })
                    .count()
            })
            .unwrap_or(0)
    };
    (count(Bin::Open), count(Bin::Done))
}

/// Opens the folder in the file manager, or a file in its default app.
pub(crate) fn open(path: &Path) -> anyhow::Result<()> {
    crate::library::reader::open_with_system(path)
}

/// Makes sure the note folders exist so the file manager has something to
/// open.
pub(crate) fn ensure_folders(root: &Path) -> anyhow::Result<PathBuf> {
    for bin in [Bin::Open, Bin::Done] {
        std::fs::create_dir_all(bin.dir(root))
            .with_context(|| format!("{} 폴더를 만들 수 없습니다", bin.name()))?;
    }
    Ok(root.join(FOLDER))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;
    use eframe::egui;

    fn when() -> chrono::DateTime<chrono::Local> {
        chrono::Local
            .with_ymd_and_hms(2026, 12, 11, 14, 30, 5)
            .unwrap()
    }

    fn draft(memo: &str) -> Draft {
        Draft {
            memo: memo.into(),
            screen: "관심 종목".into(),
            when: when(),
            errors: vec!["14:29:58 저장하지 못했습니다".into()],
            details: vec!["앱 0.33.0".into(), "창 1440×900".into()],
            image: Some(Arc::new(ColorImage::new([4, 3], Color32::WHITE))),
            secrets: vec![
                "0123456789abcdef0123456789abcdef".into(),
                "pa55word!".into(),
            ],
            marks: Vec::new(),
            scale: 1.,
            problem: String::new(),
            goal: String::new(),
        }
    }

    #[test]
    fn a_saved_note_lists_moves_to_done_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let folder = save(dir.path(), &draft("정렬이 풀립니다")).unwrap();
        assert_eq!(
            folder.file_name().unwrap().to_string_lossy(),
            "2026-12-11 1430 관심 종목 - 정렬이 풀립니다"
        );
        assert!(folder.join("화면.png").is_file());
        let open = list(dir.path(), Bin::Open).unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].memo, "정렬이 풀립니다");
        assert_eq!(open[0].screen, "관심 종목");
        assert_eq!(open[0].when, "2026-12-11 14:30:05");
        assert_eq!(open[0].errors, 1);
        assert!(open[0].image);
        // A note without boxes opens its plain picture.
        assert_eq!((open[0].marks, open[0].marked), (0, false));
        assert_eq!(open[0].shown_path(), open[0].image_path());
        let done = move_note(dir.path(), &open[0].folder, Bin::Done).unwrap();
        assert!(list(dir.path(), Bin::Open).unwrap().is_empty());
        assert_eq!(list(dir.path(), Bin::Done).unwrap()[0].folder, done);
        assert_eq!(counts(dir.path()), (0, 1));
        let back = move_note(dir.path(), &done, Bin::Open).unwrap();
        assert_eq!(back, folder);
        assert!(move_note(dir.path(), &back, Bin::Open).is_err());
    }

    #[test]
    fn notes_with_the_same_name_keep_both_and_the_list_shows_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let first = save(dir.path(), &draft("같은 메모")).unwrap();
        let second = save(dir.path(), &draft("같은 메모")).unwrap();
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("같은 메모 (2)"));
        let mut later = draft("나중 메모");
        later.when += chrono::Duration::minutes(5);
        later.image = None;
        save(dir.path(), &later).unwrap();
        let open = list(dir.path(), Bin::Open).unwrap();
        assert_eq!(open[0].memo, "나중 메모");
        assert!(!open[0].image);
        // The moved copy keeps its number when the name is taken in 완료.
        let done = move_note(dir.path(), &first, Bin::Done).unwrap();
        save(dir.path(), &draft("같은 메모")).unwrap();
        let again = list(dir.path(), Bin::Open)
            .unwrap()
            .into_iter()
            .find(|entry| entry.folder.file_name() == first.file_name())
            .unwrap();
        let moved = move_note(dir.path(), &again.folder, Bin::Done).unwrap();
        assert_ne!(moved, done);
        assert!(moved.to_string_lossy().ends_with("(2)"));
    }

    #[test]
    fn the_written_note_holds_no_secret() {
        let dir = tempfile::tempdir().unwrap();
        let mut note = draft("API hash 0123456789abcdef0123456789abcdef 넣으면 멈춤");
        note.errors
            .push("로그인 실패: password=pa55word! token: abc.def".into());
        note.details.push("창 pa55word!".into());
        let folder = save(dir.path(), &note).unwrap();
        let text = std::fs::read_to_string(folder.join("메모.md")).unwrap();
        assert!(!text.contains("0123456789abcdef"), "{text}");
        assert!(!text.contains("pa55word"), "{text}");
        assert!(!text.contains("abc.def"), "{text}");
        assert!(text.contains("## 최근 오류"));
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!(!name.contains("0123456789abcdef"), "{name}");
    }

    #[test]
    fn a_failed_save_leaves_no_half_note() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(FOLDER)).unwrap();
        std::fs::write(Bin::Open.dir(dir.path()), "a file in the way").unwrap();
        assert!(save(dir.path(), &draft("막힘")).is_err());
        assert!(list(dir.path(), Bin::Open).is_err());
        assert!(list(dir.path(), Bin::Done).unwrap().is_empty());
    }

    #[test]
    fn redaction_hides_keys_and_keeps_ordinary_text() {
        let home = "C:\\Users\\Owner";
        let cases = [
            (
                "api_hash=0123456789ABCDEF0123456789abcdef",
                "api_hash=[가림]",
            ),
            ("{\"password\": \"hunter2\"}", "{\"password\": \"[가림]\"}"),
            ("비밀번호: 1234abcd 확인", "비밀번호: [가림] 확인"),
            (
                "Authorization: Bearer abc.def-ghi",
                "Authorization: Bearer [가림]",
            ),
            ("header bearer abc.def 끝", "header bearer [가림] 끝"),
            (
                "bot 123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw0 실패",
                "bot [가림] 실패",
            ),
            (
                "key ZmFrZUtleUZvclRlc3RpbmdPbmx5MTIzNDU2Nzg5MA== end",
                "key [가림] end",
            ),
            (
                "C:\\Users\\Owner\\AppData\\Local\\InvestmentAtlas 열기 실패",
                if cfg!(windows) {
                    "%USERPROFILE%\\AppData\\Local\\InvestmentAtlas 열기 실패"
                } else {
                    "~\\AppData\\Local\\InvestmentAtlas 열기 실패"
                },
            ),
            (
                "삼성전자 005930 저장 실패: tokens 3개",
                "삼성전자 005930 저장 실패: tokens 3개",
            ),
            (
                "id 3f2a9c1e-0b1d-4c55-9a7e-1234567890ab 없음",
                "id 3f2a9c1e-0b1d-4c55-9a7e-1234567890ab 없음",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(redact(input, &[], Some(home)), expected, "{input}");
        }
        let typed = ["+82 10 1234 5678".to_owned(), "12345".to_owned()];
        assert_eq!(
            redact(
                "전화 +82 10 1234 5678 / 821012345678, 코드 12345",
                &typed,
                None
            ),
            "전화 [가림] / [가림], 코드 [가림]"
        );
        assert_eq!(redact("abc", &["ab".into()], None), "abc");
    }

    #[test]
    fn folder_names_drop_what_windows_refuses() {
        let name = folder_name(
            &when(),
            "설정 / 키보드",
            "C:\\경로? \"따옴표\" <꺾쇠> 그리고 아주 긴 메모가 이어지면 잘라 냅니다 끝까지 정말로",
        );
        assert!(
            !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']),
            "{name}"
        );
        assert!(
            name.starts_with("2026-12-11 1430 설정 키보드 - C 경로 따옴표 꺾쇠"),
            "{name}"
        );
        assert!(name.ends_with('…'), "{name}");
        assert_eq!(folder_name(&when(), "", "..."), "2026-12-11 1430");
    }

    fn boxed(memo: &str) -> Draft {
        let mut note = draft(memo);
        note.image = Some(Arc::new(ColorImage::new([200, 120], Color32::WHITE)));
        note.scale = 2.;
        note.marks = vec![
            Mark {
                rect: Rect::from_min_max(egui::pos2(20., 30.), egui::pos2(60., 50.)),
                note: "  정렬 버튼을\n pa55word! 위로  ".into(),
                words: vec![
                    "정렬".into(),
                    "정렬".into(),
                    "이름순".into(),
                    "0123456789abcdef0123456789abcdef".into(),
                ],
                ..Mark::new(Rect::ZERO)
            },
            Mark::new(Rect::from_min_max(
                egui::pos2(70., 5.),
                egui::pos2(90., 20.),
            )),
        ];
        note
    }

    #[test]
    fn boxes_save_a_marked_picture_and_a_numbered_section() {
        let dir = tempfile::tempdir().unwrap();
        let folder = save(dir.path(), &boxed("표시 확인")).unwrap();
        let plain = image::open(folder.join("화면.png")).unwrap().to_rgba8();
        let marked = image::open(folder.join("화면-표시.png"))
            .unwrap()
            .to_rgba8();
        // The plain picture stays as taken; the copy has the line just
        // outside the box and leaves its inside alone.
        assert_eq!(plain.get_pixel(38, 80).0, [255, 255, 255, 255]);
        assert_eq!(marked.get_pixel(38, 80).0, [230, 40, 40, 255]);
        assert_eq!(marked.get_pixel(80, 80).0, [255, 255, 255, 255]);
        let text = std::fs::read_to_string(folder.join("메모.md")).unwrap();
        for line in [
            "## 표시",
            "빨간 상자 2곳 · 표시한 화면: 화면-표시.png. 위치는 창 왼쪽 위에서 잰 pt입니다.",
            "1. 정렬 버튼을 [가림] 위로",
            "   - 위치: x 20, y 30, 너비 40, 높이 20",
            "   - 상자 안 글자: 정렬 · 이름순 · [가림]",
            "2. (할 일 없음)",
            "![표시한 화면](화면-표시.png)",
            "![화면](화면.png)",
        ] {
            assert!(text.lines().any(|kept| kept == line), "{line}\n{text}");
        }
        assert!(!text.contains("pa55word"), "{text}");
        assert!(!text.contains("0123456789abcdef"), "{text}");
        let entry = &list(dir.path(), Bin::Open).unwrap()[0];
        assert_eq!((entry.marks, entry.marked, entry.errors), (2, true, 1));
        assert_eq!(entry.shown_path(), folder.join("화면-표시.png"));
        // Boxes without a picture write the lines and no picture.
        let mut blind = boxed("사진 없는 표시");
        blind.image = None;
        let folder = save(dir.path(), &blind).unwrap();
        assert!(!folder.join("화면-표시.png").exists());
        let text = std::fs::read_to_string(folder.join("메모.md")).unwrap();
        assert!(text.contains("빨간 상자 2곳. 위치는"), "{text}");
    }

    #[test]
    fn a_box_says_what_kind_of_change_which_element_and_when_it_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let at = Rect::from_min_max(egui::pos2(20., 30.), egui::pos2(60., 50.));
        let mut note = draft("탭 이름");
        note.problem = "테마 글을 둘 곳이\n없음, 비밀번호: pa55word!".into();
        note.goal = "탭과 제목이 함께 바뀜".into();
        let mark = |ask| Mark {
            ask: Some(ask),
            ..Mark::new(at)
        };
        note.marks = vec![
            Mark {
                target: "버튼 ‘산업’".into(),
                from: "산업".into(),
                to: "산업 테마".into(),
                note: "영어도 함께".into(),
                ..mark(Ask::Text)
            },
            mark(Ask::Remove),
            mark(Ask::Add),
        ];
        assert_eq!(note.marks[2].wish(), "");
        let folder = save(dir.path(), &note).unwrap();
        let text = std::fs::read_to_string(folder.join("메모.md")).unwrap();
        for line in [
            "## 요청 내용",
            "- 지금 불편한 점: 테마 글을 둘 곳이 없음, 비밀번호: [가림]",
            "- 완료 기준: 탭과 제목이 함께 바뀜",
            "1. [글자 바꾸기] ‘산업’ → ‘산업 테마’ · 영어도 함께",
            "   - 고른 요소: 버튼 ‘산업’",
            "2. [없애기] 이 부분을 없애기",
            "3. [기능 추가] (할 일 없음)",
        ] {
            assert!(text.lines().any(|kept| kept == line), "{line}\n{text}");
        }
        let entries = list(dir.path(), Bin::Open).unwrap();
        let entry = &entries[0];
        assert_eq!((entry.marks, entry.blank), (3, 1));
        assert_eq!(entry.asks, ["글자 바꾸기", "없애기", "기능 추가"]);
        assert_eq!(entry.goal, "탭과 제목이 함께 바뀜");
        let sheet = instructions(Bin::Open, &entries, when());
        assert!(
            sheet.ends_with("- [ ] 1. 탭 이름 · 표시 3곳 · 완료 기준: 탭과 제목이 함께 바뀜\n"),
            "{sheet}"
        );
    }

    #[test]
    fn notes_from_this_and_later_versions_read_alike() {
        let old = "# 옛 메모\n\n- 화면: 설정\n- 시각: 2026-12-01 09:00:00\n\n## 최근 오류\n\n- 09:00 실패\n\n![화면](화면.png)\n";
        let entry = parse(old);
        assert_eq!(
            (entry.memo.as_str(), entry.errors, entry.marks),
            ("옛 메모", 1, 0)
        );
        let later = "# 새 메모\n\n## 표시\n\n1. 위로\n   - 위치: x 1\n12. 아래로\n\n## 새 절\n\n3. 세지 않음\n- 화면: 관심 종목\n";
        let entry = parse(later);
        assert_eq!((entry.marks, entry.errors), (2, 0));
        assert_eq!(entry.screen, "관심 종목");
    }

    #[test]
    fn the_instruction_sheet_numbers_the_notes_and_names_no_outside_path() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &boxed("표시한 메모")).unwrap();
        let mut plain = draft("사진만 있는 메모");
        plain.when += chrono::Duration::minutes(1);
        save(dir.path(), &plain).unwrap();
        let entries = list(dir.path(), Bin::Open).unwrap();
        let sheet = instructions(Bin::Open, &entries, when());
        assert!(
            sheet.starts_with("# Investment Atlas 개선 지시서\n"),
            "{sheet}"
        );
        assert!(
            sheet.contains("개선요청 2건 · 2026-12-11 14:30 기준"),
            "{sheet}"
        );
        assert!(sheet.contains("\n## 1. 사진만 있는 메모\n"), "{sheet}");
        assert!(sheet.contains("\n## 2. 표시한 메모\n"), "{sheet}");
        assert!(sheet.contains("\n### 표시\n"), "{sheet}");
        assert!(sheet.contains("\n### 최근 오류\n"), "{sheet}");
        assert!(
            sheet.contains("- 사진: `개선 메모/개선요청/2026-12-11 1430 관심 종목 - 표시한 메모/화면-표시.png`"),
            "{sheet}"
        );
        assert!(sheet.contains("1. 정렬 버튼을 [가림] 위로"), "{sheet}");
        // Each note's own title line is not repeated as a top heading.
        assert_eq!(sheet.matches("\n# ").count(), 0, "{sheet}");
        let root = dir.path().to_string_lossy();
        assert!(!sheet.contains(root.as_ref()), "{sheet}");
        assert!(!sheet.contains("pa55word"), "{sheet}");
    }

    #[test]
    fn burned_boxes_frame_the_area_and_carry_their_number() {
        let red = RED;
        let mut image = ColorImage::new([200, 120], Color32::WHITE);
        // At 2 pixels per point the line and the dots are 4 pixels.
        let marks = [Mark::new(Rect::from_min_max(
            egui::pos2(20., 30.),
            egui::pos2(60., 50.),
        ))];
        burn(&mut image, &marks, 2.);
        assert_eq!(pixel(&image, 38, 80), red);
        assert_eq!(pixel(&image, 80, 58), red);
        assert_eq!(pixel(&image, 121, 80), red);
        assert_eq!(pixel(&image, 80, 101), red);
        assert_eq!(pixel(&image, 80, 80), Color32::WHITE);
        assert_eq!(pixel(&image, 125, 80), Color32::WHITE);
        // The tab sits above the corner: 1 has its top dot in the middle.
        assert_eq!(pixel(&image, 37, 21), red);
        assert_eq!(pixel(&image, 49, 29), Color32::WHITE);
        assert_eq!(pixel(&image, 45, 29), red);
        // A box at the top edge carries its tab inside; a twelfth box at
        // the right edge keeps its two-digit tab on the picture.
        let mut image = ColorImage::new([200, 120], Color32::WHITE);
        let mut marks = vec![Mark::new(Rect::from_min_max(
            egui::pos2(0., 0.),
            egui::pos2(30., 20.),
        ))];
        for _ in 0..10 {
            marks.push(Mark::new(Rect::from_min_max(
                egui::pos2(40., 40.),
                egui::pos2(50., 50.),
            )));
        }
        marks.push(Mark::new(Rect::from_min_max(
            egui::pos2(95., 0.),
            egui::pos2(100., 60.),
        )));
        burn(&mut image, &marks, 2.);
        assert_eq!(pixel(&image, 1, 1), red);
        assert_eq!(pixel(&image, 199, 1), red);
        assert!((0..40).any(|x| (0..36).any(|y| pixel(&image, 199 - x, y) == Color32::WHITE)));
    }

    fn pixel(image: &ColorImage, x: usize, y: usize) -> Color32 {
        image.pixels[y * image.size[0] + x]
    }

    #[test]
    fn blackout_paints_the_marked_area_in_pixels() {
        let mut image = ColorImage::new([40, 20], Color32::WHITE);
        blackout(
            &mut image,
            &[Rect::from_min_size(egui::pos2(6., 4.), egui::vec2(4., 2.))],
            2.,
        );
        assert_eq!(pixel(&image, 16, 8), Color32::BLACK);
        assert_eq!(pixel(&image, 6, 2), Color32::BLACK);
        assert_eq!(pixel(&image, 25, 17), Color32::BLACK);
        assert_eq!(pixel(&image, 26, 18), Color32::WHITE);
        assert_eq!(pixel(&image, 0, 0), Color32::WHITE);
        // A field partly off screen is clipped to the image.
        blackout(
            &mut image,
            &[Rect::from_min_size(
                egui::pos2(15., 5.),
                egui::vec2(40., 40.),
            )],
            2.,
        );
        assert_eq!(pixel(&image, 39, 19), Color32::BLACK);
    }
}

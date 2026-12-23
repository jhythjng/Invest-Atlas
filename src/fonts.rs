//! The typeface the program draws in: the bundled Pretendard by default, or a
//! Korean font installed on the computer or added from a file.
//!
//! Only the chosen file's place is saved. A font that is gone or unreadable
//! when the program starts is passed over for Pretendard, and the settings
//! say so.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

/// What the user chose. `None` is the bundled Pretendard for the interface,
/// and "the interface font" for reading.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui: Option<Face>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<Face>,
}

impl Choice {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One family: the face for text and, when it has one, a heavier face for
/// titles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub name: String,
    pub regular: FontFile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<FontFile>,
}

/// A font file and the face within it (a `.ttc` holds several). A path
/// inside the data folder is kept relative, so the folder can move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontFile {
    pub path: PathBuf,
    #[serde(default)]
    pub index: u32,
}

impl FontFile {
    pub fn resolve(&self, root: &Path) -> PathBuf {
        if self.path.is_relative() {
            root.join(&self.path)
        } else {
            self.path.clone()
        }
    }
}

/// The folder in the data folder that keeps fonts added from a file.
pub const ADDED: &str = "fonts";

/// Font bytes ready for egui.
pub struct Loaded {
    pub regular: (Vec<u8>, u32),
    pub bold: Option<(Vec<u8>, u32)>,
}

pub fn load(face: &Face, root: &Path) -> Result<Loaded, String> {
    let regular = read(&face.regular, root)?;
    // A missing heavy face only costs the titles their weight.
    let bold = face.bold.as_ref().and_then(|file| read(file, root).ok());
    Ok(Loaded { regular, bold })
}

fn read(file: &FontFile, root: &Path) -> Result<(Vec<u8>, u32), String> {
    let path = file.resolve(root);
    let data = std::fs::read(&path).map_err(|_| "글꼴 파일을 찾지 못했습니다".to_owned())?;
    ab_glyph::FontRef::try_from_slice_and_index(&data, file.index)
        .map_err(|_| "글꼴 파일을 읽지 못했습니다".to_owned())?;
    Ok((data, file.index))
}

/// A family found on the computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// The Korean name when the font has one (맑은 고딕), else its own.
    pub name: String,
    pub regular: FontFile,
    pub bold: Option<FontFile>,
    /// Added by the user into the data folder.
    pub added: bool,
}

impl Family {
    pub fn face(&self) -> Face {
        Face {
            name: self.name.clone(),
            regular: self.regular.clone(),
            bold: self.bold.clone(),
        }
    }
}

/// Folders where the system and the user keep fonts.
pub fn system_folders() -> Vec<PathBuf> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut folders = Vec::new();
    if cfg!(windows) {
        if let Some(dir) = env("WINDIR").or_else(|| env("SystemRoot")) {
            folders.push(dir.join("Fonts"));
        }
        if let Some(dir) = env("LOCALAPPDATA") {
            folders.push(dir.join("Microsoft").join("Windows").join("Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        folders.push("/System/Library/Fonts".into());
        folders.push("/Library/Fonts".into());
        if let Some(home) = env("HOME") {
            folders.push(home.join("Library/Fonts"));
        }
    } else {
        folders.push("/usr/share/fonts".into());
        folders.push("/usr/local/share/fonts".into());
        if let Some(home) = env("HOME") {
            folders.push(home.join(".local/share/fonts"));
            folders.push(home.join(".fonts"));
        }
    }
    folders
}

/// One face read from a file, before faces are grouped into families.
struct Found {
    key: String,
    name: String,
    weight: u16,
    file: FontFile,
}

/// Every family in `folders` that draws Hangul and Latin, Korean names
/// first. Faces in `added` (the data folder) are marked and kept relative.
pub fn scan(folders: &[PathBuf], added: Option<&Path>) -> Vec<Family> {
    let mut found = Vec::new();
    let mut files = Vec::new();
    for folder in folders {
        collect(folder, 0, &mut files);
    }
    let added_files = added.map(|dir| {
        let mut list = Vec::new();
        collect(dir, 0, &mut list);
        list
    });
    for file in &files {
        read_faces(file, file.clone(), &mut found);
    }
    let mut added_keys = std::collections::HashSet::new();
    if let (Some(dir), Some(list)) = (added, &added_files) {
        let root = dir.parent().unwrap_or(dir);
        for file in list {
            let stored = file
                .strip_prefix(root)
                .map(Path::to_path_buf)
                .unwrap_or(file.clone());
            let before = found.len();
            read_faces(file, stored, &mut found);
            added_keys.extend(found[before..].iter().map(|f| f.key.clone()));
        }
    }
    group(found, &added_keys)
}

fn collect(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth < 4 {
                collect(&path, depth + 1, out);
            }
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        }) {
            out.push(path);
        }
    }
}

fn read_faces(path: &Path, stored: PathBuf, out: &mut Vec<Found>) {
    let Ok(file) = std::fs::File::open(path) else {
        return;
    };
    // SAFETY: the map is only read while this function runs; a font file
    // changed underneath at that moment yields a parse error, not unsafety
    // in our code, as ttf-parser checks every offset it reads.
    let Ok(data) = (unsafe { memmap2::Mmap::map(&file) }) else {
        return;
    };
    let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
    for index in 0..count.min(64) {
        let Ok(face) = ttf_parser::Face::parse(&data, index) else {
            continue;
        };
        if let Some(found) = describe(
            &face,
            FontFile {
                path: stored.clone(),
                index,
            },
        ) {
            out.push(found);
        }
    }
}

fn describe(face: &ttf_parser::Face, file: FontFile) -> Option<Found> {
    use ttf_parser::name_id;
    let text = ['한', '글', 'A', 'a', '1'];
    if text.iter().any(|&c| face.glyph_index(c).is_none())
        || face.is_italic()
        || face.is_oblique()
        || face.width() != ttf_parser::Width::Normal
    {
        return None;
    }
    let names: Vec<_> = face.names().into_iter().collect();
    // Korean first, then US English, then any name the font gives.
    let pick = |id: u16, language: Option<u16>| {
        names
            .iter()
            .filter(|n| n.name_id == id && n.is_unicode())
            .find(|n| language.is_none_or(|l| n.language_id == l))
            .and_then(|n| n.to_string())
            .filter(|s| !s.trim().is_empty())
    };
    let family = |language| {
        pick(name_id::TYPOGRAPHIC_FAMILY, language).or_else(|| pick(name_id::FAMILY, language))
    };
    let english = family(Some(0x0409)).or_else(|| family(None))?;
    // Vertical-writing twins of East Asian fonts.
    if english.starts_with('@') {
        return None;
    }
    let name = family(Some(0x0412)).unwrap_or_else(|| english.clone());
    Some(Found {
        key: english.trim().to_lowercase(),
        name: name.trim().to_owned(),
        weight: face.weight().to_number(),
        file,
    })
}

fn group(found: Vec<Found>, added: &std::collections::HashSet<String>) -> Vec<Family> {
    let mut by_key: std::collections::BTreeMap<String, Vec<Found>> = Default::default();
    for face in found {
        by_key.entry(face.key.clone()).or_default().push(face);
    }
    let mut families: Vec<Family> = by_key
        .into_iter()
        .filter_map(|(key, faces)| {
            // The face nearest 400 for text, preferring the lighter of two.
            let regular = faces
                .iter()
                .filter(|f| f.weight < 600)
                .min_by_key(|f| ((f.weight as i32 - 400).abs(), f.weight))?;
            // A semibold to bold face for titles, as Pretendard SemiBold.
            let bold = faces
                .iter()
                .filter(|f| (550..=800).contains(&f.weight))
                .min_by_key(|f| (f.weight as i32 - 620).abs());
            Some(Family {
                name: regular.name.clone(),
                regular: regular.file.clone(),
                bold: bold.map(|f| f.file.clone()),
                added: added.contains(&key),
            })
        })
        .collect();
    families.sort_by(|a, b| {
        let hangul = |s: &str| !s.chars().any(|c| ('가'..='힣').contains(&c));
        (hangul(&a.name), a.name.to_lowercase()).cmp(&(hangul(&b.name), b.name.to_lowercase()))
    });
    families.dedup_by(|a, b| a.name == b.name);
    families
}

/// The list of installed families, found once in the background.
#[derive(Default)]
enum ScanState {
    #[default]
    Idle,
    Running,
    Done(Arc<Vec<Family>>),
}

fn scan_state() -> &'static Mutex<ScanState> {
    static STATE: OnceLock<Mutex<ScanState>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}

/// The installed families, or `None` while they are being found. The first
/// call starts the search; `again` starts it anew (after adding a font).
pub fn families(ctx: &eframe::egui::Context, root: &Path, again: bool) -> Option<Arc<Vec<Family>>> {
    let mut state = scan_state().lock().ok()?;
    if again && !matches!(*state, ScanState::Running) {
        *state = ScanState::Idle;
    }
    match &*state {
        ScanState::Done(list) => return Some(list.clone()),
        ScanState::Running => return None,
        ScanState::Idle => {}
    }
    *state = ScanState::Running;
    let ctx = ctx.clone();
    let added = root.join(ADDED);
    std::thread::spawn(move || {
        let list = Arc::new(scan(&system_folders(), Some(&added)));
        if let Ok(mut state) = scan_state().lock() {
            *state = ScanState::Done(list);
        }
        ctx.request_repaint();
    });
    None
}

/// Copies a font file into the data folder and returns the families in it.
pub fn add_file(source: &Path, root: &Path) -> Result<Vec<Family>, String> {
    let data = std::fs::read(source).map_err(|_| "파일을 읽지 못했습니다".to_owned())?;
    let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
    let readable = (0..count).any(|i| ttf_parser::Face::parse(&data, i).is_ok());
    if !readable {
        return Err("글꼴 파일(TTF · OTF · TTC)이 아닙니다".into());
    }
    let dir = root.join(ADDED);
    std::fs::create_dir_all(&dir).map_err(|_| "데이터 폴더에 쓰지 못했습니다".to_owned())?;
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .map(sanitize)
        .unwrap_or_else(|| "font.ttf".into());
    let mut target = dir.join(&name);
    let mut n = 2;
    while target.exists() {
        if std::fs::read(&target).is_ok_and(|existing| existing == data) {
            break;
        }
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "ttf"));
        target = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    if !target.exists() {
        std::fs::write(&target, &data).map_err(|_| "데이터 폴더에 쓰지 못했습니다".to_owned())?;
    }
    let mut found = Vec::new();
    let stored = target
        .strip_prefix(root)
        .map(Path::to_path_buf)
        .unwrap_or(target.clone());
    read_faces(&target, stored, &mut found);
    let keys = found.iter().map(|f| f.key.clone()).collect();
    let families = group(found, &keys);
    if families.is_empty() {
        return Err("한글과 영문을 모두 그리는 보통 굵기 글꼴이 없습니다".into());
    }
    Ok(families)
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Why the saved choice could not be used, shown in the settings until the
/// choice changes.
pub fn problem() -> Option<String> {
    problem_slot().lock().ok()?.clone()
}

pub(crate) fn set_problem(text: Option<String>) {
    if let Ok(mut slot) = problem_slot().lock() {
        *slot = text;
    }
}

fn problem_slot() -> &'static Mutex<Option<String>> {
    static SLOT: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    SLOT.get_or_init(Default::default)
}

/// Interface zoom: the keys and the − + buttons move by 5 %, the settings
/// also offer these at once.
pub const ZOOM_MIN: f32 = 0.7;
pub const ZOOM_MAX: f32 = 1.6;
pub const ZOOM_PRESETS: [f32; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];

pub fn normalize_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        ((zoom * 20.).round() / 20.).clamp(ZOOM_MIN, ZOOM_MAX)
    } else {
        1.
    }
}

/// How much larger the whole app is drawn on a 4K screen that Windows shows
/// below 150 %, where 14 px text would be under 2 mm tall: 100 % there looks
/// as it does at 150 %. `width` is the screen's in pixels, `native` its scale.
pub fn screen_fit(width: f32, native: f32) -> f32 {
    const COMFORT: f32 = 1.5;
    if width >= 3400. && native.is_finite() && native > 0. && native < COMFORT {
        COMFORT / native
    } else {
        1.
    }
}

pub fn step_zoom(zoom: f32, up: bool) -> f32 {
    let steps = (normalize_zoom(zoom) * 20.).round();
    normalize_zoom(if up { steps + 1. } else { steps - 1. } / 20.)
}

/// Interface text sizes offered, with the titles that stay put around them.
pub const TEXT_SIZES: [(f32, &str, &str); 4] = [
    (13., "작게", "Small"),
    (14., "기본", "Default"),
    (15., "크게", "Large"),
    (16., "더 크게", "Larger"),
];

/// Settings saved before the sizes became steps: a text size above the
/// largest step moves into the zoom, so headings grow with the text.
pub fn migrate_text_size(font: &mut f32, zoom: &mut f32) {
    if !font.is_finite() {
        *font = 14.;
    }
    if *font > 16.5 {
        *zoom = normalize_zoom(*zoom * *font / 14.);
        *font = 14.;
    }
    *font = font.round().clamp(13., 16.);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_by_five_percent_and_stays_within_bounds() {
        assert_eq!(step_zoom(1., true), 1.05);
        assert_eq!(step_zoom(1., false), 0.95);
        assert_eq!(step_zoom(1.25, true), 1.3);
        assert_eq!(step_zoom(1.25, false), 1.2);
        assert_eq!(step_zoom(1.6, true), 1.6);
        assert_eq!(step_zoom(0.7, false), 0.7);
        assert_eq!(normalize_zoom(f32::NAN), 1.);
        assert_eq!(normalize_zoom(3.), ZOOM_MAX);
    }

    #[test]
    fn a_4k_screen_at_a_low_windows_scale_is_drawn_as_at_150_percent() {
        assert_eq!(screen_fit(3840., 1.), 1.5);
        assert_eq!(screen_fit(3840., 1.25), 1.2);
        for native in [1.5, 1.75, 2., 0., f32::NAN] {
            assert_eq!(screen_fit(3840., native), 1.);
        }
        assert_eq!(screen_fit(2560., 1.), 1.);
    }

    #[test]
    fn a_large_old_text_size_moves_into_the_zoom() {
        let (mut font, mut zoom) = (18., 1.);
        migrate_text_size(&mut font, &mut zoom);
        assert_eq!((font, zoom), (14., 1.3));
        let (mut font, mut zoom) = (15., 1.1);
        migrate_text_size(&mut font, &mut zoom);
        assert_eq!((font, zoom), (15., 1.1));
        let (mut font, mut zoom) = (12., 1.);
        migrate_text_size(&mut font, &mut zoom);
        assert_eq!(font, 13.);
    }

    #[test]
    fn the_bundled_font_is_found_as_a_family_with_a_title_face() {
        let dir = tempfile::tempdir().unwrap();
        let fonts = dir.path().join(ADDED);
        std::fs::create_dir_all(&fonts).unwrap();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
        for name in ["Pretendard-Regular.otf", "Pretendard-SemiBold.otf"] {
            std::fs::copy(assets.join(name), fonts.join(name)).unwrap();
        }
        let families = scan(&[], Some(&fonts));
        assert_eq!(families.len(), 1);
        let family = &families[0];
        assert_eq!(family.name, "Pretendard");
        assert!(family.added);
        assert_eq!(
            family.regular.path,
            Path::new("fonts/Pretendard-Regular.otf")
        );
        assert_eq!(
            family.bold.as_ref().map(|f| f.path.clone()),
            Some(PathBuf::from("fonts/Pretendard-SemiBold.otf"))
        );
        // Kept relative, so it loads from wherever the data folder is.
        let loaded = load(&family.face(), dir.path()).unwrap();
        assert!(loaded.bold.is_some());
    }

    #[test]
    fn adding_a_file_copies_it_once_and_refuses_what_is_not_a_font() {
        let dir = tempfile::tempdir().unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/Pretendard-Regular.otf");
        let first = add_file(&source, dir.path()).unwrap();
        let second = add_file(&source, dir.path()).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            std::fs::read_dir(dir.path().join(ADDED)).unwrap().count(),
            1
        );
        let text = dir.path().join("note.ttf");
        std::fs::write(&text, "not a font").unwrap();
        assert!(add_file(&text, dir.path()).is_err());
    }

    /// Reads the real font folders of this computer: run by hand with
    /// `cargo test --lib fonts::tests::system -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn system_folders_are_read_quickly() {
        let started = std::time::Instant::now();
        let families = scan(&system_folders(), None);
        for family in &families {
            println!("{} · bold {}", family.name, family.bold.is_some());
        }
        println!("{} families in {:?}", families.len(), started.elapsed());
    }

    #[test]
    fn a_missing_font_reports_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let face = Face {
            name: "사라진 글꼴".into(),
            regular: FontFile {
                path: "fonts/gone.ttf".into(),
                index: 0,
            },
            bold: None,
        };
        assert!(load(&face, dir.path()).is_err());
    }
}

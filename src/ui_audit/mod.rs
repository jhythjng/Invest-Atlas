//! Local, fixture-only audit. The worker entry point bypasses the normal data-directory loader.
mod capture;
mod decision;
mod fixtures;
mod pack;
mod panel;
mod plan;
mod structure;

use anyhow::{ensure, Context, Result};
pub(crate) use panel::{show, Panel};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
pub(crate) use structure::{mark, mark_scrolled};

static WORKER: AtomicBool = AtomicBool::new(false);
pub(crate) fn worker_active() -> bool {
    WORKER.load(Ordering::Relaxed)
}

pub const SIZES: [(u32, u32); 11] = [
    (900, 600),
    (1024, 768),
    (1200, 800),
    (1260, 840),
    (1440, 900),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (900, 700),
    (1280, 800),
    (1280, 900),
];
pub const FONTS: [u8; 6] = [16, 18, 20, 24, 28, 36];
const FIXTURE_VERSION: &str = "studio-audit-5";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Profile {
    Quick,
    #[default]
    Standard,
    Precise,
}

impl Profile {
    fn label(self) -> &'static str {
        match self {
            Self::Quick => "빠른 검토",
            Self::Standard => "표준 검토",
            Self::Precise => "정밀 검토",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    profile: Profile,
    selected: Option<Vec<String>>,
    sizes: Vec<(u32, u32)>,
    fonts: Vec<u8>,
    dark: bool,
    light: bool,
    details: bool,
    output: PathBuf,
    previous: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        let mut config = Self {
            profile: Profile::Standard,
            selected: None,
            sizes: vec![],
            fonts: vec![],
            dark: true,
            light: false,
            details: true,
            output: PathBuf::new(),
            previous: None,
        };
        config.preset(Profile::Standard);
        config
    }
}

impl Config {
    fn preset(&mut self, profile: Profile) {
        self.profile = profile;
        self.sizes = match profile {
            // 4K first: 2560×1440 is a 4K screen at 150 %, 3840×2160 at 100 %;
            // 1440×900 and the 900×600 floor keep smaller screens honest.
            Profile::Quick => vec![SIZES[6]],
            Profile::Standard => vec![SIZES[6], SIZES[7], SIZES[4], SIZES[0]],
            Profile::Precise => SIZES.to_vec(),
        };
        self.fonts = match profile {
            Profile::Quick => vec![20],
            _ => FONTS.into_iter().filter(|font| *font != 18).collect(),
        };
        self.details = profile != Profile::Quick;
        self.dark = true;
        self.light = profile == Profile::Precise;
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            !self.output.as_os_str().is_empty(),
            "저장 폴더를 선택하세요."
        );
        ensure!(
            !self.sizes.is_empty()
                && self.sizes.len() <= SIZES.len()
                && self.sizes.iter().all(|size| SIZES.contains(size)),
            "지원하는 창 크기를 선택하세요."
        );
        ensure!(
            !self.fonts.is_empty()
                && self.fonts.len() <= FONTS.len()
                && self.fonts.iter().all(|size| FONTS.contains(size)),
            "본문 글자 크기를 선택하세요."
        );
        ensure!(self.dark || self.light, "테마를 선택하세요.");
        if let Some(selected) = &self.selected {
            let pages = plan::catalog();
            ensure!(
                !selected.is_empty()
                    && selected.len() <= pages.len()
                    && selected
                        .iter()
                        .all(|id| pages.iter().any(|page| &page.id == id)),
                "검토할 메뉴를 선택하세요."
            );
        }
        Ok(())
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Progress {
    current: String,
    total: usize,
    passed: usize,
    failed: usize,
    captures: usize,
    done: bool,
    cancelled: bool,
    zip: Option<PathBuf>,
    error: Option<String>,
    failed_ids: Vec<String>,
    #[serde(default)]
    remaining_ids: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Job {
    config: Config,
    retry: Vec<String>,
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Missing parent")?)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.persist(path)?;
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path, max: u64) -> Result<T> {
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= max,
        "UI Audit JSON size limit exceeded"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

/// The job path selects settings only. The fixture and allowed actions are compiled into the executable.
pub fn run_cli(args: &[std::ffi::OsString]) -> Result<()> {
    let job_dir = tempfile::tempdir()?;
    let interactive_worker = args.first().is_some_and(|arg| arg == "--ui-audit-job");
    let (job, progress_dir) = match args {
        [flag, folder] if flag == "--ui-audit-job" => {
            let folder = PathBuf::from(folder);
            (
                read_json::<Job>(&folder.join("job.json"), 64 * 1024)?,
                folder,
            )
        }
        [flag, output, paused] if flag == "--ui-audit-resume" => {
            let (mut config, retry) = pack::resume(Path::new(paused))?;
            config.output = output.into();
            (Job { config, retry }, job_dir.path().to_owned())
        }
        [flag, output, rest @ ..] if flag == "--ui-audit" => {
            let mut config = Config::default();
            let mut rest = rest.iter().peekable();
            if let Some(profile) = rest.next_if(|arg| *arg != "--compare") {
                let profile = match profile.to_str() {
                    Some("quick") => Profile::Quick,
                    Some("standard") => Profile::Standard,
                    Some("precise") => Profile::Precise,
                    _ => anyhow::bail!("Profile must be quick, standard, or precise"),
                };
                config.preset(profile);
            }
            if let Some(option) = rest.next() {
                ensure!(option == "--compare", "Expected --compare PATH");
                config.previous = Some(rest.next().context("Missing previous ZIP")?.into());
            }
            ensure!(rest.next().is_none(), "Unexpected argument");
            config.output = output.into();
            (
                Job {
                    config,
                    retry: vec![],
                },
                job_dir.path().to_owned(),
            )
        }
        _ => anyhow::bail!(
            "Usage: InvestmentAtlas --ui-audit OUTPUT [quick|standard|precise] [--compare ZIP] or --ui-audit-resume OUTPUT PAUSED_ZIP"
        ),
    };
    WORKER.store(true, Ordering::Relaxed);
    let progress_path = progress_dir.join("progress.json");
    let result = capture::run(job, &progress_dir);
    if let Err(error) = &result {
        let mut state: Progress = read_json(&progress_path, 1024 * 1024).unwrap_or_default();
        state.done = true;
        state.error = Some(format!("{error:#}"));
        let _ = write_json(&progress_path, &state);
    }
    let state = result?;
    if let Some(zip) = &state.zip {
        println!("{}", zip.display());
    }
    if !interactive_worker {
        ensure!(
            !state.cancelled,
            "UI Audit cancelled after {} scenarios",
            state.passed + state.failed
        );
        ensure!(
            state.failed == 0,
            "{} UI Audit scenarios failed. See Detected_Issues.md.",
            state.failed
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn precise_covers_every_menu_and_requested_size_without_duplicate_ids() {
        let mut config = Config::default();
        config.preset(Profile::Precise);
        let cases = plan::build(&config);
        assert_eq!(
            cases
                .iter()
                .map(|case| &case.id)
                .collect::<BTreeSet<_>>()
                .len(),
            cases.len()
        );
        for menu in plan::catalog() {
            for size in SIZES {
                assert!(cases
                    .iter()
                    .any(|case| case.menu.id == menu.id && case.size == size));
            }
        }
        for font in config.fonts {
            assert!(cases
                .iter()
                .any(|case| case.menu.id == "library" && case.font == font));
        }
        assert!(cases.iter().any(|case| case.light));
    }

    #[test]
    fn audit_rejects_invalid_window_and_unknown_menu() {
        let mut config = Config {
            output: "audit-test-output".into(),
            ..Config::default()
        };
        assert!(config.validate().is_ok());
        config.sizes.push((700, 500));
        assert!(config.validate().is_err());
        config.sizes.pop();
        config.selected = Some(vec!["unknown".into()]);
        assert!(config.validate().is_err());
    }

    #[test]
    fn fixture_reads_real_pdf_and_seeds_three_isolated_report_stores() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut database = crate::database::Database::open(directory.path())?;
        let fixture = fixtures::seed(&mut database)?;
        assert!(!fixture.stock.is_empty());
        let report = crate::library::store::load(&database.conn, &fixture.pdf)?;
        assert!(report.hash.is_some());
        assert!(report.analysis.contains("분기별 추가 근거 18"));
        assert!(!fixture.daily.is_empty());
        assert!(!fixture.telegram.is_empty());
        Ok(())
    }
}

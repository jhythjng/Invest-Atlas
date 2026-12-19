use super::{plan, read_json, write_json, Config, Job, Profile, Progress, FONTS, SIZES};
use anyhow::{Context, Result};
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Panel {
    config: Config,
    process: Option<Run>,
    progress: Progress,
    stop_requested: bool,
    last_config: Option<Config>,
}

struct Run {
    child: Child,
    directory: tempfile::TempDir,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Panel {
    fn start(&mut self, config: Config, retry: Vec<String>) -> Result<()> {
        config.validate()?;
        let directory = tempfile::tempdir()?;
        write_json(
            &directory.path().join("job.json"),
            &Job {
                config: config.clone(),
                retry,
            },
        )?;
        let child = Command::new(std::env::current_exe()?)
            .arg("--ui-audit-job")
            .arg(directory.path())
            .spawn()
            .context("별도 검토 인스턴스를 시작할 수 없습니다.")?;
        self.process = Some(Run { child, directory });
        self.progress = Progress {
            current: "검토 인스턴스 시작 중".into(),
            ..Default::default()
        };
        self.stop_requested = false;
        self.last_config = Some(config);
        Ok(())
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        let Some(run) = &mut self.process else {
            return;
        };
        if let Ok(state) =
            read_json::<Progress>(&run.directory.path().join("progress.json"), 1024 * 1024)
        {
            self.progress = state;
        }
        match run.child.try_wait() {
            Ok(Some(status)) => {
                if !self.progress.done {
                    self.progress.done = true;
                    self.progress.error = Some(format!(
                        "검토 인스턴스가 패키지 작성 전에 종료됐습니다. {status}"
                    ));
                }
                self.process = None;
            }
            Ok(None) => ctx.request_repaint_after(Duration::from_millis(150)),
            Err(error) => {
                self.progress.error = Some(format!("검토 상태를 읽을 수 없습니다. {error}"));
                self.process = None;
            }
        }
    }
}

pub(crate) fn show(panel: &mut Panel, ui: &mut egui::Ui) {
    ui.add_space(15.);
    ui.separator();
    ui.label(crate::theme::headline("AI UI 검토 자료 생성", 20.));
    ui.label("별도 인스턴스에서 합성 데이터로 화면을 검토하고 ZIP에 저장합니다.");
    let busy = panel.process.is_some();
    let default_output = if super::worker_active() {
        None
    } else {
        default_output()
    };
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal_wrapped(|ui| {
            for profile in [Profile::Quick, Profile::Standard, Profile::Precise] {
                if ui
                    .selectable_label(panel.config.profile == profile, profile.label())
                    .clicked()
                {
                    panel.config.preset(profile);
                }
            }
        });
        ui.collapsing("검토 항목과 화면 조건", |ui| {
            let mut all = panel.config.selected.is_none();
            if ui.checkbox(&mut all, "전체 메뉴").changed() {
                panel.config.selected = if all { None } else { Some(Vec::new()) };
            }
            if let Some(selected) = &mut panel.config.selected {
                ui.horizontal_wrapped(|ui| {
                    for page in plan::catalog() {
                        choice(ui, selected, page.id, page.name);
                    }
                });
            }
            ui.label("창 크기");
            ui.horizontal_wrapped(|ui| {
                for size in SIZES {
                    choice(
                        ui,
                        &mut panel.config.sizes,
                        size,
                        format!("{} × {}", size.0, size.1),
                    );
                }
            });
            ui.label("본문 글자 크기");
            ui.horizontal_wrapped(|ui| {
                for font in FONTS {
                    choice(ui, &mut panel.config.fonts, font, format!("{font}px"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut panel.config.dark, "다크");
                ui.checkbox(&mut panel.config.light, "라이트");
                ui.checkbox(&mut panel.config.details, "세부 상태 캡처");
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("이전 검토 ZIP 선택").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("검토 ZIP", &["zip"])
                        .pick_file()
                    {
                        panel.config.previous = Some(path);
                    }
                }
                if let Some(previous) = &panel.config.previous {
                    ui.label(previous.file_name().unwrap_or_default().to_string_lossy());
                    if ui.button("비교 해제").clicked() {
                        panel.config.previous = None;
                    }
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("저장 폴더 선택").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    panel.config.output = path;
                }
            }
            if !panel.config.output.as_os_str().is_empty() {
                ui.label(panel.config.output.display().to_string());
            } else if default_output.is_some() {
                ui.label("기본 저장 폴더 · InvestmentAtlas UI Audit");
            }
        });
        if crate::theme::primary(ui, "검토 자료 생성").clicked() {
            let mut config = panel.config.clone();
            if config.output.as_os_str().is_empty() {
                config.output = default_output.clone().unwrap_or_default();
            }
            if let Err(error) = panel.start(config, vec![]) {
                panel.progress.error = Some(error.to_string());
            }
        }
    });
    if busy || panel.progress.done {
        let progress = &panel.progress;
        ui.label(&progress.current);
        let completed = progress.passed + progress.failed;
        ui.add(
            egui::ProgressBar::new(completed as f32 / progress.total.max(1) as f32).text(format!(
                "{completed}/{} · 성공 {} · 실패 {} · 이미지 {}",
                progress.total, progress.passed, progress.failed, progress.captures
            )),
        );
        if progress.cancelled {
            ui.label("중지 시점까지 생성한 자료를 저장했습니다.");
        }
    }
    if busy
        && ui
            .add_enabled(!panel.stop_requested, egui::Button::new("검토 중지"))
            .clicked()
    {
        if let Some(run) = &panel.process {
            match std::fs::write(run.directory.path().join("cancel"), []) {
                Ok(()) => panel.stop_requested = true,
                Err(error) => panel.progress.error = Some(error.to_string()),
            }
        }
    }
    if let Some(error) = &panel.progress.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if !busy {
        ui.horizontal_wrapped(|ui| {
            if let Some(path) = &panel.progress.zip {
                if ui.button("ZIP 파일 열기").clicked() {
                    open_local(path);
                }
                if let Some(directory) = path.parent() {
                    if ui.button("저장 폴더 열기").clicked() {
                        open_local(directory);
                    }
                }
            }
            if panel.progress.cancelled
                && !panel.progress.remaining_ids.is_empty()
                && ui.button("중지한 검토 이어서").clicked()
            {
                if let Some(config) = panel.last_config.clone() {
                    if let Err(error) = panel.start(config, panel.progress.remaining_ids.clone()) {
                        panel.progress.error = Some(error.to_string());
                    }
                }
            }
            if ui.button("중단된 검토 ZIP 열기").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("검토 ZIP", &["zip"])
                    .pick_file()
                {
                    let result = super::pack::resume(&path).and_then(|(mut config, remaining)| {
                        config.output = if panel.config.output.as_os_str().is_empty() {
                            default_output.clone().unwrap_or_default()
                        } else {
                            panel.config.output.clone()
                        };
                        panel.start(config, remaining)
                    });
                    if let Err(error) = result {
                        panel.progress.error = Some(error.to_string());
                    }
                }
            }
            if !panel.progress.failed_ids.is_empty()
                && ui.button("실패한 시나리오 재시도").clicked()
            {
                if let Some(config) = panel.last_config.clone() {
                    if let Err(error) = panel.start(config, panel.progress.failed_ids.clone()) {
                        panel.progress.error = Some(error.to_string());
                    }
                }
            }
        });
        if !panel.progress.failed_ids.is_empty() {
            ui.collapsing("실패한 시나리오", |ui| {
                for id in &panel.progress.failed_ids {
                    ui.label(id);
                }
            });
        }
    }
}

fn choice<T: PartialEq>(
    ui: &mut egui::Ui,
    values: &mut Vec<T>,
    value: T,
    label: impl Into<egui::WidgetText>,
) {
    let mut chosen = values.contains(&value);
    if ui.checkbox(&mut chosen, label).changed() {
        if chosen {
            values.push(value);
        } else {
            values.retain(|item| item != &value);
        }
    }
}

fn default_output() -> Option<PathBuf> {
    let variable = if cfg!(target_os = "windows") {
        "USERPROFILE"
    } else {
        "HOME"
    };
    let home = PathBuf::from(std::env::var_os(variable)?);
    let documents = home.join("Documents");
    let parent = if documents.is_dir() { documents } else { home };
    Some(parent.join("InvestmentAtlas UI Audit"))
}

fn open_local(path: &Path) {
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let program = "xdg-open";
    let _ = Command::new(program).arg(path).spawn();
}

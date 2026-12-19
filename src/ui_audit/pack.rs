use super::{
    plan::{self, Case, Step},
    structure::Snapshot,
    Config, Progress, FIXTURE_VERSION,
};
use anyhow::{ensure, Context, Result};
use eframe::egui;
use image::{ImageReader, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub(super) const DIRS: [&str; 6] = [
    "01_Overview",
    "02_Main_Pages",
    "03_Subpages",
    "04_Interactions",
    "05_Responsive",
    "06_Comparison",
];
const MAX_PNG: u64 = 55 * 1024 * 1024;

#[derive(Clone, Deserialize, Serialize)]
struct Shot {
    id: String,
    case_id: String,
    menu: String,
    state: String,
    file: String,
    sha256_pixels: String,
    width: u32,
    height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    framebuffer_physical: Option<[u32; 2]>,
    requested_logical: (u32, u32),
    actual_logical: [f32; 2],
    css_size: Option<[f32; 2]>,
    pixels_per_point: f32,
    display_scale: Option<f32>,
    theme: String,
    body_font: u8,
    capture_source: String,
}

#[derive(Serialize)]
struct FrameStructure {
    capture_id: String,
    scenario: String,
    screenshot: String,
    menu: String,
    result: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification: Option<&'static str>,
    frame: Snapshot,
}

#[derive(Serialize)]
struct Outcome {
    id: String,
    menu_id: String,
    passed: bool,
    completed_steps: usize,
    planned_steps: usize,
    failure: Option<String>,
}

struct Issue {
    case: String,
    menu: String,
    detail: String,
    screenshot: String,
    failed: bool,
}

struct Flow {
    id: String,
    menu: String,
    rows: Vec<(String, String, String)>,
    clicks: usize,
    inputs: usize,
    transitions: usize,
    outcome: Option<String>,
}

pub(super) struct Bundle {
    pub state: Progress,
    root: PathBuf,
    started: String,
    catalog: Vec<plan::Menu>,
    steps: Vec<Shot>,
    outcomes: Vec<Outcome>,
    structure: Vec<FrameStructure>,
    hashes: BTreeMap<String, String>,
    issues: Vec<Issue>,
    planned_cases: Vec<(String, String)>,
    flows: Vec<Flow>,
    compared: Vec<String>,
    total_bytes: u64,
}

fn text(value: &str) -> String {
    value.replace(['\r', '\n'], " ").replace('|', "∣")
}

impl Bundle {
    pub(super) fn new(root: PathBuf, cases: &[Case]) -> Result<Self> {
        for dir in DIRS {
            fs::create_dir_all(root.join(dir))?;
        }
        Ok(Self {
            state: Progress::default(),
            root,
            started: chrono::Local::now().to_rfc3339(),
            catalog: plan::catalog(),
            steps: vec![],
            outcomes: vec![],
            structure: vec![],
            hashes: BTreeMap::new(),
            issues: vec![],
            planned_cases: cases
                .iter()
                .map(|case| (case.id.clone(), case.menu.id.clone()))
                .collect(),
            flows: vec![],
            compared: vec![],
            total_bytes: 0,
        })
    }

    pub(super) fn begin_case(&mut self, case: &Case) {
        self.flows.push(Flow {
            id: case.id.clone(),
            menu: case.menu.name.into(),
            rows: vec![],
            clicks: 0,
            inputs: 0,
            transitions: 0,
            outcome: None,
        });
    }

    pub(super) fn end_case(&mut self, case: &Case, completed: usize, error: Option<String>) {
        let passed = error.is_none();
        if let Some(error) = &error {
            self.state.failed += 1;
            self.state.failed_ids.push(case.id.clone());
            let shot = self
                .steps
                .last()
                .filter(|shot| shot.case_id == case.id)
                .map(|shot| shot.file.clone())
                .unwrap_or_default();
            self.issues.push(Issue {
                case: case.id.clone(),
                menu: case.menu.name.into(),
                detail: error.clone(),
                screenshot: shot,
                failed: true,
            });
        } else {
            self.state.passed += 1;
        }
        if let Some(flow) = self.flows.last_mut() {
            flow.outcome.clone_from(&error);
        }
        self.outcomes.push(Outcome {
            id: case.id.clone(),
            menu_id: case.menu.id.clone(),
            passed,
            completed_steps: completed,
            planned_steps: case.steps.len(),
            failure: error,
        });
    }

    pub(super) fn save(
        &mut self,
        case: &Case,
        step: &Step,
        frame: Snapshot,
        image: &egui::ColorImage,
        succeeded: bool,
        profile: super::Profile,
    ) -> Result<()> {
        let id = format!("{}-{}", case.id, step.id);
        let mut width = u32::try_from(image.width())?;
        let mut height = u32::try_from(image.height())?;
        let framebuffer = [width, height];
        let mut bytes: Vec<u8> = image
            .pixels
            .iter()
            .flat_map(|color| color.to_array())
            .collect();
        let preview = matches!(
            step.id,
            "reading" | "reading-again" | "preview" | "linked-pdf"
        ) || matches!(step.action, plan::Action::Hover(_));
        if profile == super::Profile::Quick
            && succeeded
            && !preview
            && (width > 1440 || height > 900)
        {
            let scale = (1440. / f64::from(width)).min(900. / f64::from(height));
            let original =
                RgbaImage::from_raw(width, height, bytes).context("Invalid screenshot pixels")?;
            width = (f64::from(width) * scale).round() as u32;
            height = (f64::from(height) * scale).round() as u32;
            bytes = image::imageops::resize(
                &original,
                width,
                height,
                image::imageops::FilterType::Triangle,
            )
            .into_raw();
        }
        let mut digest = Sha256::new();
        digest.update(width.to_le_bytes());
        digest.update(height.to_le_bytes());
        digest.update(&bytes);
        let hash = format!("{:x}", digest.finalize());
        let mut file = format!("{}/{id}.png", case.section);
        let new = !self.hashes.contains_key(&hash);
        if new {
            let path = self.root.join(&file);
            image::save_buffer(&path, &bytes, width, height, image::ColorType::Rgba8)?;
            self.total_bytes += path.metadata()?.len();
            ensure!(
                self.total_bytes < 2 * 1024 * 1024 * 1024,
                "UI Audit screenshots exceeded 2 GiB"
            );
            self.hashes.insert(hash.clone(), file.clone());
            self.state.captures += 1;
            let ratio = (240. / f64::from(width))
                .min(144. / f64::from(height))
                .min(1.);
            let w = (f64::from(width) * ratio).round().max(1.) as u32;
            let h = (f64::from(height) * ratio).round().max(1.) as u32;
            let thumb = RgbaImage::from_fn(w, h, |x, y| {
                let [x, y] = [x * width / w, y * height / h];
                let index = (x + y * width) as usize * 4;
                image::Rgba(bytes[index..index + 4].try_into().expect("RGBA pixel"))
            });
            thumb.save(
                self.root
                    .join(format!("01_Overview/thumb-{:03}.png", self.steps.len() + 1)),
            )?;
        } else {
            file.clone_from(&self.hashes[&hash]);
        }
        let shot = Shot {
            id: id.clone(),
            case_id: case.id.clone(),
            menu: case.menu.name.into(),
            state: step.id.into(),
            file: file.clone(),
            sha256_pixels: hash,
            width,
            height,
            framebuffer_physical: Some(framebuffer),
            requested_logical: case.size,
            actual_logical: frame.logical_size,
            css_size: None,
            pixels_per_point: frame.pixels_per_point,
            display_scale: frame.native_scale,
            theme: if case.light { "light" } else { "dark" }.into(),
            body_font: case.font,
            capture_source: if framebuffer == [width, height] {
                "native egui framebuffer"
            } else {
                "native egui framebuffer, scaled preview"
            }
            .into(),
        };
        if let Some(flow) = self.flows.last_mut() {
            use plan::Action::*;
            match step.action {
                Open(_) | Restart => flow.transitions += 1,
                Click(_) | DoubleClick(_) | Drag(_, _, _) => flow.clicks += 1,
                Paste(_) | Compose(_) | Commit(_, _) | Replace(_) | Chord(_, _) => flow.inputs += 1,
                Hover(_) | Scroll(_) | ScrollAt(_, _) | ScrollTo(_) => {}
            }
            let mut action = step.action.description();
            if let Some(check) = step.verify {
                action.push_str(" · ");
                action.push_str(check.description());
            }
            flow.rows.push((step.id.into(), action, file.clone()));
        }
        for issue in frame.candidates() {
            self.issues.push(Issue {
                case: case.id.clone(),
                menu: case.menu.name.into(),
                detail: issue,
                screenshot: file.clone(),
                failed: false,
            });
        }
        if let plan::Action::Hover(label) = step.action {
            if let Some(point) = frame.anchor(label) {
                let pixels = RgbaImage::from_raw(width, height, bytes)
                    .context("Invalid screenshot pixels")?;
                let x = (point.x * frame.pixels_per_point).round().max(0.) as u32;
                let y = (point.y * frame.pixels_per_point).round().max(0.) as u32;
                let x = x.saturating_sub(200).min(width.saturating_sub(1));
                let y = y.saturating_sub(56).min(height.saturating_sub(1));
                let path = format!("{}/{}-component.png", case.section, id);
                image::imageops::crop_imm(&pixels, x, y, 400.min(width - x), 180.min(height - y))
                    .to_image()
                    .save(self.root.join(&path))?;
                self.compared
                    .push(format!("- 확대 캡처 [{id}](../{path}) · [원본](../{file})"));
            }
        }
        self.structure.push(FrameStructure {
            capture_id: id,
            scenario: case.id.clone(),
            screenshot: file,
            menu: case.menu.name.into(),
            result: if succeeded { "passed" } else { "failed" }.into(),
            verification: step.verify.map(|check| check.description()),
            frame,
        });
        self.steps.push(shot);
        Ok(())
    }

    pub(super) fn finish(mut self, config: &Config) -> Result<Progress> {
        if let Some(path) = &config.previous {
            if let Err(error) = self.compare(path) {
                self.compared.push(format!(
                    "이전 ZIP을 비교할 수 없습니다. {}",
                    text(&error.to_string())
                ));
            }
        }
        self.documents(config)?;
        self.state.zip = Some(self.archive(&config.output)?);
        self.state.done = true;
        Ok(self.state)
    }

    fn compare(&mut self, path: &Path) -> Result<()> {
        let mut archive =
            ZipArchive::new(fs::File::open(path).context("이전 ZIP을 열 수 없습니다")?)?;
        let manifest: OldManifest = {
            let file = archive.by_name("Capture_Manifest.json")?;
            ensure!(file.size() <= 4 * 1024 * 1024, "이전 목록 크기 초과");
            serde_json::from_reader(file.take(4 * 1024 * 1024 + 1))?
        };
        let old: BTreeMap<_, _> = manifest
            .captures
            .iter()
            .map(|shot| (shot.id.as_str(), shot))
            .collect();
        let mut count = 0;
        let mut unchanged = 0;
        let mut changed = 0;
        for now in &self.steps {
            let Some(before) = old
                .get(now.id.as_str())
                .filter(|old| (old.width, old.height) == (now.width, now.height))
            else {
                continue;
            };
            count += 1;
            if before.sha256_pixels == now.sha256_pixels {
                unchanged += 1;
                continue;
            }
            changed += 1;
            // Include up to 32 representative differences. The manifest still lists every new capture.
            if changed > 32 {
                continue;
            }
            let file = archive.by_name(&before.file)?;
            ensure!(file.size() <= MAX_PNG, "이전 이미지 크기 초과");
            let mut bytes = Vec::new();
            file.take(MAX_PNG + 1).read_to_end(&mut bytes)?;
            let mut reader =
                ImageReader::with_format(io::Cursor::new(&bytes), image::ImageFormat::Png);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(now.width);
            limits.max_image_height = Some(now.height);
            limits.max_alloc = Some(160 * 1024 * 1024);
            reader.limits(limits);
            let previous = reader.decode()?.to_rgba8();
            let current = image::open(self.root.join(&now.file))?.to_rgba8();
            if previous.dimensions() != current.dimensions() {
                continue;
            }
            let id = &now.id;
            let prefix = format!("06_Comparison/{id}");
            previous.save(self.root.join(format!("{prefix}-before.png")))?;
            fs::copy(
                self.root.join(&now.file),
                self.root.join(format!("{prefix}-after.png")),
            )?;
            let difference = RgbaImage::from_fn(now.width, now.height, |x, y| {
                let a = previous.get_pixel(x, y);
                let b = current.get_pixel(x, y);
                if a != b {
                    image::Rgba([240, 100, 96, 255])
                } else {
                    image::Rgba([b[0] / 3, b[1] / 3, b[2] / 3, 255])
                }
            });
            difference.save(self.root.join(format!("{prefix}-diff.png")))?;
            self.compared.push(format!(
                "- {id} · [이전]({id}-before.png) · [현재]({id}-after.png) · [차이]({id}-diff.png)"
            ));
        }
        self.compared.push(format!("이전 버전 {} · 동일 조건 {count}개 · 픽셀 일치 {unchanged}개 · 변경 {changed}개. 변경 이미지는 최대 32개입니다.", text(&manifest.version)));
        Ok(())
    }

    fn documents(&mut self, config: &Config) -> Result<()> {
        let version = env!("CARGO_PKG_VERSION");
        let commit = option_env!("ATLAS_BUILD_COMMIT").unwrap_or("unrecorded");
        let observed: BTreeSet<_> = self
            .outcomes
            .iter()
            .filter(|result| result.passed)
            .map(|result| result.menu_id.as_str())
            .collect();
        let missing_menus: Vec<_> = self
            .catalog
            .iter()
            .filter(|menu| !observed.contains(menu.id.as_str()))
            .map(|menu| menu.name)
            .collect();
        let missing_scenarios: Vec<_> = self
            .planned_cases
            .iter()
            .filter(|(id, _)| !self.outcomes.iter().any(|result| result.id == *id))
            .map(|(id, _)| id)
            .collect();
        self.state.remaining_ids = missing_scenarios.iter().map(|id| (*id).clone()).collect();
        let mut resume_config = config.clone();
        resume_config.previous = None;
        resume_config.output.clear();
        let mut overview =
            "| 번호 | 화면·상태 | 원본 | 크기 | 미리보기 |\n| --- | --- | --- | --- | --- |\n"
                .to_string();
        let mut thumbnails = BTreeMap::<&str, usize>::new();
        for (index, shot) in self.steps.iter().enumerate() {
            let number = index + 1;
            let thumb = if let Some(number) = thumbnails.get(shot.file.as_str()) {
                *number
            } else {
                thumbnails.insert(&shot.file, number);
                number
            };
            overview.push_str(&format!(
                "| {number:03} | {} · {} | [PNG](../{}) | {}×{} | ![{}](thumb-{thumb:03}.png) |\n",
                text(&shot.menu),
                shot.state,
                shot.file,
                shot.width,
                shot.height,
                shot.menu
            ));
        }
        fs::write(
            self.root.join("01_Overview/Index.md"),
            format!("# 화면 목록\n\n{overview}"),
        )?;
        fs::write(self.root.join("README.md"), format!(
            "# Investment Atlas Studio UI Audit\n\n버전 {version} · 커밋 {commit} · {} · 픽스처 {FIXTURE_VERSION}\n\n            [화면 목록과 썸네일](01_Overview/Index.md) · [조작 동선](User_Flows.md) · [자동 감지 결과](Detected_Issues.md)\n\n            계획 {}개 · 성공 {}개 · 실패 {}개 · 미실행 {}개 · 원본 PNG {}개\n\n            검토 방식 {} · 대상 메뉴 {}/{}개에서 성공한 시나리오가 있습니다.\n\n            성공한 시나리오가 없는 메뉴 {}. 개별 실패와 미실행 ID는 Capture_Manifest.json에서 확인할 수 있습니다.\n\n            합성 데이터만 사용했습니다. 같은 픽셀의 캡처는 같은 PNG를 가리킵니다. 네이티브 PNG는 앱의 클라이언트 영역이며 OS 테두리나 다른 앱은 들어가지 않습니다. CSS 크기는 네이티브 화면에서 null로 기록합니다. 레이블 구조는 egui의 실제 페인트와 등록된 일부 컨트롤에서 얻습니다.\n\n            Windows WebView2·OS 창 프레임·시스템 파일 선택창·진짜 클립보드와 같은 네이티브 경계는 이 런에서 미검증입니다. Charts/Mermaid/PDF 내보내기의 웹 검증은 개발자용 Playwright 경로에서 별도로 수행할 수 있습니다.\n\n            파일은 로컬에 생성됩니다. 외부 AI에 업로드하기 전에 내용을 직접 확인하세요.\n", self.started, self.state.total,
            self.state.passed, self.state.failed, self.state.total.saturating_sub(self.outcomes.len()), self.state.captures,
            config.profile.label(), observed.len(), self.catalog.len(),
            if missing_menus.is_empty() { "없음".into() } else { missing_menus.join(", ") },
        ))?;
        let mut flows = "# 조작 동선\n\n클릭과 입력은 실제 주입된 UI 동작의 수입니다. 내부 탐색 어댑터 호출 수는 별도로 표시했습니다.\n".to_string();
        for flow in &self.flows {
            flows.push_str(&format!("\n## {} · {}\n\n시작 상태 {} · 클릭 {}회 · 입력 {}회 · 내부 탐색 {}회 · 결과 {}\n\n",
                flow.menu, flow.id, flow.rows.first().map_or("캡처 전", |row| row.0.as_str()),
                flow.clicks, flow.inputs, flow.transitions, flow.outcome.as_deref().unwrap_or("완료")));
            for (i, (state, action, file)) in flow.rows.iter().enumerate() {
                flows.push_str(&format!("{}. {state} · {action} · [화면]({file})\n", i + 1));
            }
        }
        fs::write(self.root.join("User_Flows.md"), flows)?;
        let mut issues = "# 자동 감지 결과\n\n실행 실패는 재현 대상입니다. 클리핑은 검토 후보이며 디자인 결론은 검토자가 판단합니다.\n".to_string();
        for (index, issue) in self.issues.iter().enumerate() {
            let link = if issue.screenshot.is_empty() {
                "캡처 없음".into()
            } else {
                format!("[화면]({})", issue.screenshot)
            };
            issues.push_str(&format!(
                "\n- UI-{:03} · {} · {} · {} · 조건과 재현 ID `{}` · {}\n",
                index + 1,
                issue.menu,
                if issue.failed {
                    "실행 실패 · 높음"
                } else {
                    "레이아웃 후보 · 검토"
                },
                link,
                issue.case,
                text(&issue.detail)
            ));
        }
        if self.issues.is_empty() {
            issues.push_str("\n자동 감지된 항목이 없습니다.\n");
        }
        fs::write(self.root.join("Detected_Issues.md"), issues)?;
        fs::write(
            self.root.join("06_Comparison/Index.md"),
            format!(
                "# 버전 비교\n\n{}\n",
                if self.compared.is_empty() {
                    "이전 검토 패키지가 선택되지 않았습니다.".into()
                } else {
                    self.compared.join("\n")
                }
            ),
        )?;
        fs::write(self.root.join("Changelog.md"), format!(
            "# 검토 이력\n\n- 앱 {version} · 커밋 {commit}\n- 픽스처 {FIXTURE_VERSION}\n- 실행 {}\n",self.started))?;
        super::write_json(&self.root.join("UI_Structure.json"), &self.structure)?;
        super::write_json(
            &self.root.join("Capture_Manifest.json"),
            &serde_json::json!({
                "format_version": 1, "version": version, "commit": commit, "fixture_version": FIXTURE_VERSION,
                "captured_at": self.started, "platform": std::env::consts::OS,
                "catalog": self.catalog, "profile": config.profile, "cancelled": self.state.cancelled,
                "resume_config": resume_config,
                "planned": self.state.total, "passed": self.state.passed, "failed": self.state.failed,
                "unique_screenshots": self.state.captures, "captures": self.steps, "scenarios": self.outcomes,
                "menus_without_passing_scenario": missing_menus, "not_run_scenarios": missing_scenarios,
                "not_tested": ["Windows display scaling or WebView2", "native file dialogs", "OS desktop or window decorations", "external services"],
            }),
        )?;
        Ok(())
    }

    fn archive(&self, output: &Path) -> Result<PathBuf> {
        fs::create_dir_all(output)?;
        let name = format!(
            "InvestmentAtlas-UI-Audit-{}-{}.zip",
            env!("CARGO_PKG_VERSION"),
            chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
        );
        let path = output.join(name);
        let mut tmp = tempfile::NamedTempFile::new_in(output)?;
        let mut zip = ZipWriter::new(tmp.as_file_mut());
        archive_tree(&self.root, &self.root, &mut zip)?;
        zip.finish()?;
        tmp.as_file().sync_all()?;
        let mut verified = ZipArchive::new(tmp.reopen()?)?;
        for index in 0..verified.len() {
            io::copy(&mut verified.by_index(index)?, &mut io::sink())?;
        }
        for name in [
            "README.md",
            "UI_Structure.json",
            "User_Flows.md",
            "Capture_Manifest.json",
            "Detected_Issues.md",
            "Changelog.md",
        ] {
            ensure!(verified.by_name(name)?.size() > 0, "Missing audit document");
        }
        drop(verified);
        tmp.persist_noclobber(&path)?;
        Ok(path)
    }
}

#[derive(Deserialize)]
struct OldManifest {
    version: String,
    captures: Vec<Shot>,
}

fn archive_tree(root: &Path, dir: &Path, zip: &mut ZipWriter<&mut fs::File>) -> Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|item| item.file_name());
    for entry in entries {
        let path = entry.path();
        let name = path
            .strip_prefix(root)?
            .components()
            .filter_map(|part| {
                if let Component::Normal(part) = part {
                    part.to_str()
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        if entry.file_type()?.is_dir() {
            zip.add_directory(format!("{name}/"), SimpleFileOptions::default())?;
            archive_tree(root, &path, zip)?;
        } else {
            zip.start_file(name, SimpleFileOptions::default())?;
            io::copy(&mut fs::File::open(path)?, zip)?;
        }
    }
    zip.flush()?;
    Ok(())
}

pub(super) fn resume(path: &Path) -> Result<(Config, Vec<String>)> {
    #[derive(Deserialize)]
    struct Resume {
        version: String,
        fixture_version: String,
        cancelled: bool,
        not_run_scenarios: Vec<String>,
        resume_config: Config,
    }
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    let manifest = zip.by_name("Capture_Manifest.json")?;
    ensure!(
        manifest.size() <= 8 * 1024 * 1024,
        "검토 목록 크기가 너무 큽니다."
    );
    let saved: Resume = serde_json::from_reader(manifest)?;
    ensure!(
        saved.version == env!("CARGO_PKG_VERSION") && saved.fixture_version == FIXTURE_VERSION,
        "같은 버전에서 중지한 검토 ZIP을 선택하세요."
    );
    ensure!(
        saved.cancelled && !saved.not_run_scenarios.is_empty(),
        "이어 할 시나리오가 없습니다."
    );
    Ok((saved.resume_config, saved.not_run_scenarios))
}

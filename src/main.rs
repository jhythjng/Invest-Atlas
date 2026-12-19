#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use anyhow::{Context, Result};
use fs2::FileExt;
use investment_atlas::{
    app::{data_dir, Atlas},
    database::Database,
    theme,
};
fn run() -> Result<()> {
    let root = data_dir()?;
    std::fs::create_dir_all(&root)?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("atlas.lock"))?;
    lock.try_lock_exclusive()
        .context("이 데이터 폴더는 이미 실행 중인 Investment Atlas에서 사용하고 있습니다")?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("atlas.log"))?;
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(std::sync::Mutex::new(log))
        .try_init();
    let db = Database::open(&root)?;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1600., 960.])
            .with_min_inner_size([900., 600.])
            .with_icon(theme::icon()),
        persistence_path: Some(root.join("window.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "Investment Atlas Studio",
        options,
        Box::new(|cc| Ok(Box::new(Atlas::new(cc, db)))),
    )
    .map_err(|e| anyhow::anyhow!("화면을 시작할 수 없습니다: {e}"))?;
    drop(lock);
    Ok(())
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|flag| {
        flag == "--ui-audit" || flag == "--ui-audit-job" || flag == "--ui-audit-resume"
    }) {
        if let Err(error) = investment_atlas::ui_audit::run_cli(&args) {
            eprintln!("UI Audit: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = run() {
        rfd::MessageDialog::new()
            .set_title("Investment Atlas Studio")
            .set_description(format!("프로그램을 시작하지 못했습니다.\n\n{e:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

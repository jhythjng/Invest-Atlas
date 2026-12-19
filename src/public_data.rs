//! HTTPS transport shared by public market-data feeds.
use anyhow::{ensure, Result};
#[cfg(windows)]
use std::path::PathBuf;
use std::process::Command;

pub(crate) fn curl() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut command = Command::new(windows.join("System32").join("curl.exe"));
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }
    #[cfg(not(windows))]
    {
        Command::new("curl")
    }
}

pub(crate) fn download(url: &str, limit: usize, timeout: u32) -> Result<Vec<u8>> {
    ensure!(
        !crate::ui_audit::worker_active(),
        "Public data is disabled in the audit fixture"
    );
    let output = curl()
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
            &limit.to_string(),
            url,
        ])
        .output()?;
    ensure!(
        output.status.success(),
        "HTTPS download failed ({})",
        output.status
    );
    ensure!(
        output.stdout.len() <= limit,
        "Oversized market data response"
    );
    Ok(output.stdout)
}

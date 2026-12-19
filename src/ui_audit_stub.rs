//! 배포 빌드용 빈 구현. 실제 UI 검토 도구는 `--features ui-audit`로 빌드할 때만 포함한다.
use eframe::egui;

#[derive(Default)]
pub(crate) struct Panel;

pub(crate) fn show(_panel: &mut Panel, _ui: &mut egui::Ui) {}

#[inline(always)]
pub(crate) fn mark(_ui: &egui::Ui, _response: &egui::Response, _label: &str, _role: &'static str) {}

#[inline(always)]
pub(crate) fn mark_scrolled(
    _ui: &egui::Ui,
    _response: &egui::Response,
    _label: &str,
    _role: &'static str,
) {
}

#[inline(always)]
pub(crate) fn worker_active() -> bool {
    false
}

pub fn run_cli(_args: &[std::ffi::OsString]) -> anyhow::Result<()> {
    anyhow::bail!(
        "이 빌드에는 UI 검토 도구가 포함되지 않았습니다. `--features ui-audit`로 빌드하세요."
    )
}

impl Panel {
    #[inline(always)]
    pub(crate) fn poll(&mut self, _ctx: &egui::Context) {}
}

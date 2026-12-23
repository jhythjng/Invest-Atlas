use crate::document_viewer::{self, Options};
use eframe::egui;
#[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
use std::sync::mpsc;

/// The app's own look for a web reader: the colours of the card a post
/// sits in and the body face, so a report reads as the native post screens
/// do. The page uses them while 읽기 테마 is 프로그램 테마.
#[cfg_attr(
    not(any(windows, all(target_os = "linux", feature = "embedded-webkit"))),
    allow(dead_code)
)]
pub(crate) fn app_look(ctx: &egui::Context, local_colors: bool) -> serde_json::Value {
    let visuals = ctx.style().visuals.clone();
    let hex = |color: egui::Color32| {
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    serde_json::json!({
        "surface": hex(visuals.window_fill),
        "subtle": hex(visuals.faint_bg_color),
        "ink": hex(visuals.text_color()),
        "muted": hex(visuals.weak_text_color()),
        "border": hex(visuals.window_stroke.color),
        "accent": hex(visuals.hyperlink_color),
        "up": hex(crate::quotes::change_ink(&visuals, 1., local_colors)),
        "down": hex(crate::quotes::change_ink(&visuals, -1., local_colors)),
        "font": crate::theme::reading_face(ctx),
    })
}

pub(crate) fn available() -> bool {
    cfg!(any(
        windows,
        all(target_os = "linux", feature = "embedded-webkit")
    )) && !crate::ui_audit::worker_active()
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Read,
    Edit,
    Split,
}

impl Mode {
    #[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Read => "view",
            Self::Edit => "edit",
            Self::Split => "split",
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Message {
    Ready,
    Scroll { y: u32 },
    Outline { visible: bool },
    Dirty { value: bool },
    Follow { url: String },
    Search,
    Paste,
    CloseReadingSettings,
    CloseReaderActions,
    ExitFullscreen,
    Zoom { step: i8 },
    Print,
    Error { message: String },
}

#[derive(Default)]
pub(crate) struct Host {
    pub area: Option<egui::Rect>,
    pub mode: Mode,
    pub error: Option<String>,
    pub dirty: bool,
    pub print_requested: bool,
    find_requested: bool,
    edge_requested: Option<bool>,
    pending_draft: Option<String>,
    #[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
    live: Option<Live>,
}

impl Host {
    pub fn reserve(&mut self, ui: &mut egui::Ui) {
        self.find_requested |= document_viewer::take_find(ui.ctx());
        if let Some(edge) = document_viewer::take_edge(ui.ctx()) {
            self.edge_requested = Some(edge);
        }
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if area.width() >= 40. && area.height() >= 40. {
            self.area = Some(area);
            ui.allocate_rect(area, egui::Sense::hover());
        }
    }

    pub fn reset(&mut self) {
        self.error = None;
        self.dirty = false;
        self.area = None;
        self.print_requested = false;
        self.find_requested = false;
        self.edge_requested = None;
        self.pending_draft = None;
        #[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
        {
            self.live = None;
        }
    }

    pub fn draft(&mut self, text: String) {
        self.pending_draft = Some(text);
    }

    pub fn save(&self) {
        self.script("window.atlasReport?.save()");
    }

    pub fn find(&self) {
        self.script("window.atlasReport?.find()");
    }

    fn script(&self, _script: &str) {
        #[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
        if let Some(live) = &self.live {
            let _ = live.view.evaluate_script(_script);
        }
    }

    pub fn poll(&mut self, _ctx: &egui::Context) -> Vec<Message> {
        #[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
        {
            #[cfg(target_os = "linux")]
            if gtk::is_initialized_main_thread() {
                for _ in 0..24 {
                    if !gtk::events_pending() {
                        break;
                    }
                    gtk::main_iteration_do(false);
                }
            }
            let mut events = Vec::new();
            if let Some(live) = &mut self.live {
                for message in live.messages.try_iter().take(32) {
                    match message {
                        Message::Ready => live.ready = true,
                        Message::Dirty { value } => self.dirty = value,
                        Message::CloseReadingSettings => {
                            if live.visible {
                                document_viewer::request_settings_close(_ctx);
                            }
                        }
                        Message::CloseReaderActions => {
                            if live.visible {
                                document_viewer::close_reader_actions(_ctx);
                            }
                        }
                        other => events.push(other),
                    }
                }
            }
            events
        }
        #[cfg(not(any(windows, all(target_os = "linux", feature = "embedded-webkit"))))]
        Vec::new()
    }

    pub fn sync(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        url: Option<&str>,
        obstructed: bool,
        options: Options,
    ) {
        let area = self.take_visible_area(ctx, obstructed);
        #[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
        {
            self.sync_native(ctx, frame, url, area, options);
        }
        #[cfg(not(any(windows, all(target_os = "linux", feature = "embedded-webkit"))))]
        {
            let _ = (ctx, frame, url, area, options);
        }
    }

    fn take_visible_area(&mut self, ctx: &egui::Context, obstructed: bool) -> Option<egui::Rect> {
        self.area
            .take()
            .filter(|_| !obstructed && !document_viewer::overlay_visible(ctx))
    }

    pub fn print(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        if let Some(live) = &self.live {
            if let Err(error) = print_windows(&live.view, ctx) {
                let _ = live
                    .view
                    .evaluate_script("window.atlasReport?.printDone(false)");
                tracing::warn!(%error, "embedded report PDF export failed");
            }
            return;
        }
        #[cfg(not(windows))]
        let _ = ctx;
        self.script("window.atlasReport?.printDialog()");
    }
}

#[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
struct Live {
    view: wry::WebView,
    url: String,
    messages: mpsc::Receiver<Message>,
    visible: bool,
    ready: bool,
    zoom: f32,
    bounds: wry::Rect,
    applied: Option<(Mode, bool, Options, bool, serde_json::Value)>,
}

#[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
impl Host {
    fn sync_native(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        url: Option<&str>,
        area: Option<egui::Rect>,
        options: Options,
    ) {
        let Some(url) = url else {
            self.live = None;
            return;
        };
        if self.live.as_ref().is_some_and(|live| live.url != url) {
            self.live = None;
        }
        if self.live.is_none() && self.error.is_none() {
            if let Some(area) = area {
                match Live::new(ctx, frame, url, bounds(ctx, area)) {
                    Ok(live) => self.live = Some(live),
                    Err(error) => {
                        self.error = Some(format!("내장 리포트를 열 수 없습니다. {error}"))
                    }
                }
            }
        }
        let Some(live) = &mut self.live else {
            return;
        };
        #[cfg(target_os = "linux")]
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        if let Some(area) = area {
            let next = bounds(ctx, area);
            if next != live.bounds && live.view.set_bounds(next).is_ok() {
                live.bounds = next;
            }
        }
        let visible = area.is_some();
        if live.visible != visible && live.view.set_visible(visible).is_ok() {
            live.visible = visible;
        }
        // A web post follows 화면 크기 as the screens around it do; the
        // page itself knows only the scale Windows sets.
        let zoom = ctx.zoom_factor();
        if live.ready && (live.zoom - zoom).abs() > 0.001 && live.view.zoom(f64::from(zoom)).is_ok()
        {
            live.zoom = zoom;
        }
        let preferences = (
            self.mode,
            ctx.style().visuals.dark_mode,
            options,
            document_viewer::reader_actions_open(ctx),
            app_look(ctx, options.local_colors),
        );
        if live.ready && live.applied.as_ref() != Some(&preferences) {
            let settings = serde_json::json!({
                "outline": options.outline,
                "width": options.width,
                "theme": options.reader_theme,
                "outlineWidth": options.outline_width,
                "lineHeight": options.line_height,
                "paragraphGap": options.paragraph_gap,
                "premium": options.premium,
                "readingSettings": options.settings_open,
                "readingActions": preferences.3,
                "visuals": options.visuals,
                "measure": options.measure,
                "look": preferences.4,
            });
            let script = format!(
                "window.atlasReport?.configure('{}',{},{},{},{})",
                self.mode.name(),
                preferences.1,
                options.fullscreen,
                options.size,
                settings,
            );
            if live.view.evaluate_script(&script).is_ok() {
                live.applied = Some(preferences);
            }
        }
        if live.ready && visible && std::mem::take(&mut self.find_requested) {
            let _ = live.view.evaluate_script("window.atlasReport?.find()");
        }
        if live.ready && visible {
            if let Some(text) = self.pending_draft.take() {
                if let Ok(json) = serde_json::to_string(&text) {
                    let script = format!("window.atlasReport?.previewDraft({json})");
                    let _ = live.view.evaluate_script(&script);
                }
            }
            if let Some(end) = self.edge_requested.take() {
                let _ = live.view.evaluate_script(if end {
                    "window.atlasReport?.edge(true)"
                } else {
                    "window.atlasReport?.edge(false)"
                });
            }
        }
        if live.ready && visible && std::mem::take(&mut self.print_requested) {
            let _ = live
                .view
                .evaluate_script("window.atlasReport?.preparePrint()");
        }
    }
}

#[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
fn bounds(ctx: &egui::Context, area: egui::Rect) -> wry::Rect {
    let scale = ctx.pixels_per_point();
    let left = (area.left() * scale).ceil() as i32;
    let top = (area.top() * scale).ceil() as i32;
    let right = (area.right() * scale).floor() as i32;
    let bottom = (area.bottom() * scale).floor() as i32;
    wry::Rect {
        position: wry::dpi::PhysicalPosition::new(left, top).into(),
        size: wry::dpi::PhysicalSize::new(
            (right - left).max(1) as u32,
            (bottom - top).max(1) as u32,
        )
        .into(),
    }
}

#[cfg(any(windows, all(target_os = "linux", feature = "embedded-webkit")))]
impl Live {
    fn new(
        ctx: &egui::Context,
        frame: &eframe::Frame,
        url: &str,
        bounds: wry::Rect,
    ) -> anyhow::Result<Self> {
        #[cfg(target_os = "linux")]
        gtk::init().map_err(|error| anyhow::anyhow!(error.to_string()))?;
        let (send, messages) = mpsc::sync_channel(48);
        let prefix = url.split('?').next().unwrap_or(url).to_owned();
        let navigation = url.to_owned();
        let wake = ctx.clone();
        let builder = wry::WebViewBuilder::new()
            .with_url(url)
            .with_bounds(bounds)
            .with_focused(false)
            .with_visible(false)
            .with_incognito(true)
            // The card's own colour until the page is drawn, not white.
            .with_background_color(
                ctx.style()
                    .visuals
                    .window_fill
                    .to_srgba_unmultiplied()
                    .into(),
            )
            .with_devtools(false)
            .with_navigation_handler(move |target| {
                target == navigation || target.split('#').next() == Some(&navigation)
            })
            .with_download_started_handler(|_, _| false)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_ipc_handler(move |request| {
                let uri = request.uri().to_string();
                if uri.starts_with(&prefix) && request.body().len() <= 4096 {
                    if let Ok(message) = serde_json::from_str(request.body()) {
                        if send.try_send(message).is_ok() {
                            wake.request_repaint();
                        }
                    }
                }
            });
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder
                .with_default_context_menus(false)
                .with_browser_accelerator_keys(false)
        };
        let view = builder
            .build_as_child(frame)
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        #[cfg(windows)]
        restrict_windows(&view, url)?;
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::{PermissionRequestExt, WebViewExt};
            use wry::WebViewExtUnix;
            let webview = view.webview();
            webview.connect_permission_request(|_, request| {
                request.deny();
                true
            });
            webview.connect_context_menu(|_, _, _, _| true);
        }
        Ok(Self {
            view,
            url: url.into(),
            messages,
            visible: false,
            ready: false,
            zoom: 1.,
            bounds,
            applied: None,
        })
    }
}

#[cfg(windows)]
fn restrict_windows(view: &wry::WebView, url: &str) -> anyhow::Result<()> {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::*, PermissionRequestedEventHandler,
        WebResourceRequestedEventHandler,
    };
    use windows_core::{HSTRING, PWSTR};
    use wry::WebViewExtWindows;

    let prefix = url.split('?').next().unwrap_or(url).to_owned();
    let webview = view.webview();
    let environment = view.environment();
    unsafe {
        let mut token = 0;
        webview.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        webview.AddWebResourceRequestedFilter(
            &HSTRING::from("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut address = PWSTR::null();
                    args.Request()?.Uri(&mut address)?;
                    let address = webview2_com::CoTaskMemPWSTR::from(address).to_string();
                    if !address.starts_with(&prefix)
                        && !address.starts_with("data:")
                        && !address.starts_with("blob:")
                    {
                        let response = environment.CreateWebResourceResponse(
                            None,
                            403,
                            &HSTRING::from("Blocked"),
                            &HSTRING::new(),
                        )?;
                        args.SetResponse(&response)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn print_windows(view: &wry::WebView, ctx: &egui::Context) -> anyhow::Result<()> {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, PrintToPdfCompletedHandler};
    use windows_core::{Interface, HSTRING};
    use wry::WebViewExtWindows;

    let Some(path) = rfd::FileDialog::new()
        .set_file_name("analysis.pdf")
        .add_filter("PDF", &["pdf"])
        .save_file()
    else {
        let _ = view.evaluate_script("window.atlasReport?.printDone()");
        return Ok(());
    };
    let directory = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let stage = tempfile::tempdir_in(directory)?;
    let output = stage.path().join("analysis.pdf");
    let output_name = HSTRING::from(output.as_os_str());
    let context = ctx.clone();
    let callback_view = view.webview();
    let complete = PrintToPdfCompletedHandler::create(Box::new(move |result, saved| {
        let ok = result.is_ok()
            && saved
            && std::fs::File::open(&output)
                .and_then(|mut source| {
                    let mut target =
                        tempfile::NamedTempFile::new_in(stage.path().parent().unwrap())?;
                    std::io::copy(&mut source, &mut target)?;
                    target.persist(path).map_err(|error| error.error)?;
                    Ok(())
                })
                .is_ok();
        let script = HSTRING::from(if ok {
            "window.atlasReport?.printDone(true)"
        } else {
            "window.atlasReport?.printDone(false)"
        });
        unsafe {
            let _ = callback_view.ExecuteScript(&script, None);
        }
        context.request_repaint();
        Ok(())
    }));
    unsafe {
        let settings = view
            .environment()
            .cast::<ICoreWebView2Environment6>()?
            .CreatePrintSettings()?;
        settings.SetPageWidth(8.2677)?;
        settings.SetPageHeight(11.6929)?;
        settings.SetShouldPrintBackgrounds(true)?;
        settings.SetShouldPrintHeaderAndFooter(false)?;
        settings.SetMarginTop(0.55)?;
        settings.SetMarginBottom(0.55)?;
        settings.SetMarginLeft(0.55)?;
        settings.SetMarginRight(0.55)?;
        view.webview()
            .cast::<ICoreWebView2_7>()?
            .PrintToPdf(&output_name, &settings, &complete)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_surface_is_hidden_for_legacy_menus_and_modals_then_resumes() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let body = egui::Rect::from_min_max(egui::pos2(10., 72.), screen.max);
        let mut center = egui::Pos2::ZERO;
        let mut host = Host::default();
        let mut frame = |events, modal, visible: bool| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        center = document_viewer::reader_menu(ui, "문서 목차", |ui| {
                            ui.label("투자 검토");
                        })
                        .response
                        .rect
                        .center();
                    });
                    if modal {
                        document_viewer::mark_overlay(ctx);
                        egui::Modal::new(egui::Id::new("test-reader-dialog"))
                            .show(ctx, |ui| ui.label("버전 기록"));
                    }
                    host.area = Some(body);
                    assert_eq!(host.take_visible_area(ctx, false), visible.then_some(body));
                },
            );
            center
        };
        let center = frame(vec![], false, true);
        let button = |pressed| egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            vec![
                egui::Event::PointerMoved(center),
                button(true),
                button(false),
            ],
            false,
            false,
        );
        assert!(!ctx.memory(|memory| memory.any_popup_open()));
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![escape], false, true);
        frame(vec![], true, false);
        frame(vec![], false, false);
        frame(vec![], false, true);
    }

    #[test]
    fn opening_reader_actions_keeps_the_native_body_below_the_tools() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let mut button = egui::Pos2::ZERO;
        let mut run = |events| {
            let mut output = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let mut host = Host::default();
                    let mut panel_bottom = None;
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let menu = document_viewer::reader_actions_button(ui, "더보기");
                        button = menu.response.rect.center();
                        if let Some(menu) = menu.inner {
                            panel_bottom = document_viewer::reader_actions_panel(ui, menu, |ui| {
                                ui.label("차트 출력");
                            })
                            .map(|rect| rect.bottom());
                        }
                        host.reserve(ui);
                    });
                    assert!(!document_viewer::overlay_visible(ctx));
                    output = Some((
                        button,
                        panel_bottom,
                        host.take_visible_area(ctx, false).expect("visible body"),
                    ));
                },
            );
            output.unwrap()
        };
        let (pos, _, initial) = run(vec![]);
        let mouse = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, panel, body) = run(vec![
            egui::Event::PointerMoved(pos),
            mouse(true),
            mouse(false),
        ]);
        assert!(body.top() >= panel.unwrap());
        assert_eq!(body.width(), initial.width());
        assert!(body.height() > 200.);
        let (_, _, closed) = run(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(closed, initial);
    }

    #[test]
    fn reading_settings_keeps_the_native_body_visible_and_outside_the_dock() {
        for size in [egui::vec2(900., 600.), egui::vec2(1440., 900.)] {
            let ctx = egui::Context::default();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut dock = None;
            let mut original = None;
            for open in [false, true, false] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        if open {
                            let panel = document_viewer::reading_settings_dock(ctx, |ui| {
                                ui.label("읽기 설정");
                            });
                            dock = Some(panel.response.rect);
                        }
                        let mut host = Host::default();
                        egui::CentralPanel::default().show(ctx, |ui| {
                            host.reserve(ui);
                        });
                        let body = host.take_visible_area(ctx, false).expect("visible body");
                        let initial = original.get_or_insert(body);
                        if open {
                            let dock = dock.unwrap();
                            assert!(body.bottom() <= dock.top());
                            assert!(body.height() > 200.);
                            assert_eq!(body.width(), initial.width());
                        } else {
                            assert_eq!(body, *initial);
                        }
                    },
                );
            }
        }
    }
}

use anyhow::{ensure, Result};
use base64::Engine;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const ASSETS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/rich_assets.rs"));
const BODY_LIMIT: usize = 12 * 1024 * 1024;
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data: blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'none'";

/// A whole report pasted inside one ```markdown fence, as chat apps copy it:
/// the text inside the fence. Any other text is returned as it is.
pub fn unwrap_document(text: &str) -> &str {
    let text = text.trim_start_matches('\u{feff}');
    let fence = |line: &str| -> Option<(char, usize, String)> {
        let line = line.trim_end();
        let indent = line.len() - line.trim_start().len();
        let line = line.trim_start();
        let mark = line.chars().next().filter(|c| *c == '`' || *c == '~')?;
        let count = line.chars().take_while(|c| *c == mark).count();
        (indent <= 3 && count >= 3)
            .then(|| (mark, count, line[count..].trim().to_ascii_lowercase()))
    };
    let start = text.len() - text.trim_start().len();
    let Some(first_end) = text[start..].find('\n').map(|i| start + i) else {
        return text;
    };
    let Some((mark, count, info)) = fence(&text[start..first_end]) else {
        return text;
    };
    if !matches!(
        info.as_str(),
        "markdown" | "md" | "mdx" | "gfm" | "commonmark"
    ) {
        return text;
    }
    let body = text.trim_end();
    let last_start = body.rfind('\n').map_or(0, |i| i + 1);
    if last_start <= first_end {
        return text;
    }
    match fence(&body[last_start..]) {
        Some((close, closing, rest)) if close == mark && closing >= count && rest.is_empty() => {
            &text[first_end + 1..last_start]
        }
        _ => text,
    }
}

/// The block kind a fence names, with the other names people use for it.
fn fence_kind(info: &str) -> String {
    let name = info
        .trim_start_matches([' ', '\t', '{', '.'])
        .split(|c: char| c.is_ascii_whitespace() || c == '{' || c == '}' || c == ':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match name.trim_end_matches('.') {
        "echart" | "e-charts" | "apache-echarts" => "echarts",
        "chart.js" => "chartjs",
        "charts" => "chart",
        "vegalite" | "vl" => "vega-lite",
        "mermaidjs" | "mmd" => "mermaid",
        "tex" | "katex" | "latex-math" | "equation" => "math",
        "graphviz" | "gv" => "dot",
        "htm" | "xhtml" => "html",
        "calc" => "calculator",
        "typescript" | "ts" | "jsx" => "js",
        "json5" | "jsonc" => "json",
        other => other,
    }
    .to_owned()
}

/// Words in script code that draw a chart; the code itself is never run.
const CHART_CALLS: [&str; 9] = [
    "setOption",
    "newPlot",
    "series",
    "datasets",
    "encoding",
    "new Chart",
    "vegaEmbed",
    "ApexCharts",
    "Plotly.",
];

/// LaTeX environments that stand for display maths without `$$`.
const MATH_ENVIRONMENTS: [&str; 8] = [
    "equation", "align", "gather", "multline", "eqnarray", "aligned", "cases", "matrix",
];

pub fn contains_extensions(text: &str) -> bool {
    let text = unwrap_document(text);
    let mut json_chart = false;
    let mut script_chart = false;
    let mut html_chart = false;
    Parser::new_ext(text, Options::ENABLE_MATH).any(|event| match event {
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
            let kind = fence_kind(&info);
            json_chart = kind.is_empty() || kind == "json";
            script_chart = matches!(kind.as_str(), "js" | "javascript");
            html_chart = kind == "html";
            matches!(
                kind.as_str(),
                "echarts"
                    | "chart"
                    | "chartjs"
                    | "chart-js"
                    | "plotly"
                    | "vega"
                    | "vega-lite"
                    | "mermaid"
                    | "calculator"
                    | "latex"
                    | "math"
                    | "svg"
                    | "dot"
            )
        }
        Event::End(pulldown_cmark::TagEnd::CodeBlock) => {
            json_chart = false;
            script_chart = false;
            html_chart = false;
            false
        }
        Event::Text(raw) if json_chart && raw.len() <= 1024 * 1024 => {
            serde_json::from_str::<serde_json::Value>(&raw).is_ok_and(|value| {
                value.get("series").is_some()
                    || value.get("baseOption").is_some()
                    || ["option", "figure", "config", "echarts", "encoding"]
                        .iter()
                        .any(|key| value.get(key).is_some())
                    || (value.get("type").is_some()
                        && (value.get("data").is_some()
                            || value.get("values").is_some()
                            || value.get("datasets").is_some()))
                    || value.as_array().is_some_and(|items| {
                        items
                            .iter()
                            .any(|item| item.get("series").is_some() || item.get("type").is_some())
                    })
            }) || (raw.trim_start().starts_with('{')
                && (raw.contains("series") || raw.contains("datasets"))
                && raw.contains("data"))
        }
        Event::Text(raw) if script_chart && raw.len() <= 256 * 1024 => {
            CHART_CALLS.iter().any(|word| raw.contains(word))
        }
        Event::Text(raw) if html_chart && raw.len() <= 256 * 1024 => {
            let lower = raw.to_ascii_lowercase();
            (lower.contains("<script") && CHART_CALLS.iter().any(|word| raw.contains(word)))
                || lower.trim_start().starts_with("<svg")
        }
        // Raw HTML arrives a line at a time: a <script> opens the lines that
        // are checked for a chart call.
        Event::Html(raw) | Event::InlineHtml(raw) => {
            let lower = raw.to_ascii_lowercase();
            html_chart |= lower.contains("<script");
            let found = lower.trim_start().starts_with("<svg")
                || (html_chart && CHART_CALLS.iter().any(|word| raw.contains(word)));
            if lower.contains("</script") {
                html_chart = false;
            }
            found
        }
        Event::InlineMath(_) | Event::DisplayMath(_) => true,
        Event::Start(Tag::Image { dest_url, .. }) => {
            dest_url.starts_with("data:image/") || dest_url.ends_with(".svg")
        }
        _ => false,
    }) || text.contains("\\[")
        || text.contains("\\(")
        || MATH_ENVIRONMENTS
            .iter()
            .any(|name| text.contains(&format!("\\begin{{{name}")))
}

#[derive(Serialize)]
pub struct ReportSource {
    pub title: String,
    pub byline: [String; 3],
    pub text: String,
    pub dark: bool,
    pub summary: String,
    pub scroll: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: u64,
    text: String,
}

pub struct Edit {
    pub before: String,
    pub text: String,
    pub result: mpsc::Sender<Result<(), String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    format: String,
    name: String,
    content: String,
}

pub struct Export {
    pub format: String,
    pub name: String,
    pub bytes: Vec<u8>,
}

const MAX_CHART_VIEWS: usize = 512;
static CHART_VIEW_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChartView {
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ratio: Option<String>,
    #[serde(default)]
    fit: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChartViewUpdate {
    key: String,
    view: Option<ChartView>,
}

impl ChartViewUpdate {
    fn valid(&self) -> bool {
        self.key.len() == 16
            && self.key.bytes().all(|byte| byte.is_ascii_hexdigit())
            && self.view.as_ref().is_none_or(|view| {
                view.scale
                    .is_none_or(|scale| [75, 100, 125, 150].contains(&scale))
                    && view
                        .ratio
                        .as_deref()
                        .is_none_or(|ratio| matches!(ratio, "16:9" | "4:3" | "3:2" | "1:1"))
            })
    }
}

const VISUAL_KEY: &str = "reader-chart-views-v1";
type Views = Vec<(String, ChartView)>;

pub(crate) fn import_chart_views(conn: &rusqlite::Connection, root: &Path) -> Result<()> {
    let path = root.join("reader-visuals.json");
    if !path.try_exists()?
        || conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM settings WHERE key=?)",
            [VISUAL_KEY],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(());
    }
    let file = std::fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 96 * 1024,
        "기존 차트 설정 파일이 너무 큽니다."
    );
    let views: Views = serde_json::from_reader(file)?;
    conn.execute(
        "INSERT OR IGNORE INTO settings VALUES(?,?)",
        rusqlite::params![VISUAL_KEY, serde_json::to_string(&views)?],
    )?;
    Ok(())
}

fn chart_connection(path: &Path) -> Result<rusqlite::Connection> {
    Ok(rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?)
}
fn chart_views(conn: &rusqlite::Connection) -> Result<Views> {
    use rusqlite::OptionalExtension;
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?",
            [VISUAL_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(serde_json::from_str(value.as_deref().unwrap_or("[]"))?)
}
fn replace_chart_view(path: &Path, update: ChartViewUpdate) -> Result<()> {
    let mut conn = chart_connection(path)?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut values = chart_views(&tx)?;
    values.retain(|(key, _)| *key != update.key);
    if let Some(view) = update.view {
        values.insert(0, (update.key, view));
        values.truncate(MAX_CHART_VIEWS);
    }
    tx.execute(
        "INSERT INTO settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        rusqlite::params![VISUAL_KEY, serde_json::to_string(&values)?],
    )?;
    tx.commit()?;
    Ok(())
}

pub struct Session {
    notes: Arc<Mutex<Option<super::reader_notes::Store>>>,
    pub report_id: String,
    pub edits: mpsc::Receiver<Edit>,
    pub exports: mpsc::Receiver<Export>,
    url: String,
    stop: Arc<AtomicBool>,
    visual_store: Arc<Mutex<Option<PathBuf>>>,
}

impl Session {
    pub fn url(&self, mode: &str) -> String {
        format!("{}?mode={mode}", self.url)
    }
    pub(crate) fn url_with_options(
        &self,
        mode: &str,
        options: crate::document_viewer::Options,
    ) -> String {
        let visual = options.visuals;
        format!(
            "{}&font={}&chartScale={}&chartMaximum={}&tableMaximum={}&tableSize={}",
            self.url(mode),
            options.size,
            visual.chart_scale,
            visual.chart_maximum,
            visual.table_maximum,
            visual.table_size.name()
        )
    }
    pub fn with_document(self, workspace: &Path, key: &str) -> Self {
        *self.notes.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(super::reader_notes::Store::new(workspace, key));
        self.with_visuals(workspace)
    }
    pub fn with_visuals(self, workspace: &Path) -> Self {
        *self
            .visual_store
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(workspace.join("atlas.sqlite3"));
        self
    }
    pub fn embedded_url(&self) -> String {
        format!("{}?embedded=1", self.url)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub fn start(
    report_id: String,
    report: ReportSource,
    images: Vec<(String, Vec<u8>)>,
    wake: impl Fn() + Send + 'static,
) -> Result<Session> {
    start_session(report_id, report, images, wake, false)
}

pub fn read_only(
    report: ReportSource,
    images: Vec<(String, Vec<u8>)>,
    wake: impl Fn() + Send + 'static,
) -> Result<Session> {
    start_session(String::new(), report, images, wake, true)
}

fn start_session(
    report_id: String,
    mut report: ReportSource,
    images: Vec<(String, Vec<u8>)>,
    wake: impl Fn() + Send + 'static,
    read_only: bool,
) -> Result<Session> {
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let authority = server.server_addr().to_string();
    let origin = format!("http://{authority}");
    let prefix = format!("/{}/", uuid::Uuid::new_v4().simple());
    let url = format!("{origin}{prefix}");
    let images = images
        .into_iter()
        .filter_map(|(uri, data)| {
            let name = uri.strip_prefix("bytes://")?;
            Some((format!("image/{name}"), data))
        })
        .collect::<HashMap<_, _>>();
    let (send, edits) = mpsc::sync_channel(1);
    let (export_send, exports) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let visual_store: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
    let visual_path = Arc::clone(&visual_store);
    let notes = Arc::new(Mutex::new(None::<super::reader_notes::Store>));
    let reader_notes = Arc::clone(&notes);
    // Keep large bundled font and chart downloads off the serialized report-state handler.
    let (assets_tx, assets_rx) = mpsc::sync_channel::<(Request, &'static str, &'static [u8])>(64);
    let assets_rx = Arc::new(Mutex::new(assets_rx));
    for _ in 0..3 {
        let receiver = Arc::clone(&assets_rx);
        std::thread::Builder::new()
            .name("atlas-reader-assets".into())
            .spawn(move || loop {
                let task = receiver.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok((request, mime, bytes)) = task else {
                    break;
                };
                respond(request, 200, mime, bytes);
            })?;
    }
    std::thread::Builder::new().name("atlas-report".into()).spawn(move || {
        let mut revision = 0;
        let mut version = super::reader_notes::fingerprint(&report.text);
        let mut session_views = HashMap::new();
        while !done.load(Ordering::Acquire) {
            let Ok(request) = server.recv_timeout(Duration::from_millis(150)) else { break };
            let Some(mut request) = request else { continue };
            let route = request.url().split('?').next().unwrap_or_default().strip_prefix(&prefix);
            let host = header(&request, "Host") == Some(&authority);
            if !host || route.is_none() {
                respond(request, 404, "text/plain", b"Not found");
                continue;
            }
            let path = route.unwrap();
            match (request.method(), path) {
                (&Method::Get, "state") => {
                    let path = visual_path.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let views: HashMap<_, _> = if let Some(path) = path {
                        let _guard = CHART_VIEW_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                        chart_connection(&path).and_then(|conn|chart_views(&conn)).unwrap_or_default().into_iter().collect()
                    } else {
                        session_views.clone()
                    };
                    let data = serde_json::json!({ "chartViews": views, "version":version, "canAnnotate": reader_notes.lock().unwrap_or_else(|e| e.into_inner()).is_some(), "title": report.title, "text": report.text, "dark": report.dark, "scroll": report.scroll, "summary": report.summary, "byline": report.byline, "revision": revision, "readOnly": read_only });
                    respond(request, 200, "application/json", data.to_string().as_bytes());
                }
                (&Method::Get | &Method::Post, "notes" | "note-targets") => {
                    let path = path.to_owned();
                    let Some(store) = reader_notes.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
                        respond(request, 404, "text/plain", b"Not available");
                        continue;
                    };
                    let result = match *request.method() {
                        Method::Get if path == "notes" => store.list().and_then(|rows| Ok(serde_json::to_vec(&rows)?)),
                        Method::Get => store.targets().and_then(|rows| Ok(serde_json::to_vec(&rows)?)),
                        Method::Post if path == "notes" && can_post(&request,&origin) && request.body_length().is_some_and(|n| n <= 96*1024) =>
                            read_json(&mut request).and_then(|change|store.apply(change,&version)).map(|()|b"{}".to_vec()),
                        _ => { respond(request,403,"text/plain",b"Rejected"); continue; }
                    };
                    match result {
                        Ok(data) => respond(request,200,"application/json",&data),
                        Err(error) => {tracing::warn!("reader annotation: {error}");respond(request,409,"text/plain; charset=utf-8","메모를 처리하지 못했습니다. 문서 버전과 저장 위치를 확인하세요.".as_bytes());}
                    }
                }
                (&Method::Post, "chart-view") => {
                    if !can_post(&request, &origin) || request.body_length().is_none_or(|length| length > 2048) {
                        respond(request, 403, "text/plain", b"Chart view request rejected");
                        continue;
                    }
                    let Ok(update) = read_json::<ChartViewUpdate>(&mut request) else {
                        respond(request, 400, "text/plain", b"Invalid chart view");
                        continue;
                    };
                    if !update.valid() {
                        respond(request, 400, "text/plain", b"Invalid chart view");
                        continue;
                    }
                    let path = visual_path.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(path) = path {
                        let _guard = CHART_VIEW_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                        if replace_chart_view(&path, update).is_err() {
                            respond(request, 500, "text/plain", b"Chart view could not be saved");
                            continue;
                        }
                    } else if let Some(view) = update.view {
                        if session_views.len() < MAX_CHART_VIEWS || session_views.contains_key(&update.key) {
                            session_views.insert(update.key, view);
                        }
                    } else {
                        session_views.remove(&update.key);
                    }
                    respond(request, 200, "text/plain", b"Saved");
                }
                (&Method::Post, "state") if read_only => {
                    respond(request, 403, "text/plain", b"Read-only report");
                }
                (&Method::Post, "state") => {
                    if !can_post(&request, &origin) {
                        respond(request, 403, "text/plain", b"Save request rejected");
                        continue;
                    }
                    let result = read_json::<Update>(&mut request);
                    let Ok(update) = result else {
                        respond(request, 400, "text/plain", b"Invalid report data");
                        continue;
                    };
                    if update.revision != revision {
                        respond(request, 409, "text/plain", b"Report changed");
                        continue;
                    }
                    if update.text != report.text {
                        let (result, receipt) = mpsc::channel();
                        let edit = Edit { before: report.text.clone(), text: update.text.clone(), result };
                        if send.try_send(edit).is_err() {
                            respond(request, 503, "text/plain", b"App unavailable");
                            continue;
                        }
                        wake();
                        match receipt.recv_timeout(Duration::from_secs(15)) {
                            Ok(Ok(())) => { report.text = update.text; revision += 1; version = super::reader_notes::fingerprint(&report.text); }
                            Ok(Err(e)) => { respond(request, 409, "text/plain; charset=utf-8", e.as_bytes()); continue; }
                            Err(_) => { respond(request, 503, "text/plain", b"Save response delayed"); continue; }
                        }
                    }
                    respond(request, 200, "application/json", revision.to_string().as_bytes());
                }
                (&Method::Post, "export") => {
                    if !can_post(&request, &origin) {
                        respond(request, 403, "text/plain", b"Export request rejected");
                        continue;
                    }
                    match read_json(&mut request).and_then(decode_export).and_then(|export| {
                        ensure!(!read_only || matches!(export.format.as_str(), "png" | "svg"), "unsupported read-only export");
                        export_send.try_send(export).map_err(|_| anyhow::anyhow!("export busy"))
                    }) {
                        Ok(()) => {
                            wake();
                            respond(request, 202, "text/plain", b"Accepted");
                        }
                        _ => respond(request, 400, "text/plain", b"Invalid export data"),
                    }
                }
                (&Method::Get, path) => {
                    let path = if path.is_empty() { "index.html" } else { path };
                    let asset = ASSETS.iter().find(|(key, _)| *key == path).map(|(_, bytes)| *bytes);
                    let bytes=asset.or_else(||images.get(path).map(Vec::as_slice));
                    if let Some(bytes) = bytes {
                        let mime = match path.rsplit('.').next().unwrap_or_default() {
                            "html" => "text/html; charset=utf-8", "css" => "text/css; charset=utf-8",
                            "js" => "application/javascript; charset=utf-8", "json" => "application/json",
                            "woff2" => "font/woff2", "otf" => "font/otf", "svg" => "image/svg+xml",
                            "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "bmp" => "image/bmp",
                            _ => "text/plain; charset=utf-8",
                        };
                        if let Some(bytes)=asset {
                            if let Err(error)=assets_tx.try_send((request,mime,bytes)){
                                let (request,_,_)=match error { mpsc::TrySendError::Full(task) | mpsc::TrySendError::Disconnected(task)=>task };
                                respond(request,503,"text/plain",b"Asset queue busy");
                            }
                        }else {respond(request,200,mime,bytes);}
                    } else {
                        respond(request, 404, "text/plain", b"Not found");
                    }
                }
                _ => respond(request, 405, "text/plain", b"Method not allowed"),
            }
        }
    })?;
    Ok(Session {
        notes,
        report_id,
        edits,
        exports,
        url,
        stop,
        visual_store,
    })
}

fn can_post(request: &Request, origin: &str) -> bool {
    header(request, "Origin") == Some(origin)
        && header(request, "Content-Type") == Some("application/json")
        && request.body_length().is_some_and(|n| n <= BODY_LIMIT)
}

fn read_json<T: serde::de::DeserializeOwned>(request: &mut Request) -> Result<T> {
    let mut data = Vec::new();
    request
        .as_reader()
        .take(BODY_LIMIT as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= BODY_LIMIT, "Markdown 크기 한도 초과");
    Ok(serde_json::from_slice(&data)?)
}

fn decode_export(request: ExportRequest) -> Result<Export> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(request.content)?;
    let valid = match request.format.as_str() {
        "md" => std::str::from_utf8(&bytes).is_ok(),
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "svg" => bytes.starts_with(b"<svg") && std::str::from_utf8(&bytes).is_ok(),
        _ => false,
    };
    ensure!(valid, "내보낼 파일 형식을 확인하세요.");
    let name: String = request
        .name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(110)
        .collect();
    let name = name.trim_matches(['.', ' ']);
    let name = if name.is_empty() {
        "atlas-report"
    } else {
        name
    };
    Ok(Export {
        name: format!("{name}.{}", request.format),
        format: request.format,
        bytes,
    })
}

fn header<'a>(request: &'a Request, field: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(field))
        .map(|h| h.value.as_str())
}

fn respond(request: Request, status: u16, content_type: &str, data: &[u8]) {
    let mut response = Response::from_data(data).with_status_code(StatusCode(status));
    for (key, value) in [
        ("Content-Type", content_type),
        ("Content-Security-Policy", POLICY),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Cache-Control", "no-store"),
    ] {
        response.add_header(Header::from_bytes(key, value).unwrap());
    }
    let _ = request.respond(response);
}

#[cfg(test)]
mod tests {
    use super::{contains_extensions, unwrap_document};

    #[test]
    fn a_report_pasted_in_one_markdown_fence_reads_as_the_report() {
        let inner = "# 보고서\n\n```echarts\n{\"series\":[]}\n```\n";
        assert_eq!(
            unwrap_document(&format!("```markdown\n{inner}```\n")),
            inner
        );
        assert_eq!(unwrap_document(&format!("````md\n{inner}````")), inner);
        let partial = "```markdown\n# a\n```\n\n뒤에 본문";
        assert_eq!(unwrap_document(partial), partial);
        assert!(contains_extensions(&format!("```markdown\n{inner}```")));
    }

    #[test]
    fn charts_written_in_any_common_form_need_the_web_renderer() {
        for text in [
            "```ECharts\n{\"series\":[]}\n```",
            "```echart\n{}\n```",
            "```tex\nE=mc^2\n```",
            "```graphviz\ndigraph { A -> B }\n```",
            "```html\n<script>chart.setOption({series:[]})</script>\n```",
            "```js\nconst c = new Chart(ctx, {type:'bar', data:{}});\n```",
            "```json\n{\"series\":[{\"type\":\"bar\",\"data\":[1]}]}\n```",
            "<div id=\"c\"></div>\n<script>\nmyChart.setOption({series: []});\n</script>\n",
            "<svg viewBox=\"0 0 10 10\"><rect width=\"5\" height=\"5\"/></svg>\n",
            "\\begin{equation}\nE = mc^2\n\\end{equation}\n",
        ] {
            assert!(contains_extensions(text), "{text}");
        }
    }

    #[test]
    fn ordinary_markdown_stays_on_the_native_reader() {
        for text in [
            "# 제목\n\n본문과 **강조**, 가격은 $5 정도.",
            "```rust\nfn main() {}\n```",
            "```js\nconsole.log('hi');\n```",
            "```json\n{\"name\": \"설정\"}\n```",
            "| a | b |\n|---|---|\n| 1 | 2 |",
            "<details><summary>더 보기</summary>본문</details>",
        ] {
            assert!(!contains_extensions(text), "{text}");
        }
    }
}

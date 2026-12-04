//! `chronophone ui`: a local web app over the same core as the CLI (`ui/server.ts`), and
//! `chronophone preview` (`servePreview` of `core/preview.ts`).
//!
//! ```text
//! /api/…              JSON API (projects, capsule editing, jobs, diagnosis) + /api/events (SSE)
//! /api/ai/…           the assistant (OpenRouter): models, streamed chat with the project as context
//! /files/<project>/…  deliverables and previews (videos with byte ranges, stills, mix, voice clips)
//! /preview/<project>/ live preview page, rendered by the server, embedded by the front-end
//! /…                  the front-end
//! ```
//!
//! Listens on 127.0.0.1 by default and only answers requests addressed to the host it serves,
//! so a web page elsewhere cannot drive it (DNS rebinding, cross-site POST or WebSocket).

pub mod assistant;
pub mod events;
pub mod files;
pub mod http;
pub mod jobs;
pub mod preview;
pub mod watch;

use axum::Router;
use axum::body::Body;
use axum::extract::{FromRequestParts as _, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use chronophone_core::log;
use chronophone_core::project::load_project;
use chronophone_protocol::{JOB_REQUEST, JobRequest, NEW_PROJECT, NewProject, ProjectDetail, ServerEvent, to_value};
use events::EventHub;
use http::{HttpError, HttpResult, json, json_status};
use jobs::{Emit, JobQueue, Resolve};
use preview::PreviewSession;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Previews kept running at once (each one holds a GPU stage and a file watcher).
const KEEP_PREVIEWS: usize = 3;

/// Where the front-end is: `$CHRONOPHONE_UI_DIST`, else `<home>/ui/dist`.
pub fn ui_dist() -> PathBuf {
    chronophone_core::env::var_os("UI_DIST")
        .map_or_else(|| chronophone_core::home::INSTALL_DIR.join("ui").join("dist"), PathBuf::from)
}

/// A running server.
pub struct Server {
    /// `http://host:port/`.
    pub url: String,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
    app: Option<Arc<App>>,
}

impl Server {
    /// Stops the jobs, the previews and the event streams, then the server.
    pub async fn close(self) {
        if let Some(app) = &self.app {
            app.jobs.close().await;
            app.previews.lock().expect("previews").clear();
            app.events.close();
        }
        self.shutdown.cancel();
        let abort = self.task.abort_handle();
        if tokio::time::timeout(Duration::from_secs(3), self.task).await.is_err() {
            abort.abort();
        }
    }
}

async fn listen(router: Router, host: &str, port: u16) -> chronophone_core::Result<(String, u16, Server)> {
    let listener = tokio::net::TcpListener::bind((host, port))
        .await
        .map_err(|e| chronophone_core::Error::msg(format!("listen {host}:{port}: {e}")))?;
    let bound = listener.local_addr().map_err(|e| chronophone_core::Error::msg(e.to_string()))?.port();
    let shown = if host.contains(':') { format!("[{host}]") } else { host.to_owned() };
    let url = format!("http://{shown}:{bound}/");
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let task = tokio::spawn(async move {
        let served = axum::serve(listener, router).with_graceful_shutdown(async move { stop.cancelled().await }).await;
        if let Err(e) = served {
            log::error(&format!("ui : {e}"));
        }
    });
    Ok((url.clone(), bound, Server { url, shutdown, task, app: None }))
}

/// What `chronophone ui` listens on.
pub struct UiOptions {
    /// Port (0: any free port).
    pub port: u16,
    /// Address.
    pub host: String,
    /// Projects folder.
    pub root: PathBuf,
    /// Front-end files.
    pub ui_dist: PathBuf,
}

struct App {
    root: PathBuf,
    ui_dist: PathBuf,
    events: EventHub,
    jobs: JobQueue,
    previews: Mutex<Vec<Arc<PreviewSession>>>,
    doctor: tokio::sync::Mutex<Option<Value>>,
    allowed: OnceLock<Vec<String>>,
    _watch: Option<watch::Watch>,
}

/// The folder of project `name`: 400 for a bad name, 404 without `capsule.json`.
fn dir_of(root: &Path, name: &str) -> HttpResult<PathBuf> {
    if !chronophone_core::scaffold::is_project_name(name) {
        return Err(HttpError::new(400, format!("invalid project name \"{name}\"")));
    }
    let dir = root.join(name);
    if !dir.join("capsule.json").exists() {
        return Err(HttpError::new(404, format!("no project \"{name}\"")));
    }
    Ok(dir)
}

/// Starts `chronophone ui`.
pub async fn start_ui(opts: UiOptions) -> chronophone_core::Result<Server> {
    let events = EventHub::default();
    let hub = events.clone();
    let emit: Emit = Arc::new(move |e: ServerEvent| hub.send(chronophone_core::json::stringify(&to_value(&e))));
    let root = opts.root.clone();
    let resolve: Resolve = Arc::new(move |name| dir_of(&root, name).map_err(|e| e.message));
    let changed = Arc::clone(&emit);
    let watch = if opts.root.exists() {
        let w = watch::watch_tree(&opts.root, Duration::from_millis(400), watch::project_of, move |name| {
            changed(ServerEvent::Project { name });
        });
        if w.is_none() {
            log::warn("surveillance des fichiers indisponible : rafraîchir la page après une modification externe");
        }
        w
    } else {
        None
    };
    let app = Arc::new(App {
        root: opts.root,
        ui_dist: opts.ui_dist,
        events,
        jobs: JobQueue::new(emit, resolve),
        previews: Mutex::new(Vec::new()),
        doctor: tokio::sync::Mutex::new(None),
        allowed: OnceLock::new(),
        _watch: watch,
    });
    let router = Router::new().fallback(handle).with_state(Arc::clone(&app));
    let (_, port, mut server) = listen(router, &opts.host, opts.port).await?;
    let _ = app.allowed.set(http::allowed_hosts(&opts.host, port));
    server.app = Some(app);
    Ok(server)
}

/// Starts `chronophone preview`: one project's preview at the root of a server on 127.0.0.1.
pub async fn serve_preview(
    project: &chronophone_core::project::Project,
    port: u16,
) -> chronophone_core::Result<Server> {
    let session = PreviewSession::open(project);
    let allowed: Arc<OnceLock<Vec<String>>> = Arc::new(OnceLock::new());
    let hosts = Arc::clone(&allowed);
    let router = Router::new().fallback(move |req: Request| {
        let (session, hosts) = (Arc::clone(&session), Arc::clone(&hosts));
        async move {
            let result = async {
                http::check_origin(req.method(), req.headers(), hosts.get().map_or(&[][..], Vec::as_slice))?;
                let (mut parts, _) = req.into_parts();
                let path = parts.uri.path().to_owned();
                let upgrade = axum::extract::ws::WebSocketUpgrade::from_request_parts(&mut parts, &()).await.ok();
                session.handle(&path, upgrade)
            }
            .await;
            result.unwrap_or_else(axum::response::IntoResponse::into_response)
        }
    });
    let (_, port, server) = listen(router, "127.0.0.1", port).await?;
    let _ = allowed.set(http::allowed_hosts("127.0.0.1", port));
    Ok(server)
}

async fn handle(State(app): State<Arc<App>>, req: Request) -> Response {
    match route(&app, req).await {
        Ok(res) => res,
        Err(e) => {
            if e.status.is_server_error() {
                log::error(&format!("ui : {}", e.message));
            }
            e.into_response()
        }
    }
}

/// The segments of a URL path, dot segments resolved as `new URL()` does, then decoded.
fn segments(path: &str) -> HttpResult<Vec<String>> {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/').skip(1) {
        match seg.to_ascii_lowercase().as_str() {
            "." | "%2e" => {}
            ".." | ".%2e" | "%2e." | "%2e%2e" => {
                out.pop();
            }
            _ => out.push(seg),
        }
    }
    out.into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8()
                .map(std::borrow::Cow::into_owned)
                .map_err(|_| HttpError::new(500, "URI malformed"))
        })
        .collect()
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    form_urlencoded::parse(query.unwrap_or("").as_bytes()).find(|(k, _)| k == key).map(|(_, v)| v.into_owned())
}

async fn route(app: &Arc<App>, req: Request) -> HttpResult {
    http::check_origin(req.method(), req.headers(), app.allowed.get().map_or(&[][..], Vec::as_slice))?;
    let path = req.uri().path().to_owned();
    let parts = segments(&path)?;
    let (mut head, body) = req.into_parts();
    match parts.first().map(String::as_str) {
        Some("api") => api(app, head, body, &parts[1..]).await,
        Some("files") if parts.len() > 1 => {
            let rel = parts[2..].join("/");
            project_file(app, &head, &parts[1], &rel).await
        }
        Some("preview") if parts.len() > 1 => {
            if !path.ends_with('/') && parts.len() == 2 {
                let search = head.uri.query().map(|q| format!("?{q}")).unwrap_or_default();
                let mut res = http::empty(301);
                if let Ok(v) = HeaderValue::from_str(&format!("{path}/{search}")) {
                    res.headers_mut().insert(header::LOCATION, v);
                }
                return Ok(res);
            }
            let session = preview_session(app, &parts[1]).await?;
            let rel = format!("/{}", parts[2..].join("/"));
            let upgrade = axum::extract::ws::WebSocketUpgrade::from_request_parts(&mut head, &()).await.ok();
            session.handle(&rel, upgrade)
        }
        _ => front_end(app, &head, &path).await,
    }
}

/// The front-end: static files, and `index.html` for client-side routes.
async fn front_end(app: &App, req: &Parts, path: &str) -> HttpResult {
    let file = files::resolve_inside(&app.ui_dist, path);
    let target = if file.is_file() { file } else { app.ui_dist.join("index.html") };
    if !target.exists() {
        return Err(HttpError::new(
            500,
            "interface web absente : la construire avec `cargo xtask ui` (ou définir CHRONOPHONE_UI_DIST)",
        ));
    }
    let cache = if target.ends_with("index.html") { "no-store" } else { "max-age=3600" };
    Ok(files::send_file(&req.method, &req.headers, &target, cache).await)
}

async fn project_file(app: &App, req: &Parts, name: &str, rel: &str) -> HttpResult {
    let dir = dir_of(&app.root, name)?;
    if let Some(id) = files::voice_clip(rel) {
        return files::send_clip(&dir.join("voice").join(format!("{id}.pcm"))).await;
    }
    if !files::readable(rel) {
        return Err(HttpError::new(403, "not a deliverable"));
    }
    let file = files::resolve_inside(&dir, rel);
    Ok(files::send_file(&req.method, &req.headers, &file, "no-store").await)
}

async fn preview_session(app: &App, name: &str) -> HttpResult<Arc<PreviewSession>> {
    let found = app.previews.lock().expect("previews").iter().find(|s| s.name() == name).cloned();
    if let Some(s) = found {
        return Ok(s);
    }
    let dir = dir_of(&app.root, name)?;
    let project = blocking(move || load_project(&chronophone_core::js::path::text(&dir))).await?;
    let session = PreviewSession::open(&project);
    let mut previews = app.previews.lock().expect("previews");
    previews.push(Arc::clone(&session));
    let excess = previews.len().saturating_sub(KEEP_PREVIEWS);
    previews.drain(..excess);
    Ok(session)
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> chronophone_core::Result<T> + Send + 'static,
) -> HttpResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| HttpError::new(500, e.to_string()))?.map_err(HttpError::from)
}

fn detail(dir: &Path) -> chronophone_core::Result<Value> {
    let project = load_project(&chronophone_core::js::path::text(dir))?;
    let computed = chronophone_core::steps::compute_timeline(&project)?;
    let status = chronophone_core::status::project_status(&project)?;
    let capsule = chronophone_core::project::read_json(&project.paths.capsule)?;
    let detail = ProjectDetail {
        status,
        capsule,
        media: files::list_media(&project.paths.media),
        resolved: project.capsule,
        timeline: computed.timeline,
        estimated: computed.estimated,
        moods: chronophone_core::capsule::MOODS.iter().map(|m| (*m).to_owned()).collect(),
    };
    Ok(to_value(&detail))
}

async fn api(app: &Arc<App>, req: Parts, body: Body, parts: &[String]) -> HttpResult {
    let method = req.method.clone();
    let (resource, name, sub) = (parts.first(), parts.get(1), parts.get(2));
    let shown: Vec<&str> = [resource.map(String::as_str), name.map(|_| ":name"), sub.map(String::as_str)]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    let route = format!("{method} {}{}", shown.join("/"), if parts.len() > 3 { "/…" } else { "" });
    let name = name.cloned().unwrap_or_default();
    let query = req.uri.query().map(str::to_owned);
    let no_route = || HttpError::new(404, format!("no route {route}"));
    match route.as_str() {
        "GET events" => {
            let hello = ServerEvent::Hello { jobs: app.jobs.list(), logs: app.jobs.logs(500) };
            Ok(app.events.attach(Some(chronophone_core::json::stringify(&to_value(&hello)))))
        }
        "GET projects" => {
            let root = app.root.clone();
            let list = blocking(move || Ok(chronophone_core::status::list_projects(Some(&root)))).await?;
            Ok(json(&to_value(&list)))
        }
        "POST projects" => {
            let raw = http::read_json(&req.headers, body).await?;
            let body: NewProject = chronophone_protocol::parse(&NEW_PROJECT, &raw).map_err(HttpError::invalid)?;
            let root = app.root.clone();
            let (n, title) = (body.name.clone(), body.title.clone());
            blocking(move || {
                chronophone_core::scaffold::create_project(
                    &n,
                    title.as_deref(),
                    Some(&root),
                    body.vertical == Some(true),
                )
            })
            .await?;
            app.events
                .send(chronophone_core::json::stringify(&to_value(&ServerEvent::Project { name: body.name.clone() })));
            Ok(json_status(&json!({ "name": body.name }), StatusCode::CREATED))
        }
        "GET projects/:name" => {
            let dir = dir_of(&app.root, &name)?;
            Ok(json(&blocking(move || detail(&dir)).await?))
        }
        "PUT projects/:name/capsule" => {
            let dir = dir_of(&app.root, &name)?;
            let raw = http::read_json(&req.headers, body).await?;
            chronophone_core::capsule::normalize(&raw).map_err(|issues| {
                HttpError::invalid(
                    issues
                        .iter()
                        .map(|i| chronophone_protocol::ApiIssue {
                            path: if i.path.is_empty() { String::new() } else { i.path_text() },
                            message: i.message.clone(),
                        })
                        .collect(),
                )
            })?;
            let text = format!("{}\n", chronophone_core::json::stringify_pretty(&raw, 2));
            let file = dir.join("capsule.json");
            blocking(move || {
                chronophone_core::util::write_file_atomic(&file, text)
                    .map_err(|e| chronophone_core::Error::msg(e.to_string()))?;
                detail(&dir)
            })
            .await
            .map(|d| json(&d))
        }
        "POST projects/:name/media" => {
            let dir = dir_of(&app.root, &name)?;
            let wanted = query_param(query.as_deref(), "name").unwrap_or_default();
            let file = files::save_media(&dir.join("media"), &wanted, body).await?;
            app.events.send(chronophone_core::json::stringify(&to_value(&ServerEvent::Project { name })));
            Ok(json_status(&json!({ "name": file }), StatusCode::CREATED))
        }
        "POST projects/:name/jobs" => {
            dir_of(&app.root, &name)?;
            let raw = http::read_json(&req.headers, body).await?;
            let body: JobRequest = chronophone_protocol::parse(&JOB_REQUEST, &raw).map_err(HttpError::invalid)?;
            let job = app.jobs.submit(&name, body.kind, body.options);
            Ok(json_status(&to_value(&job), StatusCode::ACCEPTED))
        }
        "GET jobs" => Ok(json(&to_value(&app.jobs.list()))),
        "DELETE jobs/:name" => {
            if !app.jobs.cancel(&name) {
                return Err(HttpError::new(404, "no such job"));
            }
            Ok(http::empty(204))
        }
        "GET doctor" => {
            let refresh =
                query.as_deref().is_some_and(|q| form_urlencoded::parse(q.as_bytes()).any(|(k, _)| k == "refresh"));
            let mut cached = app.doctor.lock().await;
            if refresh || cached.is_none() {
                let report = tokio::task::spawn_blocking(chronophone_render::doctor::diagnose)
                    .await
                    .map_err(|e| HttpError::new(500, e.to_string()))?;
                *cached = Some(to_value(&report));
            }
            Ok(json(cached.as_ref().unwrap_or(&Value::Null)))
        }
        "GET voices" => {
            let lang = query_param(query.as_deref(), "lang").unwrap_or_else(|| "fr".into());
            let q = query_param(query.as_deref(), "query").unwrap_or_default();
            let found = chronophone_tts::search_voices(&lang, &q, 30).await?;
            Ok(json(&to_value(&found)))
        }
        "GET projects/:name/scenes/…" => {
            let dir = dir_of(&app.root, &name)?;
            let id = parts.get(3).cloned().unwrap_or_default();
            let scene = id.clone();
            let code = blocking(move || {
                if !chronophone_core::capsule::is_segment_id(&scene) {
                    return Err(chronophone_core::Error::msg(format!("invalid segment id \"{scene}\"")));
                }
                let file = dir.join("scenes").join(format!("{scene}.rs"));
                Ok(std::fs::read_to_string(file).ok())
            })
            .await?;
            Ok(json(&json!({ "id": id, "code": code })))
        }
        "GET ai/:name" if name == "status" => Ok(assistant::status().await),
        "GET ai/:name" if name == "models" => assistant::models().await,
        "POST ai/:name" if name == "apply" => {
            let raw = http::read_json(&req.headers, body).await?;
            let body = assistant::apply_request(&raw)?;
            let applied = assistant::apply(dir_of(&app.root, &body.project)?, &body).await?;
            let options = chronophone_protocol::ActionOptions { draft: Some(true), ..Default::default() };
            let job =
                body.update.then(|| app.jobs.submit(&body.project, chronophone_protocol::ActionKind::Make, options));
            let result = chronophone_protocol::assistant::ApplyResult { undo: applied.undo, files: applied.files, job };
            Ok(json(&to_value(&result)))
        }
        "POST ai/:name" if name == "undo" => {
            let raw = http::read_json(&req.headers, body).await?;
            let body = assistant::undo_request(&raw)?;
            assistant::undo(dir_of(&app.root, &body.project)?, body.undo).await
        }
        "POST ai/:name" if name == "chat" => {
            if !chronophone_ai::openrouter::available() {
                return Err(HttpError::new(503, assistant::NO_KEY));
            }
            let raw = http::read_json(&req.headers, body).await?;
            let project = raw.get("project").and_then(Value::as_str).unwrap_or_default();
            assistant::chat(dir_of(&app.root, project)?, &raw).await
        }
        _ => Err(no_route()),
    }
}

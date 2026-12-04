//! Live preview, rendered by the server (ADR 0020): the page sends the time it wants over a
//! WebSocket and receives the frame as a 720p JPEG, drawn by the same scenes and 2-D layer as a
//! render. The scenes are rebuilt when their sources change, and the timeline and the 2-D layer
//! when `capsule.json`, `styles.css`, the voice clips or `media/` change; each reload tells the
//! connected pages, which then ask again for the time they show.
//!
//! The timeline comes from the capsule and the clips on the fly (durations estimated where a clip
//! is missing), so an edited sentence shows up without running `chronophone timeline`; a missing
//! picture leaves its shot out instead of breaking the preview (`core/preview.ts`).

use crate::http::{HttpError, HttpResult, empty};
use crate::watch::{Watch, watch_tree};
use axum::extract::ws::{Message, WebSocket};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use chronophone_core::log;
use chronophone_core::project::{Project, load_project};
use chronophone_render::stage::{self, Stage};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

/// JPEG quality of the frames.
const JPEG_QUALITY: u8 = 85;
/// Quiet time before a change of the sources reloads the preview.
const DEBOUNCE: Duration = Duration::from_millis(150);

/// The adapter shared by every preview of the process.
fn shared_gpu() -> Result<Arc<chronophone_gfx::Gpu>, String> {
    static GPU: OnceLock<Result<Arc<chronophone_gfx::Gpu>, String>> = OnceLock::new();
    GPU.get_or_init(|| chronophone_gfx::Gpu::new(chronophone_gfx::GpuChoice::Auto).map_err(|e| e.to_string())).clone()
}

enum Cmd {
    Frame(f64, oneshot::Sender<Result<Vec<u8>, String>>),
    Refresh { rebuild: bool },
}

/// What draws the frames, rebuilt on every reload.
struct Live {
    stage: Stage,
    ui: chronophone_overlay::Ui,
    duration: f64,
}

/// The drawing thread of one session: it owns the GPU objects, which stay on one thread.
struct Painter {
    name: String,
    dir: PathBuf,
    library: Option<Arc<chronophone_scenes::Library>>,
    live: Option<Live>,
    status: Status,
}

/// The last `ready` or `error` message, and the pages that want the next ones.
#[derive(Clone)]
struct Status {
    last: Arc<Mutex<Option<String>>>,
    tx: broadcast::Sender<String>,
}

impl Status {
    fn set(&self, message: String) {
        *self.last.lock().expect("preview status") = Some(message.clone());
        let _ = self.tx.send(message);
    }
}

impl Painter {
    fn run(mut self, rx: &std_mpsc::Receiver<Cmd>) {
        while let Ok(cmd) = rx.recv() {
            match cmd {
                Cmd::Refresh { mut rebuild } => {
                    // a burst of changes is one reload
                    let mut frames = Vec::new();
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Cmd::Refresh { rebuild: r } => rebuild |= r,
                            Cmd::Frame(t, reply) => frames.push((t, reply)),
                        }
                    }
                    self.refresh(rebuild);
                    for (t, reply) in frames {
                        let _ = reply.send(self.frame(t));
                    }
                }
                Cmd::Frame(t, reply) => {
                    let _ = reply.send(self.frame(t));
                }
            }
        }
    }

    fn refresh(&mut self, rebuild: bool) {
        match self.load(rebuild) {
            Ok(message) => self.status.set(message),
            Err(e) => {
                // keep showing the last valid preview; the page shows the error
                log::warn(&format!("aperçu {} : {e}", self.name));
                self.status.set(json!({ "type": "error", "message": e }).to_string());
            }
        }
    }

    fn load(&mut self, rebuild: bool) -> Result<String, String> {
        let project = load_project(&chronophone_core::js::path::text(&self.dir)).map_err(|e| e.to_string())?;
        let timeline = chronophone_core::steps::compute_timeline(&project).map_err(|e| e.to_string())?.timeline;
        let library = match &self.library {
            Some(l) if !rebuild => Arc::clone(l),
            _ => {
                let built = stage::build_scenes(&project).map_err(|e| e.to_string())?;
                let l = chronophone_scenes::Library::open(&built.library).map_err(|e| e.to_string())?;
                self.library = Some(Arc::clone(&l));
                l
            }
        };
        let gpu = shared_gpu()?;
        let (scale, ..) = chronophone_render::Quality::Draft.preset();
        let target = stage::target(&project, &gpu, scale);
        let mut stage = Stage::new(library, &stage::config(&project, &timeline), Arc::clone(&gpu), target)
            .map_err(|e| e.to_string())?;
        let name = self.name.clone();
        stage.info().warnings.iter().for_each(|w| log::warn(&format!("aperçu {name} : {w}")));
        let ui = ui_layer(&project, &timeline, stage.info().credits_scene.clone(), target.pixel_ratio)?;
        // a preview is not encoded: the frame takes the 2-D layer's size even when the format,
        // scaled to 720p, has an odd width (a render rounds it to an even size for the encoder)
        let (w, h) = ui.size();
        stage.resize(w, h);
        log::debug(&format!("aperçu {name} : rechargé"));
        let duration = timeline.duration;
        self.live = Some(Live { stage, ui, duration });
        Ok(json!({ "type": "ready", "duration": chronophone_core::json::num(duration), "gpu": gpu.describe() })
            .to_string())
    }

    fn frame(&mut self, t: f64) -> Result<Vec<u8>, String> {
        let live = self.live.as_mut().ok_or("aperçu indisponible")?;
        let t = t.clamp(0.0, live.duration);
        let mut image = live.stage.render(t).map_err(|e| e.to_string())?;
        live.ui.paint_rgba(t, &mut image.data);
        let (w, h) = (u16::try_from(image.width), u16::try_from(image.height));
        let (Ok(w), Ok(h)) = (w, h) else { return Err("image trop grande pour un JPEG".into()) };
        let mut out = Vec::with_capacity(image.data.len() / 8);
        jpeg_encoder::Encoder::new(&mut out, JPEG_QUALITY)
            .encode(&image.data, w, h, jpeg_encoder::ColorType::Rgba)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// The 2-D layer at the preview's pixel ratio; shots whose file is missing are left out.
fn ui_layer(
    project: &Project,
    timeline: &chronophone_core::timeline::Timeline,
    credits: Option<String>,
    pixel_ratio: f32,
) -> Result<chronophone_overlay::Ui, String> {
    let paths = &project.paths;
    let resolved = chronophone_overlay::media::resolve(&project.capsule, &paths.media, &paths.frames, false)?;
    let name = &project.name;
    resolved.problems.iter().for_each(|p| log::warn(&format!("aperçu {name} : {p}")));
    let styles = stage::project_styles(project).map_err(|e| e.to_string())?;
    Ok(chronophone_overlay::Ui::with_media(
        &project.capsule,
        timeline,
        &styles,
        &resolved,
        credits,
        Some(pixel_ratio),
        &mut |w| log::warn(&format!("aperçu {name} : {w}")),
    ))
}

/// What a change of `rel` (relative to the project) asks of the preview.
fn reload_kind(rel: &str, voice_manifest: &str) -> Option<String> {
    let scenes = rel.strip_prefix("scenes/");
    if scenes.is_some_and(|s| {
        let path = Path::new(s);
        path.extension().is_some_and(|e| e == "rs") || path.file_name().is_some_and(|n| n == "Cargo.toml")
    }) {
        return Some("rebuild".into());
    }
    let media = rel.strip_prefix("media/").is_some_and(|m| !m.ends_with(".part"));
    (rel == "capsule.json" || rel == "styles.css" || rel == voice_manifest || media).then(|| "refresh".into())
}

/// One project's live preview.
pub struct PreviewSession {
    name: String,
    title: String,
    tx: Mutex<std_mpsc::Sender<Cmd>>,
    status: Status,
    _watch: Option<Watch>,
}

impl PreviewSession {
    /// Starts the preview of `project`: the scenes build in the background, pages connected
    /// meanwhile receive `ready` (or `error`) when it is done.
    pub fn open(project: &Project) -> Arc<Self> {
        let (tx, rx) = std_mpsc::channel::<Cmd>();
        let status = Status { last: Arc::new(Mutex::new(None)), tx: broadcast::channel(16).0 };
        let (name, dir, painter_status) = (project.name.clone(), project.paths.root.clone(), status.clone());
        // the GPU objects are made and stay on the drawing thread
        let spawned = std::thread::Builder::new().name(format!("preview-{}", project.name)).spawn(move || {
            Painter { name, dir, library: None, live: None, status: painter_status }.run(&rx);
        });
        if let Err(e) = spawned {
            status.set(json!({ "type": "error", "message": e.to_string() }).to_string());
        }
        let _ = tx.send(Cmd::Refresh { rebuild: true });
        let manifest = project
            .paths
            .voice_manifest
            .strip_prefix(&project.paths.root)
            .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
            .unwrap_or_default();
        let sender = Mutex::new(tx.clone());
        let watch = watch_tree(
            &project.paths.root,
            DEBOUNCE,
            move |rel| reload_kind(rel, &manifest),
            move |kind| {
                let _ = sender.lock().expect("preview sender").send(Cmd::Refresh { rebuild: kind == "rebuild" });
            },
        );
        if watch.is_none() {
            log::warn(&format!("aperçu {} : surveillance des fichiers indisponible", project.name));
        }
        Arc::new(Self {
            name: project.name.clone(),
            title: project.capsule.title.clone(),
            tx: Mutex::new(tx),
            status,
            _watch: watch,
        })
    }

    /// The project.
    pub fn name(&self) -> &str {
        &self.name
    }

    async fn frame(&self, t: f64) -> Result<Vec<u8>, String> {
        let (reply, answer) = oneshot::channel();
        self.tx.lock().expect("preview sender").send(Cmd::Frame(t, reply)).map_err(|_| "aperçu arrêté")?;
        answer.await.map_err(|_| "aperçu arrêté".to_owned())?
    }

    /// Serves a request whose path is relative to the preview root: the page, and its socket.
    pub fn handle(self: &Arc<Self>, rel: &str, upgrade: Option<axum::extract::ws::WebSocketUpgrade>) -> HttpResult {
        match rel {
            "/" | "/index.html" => {
                let mut res = Response::new(page(&self.title).into());
                let h = res.headers_mut();
                h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
                h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                Ok(res)
            }
            "/favicon.ico" => Ok(empty(204)),
            "/ws" => {
                let upgrade = upgrade.ok_or_else(|| HttpError::new(426, "expected a WebSocket"))?;
                let session = Arc::clone(self);
                Ok(upgrade.on_upgrade(move |socket| session.serve(socket)))
            }
            _ => Ok(empty(404)),
        }
    }

    /// One page: frames on request, `ready` and `error` as they come.
    async fn serve(self: Arc<Self>, mut socket: WebSocket) {
        let mut updates = self.status.tx.subscribe();
        let last = self.status.last.lock().expect("preview status").clone();
        if let Some(m) = last
            && socket.send(Message::Text(m.into())).await.is_err()
        {
            return;
        }
        loop {
            tokio::select! {
                update = updates.recv() => match update {
                    Ok(m) => if socket.send(Message::Text(m.into())).await.is_err() { return },
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                msg = socket.recv() => {
                    let Some(Ok(msg)) = msg else { return };
                    let Message::Text(text) = msg else { continue };
                    let t = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["t"].as_f64());
                    let Some(t) = t.filter(|t| t.is_finite()) else { continue };
                    let reply = match self.frame(t).await {
                        Ok(jpeg) => Message::Binary(jpeg.into()),
                        Err(e) => Message::Text(json!({ "type": "error", "message": e, "frame": true }).to_string().into()),
                    };
                    if socket.send(reply).await.is_err() {
                        return;
                    }
                }
            }
        }
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The preview page: draws the frames the server sends. Embedded in the UI (`?embed`), it
/// follows the parent's clock (`{studio: 'seek', t}`) and answers `ready` and `error` as the
/// TypeScript studio's page does; on its own it plays in real time, in a loop.
fn page(title: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="fr">
<head>
<meta charset="utf-8">
<title>{}</title>
<style>
html,body{{margin:0;height:100%;background:#000;overflow:hidden}}
canvas{{position:absolute;inset:0;margin:auto}}
#err{{position:absolute;left:0;right:0;bottom:0;margin:0;padding:12px;display:none;color:#ffb3b3;background:rgba(0,0,0,.85);font:13px/1.4 ui-monospace,monospace;white-space:pre-wrap;max-height:50%;overflow:auto}}
</style>
</head>
<body>
<canvas id="c" width="1280" height="720"></canvas><pre id="err"></pre>
<script>
(() => {{
  const embed = new URLSearchParams(location.search).has('embed');
  const canvas = document.getElementById('c');
  const ctx = canvas.getContext('2d');
  const err = document.getElementById('err');
  const fit = () => {{
    const s = Math.min(innerWidth / canvas.width, innerHeight / canvas.height);
    canvas.style.width = `${{canvas.width * s}}px`;
    canvas.style.height = `${{canvas.height * s}}px`;
  }};
  addEventListener('resize', fit);
  fit();
  const post = (m) => {{ if (embed && parent !== window) parent.postMessage(m, location.origin); }};
  const start = performance.now();
  let ws = null, ready = false, busy = false, duration = 0, pending = embed ? null : 0;
  // one frame in flight; the latest request wins
  const pump = () => {{
    if (busy || !ready || !ws || ws.readyState !== 1) return;
    let t = pending;
    if (!embed) t = duration > 0 ? ((performance.now() - start) / 1000) % duration : 0;
    if (t === null) return;
    pending = null;
    busy = true;
    ws.send(JSON.stringify({{ t: Math.min(Math.max(t, 0), duration) }}));
  }};
  const connect = () => {{
    ws = new WebSocket(`${{location.protocol === 'https:' ? 'wss' : 'ws'}}://${{location.host}}${{location.pathname.replace(/\/?$/, '/')}}ws`);
    ws.binaryType = 'blob';
    ws.onmessage = async (e) => {{
      if (typeof e.data === 'string') {{
        const m = JSON.parse(e.data);
        if (m.type === 'ready') {{
          ready = true;
          duration = m.duration;
          err.style.display = 'none';
          post({{ studio: 'ready', duration: m.duration, gpu: m.gpu }});
        }} else if (m.type === 'error') {{
          err.textContent = m.message;
          err.style.display = 'block';
          post({{ studio: 'error', message: m.message }});
          if (m.frame) busy = false;
        }}
        if (embed) pump(); else setTimeout(pump, 250);
        return;
      }}
      const frame = await createImageBitmap(e.data);
      if (canvas.width !== frame.width || canvas.height !== frame.height) {{
        canvas.width = frame.width;
        canvas.height = frame.height;
        fit();
      }}
      ctx.drawImage(frame, 0, 0);
      frame.close();
      busy = false;
      if (embed) pump(); else requestAnimationFrame(pump);
    }};
    ws.onclose = () => {{
      ready = false;
      busy = false;
      setTimeout(connect, 1000);
    }};
  }};
  addEventListener('message', (e) => {{
    const d = e.data;
    if (e.origin === location.origin && d && d.studio === 'seek' && typeof d.t === 'number') {{
      pending = d.t;
      pump();
    }}
  }});
  connect();
}})();
</script>
</body>
</html>
"#,
        escape_html(title)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reloads_the_preview() {
        let m = "voice/manifest.json";
        assert_eq!(reload_kind("scenes/intro.rs", m).as_deref(), Some("rebuild"));
        assert_eq!(reload_kind("scenes/Cargo.toml", m).as_deref(), Some("rebuild"));
        assert_eq!(reload_kind("capsule.json", m).as_deref(), Some("refresh"));
        assert_eq!(reload_kind("voice/manifest.json", m).as_deref(), Some("refresh"));
        assert_eq!(reload_kind("media/photo.png", m).as_deref(), Some("refresh"));
        assert_eq!(reload_kind("media/.photo.png.part", m), None);
        assert_eq!(reload_kind("voice/intro.pcm", m), None);
        assert_eq!(reload_kind(".studio/timeline.json", m), None);
    }

    #[test]
    fn the_page_escapes_the_title() {
        assert!(page("<a & b>").contains("<title>&lt;a &amp; b&gt;</title>"));
    }
}

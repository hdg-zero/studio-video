//! Live preview of the web UI (ADR 0020): the page sends the time it wants over a WebSocket and
//! receives the frame as a 720p JPEG, drawn by [`chronophone_studio::preview`]; each reload is
//! sent to the connected pages (`ready` or `error`), which then ask again for the time they show.

use crate::http::{HttpError, HttpResult, empty};
use axum::extract::ws::{Message, WebSocket};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use chronophone_core::project::Project;
use chronophone_studio::preview::{Preview, Status};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::broadcast;

/// JPEG quality of the frames.
const JPEG_QUALITY: u8 = 85;

/// The message a status becomes for the page.
fn message(status: &Status) -> String {
    match status {
        Status::Ready { duration, gpu } => {
            json!({ "type": "ready", "duration": chronophone_core::json::num(*duration), "gpu": gpu }).to_string()
        }
        Status::Error(e) => json!({ "type": "error", "message": e }).to_string(),
    }
}

fn jpeg(image: &chronophone_gfx::Image) -> Result<Vec<u8>, String> {
    let (w, h) = (u16::try_from(image.width), u16::try_from(image.height));
    let (Ok(w), Ok(h)) = (w, h) else { return Err("image trop grande pour un JPEG".into()) };
    let mut out = Vec::with_capacity(image.data.len() / 8);
    jpeg_encoder::Encoder::new(&mut out, JPEG_QUALITY)
        .encode(&image.data, w, h, jpeg_encoder::ColorType::Rgba)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// One project's live preview, served to web pages.
pub struct PreviewSession {
    preview: Arc<Preview>,
}

impl PreviewSession {
    /// Starts the preview of `project`: the scenes build in the background, pages connected
    /// meanwhile receive `ready` (or `error`) when it is done.
    pub fn open(project: &Project) -> Arc<Self> {
        Arc::new(Self { preview: Preview::open(project) })
    }

    /// The project.
    pub fn name(&self) -> &str {
        self.preview.name()
    }

    /// Serves a request whose path is relative to the preview root: the page, and its socket.
    pub fn handle(self: &Arc<Self>, rel: &str, upgrade: Option<axum::extract::ws::WebSocketUpgrade>) -> HttpResult {
        match rel {
            "/" | "/index.html" => {
                let mut res = Response::new(page(self.preview.title()).into());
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
        let mut updates = self.preview.subscribe();
        if let Some(status) = self.preview.status()
            && socket.send(Message::Text(message(&status).into())).await.is_err()
        {
            return;
        }
        loop {
            tokio::select! {
                update = updates.recv() => match update {
                    Ok(status) => if socket.send(Message::Text(message(&status).into())).await.is_err() { return },
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                msg = socket.recv() => {
                    let Some(Ok(msg)) = msg else { return };
                    let Message::Text(text) = msg else { continue };
                    let t = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["t"].as_f64());
                    let Some(t) = t.filter(|t| t.is_finite()) else { continue };
                    let reply = match self.preview.frame(t).await.and_then(|image| jpeg(&image)) {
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
    fn the_page_escapes_the_title() {
        assert!(page("<a & b>").contains("<title>&lt;a &amp; b&gt;</title>"));
    }
}

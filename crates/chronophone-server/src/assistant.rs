//! `/api/ai/…`: the assistant's routes (`ui/server.ts`), over `chronophone-ai`.
//!
//! - `GET ai/status`: whether a key is set, the default model, the search providers;
//! - `GET ai/models`: the models offered by OpenRouter;
//! - `POST ai/chat`: one answer, streamed as server-sent events ([`ChatEvent`]); closing the
//!   stream (stop button, page left) cancels the model call;
//! - `POST ai/apply`, `POST ai/undo`: a validated plan written with an undo snapshot, and undone.

use crate::http::{HttpError, HttpResult, json};
use axum::body::Body;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use chronophone_ai::apply::{ApplyError, apply_plan, undo_plan};
use chronophone_ai::{openrouter, search};
use chronophone_core::project::{Project, load_project};
use chronophone_protocol::assistant::{
    APPLY, ApplyRequest, CHAT_REQUEST, ChatEvent, ChatRequest, UNDO, UndoRequest, UndoResult,
};
use chronophone_protocol::{AiStatus, to_value};
use futures_util::stream;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// The chat's answer without a key.
pub const NO_KEY: &str =
    "pas de clé OpenRouter : lancer `chronophone ui` depuis un terminal où OPENROUTER_API_KEY est définie";

/// `GET ai/status`.
pub async fn status() -> Response {
    let available = openrouter::available();
    let models = if available { openrouter::list_models().await.unwrap_or_default() } else { Vec::new() };
    json(&to_value(&AiStatus {
        available,
        default_model: available.then(|| openrouter::default_model(&models)),
        search: search::providers(),
    }))
}

/// `GET ai/models`.
pub async fn models() -> HttpResult {
    let list = openrouter::list_models().await.map_err(|e| HttpError::new(500, e))?;
    Ok(json(&to_value(&list)))
}

async fn project(dir: std::path::PathBuf) -> HttpResult<Project> {
    tokio::task::spawn_blocking(move || load_project(&chronophone_core::js::path::text(&dir)))
        .await
        .map_err(|e| HttpError::new(500, e.to_string()))?
        .map_err(HttpError::from)
}

fn frame(e: &ChatEvent) -> String {
    format!("data: {}\n\n", chronophone_core::json::stringify(&to_value(e)))
}

/// `POST ai/chat`, once the project is found: the answer as server-sent events.
pub async fn chat(dir: std::path::PathBuf, raw: &Value) -> HttpResult {
    let project = project(dir).await?;
    let body: ChatRequest = chronophone_protocol::parse(&CHAT_REQUEST, raw).map_err(HttpError::invalid)?;
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let cancel = CancellationToken::new();
    tokio::spawn(chronophone_ai::chat::stream_chat(project, body, cancel.clone(), tx));
    // dropped with the response body when the browser closes the stream: the answer stops
    let guard = cancel.drop_guard();
    let events = stream::unfold((rx, guard), |(mut rx, guard)| async move {
        let e = rx.recv().await?;
        Some((Ok::<_, std::io::Error>(frame(&e)), (rx, guard)))
    });
    let mut res = Response::new(Body::from_stream(events));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    Ok(res)
}

/// `POST ai/apply` body, read.
pub fn apply_request(raw: &Value) -> HttpResult<ApplyRequest> {
    chronophone_protocol::parse(&APPLY, raw).map_err(HttpError::invalid)
}

/// Writes the plan: 409 when it no longer fits the project. Returns the undo key and the files.
pub async fn apply(dir: std::path::PathBuf, body: &ApplyRequest) -> HttpResult<chronophone_ai::apply::Applied> {
    let project = project(dir).await?;
    let plan = body.plan.clone();
    tokio::task::spawn_blocking(move || apply_plan(&project, &plan))
        .await
        .map_err(|e| HttpError::new(500, e.to_string()))?
        .map_err(|e| match e {
            ApplyError::Rejected(m) => HttpError::new(409, m),
            ApplyError::Failed(m) => HttpError::new(500, m),
        })
}

/// `POST ai/undo` body, read.
pub fn undo_request(raw: &Value) -> HttpResult<UndoRequest> {
    chronophone_protocol::parse(&UNDO, raw).map_err(HttpError::invalid)
}

/// Puts the files back: 409 when there is nothing to undo.
pub async fn undo(dir: std::path::PathBuf, key: String) -> HttpResult {
    let project = project(dir).await?;
    let files = tokio::task::spawn_blocking(move || undo_plan(&project, &key))
        .await
        .map_err(|e| HttpError::new(500, e.to_string()))?
        .map_err(|e| HttpError::new(409, e))?;
    Ok(json(&to_value(&UndoResult { files })))
}

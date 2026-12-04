//! Typed client of the `chronophone ui` API (`api.ts`).

use crate::json::encode;
use chronophone_core::status::ProjectSummary;
use chronophone_protocol::{
    ActionKind, ActionOptions, AiStatus, ApiError, DoctorReport, JobInfo, ProjectDetail, VoiceSearchResult,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// A failed call: the error body the server answered, or one describing why it could not be
/// reached or read.
#[derive(Debug, Clone)]
pub struct RequestError {
    /// What the server said.
    pub body: ApiError,
}

impl RequestError {
    fn new(message: impl Into<String>) -> Self {
        Self { body: ApiError { error: message.into(), issues: None } }
    }
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.body.error)
    }
}

/// Result of a call.
pub type ApiResult<T> = Result<T, RequestError>;

fn js_message(e: &JsValue) -> String {
    e.dyn_ref::<js_sys::Error>().map_or_else(|| format!("{e:?}"), |e| String::from(e.message()))
}

/// Sends a request; the answer's status and text.
async fn fetch(method: &str, url: &str, body: Option<(&str, JsValue)>) -> ApiResult<(u16, String, String)> {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    if let Some((kind, data)) = body {
        let headers = web_sys::Headers::new().map_err(|e| RequestError::new(js_message(&e)))?;
        headers.set("content-type", kind).map_err(|e| RequestError::new(js_message(&e)))?;
        init.set_headers(&headers);
        init.set_body(&data);
    }
    let window = web_sys::window().expect("a browser window");
    let res: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .and_then(JsCast::dyn_into)
        .map_err(|e| RequestError::new(js_message(&e)))?;
    let text = match res.text() {
        Ok(p) => JsFuture::from(p).await.ok().and_then(|t| t.as_string()).unwrap_or_default(),
        Err(_) => String::new(),
    };
    Ok((res.status(), res.status_text(), text))
}

async fn call<T: DeserializeOwned>(method: &str, url: &str, body: Option<&Value>) -> ApiResult<T> {
    let body = body.map(|b| ("application/json", JsValue::from_str(&b.to_string())));
    let (status, status_text, text) = fetch(method, url, body).await?;
    if status == 204 {
        return serde_json::from_value(Value::Null).map_err(|e| RequestError::new(e.to_string()));
    }
    if !(200..300).contains(&status) {
        let body = serde_json::from_str::<ApiError>(&text).unwrap_or(ApiError { error: status_text, issues: None });
        return Err(RequestError { body });
    }
    serde_json::from_str(&text).map_err(|e| RequestError::new(format!("réponse illisible : {e}")))
}

/// `{ name }` of a created project or imported file.
#[derive(serde::Deserialize)]
pub struct Named {
    /// The name.
    pub name: String,
}

/// The projects of the projects folder.
pub async fn projects() -> ApiResult<Vec<ProjectSummary>> {
    call("GET", "/api/projects", None).await
}

/// Creates a project from the template.
pub async fn create_project(name: &str, title: &str, vertical: bool) -> ApiResult<Named> {
    call("POST", "/api/projects", Some(&json!({ "name": name, "title": title, "vertical": vertical }))).await
}

/// Everything the UI shows of a project.
pub async fn project(name: &str) -> ApiResult<ProjectDetail> {
    call("GET", &format!("/api/projects/{}", encode(name)), None).await
}

/// Writes capsule.json; 422 with the issues when it does not validate.
pub async fn save_capsule(name: &str, capsule: &Value) -> ApiResult<ProjectDetail> {
    call("PUT", &format!("/api/projects/{}/capsule", encode(name)), Some(capsule)).await
}

/// Queues a step.
pub async fn run(name: &str, kind: ActionKind, options: &ActionOptions) -> ApiResult<JobInfo> {
    let body = json!({ "kind": kind, "options": options });
    call("POST", &format!("/api/projects/{}/jobs", encode(name)), Some(&body)).await
}

/// Cancels a queued job or stops the running one.
pub async fn cancel(id: &str) -> ApiResult<()> {
    call("DELETE", &format!("/api/jobs/{}", encode(id)), None).await
}

/// What the studio needs on this machine.
pub async fn doctor(refresh: bool) -> ApiResult<DoctorReport> {
    call("GET", if refresh { "/api/doctor?refresh=1" } else { "/api/doctor" }, None).await
}

/// Voices of Fish Audio's library.
pub async fn voices(lang: &str, query: &str) -> ApiResult<Vec<VoiceSearchResult>> {
    call("GET", &format!("/api/voices?lang={}&query={}", encode(lang), encode(query)), None).await
}

/// Whether the assistant can answer.
pub async fn ai_status() -> ApiResult<AiStatus> {
    call("GET", "/api/ai/status", None).await
}

/// Models offered by OpenRouter.
pub async fn ai_models() -> ApiResult<Vec<chronophone_protocol::assistant::ModelInfo>> {
    call("GET", "/api/ai/models", None).await
}

/// Posts a JSON body.
pub async fn post<T: DeserializeOwned>(url: &str, body: &Value) -> ApiResult<T> {
    call("POST", url, Some(body)).await
}

/// Imports a picture or clip into the project's `media/` folder; the name it was saved under.
pub async fn upload_media(project: &str, file: &web_sys::File) -> ApiResult<String> {
    let url = format!("/api/projects/{}/media?name={}", encode(project), encode(&file.name()));
    let (status, _, text) = fetch("POST", &url, Some(("application/octet-stream", file.into()))).await?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    match body.get("name").and_then(Value::as_str) {
        Some(name) if (200..300).contains(&status) => Ok(name.to_owned()),
        _ => Err(RequestError::new(
            body.get("error")
                .and_then(Value::as_str)
                .map_or_else(|| format!("import impossible (HTTP {status})"), str::to_owned),
        )),
    }
}

/// URL of a project file served under `/files` (deliverables, stills, mix, voice clips), with
/// a version to defeat the cache.
pub fn file_url(project: &str, rel: &str, version: Option<f64>) -> String {
    let path = rel.split('/').map(encode).collect::<Vec<_>>().join("/");
    let v = version
        .filter(|v| *v != 0.0)
        .map(|v| format!("?v={}", chronophone_core::js::math_round(v)))
        .unwrap_or_default();
    format!("/files/{}/{path}{v}", encode(project))
}

/// Path of `file` relative to the project root, as `/files` expects it.
pub fn relative_to(root: &str, file: &str) -> String {
    file.strip_prefix(&format!("{root}/")).unwrap_or(file).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls() {
        assert_eq!(file_url("a b", "out/É x.mp4", Some(12.6)), "/files/a%20b/out/%C3%89%20x.mp4?v=13");
        assert_eq!(file_url("p", "voice/x.wav", None), "/files/p/voice/x.wav");
        assert_eq!(relative_to("/r/p", "/r/p/out/a.mp4"), "out/a.mp4");
        assert_eq!(relative_to("/r/p", "/elsewhere/a.mp4"), "/elsewhere/a.mp4");
    }
}

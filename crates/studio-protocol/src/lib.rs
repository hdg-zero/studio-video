//! Contract between `studio ui` and its web front-end (`ui/protocol.ts` of the TypeScript
//! studio): the JSON the API answers and accepts, and the messages of the event stream.
//!
//! Field names and order follow the TypeScript studio, so its front-end works against this
//! server unchanged; JSON is written with [`studio_core::json::stringify`] (numbers as JavaScript
//! writes them).

mod actions;

pub use actions::{ACTIONS, ActionKind, ActionOptions, ActionResult, CODECS, GPU_MODES, JOB_REQUEST, RenderSummary};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;
use studio_core::log::{Level, Progress};
use studio_core::schema::{self, Pattern, Schema, StrCheck, opt, req, string};

/// State of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    /// Waiting for the jobs before it.
    Queued,
    /// Running.
    Running,
    /// Finished.
    Done,
    /// Stopped by an error.
    Failed,
    /// Stopped on request.
    Cancelled,
}

impl JobState {
    /// Queued or running.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

/// A step run by the server's job queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    /// UUID.
    pub id: String,
    /// Project name.
    pub project: String,
    /// The step.
    pub kind: ActionKind,
    /// Its options.
    pub options: ActionOptions,
    /// State.
    pub state: JobState,
    /// `Date.now()` at submission.
    pub created: f64,
    /// `Date.now()` when it started.
    pub started: Option<f64>,
    /// `Date.now()` when it ended.
    pub ended: Option<f64>,
    /// Last progress update.
    pub progress: Option<Progress>,
    /// What it produced.
    pub result: Option<ActionResult>,
    /// Why it failed.
    pub error: Option<String>,
}

/// A log line, tagged with the job running when it was written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// The running job, if any.
    pub job_id: Option<String>,
    /// Level.
    pub level: Level,
    /// Text.
    pub msg: String,
    /// `Date.now()`.
    pub time: f64,
}

/// Messages of the `/api/events` stream.
// events are built, serialised and dropped at once: their size does not matter
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ServerEvent {
    /// First message: the jobs and the recent log.
    Hello {
        /// Jobs kept.
        jobs: Vec<JobInfo>,
        /// The last 500 log lines.
        logs: Vec<LogLine>,
    },
    /// A job changed.
    Job {
        /// Its new state.
        job: JobInfo,
    },
    /// A log line.
    Log(LogLine),
    /// Files of a project changed (a job finished, an edit, or a change made outside the UI).
    Project {
        /// The project.
        name: String,
    },
}

/// A picture or clip of `media/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaFile {
    /// File name.
    pub name: String,
    /// `image` or `video`.
    pub kind: String,
    /// Bytes.
    pub size: u64,
}

/// `GET /api/projects/:name`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDetail {
    /// `studio status`.
    pub status: studio_core::status::ProjectStatus,
    /// capsule.json exactly as written on disk (without defaults filled in).
    pub capsule: Value,
    /// The same capsule with every default filled in (what the render uses).
    pub resolved: studio_core::capsule::Capsule,
    /// The timeline the capsule produces now (estimated where a clip is missing).
    pub timeline: studio_core::timeline::Timeline,
    /// Segments whose duration is estimated.
    pub estimated: Vec<String>,
    /// Moods accepted by the music generator.
    pub moods: Vec<String>,
    /// Pictures and clips of `media/`, usable in ready-made shots.
    pub media: Vec<MediaFile>,
}

/// One check of `studio doctor`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    /// What is checked.
    pub label: String,
    /// It passed.
    pub ok: bool,
    /// Version, adapter, advice.
    pub detail: String,
    /// A failed blocking check prevents rendering; others only slow it down or disable a feature.
    pub blocking: bool,
}

/// The GPU adapter a render would use.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuInfo {
    /// Backend (`Vulkan`, `Gl`).
    pub profile: String,
    /// Adapter description.
    pub renderer: String,
    /// Not a software rasteriser.
    pub hardware: bool,
}

/// `GET /api/doctor`: the whole diagnosis (`studio doctor`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    /// Every check, in order.
    pub checks: Vec<Check>,
    /// CPU threads.
    pub cpu_threads: usize,
    /// The selected adapter, when there is one.
    pub gpu: Option<GpuInfo>,
    /// No blocking check failed.
    pub ok: bool,
}

/// `GET /api/voices`: a voice of Fish Audio's public library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceSearchResult {
    /// `reference_id`.
    pub id: String,
    /// Title.
    pub title: String,
    /// Languages.
    pub languages: Vec<String>,
    /// Number of uses.
    pub uses: f64,
    /// Description, whitespace collapsed, 90 characters at most.
    pub description: String,
}

/// One validation problem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiIssue {
    /// JSON path, dot-separated (`segments.3.text`; empty for the root).
    pub path: String,
    /// Message.
    pub message: String,
}

/// Error body of every failed API call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    /// Message.
    pub error: String,
    /// Validation problems, by JSON path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<ApiIssue>>,
}

/// `POST /api/projects/:name/jobs` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobRequest {
    /// The step.
    pub kind: ActionKind,
    /// Its options.
    #[serde(default)]
    pub options: ActionOptions,
}

/// `POST /api/projects` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewProject {
    /// Folder name.
    pub name: String,
    /// Title.
    #[serde(default)]
    pub title: Option<String>,
    /// Vertical short video (1080×1920).
    #[serde(default)]
    pub vertical: Option<bool>,
}

/// `GET /api/ai/status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    /// Whether the assistant can answer.
    pub available: bool,
    /// Its default model.
    pub default_model: Option<String>,
    /// Web search providers whose key is set.
    pub search: Vec<String>,
}

/// `NewProjectSpec` of the TypeScript server.
pub static NEW_PROJECT: LazyLock<Schema> = LazyLock::new(|| {
    Schema::Object(vec![
        req(
            "name",
            string([StrCheck::Pattern(
                Pattern { source: "^[a-z0-9][a-z0-9_-]*$", test: studio_core::scaffold::is_project_name },
                "Chaîne de caractères invalide : doit correspondre au motif /^[a-z0-9][a-z0-9_-]*$/",
            )]),
        ),
        opt("title", string([StrCheck::MinLen(1, None)])),
        opt("vertical", Schema::Bool),
    ])
});

/// Validates `data` against `spec` (zod's `safeParse`): the normalised value, or the issues.
pub fn validate(spec: &Schema, data: &Value) -> Result<Value, Vec<ApiIssue>> {
    let mut ctx = schema::Ctx::default();
    let out = spec.parse(Some(data), &mut ctx);
    match out {
        Some(v) if ctx.issues.is_empty() => Ok(v),
        _ => Err(ctx
            .issues
            .iter()
            .map(|i| ApiIssue {
                path: if i.path.is_empty() { String::new() } else { i.path_text() },
                message: i.message.clone(),
            })
            .collect()),
    }
}

/// Parses `data` as `T` after validating it against `spec`.
pub fn parse<T: serde::de::DeserializeOwned>(spec: &Schema, data: &Value) -> Result<T, Vec<ApiIssue>> {
    let v = validate(spec, data)?;
    serde_json::from_value(v)
        .map_err(|e| vec![ApiIssue { path: String::new(), message: format!("Entrée invalide : {e}") }])
}

/// A value as JSON.
pub fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("protocol types serialise")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn job_requests_like_zod() {
        let r: JobRequest = parse(&JOB_REQUEST, &json!({"kind": "render", "options": {"draft": true}})).unwrap();
        assert_eq!(r.kind, ActionKind::Render);
        assert_eq!(r.options.draft, Some(true));
        let r: JobRequest = parse(&JOB_REQUEST, &json!({"kind": "music"})).unwrap();
        assert_eq!(r.options, ActionOptions::default());
        let issues =
            validate(&JOB_REQUEST, &json!({"kind": "x", "options": {"output": "a", "workers": 0}})).unwrap_err();
        let lines: Vec<String> = issues.iter().map(|i| format!("{}: {}", i.path, i.message)).collect();
        assert_eq!(
            lines,
            [
                "kind: Option invalide : une valeur parmi \"tts\"|\"timeline\"|\"music\"|\"stills\"|\"render\"|\"make\" attendue",
                "options.workers: Trop petit : nombre doit être >0",
                "options: Clé non reconnue : \"output\"",
            ]
        );
    }

    #[test]
    fn events_serialise_like_the_typescript_server() {
        let line = LogLine { job_id: None, level: Level::Ok, msg: "fini".into(), time: 1.0 };
        let text = studio_core::json::stringify(&to_value(&ServerEvent::Log(line)));
        assert_eq!(text, r#"{"type":"log","jobId":null,"level":"ok","msg":"fini","time":1}"#);
        let r = ActionResult::Render(RenderSummary {
            output: "o.mp4".into(),
            frames: 3,
            rendered_frames: 1,
            seconds: 2.5,
            renderer: "cpu".into(),
        });
        assert_eq!(
            studio_core::json::stringify(&to_value(&r)),
            r#"{"kind":"render","output":"o.mp4","frames":3,"renderedFrames":1,"seconds":2.5,"renderer":"cpu"}"#
        );
    }
}

#[cfg(test)]
mod read_back {
    use super::*;

    #[test]
    fn events_read_back() {
        let e: ServerEvent = serde_json::from_str(r#"{"type":"project","name":"demo"}"#).unwrap();
        assert_eq!(e, ServerEvent::Project { name: "demo".into() });
    }
}

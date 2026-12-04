//! The production steps as the CLI and the web UI's job queue request them (`core/actions.ts`).

use chronophone_core::schema::{Schema, array, def, excl, incl, integer, number, opt, req, string};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

/// A production step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// Voices.
    Tts,
    /// `.studio/timeline.json`.
    Timeline,
    /// The soundtrack.
    Music,
    /// A few frames and the contact sheet.
    Stills,
    /// The video.
    Render,
    /// Voices (with a key), timeline, music and render.
    Make,
}

/// Every step, in the order the UI lists them.
pub const ACTIONS: &[&str] = &["tts", "timeline", "music", "stills", "render", "make"];
/// `--gpu` values.
pub const GPU_MODES: &[&str] = &["auto", "gpu", "cpu"];
/// `--codec` values.
pub const CODECS: &[&str] = &["x264", "vaapi", "nvenc"];

impl ActionKind {
    /// The step's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tts => "tts",
            Self::Timeline => "timeline",
            Self::Music => "music",
            Self::Stills => "stills",
            Self::Render => "render",
            Self::Make => "make",
        }
    }
}

/// Every option of every step; each step reads the ones it understands. Keys serialise in the
/// order of the TypeScript studio's request schema.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOptions {
    /// tts: regenerate these ids · render: only these segments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only: Option<Vec<String>>,
    /// tts: regenerate everything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
    /// tts: check the voices afterwards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<bool>,
    /// timeline: estimate missing durations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<bool>,
    /// music: mix without the voice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_voice: Option<bool>,
    /// stills: the times to draw (default: one per segment).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<Vec<f64>>,
    /// render: 720p draft.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<bool>,
    /// `auto`, `gpu` or `cpu`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
    /// `x264`, `vaapi` or `nvenc`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    /// render: parallel workers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workers: Option<u32>,
    /// render: largest chunk, in frames.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_frames: Option<u32>,
    /// render: output file (command line only).
    #[serde(skip)]
    pub output: Option<String>,
    /// stills: `3d`, `ui` or `all` (command line only, an addition of the Rust studio).
    #[serde(skip)]
    pub layer: Option<String>,
}

/// What a render did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderSummary {
    /// The video.
    pub output: String,
    /// Frames in the video.
    pub frames: usize,
    /// Frames rendered (the others came from the cache).
    pub rendered_frames: usize,
    /// Wall time.
    pub seconds: f64,
    /// The adapter.
    pub renderer: String,
}

/// What a step produced, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ActionResult {
    /// Voices.
    Tts {
        /// Clips in the manifest.
        clips: usize,
    },
    /// Timeline.
    Timeline {
        /// Length (s).
        duration: f64,
        /// Segments.
        segments: usize,
    },
    /// Soundtrack.
    Music {
        /// The mix.
        file: String,
    },
    /// Stills.
    Stills {
        /// The contact sheet.
        file: String,
    },
    /// Render.
    Render(RenderSummary),
    /// Whole chain.
    Make(RenderSummary),
}

/// `JobRequestSpec` of the TypeScript server: `{ kind, options? }`, options strict.
pub static JOB_REQUEST: LazyLock<Schema> = LazyLock::new(|| {
    Schema::Object(vec![
        req("kind", Schema::Enum(ACTIONS)),
        def(
            "options",
            Schema::Strict(vec![
                opt("only", array(string([]), None, None)),
                opt("force", Schema::Bool),
                opt("check", Schema::Bool),
                opt("estimate", Schema::Bool),
                opt("noVoice", Schema::Bool),
                opt("times", array(number(incl(0.0), None), None, None)),
                opt("draft", Schema::Bool),
                opt("gpu", Schema::Enum(GPU_MODES)),
                opt("codec", Schema::Enum(CODECS)),
                opt("workers", integer(excl(0.0), incl(64.0))),
                opt("chunkFrames", integer(excl(0.0), None)),
            ]),
            Value::Object(serde_json::Map::new()),
        ),
    ])
});

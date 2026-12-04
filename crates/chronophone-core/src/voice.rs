//! Voice clips on disk: the manifest that caches them by content, and their paths.
//!
//! The network side (OpenRouter, Fish Audio) lives in the `chronophone-tts` crate.

use crate::error::Result;
use crate::project::{Project, read_json};
use crate::util::sha256;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Clips are raw PCM: signed 16-bit little-endian, mono, 44.1 kHz.
pub const PCM_RATE: u32 = 44_100;

/// One cached clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceClip {
    /// `sha256(model, voice, text)`.
    pub hash: String,
    /// Duration in seconds.
    pub dur: f64,
}

/// `voice/manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceManifest {
    /// Model the clips were made with.
    pub model: String,
    /// Fixed speaker, `null` when Fish picked one.
    pub voice: Option<String>,
    /// Clips by segment id, in the capsule's order.
    pub clips: IndexMap<String, VoiceClip>,
}

impl VoiceManifest {
    /// The file's text: `JSON.stringify(manifest, null, 1)` and a newline.
    pub fn to_text(&self) -> String {
        let v = serde_json::to_value(self).expect("a manifest always serialises");
        format!("{}\n", crate::json::stringify_pretty(&v, 1))
    }
}

/// `voice/<id>.pcm`.
pub fn clip_path(project: &Project, id: &str) -> PathBuf {
    project.paths.voice.join(format!("{id}.pcm"))
}

/// Duration of a clip of `bytes` bytes, rounded to the millisecond.
pub fn pcm_duration(bytes: usize) -> f64 {
    crate::js::round3(bytes as f64 / 2.0 / f64::from(PCM_RATE))
}

/// The cache key of a clip.
pub fn clip_hash(model: &str, voice: Option<&str>, text: &str) -> String {
    sha256([model, voice.unwrap_or(""), text])
}

/// The manifest, if there is one.
pub fn read_manifest(project: &Project) -> Result<Option<VoiceManifest>> {
    if !project.paths.voice_manifest.exists() {
        return Ok(None);
    }
    let v = read_json(&project.paths.voice_manifest)?;
    serde_json::from_value(v)
        .map(Some)
        .map_err(|e| crate::Error::msg(format!("{}: {e}", crate::js::path::text(&project.paths.voice_manifest))))
}

/// `OPENROUTER_API_KEY ?? OR_KEY ?? key_or`: the first variable that is set wins, even empty.
fn key_from_env() -> Option<String> {
    ["OPENROUTER_API_KEY", "OR_KEY", "key_or"].iter().find_map(|k| std::env::var(k).ok())
}

/// Whether voices can be generated (the key itself never leaves this module and `chronophone-tts`).
pub fn api_key_available() -> bool {
    key_from_env().is_some_and(|k| !k.is_empty())
}

/// The OpenRouter key, read from the environment only.
pub fn api_key() -> Result<String> {
    key_from_env().filter(|k| !k.is_empty()).ok_or_else(|| {
        crate::Error::msg("no OpenRouter key: export OPENROUTER_API_KEY=… (never write it in a file of the project)")
    })
}

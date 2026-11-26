//! Voice-over through OpenRouter's `/audio/speech` endpoint, and the search of a fixed narrator
//! voice in Fish Audio's public library.
//!
//! Clips are generated in parallel and cached by content: a clip is regenerated only when its
//! text, model or voice changed (sha256 stored in `voice/manifest.json`), so editing one sentence
//! costs one request instead of twelve.
//!
//! Paid requests are only ever sent by [`generate_voices`], for clips that are not cached; the
//! key is read from the environment and never written anywhere.

use indexmap::IndexMap;
use std::path::Path;
use std::time::Duration;
use studio_core::js::{pad_end, slice_start, to_fixed};
use studio_core::project::Project;
use studio_core::voice::{
    PCM_RATE, VoiceClip, VoiceManifest, api_key, clip_hash, clip_path, pcm_duration, read_manifest,
};
use studio_core::{Error, Result, log, util};
use tokio_util::sync::CancellationToken;

/// OpenRouter's endpoint; `STUDIO_OPENROUTER_URL` replaces it (tests point it at a local server).
pub fn endpoint() -> String {
    std::env::var("STUDIO_OPENROUTER_URL").unwrap_or_else(|_| "https://openrouter.ai/api/v1/audio/speech".to_owned())
}

/// Fish Audio's model search; `STUDIO_FISH_URL` replaces it (tests).
pub fn fish_endpoint() -> String {
    std::env::var("STUDIO_FISH_URL").unwrap_or_else(|_| "https://api.fish.audio/model".to_owned())
}

const ATTEMPTS: u32 = 5;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);

/// Sample rate announced by a PCM content-type such as `audio/pcm;rate=24000`, or `None`.
pub fn pcm_rate(content_type: &str) -> Option<u32> {
    let at = content_type.find("rate=")? + 5;
    let digits: String = content_type[at..].chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { None } else { digits.parse().ok() }
}

/// Converts mono 16-bit PCM from `rate` to [`PCM_RATE`] with ffmpeg.
async fn resample(data: &[u8], rate: u32, name: &str) -> Result<Vec<u8>> {
    let dir = std::env::temp_dir().join("studio-tts");
    tokio::fs::create_dir_all(&dir).await.map_err(|e| Error::msg(e.to_string()))?;
    let src = dir.join(format!("{name}.in.pcm"));
    let dst = dir.join(format!("{name}.out.pcm"));
    let result = async {
        tokio::fs::write(&src, data).await.map_err(|e| Error::msg(e.to_string()))?;
        let rate = rate.to_string();
        let pcm = ["-f", "s16le", "-ac", "1"];
        let mut args: Vec<std::ffi::OsString> = ["-y", "-loglevel", "error"].iter().map(Into::into).collect();
        args.extend(pcm.iter().map(Into::into));
        args.extend(["-ar", rate.as_str(), "-i"].iter().map(Into::into));
        args.push(src.clone().into_os_string());
        args.extend(pcm.iter().map(Into::into));
        args.extend(["-ar", "44100"].iter().map(Into::into));
        args.push(dst.clone().into_os_string());
        let out = tokio::process::Command::new("ffmpeg")
            .args(&args)
            .output()
            .await
            .map_err(|e| Error::msg(format!("ffmpeg: {e}")))?;
        if !out.status.success() {
            let shown: Vec<String> = args.iter().take(4).map(|a| a.to_string_lossy().into_owned()).collect();
            return Err(Error::msg(format!(
                "ffmpeg {}… failed ({}):\n{}",
                shown.join(" "),
                out.status.code().unwrap_or(1),
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        tokio::fs::read(&dst).await.map_err(|e| Error::msg(e.to_string()))
    }
    .await;
    let _ = tokio::fs::remove_file(&src).await;
    let _ = tokio::fs::remove_file(&dst).await;
    result
}

enum Failure {
    /// Client errors (bad key, no credit, bad voice) will not fix themselves.
    Fatal(String),
    Retry(String),
}

async fn attempt(client: &reqwest::Client, key: &str, body: &serde_json::Value, id: &str) -> Result<Vec<u8>, Failure> {
    let res = client
        .post(endpoint())
        .bearer_auth(key)
        .header("content-type", "application/json")
        .body(studio_core::json::stringify(body))
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| Failure::Retry(e.to_string()))?;
    let status = res.status().as_u16();
    let kind = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    if !res.status().is_success() {
        let text = res.text().await.unwrap_or_default();
        let msg = format!("HTTP {status} for \"{id}\": {}", slice_start(&text, 300));
        return Err(if (400..=404).contains(&status) { Failure::Fatal(msg) } else { Failure::Retry(msg) });
    }
    let data = res.bytes().await.map_err(|e| Failure::Retry(e.to_string()))?.to_vec();
    if kind.contains("json") {
        let text = String::from_utf8_lossy(&data);
        return Err(Failure::Retry(format!("\"{id}\": JSON instead of audio: {}", slice_start(&text, 300))));
    }
    let rate = pcm_rate(&kind);
    match rate {
        None => {
            log::warn(&format!("\"{id}\": no sample rate in content-type {kind}, assuming {PCM_RATE} Hz"));
            Ok(data)
        }
        Some(PCM_RATE) => Ok(data),
        Some(r) => {
            resample(&data, r, &format!("{id}.{}", std::process::id())).await.map_err(|e| Failure::Retry(e.to_string()))
        }
    }
}

/// One clip, with 5 attempts and exponential backoff (1 s, 2 s, 4 s…).
async fn synthesize(
    client: &reqwest::Client,
    key: &str,
    body: &serde_json::Value,
    id: &str,
    cancel: &CancellationToken,
) -> Result<Vec<u8>> {
    let mut last = String::new();
    for n in 0..ATTEMPTS {
        let r = tokio::select! {
            () = cancel.cancelled() => return Err(Error::Aborted),
            r = attempt(client, key, body, id) => r,
        };
        match r {
            Ok(data) => return Ok(data),
            Err(Failure::Fatal(m)) => return Err(Error::Msg(m)),
            Err(Failure::Retry(m)) => {
                log::debug(&format!("retry {id}: {m}"));
                last = m;
                tokio::select! {
                    () = cancel.cancelled() => return Err(Error::Aborted),
                    () = tokio::time::sleep(Duration::from_millis(1000 << n)) => {}
                }
            }
        }
    }
    Err(Error::msg(format!("voice generation failed for \"{id}\": {last}")))
}

/// What to regenerate.
#[derive(Debug, Clone, Default)]
pub struct TtsOptions {
    /// Regenerate these ids even if cached.
    pub only: Option<Vec<String>>,
    /// Regenerate everything.
    pub force: bool,
}

fn save(project: &Project, clips: &IndexMap<String, VoiceClip>) -> Result<VoiceManifest> {
    // keep the capsule's order for readable diffs
    let ordered =
        project.capsule.segments.iter().filter_map(|s| clips.get(&s.id).map(|c| (s.id.clone(), c.clone()))).collect();
    let manifest = VoiceManifest {
        model: project.capsule.voice.model.clone(),
        voice: project.capsule.voice.voice.clone(),
        clips: ordered,
    };
    util::write_file_atomic(&project.paths.voice_manifest, manifest.to_text())
        .map_err(|e| Error::msg(e.to_string()))?;
    Ok(manifest)
}

/// Generates the missing or stale clips (or the ones asked for), `voice.concurrency` at a time.
/// Clips finished before a failure or a cancellation stay cached.
pub async fn generate_voices(
    project: &Project,
    opts: &TtsOptions,
    cancel: &CancellationToken,
) -> Result<VoiceManifest> {
    let cfg = &project.capsule.voice;
    if cfg.model.starts_with("fish-audio/") && cfg.voice.is_none() {
        log::warn("Fish Audio without `voice.voice` picks a random speaker for every clip: set a fixed reference_id");
    }
    tokio::fs::create_dir_all(&project.paths.voice).await.map_err(|e| Error::msg(e.to_string()))?;
    let previous = read_manifest(project)?.map(|m| m.clips).unwrap_or_default();
    let mut clips: IndexMap<String, VoiceClip> = IndexMap::new();
    let mut todo = Vec::new();
    for s in &project.capsule.segments {
        let hash = clip_hash(&cfg.model, cfg.voice.as_deref(), &s.text);
        let cached = previous.get(&s.id).filter(|c| c.hash == hash && clip_path(project, &s.id).exists());
        let asked = opts.only.as_ref().is_some_and(|o| o.contains(&s.id));
        match cached {
            Some(c) if !opts.force && !asked => {
                clips.insert(s.id.clone(), c.clone());
            }
            _ => todo.push(s),
        }
    }
    log::info(&format!(
        "{} clip(s) en cache, {} à générer ({})",
        project.capsule.segments.len() - todo.len(),
        todo.len(),
        cfg.model
    ));
    if todo.is_empty() {
        return save(project, &clips);
    }

    let key = api_key()?;
    let client = reqwest::Client::builder().build().map_err(|e| Error::msg(e.to_string()))?;
    let total = todo.len() as u64;
    let progress = |done: u64| {
        log::progress(log::Progress {
            task: "tts".into(),
            done,
            total,
            rate: None,
            eta: None,
            unit: Some("clips".into()),
        });
    };
    progress(0);

    let stop = cancel.child_token();
    let mut set = tokio::task::JoinSet::new();
    let mut queue = todo.into_iter();
    let mut first_error: Option<Error> = None;
    let mut done = 0;
    let lanes = cfg.concurrency as usize;
    let spawn = |set: &mut tokio::task::JoinSet<_>, s: &studio_core::capsule::SegmentSpec| {
        let mut body = serde_json::json!({ "model": cfg.model, "input": s.text, "response_format": "pcm" });
        if let Some(v) = cfg.voice.as_deref().filter(|v| !v.is_empty()) {
            body["voice"] = v.into();
        }
        let (client, key, stop, id, file) =
            (client.clone(), key.clone(), stop.clone(), s.id.clone(), clip_path(project, &s.id));
        let hash = clip_hash(&cfg.model, cfg.voice.as_deref(), &s.text);
        set.spawn(async move {
            let data = synthesize(&client, &key, &body, &id, &stop).await?;
            write_clip(&file, &data)?;
            Ok::<_, Error>((id, VoiceClip { hash, dur: pcm_duration(data.len()) }))
        });
    };
    for s in queue.by_ref().take(lanes) {
        spawn(&mut set, s);
    }
    while let Some(joined) = set.join_next().await {
        match joined.unwrap_or_else(|e| Err(Error::msg(e.to_string()))) {
            Ok((id, clip)) => {
                log::ok(&format!("{} {} s", pad_end(&id, 16), to_fixed(clip.dur, 2)));
                clips.insert(id, clip);
                done += 1;
                progress(done);
                if first_error.is_none()
                    && !cancel.is_cancelled()
                    && let Some(s) = queue.next()
                {
                    spawn(&mut set, s);
                }
            }
            Err(e) => {
                // no new request after a failure; requests in flight finish and are kept
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }
    let manifest = save(project, &clips)?;
    if cancel.is_cancelled() {
        return Err(Error::Aborted);
    }
    first_error.map_or(Ok(manifest), Err)
}

fn write_clip(file: &Path, data: &[u8]) -> Result<()> {
    util::write_file_atomic(file, data).map_err(|e| Error::msg(e.to_string()))
}

/// A voice of Fish Audio's public library.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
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

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `s.replace(/\s+/g, ' ')`.
fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if js_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// Searches Fish Audio's public voice library (no key needed) for a fixed narrator voice.
pub async fn search_voices(lang: &str, query: &str, size: u64) -> Result<Vec<VoiceSearchResult>> {
    let mut url = reqwest::Url::parse(&fish_endpoint()).map_err(|e| Error::msg(e.to_string()))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("page_size", &size.to_string())
            .append_pair("language", lang)
            .append_pair("sort_by", "task_count");
        if !query.is_empty() {
            q.append_pair("title", query);
        }
    }
    let client = reqwest::Client::new();
    let res = client.get(url).timeout(Duration::from_secs(30)).send().await.map_err(|e| Error::msg(e.to_string()))?;
    if !res.status().is_success() {
        return Err(Error::msg(format!("Fish Audio search failed: HTTP {}", res.status().as_u16())));
    }
    let data: serde_json::Value = res.json().await.map_err(|e| Error::msg(e.to_string()))?;
    let items = data["items"].as_array().cloned().unwrap_or_default();
    Ok(items
        .iter()
        .map(|m| VoiceSearchResult {
            id: m["_id"].as_str().unwrap_or_default().to_owned(),
            title: m["title"].as_str().unwrap_or_default().to_owned(),
            languages: m["languages"]
                .as_array()
                .map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
            uses: m["task_count"].as_f64().unwrap_or(0.0),
            description: slice_start(&collapse_spaces(m["description"].as_str().unwrap_or("")), 90),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_type_rates() {
        assert_eq!(pcm_rate("audio/pcm;rate=24000"), Some(24_000));
        assert_eq!(pcm_rate("audio/pcm"), None);
        assert_eq!(pcm_rate("audio/pcm; rate=x"), None);
    }

    #[test]
    fn whitespace_like_javascript() {
        assert_eq!(collapse_spaces("a \n\t b\u{a0}c\u{85}d"), "a b c\u{85}d");
    }
}

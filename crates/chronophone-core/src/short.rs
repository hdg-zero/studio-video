//! Vertical short videos made from an existing capsule: `chronophone short <project> --segments a,b,c`
//! writes a new project with the chosen segments, framed 9:16, with short timings. The voice clips
//! of those segments are copied with their manifest entries: same model, voice and text give the
//! same hash, so the short needs no new voice generation.

use crate::capsule::{Capsule, SHORT_TIMING, TimingSpec, VERTICAL_FORMAT};
use crate::error::{Context, Error, Result};
use crate::js::{path as jspath, replace_first};
use crate::project::{Project, read_json};
use crate::scaffold::{bad_name, is_project_name, schema_ref, write_capsule};
use crate::timeline::{build_timeline, estimate_duration};
use crate::voice::clip_path;
use crate::{fsx, json};
use indexmap::IndexMap;
use serde_json::{Map, Value};
use std::path::Path;

/// Beyond this, some apps stop treating a video as a short one: the command warns.
pub const SHORT_MAX_SECONDS: f64 = 60.0;

/// Entries of the source project that a short never copies.
const COPY_SKIP: [&str; 5] = [".studio", "out", "voice", "capsule.json", "node_modules"];

/// The short before it is written.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortPlan {
    /// The new `capsule.json`, as written (fields of the source kept, unknown ones included).
    pub capsule: Value,
    /// Estimated length in seconds (voice durations when known, else reading time).
    pub duration: f64,
    /// Segments whose duration is an estimate.
    pub estimated: Vec<String>,
}

/// `{ ...a, ...b }`: keys of `a` keep their place, new keys of `b` are appended.
fn spread(a: Option<&Value>, b: impl IntoIterator<Item = (String, Value)>) -> Value {
    let mut out = a.and_then(Value::as_object).cloned().unwrap_or_default();
    for (k, v) in b {
        out.insert(k, v);
    }
    Value::Object(out)
}

fn short_timing(base: &TimingSpec) -> TimingSpec {
    let mut t = base.clone();
    for (k, v) in SHORT_TIMING {
        match k {
            "introLead" => t.intro_lead = v,
            "lead" => t.lead = v,
            "tail" => t.tail = v,
            "outroTail" => t.outro_tail = v,
            "credits" => t.credits = v,
            _ => unreachable!("SHORT_TIMING keys are timing fields"),
        }
    }
    t
}

/// Builds the short's capsule from the source's raw JSON (kept as written) and its parsed form.
/// `segments` keeps the given order; durations come from the voice manifest when present.
pub fn plan_short(
    raw: &Value,
    capsule: &Capsule,
    segments: &[String],
    durations: &IndexMap<String, f64>,
    title: Option<&str>,
) -> Result<ShortPlan> {
    if segments.is_empty() {
        return Err(Error::msg("choose at least one segment (--segments a,b,c)"));
    }
    let by_id: IndexMap<&str, _> = capsule.segments.iter().map(|s| (s.id.as_str(), s)).collect();
    let unknown: Vec<&str> = segments.iter().map(String::as_str).filter(|id| !by_id.contains_key(id)).collect();
    if !unknown.is_empty() {
        let available: Vec<&str> = by_id.keys().copied().collect();
        return Err(Error::msg(format!(
            "unknown segment(s): {} (available: {})",
            unknown.join(", "),
            available.join(", ")
        )));
    }
    let mut twice: Vec<&str> = Vec::new();
    for (i, id) in segments.iter().enumerate() {
        if segments.iter().position(|x| x == id) != Some(i) && !twice.contains(&id.as_str()) {
            twice.push(id);
        }
    }
    if !twice.is_empty() {
        return Err(Error::msg(format!("segment(s) chosen twice: {}", twice.join(", "))));
    }

    let raw_segments: Vec<&Value> = raw["segments"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let raw_by_id = |id: &str| raw_segments.iter().rev().find(|s| s["id"].as_str() == Some(id)).copied();
    let (w, h, ratio) = VERTICAL_FORMAT;
    let format = spread(
        raw.get("format"),
        [
            ("width".to_owned(), Value::from(w)),
            ("height".to_owned(), Value::from(h)),
            ("pixelRatio".to_owned(), json::num(ratio)),
            ("fps".to_owned(), Value::from(capsule.format.fps)),
        ],
    );
    let timing = spread(raw.get("timing"), SHORT_TIMING.iter().map(|(k, v)| ((*k).to_owned(), json::num(*v))));
    let chosen: Vec<Value> = segments
        .iter()
        .map(|id| raw_by_id(id).cloned().unwrap_or_else(|| serde_json::to_value(by_id[id.as_str()]).expect("segment")))
        .collect();
    let mut out = spread(
        Some(raw),
        [
            ("title".to_owned(), Value::from(title.unwrap_or(&capsule.title))),
            ("format".to_owned(), format),
            ("timing".to_owned(), timing),
            ("segments".to_owned(), Value::Array(chosen)),
        ],
    );
    if let Some(t) = title.filter(|t| !t.is_empty())
        && let Some(Value::String(credits)) = out.get("credits")
    {
        let replaced = replace_first(credits, &capsule.title, t);
        out["credits"] = replaced.into();
    }

    let mut estimated = Vec::new();
    let timed: Vec<_> = segments
        .iter()
        .map(|id| {
            let s = by_id[id.as_str()];
            let dur = durations.get(id).copied().unwrap_or_else(|| {
                estimated.push(id.clone());
                estimate_duration(&s.text, capsule.timing.reading_speed)
            });
            (s.clone(), dur)
        })
        .collect();
    let duration = build_timeline(&timed, &short_timing(&capsule.timing)).duration;
    Ok(ShortPlan { capsule: out, duration, estimated })
}

/// Voice durations of a project by segment id, from the manifest's clips.
pub fn known_durations(capsule: &Capsule, manifest: Option<&Value>) -> IndexMap<String, f64> {
    let mut out = IndexMap::new();
    for s in &capsule.segments {
        if let Some(clip) = manifest.and_then(|m| m["clips"].get(&s.id)).filter(|c| c.is_object()) {
            out.insert(s.id.clone(), clip["dur"].as_f64().unwrap_or(f64::NAN));
        }
    }
    out
}

/// The raw manifest of a project (unknown fields kept), if any.
pub fn raw_manifest(project: &Project) -> Result<Option<Value>> {
    if project.paths.voice_manifest.exists() { read_json(&project.paths.voice_manifest).map(Some) } else { Ok(None) }
}

/// A written short.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortResult {
    /// The plan.
    pub plan: ShortPlan,
    /// New project name.
    pub name: String,
    /// New project folder.
    pub root: String,
    /// Voice clips copied (the others must be generated with `chronophone tts`).
    pub voices: Vec<String>,
}

/// Writes the short as a new project next to the source (or in `dir`).
pub fn create_short(
    source: &Project,
    segments: &[String],
    name: Option<&str>,
    title: Option<&str>,
    dir: Option<&Path>,
) -> Result<ShortResult> {
    let name = name.map_or_else(|| format!("{}-court", source.name), str::to_owned);
    if !is_project_name(&name) {
        return Err(bad_name());
    }
    let parent =
        dir.map_or_else(|| source.paths.root.parent().unwrap_or(Path::new("/")).to_path_buf(), jspath::resolve_cwd);
    let dest = parent.join(&name);
    if dest.exists() {
        return Err(Error::msg(format!("{} already exists (choose another --name)", jspath::text(&dest))));
    }

    let raw = read_json(&source.paths.capsule)?;
    let manifest = raw_manifest(source)?;
    let mut plan =
        plan_short(&raw, &source.capsule, segments, &known_durations(&source.capsule, manifest.as_ref()), title)?;

    // everything the scenes may import or load (scenes/, media/, tools/, README…), never caches,
    // renders or the voice folder: only the chosen clips are copied below
    std::fs::create_dir_all(&dest).context(|| format!("cannot create {}", jspath::text(&dest)))?;
    let entries = std::fs::read_dir(&source.paths.root).context(|| jspath::text(&source.paths.root))?;
    for e in entries.flatten() {
        let n = e.file_name();
        if COPY_SKIP.iter().any(|s| n == *s) {
            continue;
        }
        fsx::copy_recursive(&e.path(), &dest.join(&n))
            .context(|| format!("cannot copy {}", jspath::text(&e.path())))?;
    }
    if plan.capsule.get("$schema").is_some_and(Value::is_string) {
        plan.capsule["$schema"] = schema_ref(&dest).into();
    }
    write_capsule(&dest.join("capsule.json"), &plan.capsule)?;

    let mut voices = Vec::new();
    if let Some(manifest) = manifest {
        let mut clips = Map::new();
        let voice_dir = dest.join("voice");
        std::fs::create_dir_all(&voice_dir).context(|| jspath::text(&voice_dir))?;
        for id in segments {
            let clip = manifest["clips"].get(id).filter(|c| !c.is_null());
            let file = clip_path(source, id);
            let Some(clip) = clip.filter(|_| file.exists()) else { continue };
            let to = voice_dir.join(file.file_name().expect("clip file name"));
            fsx::copy_recursive(&file, &to).context(|| format!("cannot copy {}", jspath::text(&file)))?;
            clips.insert(id.clone(), clip.clone());
            voices.push(id.clone());
        }
        let copied = spread(Some(&manifest), [("clips".to_owned(), Value::Object(clips))]);
        let text = format!("{}\n", json::stringify_pretty(&copied, 1));
        let file = dest.join("voice").join("manifest.json");
        std::fs::write(&file, text).context(|| format!("cannot write {}", jspath::text(&file)))?;
    }
    Ok(ShortResult { plan, name, root: jspath::text(&dest), voices })
}

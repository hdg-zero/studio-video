//! Where a project stands: which steps are done, which are stale, and what to run next.
//! Shared by `chronophone status` (people and agents, `--json`) and the web UI.

use crate::error::{Error, Result};
use crate::home::projects_root;
use crate::js::{cmp_utf16, mtime_ms, path as jspath, str_len};
use crate::json;
use crate::project::{Project, load_project, output_name};
use crate::steps::compute_timeline;
use crate::util::sha256;
use crate::voice::{api_key_available, clip_hash, clip_path, read_manifest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// `fresh`: up to date · `stale`: exists but its inputs changed · `missing`: never produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Freshness {
    /// Up to date.
    Fresh,
    /// Its inputs changed.
    Stale,
    /// Never produced.
    Missing,
}

/// One segment's state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentStatus {
    /// Id.
    pub id: String,
    /// Mood.
    pub mood: String,
    /// Label.
    pub label: String,
    /// Characters of the text (UTF-16 units).
    pub chars: usize,
    /// Voice clip state.
    pub voice: Freshness,
    /// Voice duration (s): measured when the clip is fresh, else estimated.
    pub dur: f64,
    /// Start in the timeline file, when there is one.
    pub t0: Option<f64>,
    /// End in the timeline file, when there is one.
    pub t1: Option<f64>,
    /// `scenes/<id>.rs` (or `.ts` in a TypeScript project) exists.
    pub scene: bool,
}

/// State of a produced file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepStatus {
    /// State.
    pub state: Freshness,
    /// File.
    pub file: String,
    /// `mtimeMs`, when the file exists.
    pub mtime: Option<f64>,
}

/// State of the mix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicStatus {
    /// State.
    pub state: Freshness,
    /// File.
    pub file: String,
    /// `mtimeMs`.
    pub mtime: Option<f64>,
    /// The mix was made with the voice.
    pub with_voice: bool,
}

/// A video in `out/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderFile {
    /// Path.
    pub file: String,
    /// File name.
    pub name: String,
    /// Bytes.
    pub size: u64,
    /// `mtimeMs`.
    pub mtime: f64,
    /// A draft (`_brouillon` in the name).
    pub draft: bool,
    /// Older than the timeline, the mix, the capsule or a scene file.
    pub stale: bool,
}

/// The command that moves the project forward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextStep {
    /// Command line.
    pub command: String,
    /// Why.
    pub reason: String,
}

/// Names of the full renders in `out/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outputs {
    /// Final render.
    #[serde(rename = "final")]
    pub final_: String,
    /// Draft render.
    pub draft: String,
}

/// Size of the render cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheUsage {
    /// Cached chunks.
    pub chunks: u64,
    /// Bytes.
    pub bytes: u64,
}

/// Everything `chronophone status` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatus {
    /// Project name.
    pub name: String,
    /// Title.
    pub title: String,
    /// Folder.
    pub root: String,
    /// Frames per second.
    pub fps: u32,
    /// Length of the timeline the capsule produces now (s).
    pub duration: f64,
    /// Segments.
    pub segments: Vec<SegmentStatus>,
    /// Worst voice state.
    pub voice: Freshness,
    /// Timeline file.
    pub timeline: StepStatus,
    /// Mix.
    pub music: MusicStatus,
    /// Contact sheet.
    pub stills: StepStatus,
    /// Videos in `out/`.
    pub renders: Vec<RenderFile>,
    /// File names of the full final render and draft.
    pub outputs: Outputs,
    /// Render cache.
    pub cache: CacheUsage,
    /// An OpenRouter key is available.
    pub api_key: bool,
    /// Next command, or `null` when the final video is up to date.
    pub next: Option<NextStep>,
}

fn mtime_of(file: &Path) -> Option<f64> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok().map(mtime_ms)
}

/// Regular files below `dir`, symbolic links not followed (Node's recursive `readdir`).
fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => out.push(e.path()),
                _ => {}
            }
        }
    }
    out
}

fn newest_in(dir: &Path) -> f64 {
    files_below(dir).iter().filter_map(|f| mtime_of(f)).fold(0.0, f64::max)
}

/// Rendered videos listed in `out/`.
const VIDEO_OUTPUTS: [&str; 2] = [".mp4", ".mkv"];

fn dir_usage(dir: &Path) -> CacheUsage {
    let files: Vec<_> = files_below(dir)
        .into_iter()
        .filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".mp4")))
        .collect();
    let bytes = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    CacheUsage { chunks: files.len() as u64, bytes }
}

fn worst(states: impl IntoIterator<Item = Freshness>) -> Freshness {
    let v: Vec<_> = states.into_iter().collect();
    if v.contains(&Freshness::Missing) {
        Freshness::Missing
    } else if v.contains(&Freshness::Stale) {
        Freshness::Stale
    } else {
        Freshness::Fresh
    }
}

/// A file read as UTF-8 text the way Node does (invalid bytes become U+FFFD), or `""`.
fn read_text_or_empty(file: &Path) -> String {
    std::fs::read(file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Fingerprint of everything the mix depends on: music settings, timeline, voice clips.
pub fn mix_inputs(project: &Project) -> String {
    let music = serde_json::to_value(&project.capsule.music).expect("music settings serialise");
    sha256([
        json::stringify(&music),
        read_text_or_empty(&project.paths.timeline),
        read_text_or_empty(&project.paths.voice_manifest),
    ])
}

/// Whether the segment has a scene file.
pub fn has_scene(project: &Project, id: &str) -> bool {
    ["rs", "ts"].iter().any(|ext| project.paths.scenes.join(format!("{id}.{ext}")).exists())
}

/// The state of a project.
pub fn project_status(project: &Project) -> Result<ProjectStatus> {
    let (c, paths) = (&project.capsule, &project.paths);
    let manifest = read_manifest(project)?;
    let computed = compute_timeline(project)?;
    let expected = computed.timeline.to_value();

    let voice_of = |id: &str, text: &str| {
        let clip = manifest.as_ref().and_then(|m| m.clips.get(id));
        match clip {
            Some(clip) if clip_path(project, id).exists() => {
                if clip.hash == clip_hash(&c.voice.model, c.voice.voice.as_deref(), text) {
                    Freshness::Fresh
                } else {
                    Freshness::Stale
                }
            }
            _ => Freshness::Missing,
        }
    };

    // timeline: up to date when the file equals what the capsule and clips produce now
    let on_disk: Option<Value> = if paths.timeline.exists() {
        let text = read_text_or_empty(&paths.timeline);
        Some(serde_json::from_str(&text).map_err(|e| Error::msg(format!("{}: {e}", jspath::text(&paths.timeline))))?)
    } else {
        None
    };
    let timeline_state = match &on_disk {
        None => Freshness::Missing,
        Some(v) if json::stringify(v) == json::stringify(&expected) => Freshness::Fresh,
        Some(_) => Freshness::Stale,
    };

    let placed = |id: &str, key: &str| -> Option<f64> {
        on_disk.as_ref()?["segments"].as_array()?.iter().find(|x| x["id"].as_str() == Some(id))?[key].as_f64()
    };
    let segments: Vec<SegmentStatus> = c
        .segments
        .iter()
        .map(|s| SegmentStatus {
            id: s.id.clone(),
            mood: s.mood.clone(),
            label: s.label.clone(),
            chars: str_len(&s.text),
            voice: voice_of(&s.id, &s.text),
            dur: computed.timeline.segments.iter().find(|x| x.spec.id == s.id).map_or(0.0, |x| x.dur),
            t0: placed(&s.id, "t0"),
            t1: placed(&s.id, "t1"),
            scene: has_scene(project, &s.id),
        })
        .collect();
    let voice = worst(segments.iter().map(|s| s.voice));

    // music: up to date when its recorded inputs match, and it has the voice once the voice exists
    let mix_time = mtime_of(&paths.mix);
    let (mut music_state, mut with_voice) = (Freshness::Missing, false);
    if mix_time.is_some() {
        let info: Option<Value> = if paths.mix_info.exists() {
            Some(
                serde_json::from_str(&read_text_or_empty(&paths.mix_info))
                    .map_err(|e| Error::msg(format!("{}: {e}", jspath::text(&paths.mix_info))))?,
            )
        } else {
            None
        };
        with_voice = info.as_ref().is_some_and(|i| !js_truthy(&i["noVoice"]));
        let voice_available = computed.estimated.len() < c.segments.len();
        let inputs_match = info.as_ref().and_then(|i| i["inputs"].as_str()) == Some(mix_inputs(project).as_str());
        music_state = if inputs_match && (with_voice || !voice_available) && timeline_state == Freshness::Fresh {
            Freshness::Fresh
        } else {
            Freshness::Stale
        };
    }

    // pictures depend on the capsule, the timeline and the scene code
    let picture_inputs = [
        mtime_of(&paths.capsule).unwrap_or(0.0),
        mtime_of(&paths.timeline).unwrap_or(0.0),
        newest_in(&paths.scenes),
        mtime_of(&paths.styles).unwrap_or(0.0),
    ]
    .into_iter()
    .fold(0.0, f64::max);
    let sheet = paths.work.join("contact_sheet.png");
    let sheet_time = mtime_of(&sheet);
    let stills_state = match sheet_time {
        None => Freshness::Missing,
        Some(t) if t >= picture_inputs && timeline_state == Freshness::Fresh => Freshness::Fresh,
        Some(_) => Freshness::Stale,
    };

    let mut renders = Vec::new();
    if paths.out.exists() {
        let mut names: Vec<String> = std::fs::read_dir(&paths.out)
            .map_err(|e| Error::msg(e.to_string()))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| VIDEO_OUTPUTS.iter().any(|x| n.ends_with(x)))
            .collect();
        names.sort_by(|a, b| cmp_utf16(a, b));
        for name in names {
            let file = paths.out.join(&name);
            let meta = std::fs::metadata(&file).map_err(|e| Error::msg(e.to_string()))?;
            let mtime = meta.modified().map_or(0.0, mtime_ms);
            let inputs = picture_inputs.max(mix_time.unwrap_or(0.0));
            renders.push(RenderFile {
                file: jspath::text(&file),
                draft: name.contains("_brouillon"),
                stale: mtime < inputs || timeline_state != Freshness::Fresh,
                name,
                size: meta.len(),
                mtime,
            });
        }
    }

    let base = output_name(&c.title);
    let mut status = ProjectStatus {
        name: project.name.clone(),
        title: c.title.clone(),
        root: jspath::text(&paths.root),
        fps: c.format.fps,
        duration: computed.timeline.duration,
        segments,
        voice,
        timeline: StepStatus {
            state: timeline_state,
            file: jspath::text(&paths.timeline),
            mtime: mtime_of(&paths.timeline),
        },
        music: MusicStatus { state: music_state, file: jspath::text(&paths.mix), mtime: mix_time, with_voice },
        stills: StepStatus { state: stills_state, file: jspath::text(&sheet), mtime: sheet_time },
        renders,
        outputs: {
            let ext = c.format.container.extension();
            Outputs { final_: format!("{base}.{ext}"), draft: format!("{base}_brouillon.{ext}") }
        },
        cache: dir_usage(&paths.chunks),
        api_key: api_key_available(),
        next: None,
    };
    status.next = next_step(&status);
    Ok(status)
}

/// JavaScript truthiness of a JSON value.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The next command to run, in pipeline order (`next` of `s` is ignored).
pub fn next_step(s: &ProjectStatus) -> Option<NextStep> {
    let n = &s.name;
    let step = |command: String, reason: &str| Some(NextStep { command, reason: reason.to_owned() });
    if s.voice != Freshness::Fresh && s.api_key {
        return step(format!("chronophone tts {n}"), "voix off manquante ou texte modifié");
    }
    if s.timeline.state != Freshness::Fresh {
        return if s.voice == Freshness::Fresh {
            step(format!("chronophone timeline {n}"), "timeline absente ou périmée")
        } else {
            step(
                format!("chronophone timeline {n} --estimate"),
                "timeline absente ou périmée (durées estimées : pas de clé OpenRouter)",
            )
        };
    }
    if s.music.state != Freshness::Fresh {
        let command = if s.voice == Freshness::Missing && !s.music.with_voice {
            format!("chronophone music {n} --no-voice")
        } else {
            format!("chronophone music {n}")
        };
        return step(command, "musique absente ou périmée");
    }
    if s.stills.state != Freshness::Fresh {
        return step(format!("chronophone stills {n}"), "vérifier le cadrage sur la planche contact");
    }
    let final_ = s.renders.iter().find(|r| r.name == s.outputs.final_);
    if final_.is_none_or(|r| r.stale) {
        let draft = s.renders.iter().find(|r| r.name == s.outputs.draft);
        return if draft.is_none_or(|r| r.stale) {
            step(format!("chronophone render {n} --draft"), "brouillon 720p pour valider le rythme")
        } else {
            step(format!("chronophone render {n}"), "rendu final 1080p")
        };
    }
    None
}

/// One line of `chronophone projects`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSummary {
    /// Folder name.
    pub name: String,
    /// Title (the folder name when the capsule is invalid).
    pub title: String,
    /// Folder.
    pub root: String,
    /// Number of segments.
    pub segments: usize,
    /// Newest of `capsule.json` and `out/`.
    pub mtime: f64,
    /// Set when `capsule.json` does not parse or validate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The projects in `root` (default: [`projects_root`]), sorted by name.
pub fn list_projects(root: Option<&Path>) -> Vec<ProjectSummary> {
    let root = root.map_or_else(projects_root, Path::to_path_buf);
    let Ok(entries) = std::fs::read_dir(&root) else { return Vec::new() };
    let mut dirs: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.path().join("capsule.json").exists())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    dirs.sort_by(|a, b| cmp_utf16(a, b));
    dirs.into_iter()
        .map(|name| {
            let dir = root.join(&name);
            let mtime =
                mtime_of(&dir.join("capsule.json")).unwrap_or(0.0).max(mtime_of(&dir.join("out")).unwrap_or(0.0));
            let root_text = jspath::text(&dir);
            match load_project(&root_text) {
                Ok(p) => ProjectSummary {
                    title: p.capsule.title.clone(),
                    segments: p.capsule.segments.len(),
                    name,
                    root: root_text,
                    mtime,
                    error: None,
                },
                Err(e) => ProjectSummary {
                    title: name.clone(),
                    name,
                    root: root_text,
                    segments: 0,
                    mtime,
                    error: Some(e.to_string()),
                },
            }
        })
        .collect()
}

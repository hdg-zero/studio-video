//! Pipeline steps shared by several commands and by the web UI.

use crate::error::{Error, Result};
use crate::js::{math_round, pad_end, pad_start, to_fixed};
use crate::project::Project;
use crate::timeline::{Timeline, build_frame_timeline, build_timeline, estimate_duration};
use crate::voice::{clip_hash, read_manifest};
use crate::{json, log, util};

/// The timeline the capsule and voice clips produce now.
#[derive(Debug, Clone)]
pub struct ComputedTimeline {
    /// The timeline.
    pub timeline: Timeline,
    /// Segments whose duration was estimated (no up-to-date voice clip).
    pub estimated: Vec<String>,
}

/// Computes the timeline from the capsule and the voice manifest; nothing is written.
/// Segments last whole frames, unless `CHRONOPHONE_TIMELINE=ms` asks for the TypeScript studio's
/// milliseconds.
pub fn compute_timeline(project: &Project) -> Result<ComputedTimeline> {
    let c = &project.capsule;
    let manifest = read_manifest(project)?;
    let mut estimated = Vec::new();
    let timed: Vec<_> = c
        .segments
        .iter()
        .map(|s| {
            let clip = manifest.as_ref().and_then(|m| m.clips.get(&s.id));
            match clip {
                Some(clip) if clip.hash == clip_hash(&c.voice.model, c.voice.voice.as_deref(), &s.text) => {
                    (s.clone(), clip.dur)
                }
                _ => {
                    estimated.push(s.id.clone());
                    (s.clone(), estimate_duration(&s.text, c.timing.reading_speed))
                }
            }
        })
        .collect();
    // the parity suites compare the timeline with the TypeScript studio's, to the byte
    let timeline = if crate::env::var("TIMELINE").as_deref() == Some("ms") {
        build_timeline(&timed, &c.timing)
    } else {
        build_frame_timeline(&timed, &c.timing, c.format.fps)
    };
    Ok(ComputedTimeline { timeline, estimated })
}

/// Writes `.studio/timeline.json`. Without `estimate`, fails when a voice clip is missing or stale.
pub fn write_timeline(project: &Project, estimate: bool) -> Result<Timeline> {
    let c = &project.capsule;
    let ComputedTimeline { timeline, estimated } = compute_timeline(project)?;
    if !estimated.is_empty() && !estimate {
        return Err(Error::msg(format!(
            "no up-to-date voice for: {}. Run `chronophone tts {1}`, or `chronophone timeline {1} --estimate` to work without voice.",
            estimated.join(", "),
            project.name
        )));
    }
    if !estimated.is_empty() {
        log::warn(&format!(
            "durées estimées (lecture à {} car./s) pour : {}",
            json::format_number(c.timing.reading_speed),
            estimated.join(", ")
        ));
    }
    std::fs::create_dir_all(&project.paths.work).map_err(|e| Error::msg(e.to_string()))?;
    let text = format!("{}\n", json::stringify_pretty(&timeline.to_value(), 1));
    util::write_file_atomic(&project.paths.timeline, text).map_err(|e| Error::msg(e.to_string()))?;
    for s in &timeline.segments {
        log::info(&format!(
            "  {} {} → {}",
            pad_end(&s.spec.id, 16),
            pad_start(&to_fixed(s.t0, 2), 7),
            pad_start(&to_fixed(s.t1, 2), 7)
        ));
    }
    log::ok(&format!(
        "timeline : {} s, {} images",
        to_fixed(timeline.duration, 2),
        json::format_number(math_round(timeline.duration * f64::from(c.format.fps)))
    ));
    Ok(timeline)
}

//! The voice drives the timeline: each segment lasts lead + voice + tail, so picture, subtitles
//! and music line up without any manual syncing.

use crate::capsule::{CREDITS_ID, SegmentSpec, TimingSpec};
use crate::js::{round3, str_len};
use serde::{Deserialize, Serialize};

/// A segment placed in time. Serialised as the capsule segment followed by `dur`, `t0`,
/// `voice` and `t1`, as in `timeline.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// The capsule segment.
    #[serde(flatten)]
    pub spec: SegmentSpec,
    /// Voice duration (s).
    pub dur: f64,
    /// Start (s).
    pub t0: f64,
    /// When the voice starts (s); `null` for the credits.
    pub voice: Option<f64>,
    /// End (s).
    pub t1: f64,
}

/// The whole video in time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    /// Segments, credits included.
    pub segments: Vec<Segment>,
    /// Total length (s).
    pub duration: f64,
}

impl Timeline {
    /// The JSON value written to `timeline.json`.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("a timeline always serialises")
    }
}

/// Places the segments (each with its voice duration) in time, then appends the credits.
pub fn build_timeline(segments: &[(SegmentSpec, f64)], timing: &TimingSpec) -> Timeline {
    let mut out = Vec::with_capacity(segments.len() + 1);
    let mut t = 0.0;
    let last = segments.len().saturating_sub(1);
    for (i, (spec, dur)) in segments.iter().enumerate() {
        let lead = if i == 0 { timing.intro_lead } else { timing.lead };
        let tail = if i == last { timing.outro_tail } else { timing.tail };
        let voice = t + lead;
        let end = voice + dur + tail;
        out.push(Segment { spec: spec.clone(), dur: *dur, t0: round3(t), voice: Some(round3(voice)), t1: round3(end) });
        t = end;
    }
    if timing.credits > 0.0 {
        out.push(Segment {
            spec: SegmentSpec {
                id: CREDITS_ID.to_owned(),
                mood: "finale".to_owned(),
                label: String::new(),
                key: String::new(),
                text: String::new(),
                visual: None,
            },
            dur: 0.0,
            t0: round3(t),
            voice: None,
            t1: round3(t + timing.credits),
        });
        t += timing.credits;
    }
    Timeline { segments: out, duration: round3(t) }
}

/// Reading-time estimate used when no voice has been generated (`text.length` in UTF-16 units).
pub fn estimate_duration(text: &str, chars_per_second: f64) -> f64 {
    round3(str_len(text) as f64 / chars_per_second)
}

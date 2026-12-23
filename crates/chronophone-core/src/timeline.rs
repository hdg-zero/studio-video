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

/// Places the segments (each with its voice duration) in time, then appends the credits, as the
/// TypeScript studio: rounded to the millisecond, regardless of the frames.
pub fn build_timeline(segments: &[(SegmentSpec, f64)], timing: &TimingSpec) -> Timeline {
    place(segments, timing, round3, |t, len| t + len)
}

/// [`build_timeline`], with every segment lasting a whole number of frames (its tail grows by less
/// than one): segments start on a frame, so a segment looks the same wherever it falls in the
/// video, and the render cache can reuse it when an earlier one changes length.
pub fn build_frame_timeline(segments: &[(SegmentSpec, f64)], timing: &TimingSpec, fps: u32) -> Timeline {
    let fps = f64::from(fps);
    // frame `i` is shown at `i / fps`: starts are computed the same way, from whole frames
    place(segments, timing, |t| t, |t, len| ((t * fps).round() + (len * fps - 1e-6).ceil().max(0.0)) / fps)
}

/// The segments one after the other: `at` rounds a time, `end` gives where a segment starting at
/// `t` and `len` long ends.
fn place(
    segments: &[(SegmentSpec, f64)],
    timing: &TimingSpec,
    at: impl Fn(f64) -> f64,
    end: impl Fn(f64, f64) -> f64,
) -> Timeline {
    let mut out = Vec::with_capacity(segments.len() + 1);
    let mut t = 0.0;
    let last = segments.len().saturating_sub(1);
    for (i, (spec, dur)) in segments.iter().enumerate() {
        let lead = if i == 0 { timing.intro_lead } else { timing.lead };
        let tail = if i == last { timing.outro_tail } else { timing.tail };
        let voice = t + lead;
        let next = end(t, lead + dur + tail);
        out.push(Segment { spec: spec.clone(), dur: *dur, t0: at(t), voice: Some(at(voice)), t1: at(next) });
        t = next;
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
            t0: at(t),
            voice: None,
            t1: at(end(t, timing.credits)),
        });
        t = end(t, timing.credits);
    }
    Timeline { segments: out, duration: at(t) }
}

/// Reading-time estimate used when no voice has been generated (`text.length` in UTF-16 units).
pub fn estimate_duration(text: &str, chars_per_second: f64) -> f64 {
    round3(str_len(text) as f64 / chars_per_second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing() -> TimingSpec {
        let raw = serde_json::json!({"title": "T", "segments": [{"id": "a", "text": "x"}]});
        crate::capsule::parse_capsule(&raw, "capsule.json").expect("a valid capsule").timing
    }

    fn segments(durations: &[f64]) -> Vec<(SegmentSpec, f64)> {
        durations
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let raw =
                    serde_json::json!({"id": format!("s{i}"), "mood": "calm", "label": "", "key": "", "text": "x"});
                (serde_json::from_value(raw).unwrap(), *d)
            })
            .collect()
    }

    #[test]
    fn segments_last_whole_frames_wherever_they_are() {
        for fps in [24, 25, 30, 60] {
            let rate = f64::from(fps);
            let lengths = |durations: &[f64]| -> Vec<f64> {
                let tl = build_frame_timeline(&segments(durations), &timing(), fps);
                assert!(tl.segments.windows(2).all(|w| w[0].t1.to_bits() == w[1].t0.to_bits()));
                for s in &tl.segments {
                    let frame = (s.t0 * rate).round();
                    assert_eq!(s.t0.to_bits(), (frame / rate).to_bits(), "a segment starts on a frame");
                }
                tl.segments.iter().map(|s| ((s.t1 - s.t0) * rate).round()).collect()
            };
            let (a, b) = (lengths(&[3.217, 5.041, 8.333, 2.5]), lengths(&[4.609, 5.041, 8.333, 2.5]));
            assert_ne!(a[0].to_bits(), b[0].to_bits());
            assert_eq!(a[1..], b[1..]);
        }
    }

    #[test]
    fn frames_lengthen_a_segment_by_less_than_one() {
        let durations = [3.217, 5.041, 8.333, 2.5];
        let exact = build_timeline(&segments(&durations), &timing());
        let frames = build_frame_timeline(&segments(&durations), &timing(), 30);
        for (e, f) in exact.segments.iter().zip(&frames.segments) {
            let longer = (f.t1 - f.t0) - (e.t1 - e.t0);
            assert!((-0.0011..1.0 / 30.0).contains(&longer), "{}: {longer}", e.spec.id);
        }
    }
}

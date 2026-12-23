//! Render planning (pure): which frames go into which chunk, and the cache key of each chunk
//! (the TypeScript studio's `plan.ts`).
//!
//! Chunks never cross a segment boundary. A chunk therefore depends on one segment only, and
//! editing one scene re-renders that scene's chunks and nothing else.

use std::collections::BTreeSet;

use chronophone_core::capsule::CREDITS_ID;
use chronophone_core::js::math_round;
use chronophone_core::timeline::{Segment, Timeline};
use chronophone_core::util::sha256;
use serde::Serialize;

/// Bump to invalidate every cached chunk after a change in the render pipeline itself (4: colour
/// tags the players read).
pub const PIPELINE_VERSION: u32 = 4;

/// Consecutive frames of one segment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Chunk {
    /// Segment id.
    pub segment: String,
    /// First frame (inclusive).
    pub start: usize,
    /// Last frame (exclusive).
    pub end: usize,
}

impl Chunk {
    /// Number of frames.
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// No frame.
    pub fn is_empty(&self) -> bool {
        self.end == self.start
    }
}

/// Frames of the whole video.
pub fn frame_count(timeline: &Timeline, fps: u32) -> usize {
    math_round(timeline.duration * f64::from(fps)).max(0.0) as usize
}

/// First frame whose time `i / fps` falls at or after `t`.
fn first_frame_at(t: f64, fps: u32) -> usize {
    (t * f64::from(fps) - 1e-6).ceil().max(0.0) as usize
}

/// Splits every segment's frames into chunks of at most `max_frames`, of balanced sizes. Frame
/// `i` shows time `i / fps` and belongs to the segment with `t0 <= i / fps < t1`.
pub fn plan_chunks(timeline: &Timeline, fps: u32, max_frames: usize) -> Vec<Chunk> {
    let total = frame_count(timeline, fps);
    let max_frames = max_frames.max(1);
    let last = timeline.segments.len().saturating_sub(1);
    let mut chunks = Vec::new();
    for (i, seg) in timeline.segments.iter().enumerate() {
        let start = total.min(first_frame_at(seg.t0, fps));
        let end = if i == last { total } else { total.min(first_frame_at(seg.t1, fps)) };
        if end <= start {
            continue;
        }
        let n = end - start;
        let pieces = n.div_ceil(max_frames);
        for k in 0..pieces {
            chunks.push(Chunk {
                segment: seg.spec.id.clone(),
                start: start + k * n / pieces,
                end: start + (k + 1) * n / pieces,
            });
        }
    }
    chunks
}

/// What a chunk's pixels depend on besides its frames.
#[derive(Debug, Clone, Copy)]
pub struct KeyInputs<'a, S: Serialize> {
    /// Fingerprint of what every frame shares (studio, world setup, styles).
    pub global_hash: &'a str,
    /// Fingerprint of the scene drawing this segment and of its ready-made shot.
    pub scene_hash: &'a str,
    /// Texts and settings that change pixels everywhere (titles, credits, format, encoder).
    pub settings: &'a S,
}

/// Segment data a chunk's pixels depend on (the credits also show the source scene).
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum SegmentData<'a> {
    /// A spoken segment.
    Plain(&'a Segment),
    /// The credits and the segment they replay.
    Credits {
        /// The credits.
        seg: &'a Segment,
        /// The replayed segment.
        source: Option<&'a Segment>,
    },
}

/// What `seg`'s chunks depend on in the timeline.
pub fn segment_fingerprint<'a>(
    timeline: &'a Timeline,
    seg: &'a Segment,
    credits_scene: Option<&str>,
) -> SegmentData<'a> {
    if seg.spec.id != CREDITS_ID {
        return SegmentData::Plain(seg);
    }
    let source = timeline.segments.iter().find(|s| Some(s.spec.id.as_str()) == credits_scene);
    SegmentData::Credits { seg, source }
}

/// The cache key of `chunk` (32 hexadecimal digits).
pub fn chunk_key<S: Serialize>(chunk: &Chunk, segment: &SegmentData<'_>, k: &KeyInputs<'_, S>) -> String {
    #[derive(Serialize)]
    struct Key<'a, S: Serialize> {
        v: u32,
        chunk: &'a Chunk,
        #[serde(rename = "segmentData")]
        segment: &'a SegmentData<'a>,
        settings: &'a S,
    }
    let json = serde_json::to_string(&Key { v: PIPELINE_VERSION, chunk, segment, settings: k.settings })
        .expect("a key always serialises");
    sha256([json.as_str(), k.global_hash, k.scene_hash])[..32].to_owned()
}

/// The segments to render: all of them, or the `only` ones (an unknown id is an error).
pub fn select_segments(timeline: &Timeline, only: &[String]) -> Result<BTreeSet<String>, String> {
    let ids: Vec<&str> = timeline.segments.iter().map(|s| s.spec.id.as_str()).collect();
    if only.is_empty() {
        return Ok(ids.iter().map(|s| (*s).to_owned()).collect());
    }
    let unknown: Vec<&str> = only.iter().map(String::as_str).filter(|id| !ids.contains(id)).collect();
    if !unknown.is_empty() {
        return Err(format!("unknown segment(s): {} (available: {})", unknown.join(", "), ids.join(", ")));
    }
    Ok(only.iter().cloned().collect())
}

/// Part of the soundtrack (seconds) under the planned chunks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioSpan {
    /// Start in the soundtrack.
    pub offset: f64,
    /// Length.
    pub duration: f64,
}

/// The soundtrack under `planned`: all of it, a contiguous slice, or none (gaps, nothing).
pub fn audio_span(timeline: &Timeline, planned: &[Chunk], fps: u32) -> Option<AudioSpan> {
    let (first, last) = (planned.first()?, planned.last()?);
    if planned.windows(2).any(|w| w[1].start != w[0].end) {
        return None;
    }
    let fps = f64::from(fps);
    if first.start == 0 && last.end == frame_count(timeline, fps as u32) {
        return Some(AudioSpan { offset: 0.0, duration: timeline.duration });
    }
    Some(AudioSpan { offset: first.start as f64 / fps, duration: (last.end - first.start) as f64 / fps })
}

/// Longest chunks first: the LPT heuristic keeps every worker busy until the end. Stable, as
/// JavaScript's sort: equal chunks keep their order.
pub fn schedule_order<T: AsRef<Chunk> + Clone>(chunks: &[T]) -> Vec<T> {
    let mut out = chunks.to_vec();
    out.sort_by_key(|c| std::cmp::Reverse(c.as_ref().len()));
    out
}

impl AsRef<Chunk> for Chunk {
    fn as_ref(&self) -> &Chunk {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chronophone_core::capsule::SegmentSpec;

    fn seg(id: &str, t0: f64, t1: f64) -> Segment {
        let spec: SegmentSpec =
            serde_json::from_value(serde_json::json!({ "id": id, "mood": "calm", "label": "", "key": "", "text": "" }))
                .unwrap();
        Segment { spec, dur: 1.0, t0, voice: Some(t0), t1 }
    }

    fn timeline() -> Timeline {
        let mut credits = seg("credits", 10.0, 12.0);
        credits.voice = None;
        Timeline { segments: vec![seg("a", 0.0, 3.25), seg("b", 3.25, 10.0), credits], duration: 12.0 }
    }

    #[test]
    fn chunks_cover_every_frame_once_within_their_segment() {
        let tl = timeline();
        let chunks = plan_chunks(&tl, 30, 90);
        assert_eq!(chunks[0].start, 0);
        assert_eq!(chunks.last().unwrap().end, frame_count(&tl, 30));
        assert!(chunks.windows(2).all(|w| w[1].start == w[0].end));
        for c in &chunks {
            let s = tl.segments.iter().find(|s| s.spec.id == c.segment).unwrap();
            assert!(c.start as f64 / 30.0 >= s.t0);
            assert!(((c.end - 1) as f64 / 30.0) < s.t1);
            assert!(c.len() <= 90);
        }
        let b: Vec<usize> = chunks.iter().filter(|c| c.segment == "b").map(Chunk::len).collect();
        assert!(b.iter().max().unwrap() - b.iter().min().unwrap() <= 1);
        let sizes: Vec<usize> = schedule_order(&chunks).iter().map(Chunk::len).collect();
        let mut sorted = sizes.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(sizes, sorted);
        // the TypeScript studio's plan of the same timeline
        let plain: Vec<(&str, usize, usize)> = chunks.iter().map(|c| (c.segment.as_str(), c.start, c.end)).collect();
        assert_eq!(
            plain,
            [("a", 0, 49), ("a", 49, 98), ("b", 98, 165), ("b", 165, 232), ("b", 232, 300), ("credits", 300, 360)]
        );
    }

    #[test]
    fn keys_change_with_what_the_pixels_depend_on() {
        let tl = timeline();
        let chunk = Chunk { segment: "b".into(), start: 100, end: 190 };
        let data = segment_fingerprint(&tl, &tl.segments[1], None);
        let settings = serde_json::json!({ "w": 1920 });
        let base = KeyInputs { global_hash: "g", scene_hash: "s", settings: &settings };
        let key = chunk_key(&chunk, &data, &base);
        assert_eq!(key.len(), 32);
        assert_eq!(chunk_key(&chunk, &data, &base), key);
        assert_ne!(chunk_key(&chunk, &data, &KeyInputs { scene_hash: "s2", ..base }), key);
        assert_ne!(chunk_key(&chunk, &data, &KeyInputs { global_hash: "g2", ..base }), key);
        let other = serde_json::json!({ "w": 1280 });
        assert_ne!(chunk_key(&chunk, &data, &KeyInputs { settings: &other, ..base }), key);
        let moved = {
            let mut s = tl.segments[1].clone();
            s.t0 = 3.5;
            s
        };
        assert_ne!(chunk_key(&chunk, &SegmentData::Plain(&moved), &base), key);
        // the credits depend on the scene they replay
        match segment_fingerprint(&tl, &tl.segments[2], Some("b")) {
            SegmentData::Credits { source: Some(s), .. } => assert_eq!(s.spec.id, "b"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn selects_segments() {
        let tl = timeline();
        assert_eq!(select_segments(&tl, &[]).unwrap().into_iter().collect::<Vec<_>>(), ["a", "b", "credits"]);
        assert_eq!(select_segments(&tl, &["b".into()]).unwrap().into_iter().collect::<Vec<_>>(), ["b"]);
        assert!(select_segments(&tl, &["zz".into()]).unwrap_err().contains("unknown segment"));
    }

    #[test]
    fn audio_follows_a_contiguous_selection() {
        let tl = timeline();
        let chunks = plan_chunks(&tl, 30, 90);
        assert_eq!(audio_span(&tl, &chunks, 30), Some(AudioSpan { offset: 0.0, duration: 12.0 }));
        let b: Vec<Chunk> = chunks.iter().filter(|c| c.segment == "b").cloned().collect();
        let span = audio_span(&tl, &b, 30).unwrap();
        assert!((span.offset - 98.0 / 30.0).abs() < 1e-9);
        assert!((span.duration - (300.0 - 98.0) / 30.0).abs() < 1e-9);
        let gap: Vec<Chunk> = chunks.iter().filter(|c| c.segment != "b").cloned().collect();
        assert_eq!(audio_span(&tl, &gap, 30), None);
        assert_eq!(audio_span(&tl, &[], 30), None);
    }
}

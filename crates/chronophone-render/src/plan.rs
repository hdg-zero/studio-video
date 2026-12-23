//! Render planning (pure): which frames go into which chunk, and the cache key of each chunk
//! (the TypeScript studio's `plan.ts`).
//!
//! Chunks never cross a segment boundary. A chunk therefore depends on one segment only, and
//! editing one scene re-renders that scene's chunks and nothing else. Its key is in the segment's own
//! time (ADR 0026): a segment moved by an edit before it keeps its chunks, unless its scene follows
//! the video's clock.

use std::collections::BTreeSet;

use chronophone_core::capsule::{CREDITS_ID, SegmentSpec};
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

/// What a chunk's pixels depend on besides its segment and frames.
#[derive(Debug, Clone, Copy)]
pub struct KeyInputs<'a, S: Serialize> {
    /// Fingerprint of what every frame shares (studio, world setup, styles).
    pub global_hash: &'a str,
    /// Fingerprint of the scene drawing this segment and of its ready-made shot.
    pub scene_hash: &'a str,
    /// Texts and settings that change pixels everywhere (titles, credits, format, encoder).
    pub settings: &'a S,
    /// The scene sees the video's clock (`f.t`): the same segment elsewhere in the video is another
    /// picture.
    pub video_clock: bool,
    /// The scenes read the whole timeline when they are built.
    pub whole_timeline: bool,
}

/// A time in microseconds: equal wherever the segment starts, whatever the subtraction's last bits.
fn micros(t: f64) -> i64 {
    (t * 1e6).round() as i64
}

/// A segment in its own time.
#[derive(Debug, Serialize)]
struct LocalSegment<'a> {
    spec: &'a SegmentSpec,
    dur: i64,
    voice: Option<i64>,
    len: i64,
}

impl<'a> LocalSegment<'a> {
    fn new(s: &'a Segment) -> Self {
        Self { spec: &s.spec, dur: micros(s.dur), voice: s.voice.map(|v| micros(v - s.t0)), len: micros(s.t1 - s.t0) }
    }
}

/// What a chunk shows of the timeline, in its segment's own time: a segment that only moved in the
/// video keeps its chunks.
#[derive(Debug, Serialize)]
struct Shown<'a> {
    segment: LocalSegment<'a>,
    /// Time of the chunk's first frame since the segment's start, and number of frames.
    from: i64,
    frames: usize,
    /// The title card and the longer opening fade.
    first: bool,
    /// The scene the credits go on with.
    source: Option<LocalSegment<'a>>,
    /// End of the last voice since the segment's start, when the closing line shows here.
    closing: Option<i64>,
    /// Subtitles of the neighbours that overlap this segment (timings without silence): the text,
    /// when its voice starts since this segment's start, its length.
    overlaps: Vec<(&'a str, i64, i64)>,
    /// The segment's start, when its pictures depend on it.
    start: Option<i64>,
    timeline: Option<&'a Timeline>,
}

/// How far a cue shows beyond its voice, at most (`chronophone-overlay`: 0.12 s before, 0.05 s after).
const CUE_MARGIN: f64 = 0.15;

fn shown<'a>(
    timeline: &'a Timeline,
    chunk: &Chunk,
    fps: u32,
    credits_scene: Option<&str>,
    (video_clock, whole_timeline): (bool, bool),
) -> Shown<'a> {
    let segments = &timeline.segments;
    let index = segments.iter().position(|s| s.spec.id == chunk.segment).expect("planned from the timeline");
    let seg = &segments[index];
    let credits = seg.spec.id == CREDITS_ID;
    let last_spoken = segments.iter().rposition(|s| s.voice.is_some());
    let closing = last_spoken
        .filter(|&i| i == index || credits)
        .and_then(|i| Some(micros(segments[i].voice? + segments[i].dur - seg.t0)));
    let overlaps = segments
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != index)
        .filter_map(|(_, s)| {
            let v = s.voice?;
            let seen = v - CUE_MARGIN < seg.t1 && v + s.dur + CUE_MARGIN > seg.t0;
            seen.then(|| (s.spec.text.as_str(), micros(v - seg.t0), micros(s.dur)))
        })
        .collect();
    Shown {
        segment: LocalSegment::new(seg),
        from: micros(chunk.start as f64 / f64::from(fps) - seg.t0),
        frames: chunk.len(),
        first: index == 0,
        source: segments.iter().find(|s| credits && Some(s.spec.id.as_str()) == credits_scene).map(LocalSegment::new),
        closing,
        overlaps,
        start: video_clock.then(|| micros(seg.t0)),
        timeline: whole_timeline.then_some(timeline),
    }
}

/// The cache key of `chunk` (32 hexadecimal digits).
///
/// # Panics
/// If the chunk was not planned from `timeline`.
pub fn chunk_key<S: Serialize>(
    timeline: &Timeline,
    chunk: &Chunk,
    fps: u32,
    credits_scene: Option<&str>,
    k: &KeyInputs<'_, S>,
) -> String {
    #[derive(Serialize)]
    struct Key<'a, S: Serialize> {
        v: u32,
        shown: Shown<'a>,
        settings: &'a S,
    }
    let shown = shown(timeline, chunk, fps, credits_scene, (k.video_clock, k.whole_timeline));
    let json = serde_json::to_string(&Key { v: PIPELINE_VERSION, shown, settings: k.settings })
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
        Segment { spec, dur: 1.0, t0, voice: Some(t0 + 0.5), t1 }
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

    const SETTINGS: &str = "1920x1080";

    fn inputs() -> KeyInputs<'static, &'static str> {
        KeyInputs { global_hash: "g", scene_hash: "s", settings: &SETTINGS, video_clock: false, whole_timeline: false }
    }

    /// The keys of segment `id`'s chunks.
    fn keys(tl: &Timeline, id: &str, k: &KeyInputs<'_, &str>) -> Vec<String> {
        plan_chunks(tl, 30, 90).iter().filter(|c| c.segment == id).map(|c| chunk_key(tl, c, 30, Some("b"), k)).collect()
    }

    /// `timeline()` with everything after the first segment `by` seconds later.
    fn moved(by: f64) -> Timeline {
        let mut tl = timeline();
        tl.segments[0].t1 += by;
        for s in &mut tl.segments[1..] {
            s.t0 += by;
            s.t1 += by;
            s.voice = s.voice.map(|v| v + by);
        }
        tl.duration += by;
        tl
    }

    #[test]
    fn keys_change_with_what_the_pixels_depend_on() {
        let tl = timeline();
        let base = inputs();
        let b = keys(&tl, "b", &base);
        assert!(b.iter().all(|k| k.len() == 32));
        assert_eq!(b.iter().collect::<BTreeSet<_>>().len(), 3, "one key per chunk");
        assert_eq!(keys(&tl, "b", &base), b);
        assert_ne!(keys(&tl, "b", &KeyInputs { scene_hash: "s2", ..base }), b);
        assert_ne!(keys(&tl, "b", &KeyInputs { global_hash: "g2", ..base }), b);
        assert_ne!(keys(&tl, "b", &KeyInputs { settings: &"1280x720", ..base }), b);
        // the credits depend on the scene they replay
        let mut longer = tl.clone();
        longer.segments[1].spec.text = "autre".into();
        assert_ne!(keys(&longer, "b", &base), b);
        assert_ne!(keys(&longer, "credits", &base), keys(&tl, "credits", &base));
        assert_eq!(keys(&longer, "a", &base), keys(&tl, "a", &base));
    }

    #[test]
    fn a_segment_moved_by_whole_frames_keeps_its_chunks() {
        let (tl, base) = (timeline(), inputs());
        for by in [1.0 / 30.0, 0.5, 7.0] {
            let later = moved(by);
            assert_ne!(keys(&later, "a", &base), keys(&tl, "a", &base), "the edited one");
            for id in ["b", "credits"] {
                assert_eq!(keys(&later, id, &base), keys(&tl, id, &base), "{id}, {by} s later");
                let clock = KeyInputs { video_clock: true, ..base };
                assert_ne!(keys(&later, id, &clock), keys(&tl, id, &clock), "{id}: the video's clock");
                let whole = KeyInputs { whole_timeline: true, ..base };
                assert_ne!(keys(&later, id, &whole), keys(&tl, id, &whole), "{id}: the whole timeline");
            }
        }
        // part of a frame: the pictures fall at other times of the segment
        assert_ne!(keys(&moved(0.01), "b", &base), keys(&tl, "b", &base));
    }

    #[test]
    fn the_place_in_the_video_counts_where_it_shows() {
        let base = inputs();
        // the first segment has the title, the last spoken one the closing line
        let tl = timeline();
        let mut without_first = tl.clone();
        without_first.segments.remove(0);
        assert_ne!(keys(&without_first, "b", &base), keys(&tl, "b", &base));
        let mut one_more = tl.clone();
        one_more.segments.insert(2, seg("c", 10.0, 10.0));
        assert_ne!(keys(&one_more, "b", &base), keys(&tl, "b", &base));
        // a neighbour's subtitle that overlaps the segment
        let mut close = tl.clone();
        close.segments[0].dur = 3.2;
        let before = keys(&close, "b", &base);
        assert_ne!(before, keys(&tl, "b", &base));
        close.segments[0].spec.text = "autre".into();
        assert_ne!(before, keys(&close, "b", &base));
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

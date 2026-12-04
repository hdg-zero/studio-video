//! The timeline as written by `chronophone timeline`; the audio side needs only ids, moods and times.

use std::path::Path;

use serde_json::Value;

use chronophone_core::{Error, Result};

/// One segment of the timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// Segment id (also the voice clip's file name).
    pub id: String,
    /// Mood; `calm` when absent or empty.
    pub mood: String,
    /// Start, in seconds.
    pub t0: f64,
    /// End, in seconds.
    pub t1: f64,
    /// Start of the voice, if the segment is narrated.
    pub voice: Option<f64>,
    /// Duration of the voice clip.
    pub dur: f64,
}

/// The segments and the total duration.
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// Segments in order.
    pub segments: Vec<Segment>,
    /// Total duration, in seconds.
    pub duration: f64,
}

fn number(v: &Value, what: &str) -> Result<f64> {
    v.as_f64().ok_or_else(|| Error::msg(format!("timeline: {what} is not a number")))
}

/// Reads `timeline.json` (`load_timeline` of `timeline.py`).
pub fn load_timeline(path: &Path) -> Result<Timeline> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::msg(format!("{}: {e}", path.display())))?;
    let data: Value = serde_json::from_str(&text).map_err(|e| Error::msg(format!("{}: {e}", path.display())))?;
    parse_timeline(&data)
}

/// The timeline from its JSON value.
pub fn parse_timeline(data: &Value) -> Result<Timeline> {
    let segments = data["segments"]
        .as_array()
        .ok_or_else(|| Error::msg("timeline: segments is not a list"))?
        .iter()
        .map(|s| {
            Ok(Segment {
                id: s["id"].as_str().ok_or_else(|| Error::msg("timeline: segment without id"))?.to_owned(),
                // s.get("mood") or "calm"
                mood: s["mood"].as_str().filter(|m| !m.is_empty()).unwrap_or("calm").to_owned(),
                t0: number(&s["t0"], "t0")?,
                t1: number(&s["t1"], "t1")?,
                voice: if s["voice"].is_null() { None } else { Some(number(&s["voice"], "voice")?) },
                dur: if s.get("dur").is_some() { number(&s["dur"], "dur")? } else { 0.0 },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Timeline { segments, duration: number(&data["duration"], "duration")? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_python() {
        let v = serde_json::json!({
            "duration": 12.5,
            "segments": [
                {"id": "a", "mood": "", "t0": 0, "t1": 5.5, "voice": 0.6, "dur": 4},
                {"id": "b", "t0": 5.5, "t1": 12.5, "voice": null}
            ]
        });
        let t = parse_timeline(&v).unwrap();
        assert_eq!(t.segments[0].mood, "calm");
        assert_eq!(t.segments[0].voice, Some(0.6));
        assert_eq!(t.segments[1].voice, None);
        assert_eq!(t.segments[1].dur, 0.0);
        assert_eq!(t.duration, 12.5);
    }
}

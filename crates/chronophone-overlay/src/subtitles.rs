//! Subtitle cues cut from the narration, timed in proportion to their length (the runtime's
//! `subtitles.ts`). Lengths are counted in UTF-16 code units, as JavaScript does.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

/// One line of text shown from `start` to `end` (seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    /// Text.
    pub text: String,
    /// Start (s).
    pub start: f64,
    /// End (s).
    pub end: f64,
}

/// A word of a word-by-word cue, with the time the voice is estimated to reach it.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedWord {
    /// Text.
    pub text: String,
    /// Start (s).
    pub start: f64,
}

/// A short cue of a few words (vertical videos), each word timed for highlighting.
#[derive(Debug, Clone, PartialEq)]
pub struct WordCue {
    /// The words joined by spaces.
    pub text: String,
    /// Start (s).
    pub start: f64,
    /// End (s).
    pub end: f64,
    /// Words.
    pub words: Vec<TimedWord>,
}

fn len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// JavaScript's `String.prototype.trim` (white space and line terminators, BOM included).
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

static SENTENCE_END: LazyLock<Regex> = LazyLock::new(|| Regex::new("([.?!…]) ").expect("valid"));

/// Splits narration into cues: cuts after sentence ends and colons, then wraps sentences still
/// longer than 95 characters at 80; a pause of 6 characters weighs on every cue.
pub fn split_subtitles(text: &str, voice_start: f64, voice_duration: f64) -> Vec<Cue> {
    const MAX_LINE: usize = 95;
    const WRAP_AT: usize = 80;
    const PAUSE: usize = 6;
    let marked = text.replace(" : ", " :|");
    let marked = SENTENCE_END.replace_all(&marked, "$1|");
    let lines: Vec<String> = marked
        .split('|')
        .map(js_trim)
        .filter(|s| !s.is_empty())
        .flat_map(|s| if len(s) <= MAX_LINE { vec![s.to_owned()] } else { wrap_words(s, WRAP_AT) })
        .collect();
    let total: usize = lines.iter().map(|l| len(l) + PAUSE).sum();
    let mut t = voice_start;
    lines
        .into_iter()
        .map(|line| {
            let d = voice_duration * (len(&line) + PAUSE) as f64 / total as f64;
            let cue = Cue { text: line, start: t, end: t + d };
            t += d;
            cue
        })
        .collect()
}

fn wrap_words(sentence: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for word in sentence.split(' ') {
        if !current.is_empty() && len(&current) + 1 + len(word) > width {
            out.push(std::mem::replace(&mut current, word.to_owned()));
        } else if current.is_empty() {
            word.clone_into(&mut current);
        } else {
            current.push(' ');
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

static BEFORE_PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s\u{feff}]+([:;?!»])").expect("valid"));
static AFTER_QUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(«)[\s\u{feff}]+").expect("valid"));
static SENTENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[.?!…]["»)]?$"#).expect("valid"));
static CLAUSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[,;:]["»)]?$"#).expect("valid"));

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Sentence,
    Clause,
}

fn ends(w: &str) -> Option<End> {
    if SENTENCE.is_match(w) {
        Some(End::Sentence)
    } else if CLAUSE.is_match(w) {
        Some(End::Clause)
    } else {
        None
    }
}

/// Splits narration into short cues of at most 4 words and 24 characters, never across a
/// sentence end; each word's time is estimated from its length, plus 6 characters after a
/// sentence end and 3 after a comma, colon or semicolon.
pub fn split_word_cues(text: &str, voice_start: f64, voice_duration: f64) -> Vec<WordCue> {
    const MAX_WORDS: usize = 4;
    const MAX_CHARS: usize = 24;
    const PAUSE: usize = 6;
    const SHORT_PAUSE: usize = 3;
    // French typography: keep « : », « ? », « ! » and « ; » with the word before them
    let glued = BEFORE_PUNCT.replace_all(text, "\u{a0}$1");
    let glued = AFTER_QUOTE.replace_all(&glued, "$1\u{a0}");
    let words: Vec<&str> = glued.split([' ', '\t', '\r', '\n']).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let weight = |w: &str| {
        len(w)
            + 1
            + match ends(w) {
                Some(End::Sentence) => PAUSE,
                Some(End::Clause) => SHORT_PAUSE,
                None => 0,
            }
    };
    let total: usize = words.iter().map(|w| weight(w)).sum();

    let mut groups: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for w in words {
        let length = current.iter().map(|x| len(x) + 1).sum::<usize>() + len(w);
        if !current.is_empty() && (current.len() >= MAX_WORDS || length > MAX_CHARS) {
            groups.push(std::mem::take(&mut current));
        }
        current.push(w);
        if ends(w).is_some() {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }

    let mut t = voice_start;
    groups
        .into_iter()
        .map(|group| {
            let start = t;
            let words = group
                .iter()
                .map(|w| {
                    let word = TimedWord { text: (*w).to_owned(), start: t };
                    t += voice_duration * weight(w) as f64 / total as f64;
                    word
                })
                .collect();
            WordCue { text: group.join(" "), start, end: t, words }
        })
        .collect()
}

/// The narration as a SubRip file: the line cues the picture shows (one sentence at a time,
/// whatever the style burnt in), back to back (a player shows one at a time), for the part of the video from `from` to
/// `to` seconds of the timeline (the file's times start at `from`).
pub fn srt(timeline: &chronophone_core::timeline::Timeline, from: f64, to: f64) -> String {
    let mut out = String::new();
    let mut n = 0;
    for s in &timeline.segments {
        let Some(voice) = s.voice else { continue };
        if s.spec.text.is_empty() {
            continue;
        }
        for cue in split_subtitles(&s.spec.text, voice, s.dur) {
            let (start, end) = (cue.start.max(from), cue.end.min(to));
            if end <= start {
                continue;
            }
            n += 1;
            let _ = write!(out, "{n}\n{} --> {}\n{}\n\n", srt_time(start - from), srt_time(end - from), cue.text);
        }
    }
    out
}

/// `00:01:02,345`.
fn srt_time(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_follows_the_cues() {
        use chronophone_core::timeline::Timeline;
        let raw = serde_json::json!({"duration": 70.0, "segments": [
            {"id": "a", "text": "Un. Deux.", "mood": "calme", "label": "", "key": "", "dur": 2.0, "t0": 0.0, "voice": 1.0, "t1": 4.0},
            {"id": "b", "text": "", "mood": "calme", "label": "", "key": "", "dur": 0.0, "t0": 4.0, "voice": null, "t1": 70.0}
        ]});
        let timeline: Timeline = serde_json::from_value(raw).unwrap();
        let text = srt(&timeline, 0.0, 70.0);
        assert_eq!(text, "1\n00:00:01,000 --> 00:00:01,900\nUn.\n\n2\n00:00:01,900 --> 00:00:03,000\nDeux.\n\n");
        // a part of the video: the times start at its beginning, cues outside are left out
        assert_eq!(srt(&timeline, 2.0, 70.0).lines().nth(1), Some("00:00:00,000 --> 00:00:01,000"));
        assert_eq!(srt_time(3725.5), "01:02:05,500");
    }

    #[test]
    fn cuts_at_sentences_and_colons() {
        let cues = split_subtitles("Un : deux trois. Quatre ? Cinq", 1.0, 10.0);
        let texts: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["Un :", "deux trois.", "Quatre ?", "Cinq"]);
        assert!((cues[0].start - 1.0).abs() < 1e-12 && (cues[3].end - 11.0).abs() < 1e-9);
        // weights: 4+6, 11+6, 8+6, 4+6 = 51
        assert!((cues[0].end - 1.0 - 10.0 * 10.0 / 51.0).abs() < 1e-12);
    }

    #[test]
    fn wraps_long_sentences() {
        let s = "mot ".repeat(30);
        let cues = split_subtitles(s.trim(), 0.0, 1.0);
        assert!(cues.len() >= 2 && cues.iter().all(|c| c.text.len() <= 80));
    }

    #[test]
    fn groups_words() {
        let cues = split_word_cues("Les voix sont générées segment par segment. Modifiez une phrase !", 2.0, 4.0);
        let texts: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["Les voix sont générées", "segment par segment.", "Modifiez une phrase\u{a0}!"]);
        assert!((cues[2].end - 6.0).abs() < 1e-9);
        assert_eq!(cues[1].words[0].start, cues[0].end);
    }
}

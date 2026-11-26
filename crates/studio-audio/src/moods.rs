//! One generator per segment mood (port of `moods.py`).
//!
//! A generator receives the synth, the block bounds `(t0, t1)`, the first voice start and the
//! last segment of the block: consecutive segments sharing a mood are generated as one block.

use crate::np::{arange, fixed, left};
use crate::synth::{BRIGHT_PROGRESSION, Synth};
use crate::timeline::Segment;

/// A mood generator.
pub type MoodFn = fn(&mut Synth, f64, f64, Option<f64>, &Segment);

fn intro(s: &mut Synth, t0: f64, t1: f64, v: Option<f64>, _seg: &Segment) {
    let hit = (t0 + 0.5).max(v.unwrap_or(t0 + 1.0) - 0.2);
    s.sub(t0, t1 + 2.0, -24.0, 0.14);
    s.riser(t0, hit, 0.07);
    s.pad(t0 + 1.0, t1 + 2.0, s.progression[0], 0.035, 900.0, 3.0, 3.0);
    s.boom(hit, 0.35);
}

fn calm(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    s.progression_pads(t0, t1, 7.0, None, 0.045, 1500.0, 2.5, 2.5);
    s.sub(t0, t1 + 1.0, -12.0, 0.08);
}

fn pulse(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    s.progression_pads(t0, t1, 8.0, None, 0.04, 1800.0, 2.5, 2.5);
    s.arpeggio(t0 + 0.8, t1, 92.0, 0.045, 0.55, 0.3);
    s.sub(t0, t1 + 1.0, -12.0, 0.08);
}

fn build(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    s.progression_pads(t0, t1, 4.0, None, 0.045, 2500.0, 1.0, 1.5);
    s.arpeggio(t0, t1, 104.0, 0.06, 0.7, 0.3);
    for bt in arange(t0, t1, 60.0 / 104.0 / 2.0) {
        s.kick(bt, 0.18);
    }
}

fn explosion(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    let span = (t1 - t0) - 1.5;
    let impact = t0 + span;
    s.pad(t0, t1 + 1.0, &[0, 7, 12, 14, 19], 0.045, 3000.0, 1.0, 1.0);
    let mut bt = t0;
    while bt < impact {
        // accelerating kicks
        s.kick(bt, 0.25);
        bt += 0.07f64.max(0.6 * (1.0 - (bt - t0) / span).powf(1.5));
    }
    s.riser(impact - 5.0, impact, 0.12);
    s.arpeggio(t0, impact, 120.0, 0.05, 0.6, 0.4);
    s.boom(impact, 0.7);
    s.pad(impact, t1 + 3.0, &[-12, 0, 7, 12, 15, 19, 24], 0.05, 2200.0, 0.05, 3.0);
}

fn suspense(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    const NOTES: [i32; 4] = [29, 24, 31, 26];
    s.pad(t0, t1 + 1.0, &[-7, 0, 5, 10, 12], 0.04, 1200.0, 2.0, 2.0);
    for (k, tt) in arange(t0 + 1.0, t1 - 1.0, 1.9).into_iter().enumerate() {
        s.bell(tt, f64::from(NOTES[k % 4]), 0.025, -0.5 + (k % 3) as f64 * 0.5);
    }
}

fn bright(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    const NOTES: [i32; 6] = [24, 28, 31, 35, 36, 38];
    s.progression_pads(t0, t1 + 1.0, 5.0, Some(BRIGHT_PROGRESSION), 0.045, 3200.0, 2.5, 2.5);
    for (k, tt) in arange(t0 + 0.3, t1 - 0.5, 0.45).into_iter().enumerate() {
        s.bell(tt, f64::from(NOTES[k % 6]), 0.022, (k as f64 * 0.7).sin() * 0.7);
    }
}

fn dark(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    s.pad(t0, t1 + 1.0, &[-24, -12, -11, -5], 0.06, 500.0, 1.5, 2.0);
    s.sub(t0, t1 + 1.0, -24.0, 0.14);
    let count = ((t1 - t0) * 5.0).trunc();
    for _ in 0..(count.max(0.0) as usize) {
        // scattered metallic ticks; arguments drawn left to right, as Python evaluates them
        let tt = t0 + s.rng.random() * (t1 - t0);
        let freq = 1800.0 + s.rng.random() * 2500.0;
        let pan = s.rng.random() * 2.0 - 1.0;
        s.tick(tt, freq, 0.05, pan);
    }
}

fn minimal(s: &mut Synth, t0: f64, t1: f64, _v: Option<f64>, _seg: &Segment) {
    const NOTES: [i32; 6] = [12, 19, 15, 22, 10, 17];
    s.pad(t0, t1 + 1.0, &[0, 7, 10, 15], 0.035, 1100.0, 2.0, 2.0);
    for (k, tt) in arange(t0 + 0.8, t1 - 1.0, 1.2).into_iter().enumerate() {
        s.pluck(tt, f64::from(NOTES[k % 6]), 0.045, 0.5, (k as f64).sin() * 0.5);
    }
}

fn finale(s: &mut Synth, t0: f64, t1: f64, v: Option<f64>, seg: &Segment) {
    const NOTES: [i32; 5] = [36, 31, 27, 24, 19];
    s.pad(t0, t1 + 4.0, &[-12, 0, 7, 12, 14, 15, 19], 0.05, 1800.0, 3.0, 5.0);
    s.sub(t0, t1 + 4.0, -24.0, 0.1);
    let start = v.map_or(t0 + 1.0, |v| v + seg.dur);
    for (k, tt) in arange(start, t1 - 2.0, 1.1).into_iter().enumerate() {
        s.bell(tt, f64::from(NOTES[k % 5]), 0.025, (k as f64).sin() * 0.5);
    }
}

/// The registered moods, in the order of `MOODS` in `moods.py`.
pub const MOODS: [(&str, MoodFn); 10] = [
    ("intro", intro),
    ("calm", calm),
    ("pulse", pulse),
    ("build", build),
    ("explosion", explosion),
    ("suspense", suspense),
    ("bright", bright),
    ("dark", dark),
    ("minimal", minimal),
    ("finale", finale),
];

/// Moods never merged with a neighbour of the same mood (they have a single climax).
pub const UNMERGEABLE: [&str; 2] = ["intro", "explosion"];

/// The generator of a mood; `calm` for an unknown one.
pub fn mood(name: &str) -> MoodFn {
    MOODS.iter().find(|(n, _)| *n == name).map_or(calm as MoodFn, |(_, f)| *f)
}

/// Groups consecutive segments sharing a mood: one smooth musical block instead of restarts.
/// Returns the first and last segment of each block.
pub fn blocks(segments: &[Segment]) -> Vec<(&Segment, &Segment)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < segments.len() {
        let first = &segments[i];
        let mut j = i;
        while j + 1 < segments.len()
            && segments[j + 1].mood == first.mood
            && !UNMERGEABLE.contains(&first.mood.as_str())
        {
            j += 1;
        }
        out.push((first, &segments[j]));
        i = j + 1;
    }
    out
}

/// Writes the soundtrack for every block; returns one human-readable line per block.
/// `cancelled` is polled between blocks.
pub fn compose(synth: &mut Synth, segments: &[Segment], cancelled: &dyn Fn() -> bool) -> Option<Vec<String>> {
    let mut report = Vec::new();
    for (first, last) in blocks(segments) {
        if cancelled() {
            return None;
        }
        mood(&first.mood)(synth, first.t0, last.t1, first.voice, last);
        report.push(format!("{} {} → {}", left(&first.mood, 10), fixed(first.t0, 7, 2), fixed(last.t1, 7, 2)));
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(id: &str, mood: &str) -> Segment {
        Segment { id: id.into(), mood: mood.into(), t0: 0.0, t1: 1.0, voice: None, dur: 0.0 }
    }

    #[test]
    fn blocks_merge_same_moods_except_climaxes() {
        let s = [seg("a", "calm"), seg("b", "calm"), seg("c", "intro"), seg("d", "intro"), seg("e", "calm")];
        let ids: Vec<(&str, &str)> = blocks(&s).iter().map(|(a, b)| (a.id.as_str(), b.id.as_str())).collect();
        assert_eq!(ids, [("a", "b"), ("c", "c"), ("d", "d"), ("e", "e")]);
    }
}

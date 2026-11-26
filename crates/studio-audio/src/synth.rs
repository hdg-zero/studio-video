//! Additive and subtractive instruments rendered into a stereo buffer (port of `synth.py`).
//!
//! Every expression keeps numpy's order of operations, so that the samples match the Python
//! engine to within the last bits of `sin`, `exp` and the FFT. Short repeated sounds (plucks,
//! bells) are synthesised once per pitch and cached, long filters go through the FFT.
//!
//! Instruments draw their random numbers at once, in the order of the Python code, but render
//! later: sounds are queued, rendered in parallel, then mixed into the buffer in the order they
//! were played, so the floating-point sums are those of the sequential engine.

use std::collections::HashMap;
use std::f64::consts::{PI, SQRT_2, TAU};
use std::sync::Arc;

use rayon::prelude::*;

use crate::fft::with_fft;
use crate::np::{arange, linspace, round4, times};
use crate::rng::Generator;
use crate::{SR, SRF};

/// A chord: semitone offsets from the root.
pub type Chord = &'static [i32];

/// Diatonic chords of the minor mode.
pub const MINOR_PROGRESSION: &[Chord] =
    &[&[0, 7, 12, 15, 19], &[-4, 3, 8, 12, 15], &[-9, 3, 7, 10, 15], &[-2, 5, 10, 14, 17]];
/// Diatonic chords of the major mode.
pub const MAJOR_PROGRESSION: &[Chord] =
    &[&[0, 7, 12, 16, 19], &[-3, 4, 9, 12, 16], &[-7, 5, 9, 12, 17], &[-5, 2, 7, 11, 14]];
/// Major colour borrowed for "bright" segments, in both modes.
pub const BRIGHT_PROGRESSION: &[Chord] = &[&[0, 7, 12, 16, 19, 26], &[5, 12, 16, 19, 24, 28]];

/// `440 * 2 ** ((m - 69) / 12)`.
pub fn midi_to_hz(m: f64) -> f64 {
    440.0 * 2f64.powf((m - 69.0) / 12.0)
}

/// `int(x)` of a non-negative float: truncation (negative values give 0).
fn samples(seconds: f64) -> usize {
    (seconds * SRF) as usize
}

/// Quadratic attack and release envelope over `n` samples.
pub fn envelope(n: usize, attack: f64, release: f64) -> Vec<f64> {
    let mut e = vec![1.0; n];
    let at = samples(attack).min(n / 2);
    let rt = samples(release).min(n - at);
    if at > 0 {
        for (v, x) in e[..at].iter_mut().zip(linspace(0.0, 1.0, at)) {
            *v = x * x;
        }
    }
    if rt > 0 {
        for (v, x) in e[n - rt..].iter_mut().zip(linspace(1.0, 0.0, rt)) {
            *v *= x * x;
        }
    }
    e
}

/// `-t * k` then `exp`: the decays of the instruments.
fn decay(t: &[f64], k: f64) -> impl Iterator<Item = f64> + '_ {
    t.iter().map(move |&t| (-t * k).exp())
}

/// A rendered sound: computed for this note, or shared from a cache.
enum Sound {
    Owned(Vec<f64>),
    Shared(Arc<[f64]>),
}

impl std::ops::Deref for Sound {
    type Target = [f64];
    fn deref(&self) -> &[f64] {
        match self {
            Self::Owned(v) => v,
            Self::Shared(v) => v,
        }
    }
}

/// A sound waiting to be rendered and mixed in.
struct Job {
    t0: f64,
    pan: f64,
    gain: f64,
    render: Box<dyn FnOnce() -> Sound + Send>,
}

/// Queued sounds are rendered once there are this many…
const BATCH_JOBS: usize = 64;
/// … or this many samples (memory bound: 8 bytes each).
const BATCH_SAMPLES: usize = 8_000_000;

/// A stereo buffer plus the instruments that write into it.
pub struct Synth {
    /// Length of the music in seconds (the buffer has one more second for the tails).
    pub duration: f64,
    /// Samples per channel.
    pub n: usize,
    buffer: [Vec<f64>; 2],
    /// The random generator shared by every instrument, then by the reverb.
    pub rng: Generator,
    root: f64,
    /// Chords of the mode.
    pub progression: &'static [Chord],
    arpeggios: [[i32; 4]; 4],
    plucks: HashMap<(u64, u64), Arc<[f64]>>,
    bells: HashMap<u64, Arc<[f64]>>,
    pending: Vec<Job>,
    pending_samples: usize,
}

impl std::fmt::Debug for Synth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Synth")
            .field("duration", &self.duration)
            .field("n", &self.n)
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

impl Synth {
    /// `Synth(duration, root=…, major=…, seed=…)`.
    pub fn new(duration: f64, root: i32, major: bool, seed: u64) -> Self {
        let n = samples(duration) + SR;
        let m = i32::from(major);
        Self {
            duration,
            n,
            buffer: [vec![0.0; n], vec![0.0; n]],
            rng: Generator::new(seed),
            root: f64::from(root),
            progression: if major { MAJOR_PROGRESSION } else { MINOR_PROGRESSION },
            arpeggios: [[12, 15 + m, 19, 22 + 2 * m], [8, 12, 15, 19], [10, 15, 19, 22], [10, 14, 17, 21]],
            plucks: HashMap::new(),
            bells: HashMap::new(),
            pending: Vec::new(),
            pending_samples: 0,
        }
    }

    /// Frequency of a note given in semitones from the root.
    pub fn freq(&self, semitones: f64) -> f64 {
        midi_to_hz(self.root + semitones)
    }

    /// The finished buffer (left, right) and the generator, which the reverb uses next.
    pub fn finish(mut self) -> ([Vec<f64>; 2], Generator) {
        self.flush();
        (self.buffer, self.rng)
    }

    /// Where a sound of `len` samples starting at `t0` lands in the buffer, if anywhere.
    fn span(&self, t0: f64, len: usize) -> Option<(usize, usize)> {
        let i = (t0 * SRF).trunc();
        if i < 0.0 || i >= self.n as f64 {
            return None;
        }
        let i = i as usize;
        let n = len.min(self.n - i);
        (n > 0).then_some((i, n))
    }

    /// Mixes `sig` at time `t0` with constant-power panning (-1 left … 1 right), after every
    /// queued sound.
    pub fn add(&mut self, t0: f64, sig: &[f64], pan: f64, gain: f64) {
        self.flush();
        self.mix_in(t0, sig, pan, gain);
    }

    /// Queues a sound of `len` samples; `render` runs later, on any thread.
    fn queue(&mut self, t0: f64, len: usize, pan: f64, gain: f64, render: impl FnOnce() -> Sound + Send + 'static) {
        if self.span(t0, len).is_none() {
            return; // never heard: not even rendered
        }
        self.pending.push(Job { t0, pan, gain, render: Box::new(render) });
        self.pending_samples += len;
        if self.pending.len() >= BATCH_JOBS || self.pending_samples >= BATCH_SAMPLES {
            self.flush();
        }
    }

    /// Renders the queued sounds in parallel, then mixes them in, in the order they were played.
    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let jobs = std::mem::take(&mut self.pending);
        self.pending_samples = 0;
        let rendered: Vec<(f64, f64, f64, Sound)> =
            jobs.into_par_iter().map(|j| (j.t0, j.pan, j.gain, (j.render)())).collect();
        for (t0, pan, gain, sig) in rendered {
            self.mix_in(t0, &sig, pan, gain);
        }
    }

    fn mix_in(&mut self, t0: f64, sig: &[f64], pan: f64, gain: f64) {
        let Some((i, n)) = self.span(t0, sig.len()) else { return };
        let angle = (pan + 1.0) * PI / 4.0;
        let left = angle.cos() * gain * SQRT_2;
        let right = angle.sin() * gain * SQRT_2;
        let [l, r] = &mut self.buffer;
        for ((dl, dr), &s) in l[i..i + n].iter_mut().zip(&mut r[i..i + n]).zip(&sig[..n]) {
            *dl += s * left;
            *dr += s * right;
        }
    }

    // ---- instruments ---------------------------------------------------------------------

    /// Detuned saw chord, low-passed, spread across the stereo field.
    #[allow(clippy::too_many_arguments)]
    pub fn pad(&mut self, t0: f64, t1: f64, notes: &[i32], amp: f64, cutoff: f64, attack: f64, release: f64) {
        let n = samples(t1 - t0);
        if t1 - t0 <= 0.0 || n <= SR / 10 {
            return;
        }
        let env: Arc<[f64]> = envelope(n, attack, release).into();
        for (k, &m) in notes.iter().enumerate() {
            let f = self.freq(f64::from(m));
            let phase = self.rng.random();
            let pan = (k as f64 / (notes.len().saturating_sub(1).max(1)) as f64 - 0.5) * 1.2;
            let env = Arc::clone(&env);
            self.queue(t0, n, pan, amp, move || {
                let saw: Vec<f64> = (0..n)
                    .map(|j| {
                        let tp = j as f64 / SRF + phase;
                        // `x % 1` of numpy is fmod; for a finite x it equals x - trunc(x), exactly
                        let s = |d: f64| 2.0 * (f * (1.0 + d) * tp).fract() - 1.0;
                        (s(-0.006) + s(0.0) + s(0.007)) / 3.0
                    })
                    .collect();
                let mut sig = with_fft(|fft| fft.lowpass(&saw, cutoff));
                for (v, e) in sig.iter_mut().zip(env.iter()) {
                    *v *= e;
                }
                Sound::Owned(sig)
            });
        }
    }

    /// A plucked string, cached per pitch.
    pub fn pluck(&mut self, t0: f64, m: f64, amp: f64, decay_s: f64, pan: f64) {
        let freq = round4(self.freq(m));
        let sig = Arc::clone(self.plucks.entry((freq.to_bits(), decay_s.to_bits())).or_insert_with(|| {
            let n = samples(1.6);
            let t = times(n, SRF);
            let env = envelope(n, 0.003, 0.05);
            t.iter()
                .zip(&env)
                .map(|(&t, e)| {
                    let s = (TAU * freq * t).sin()
                        + 0.35 * (4.0 * PI * freq * t).sin()
                        + 0.12 * (6.0 * PI * freq * t).sin();
                    s * (-t / decay_s).exp() * e
                })
                .collect()
        }));
        self.queue(t0, sig.len(), pan, amp, move || Sound::Shared(sig));
    }

    /// A bell (four inharmonic partials), cached per pitch.
    pub fn bell(&mut self, t0: f64, m: f64, amp: f64, pan: f64) {
        let freq = round4(self.freq(m));
        let sig = Arc::clone(self.bells.entry(freq.to_bits()).or_insert_with(|| {
            const PARTIALS: [(f64, f64, f64); 4] =
                [(1.0, 1.0, 1.2), (2.76, 0.5, 0.5), (5.4, 0.25, 0.25), (8.9, 0.1, 0.12)];
            let n = samples(3.0);
            let t = times(n, SRF);
            let env = envelope(n, 0.002, 0.1);
            t.iter()
                .zip(&env)
                .map(|(&t, e)| {
                    let mut s = 0.0;
                    for (k, &(h, g, d)) in PARTIALS.iter().enumerate() {
                        let p = g * (TAU * freq * h * t).sin() * (-t / d).exp();
                        // Python's sum() starts from 0: the first term is taken as is
                        s = if k == 0 { p } else { s + p };
                    }
                    s * e
                })
                .collect()
        }));
        self.queue(t0, sig.len(), pan, amp, move || Sound::Shared(sig));
    }

    /// Sub-bass sine under a block.
    pub fn sub(&mut self, t0: f64, t1: f64, m: f64, amp: f64) {
        let n = samples(t1 - t0);
        if t1 - t0 <= 0.0 || n == 0 {
            return;
        }
        let w = TAU * self.freq(m);
        self.queue(t0, n, 0.0, amp, move || {
            let env = envelope(n, 2.0, 2.0);
            Sound::Owned(times(n, SRF).iter().zip(&env).map(|(&t, e)| (w * t).sin() * e).collect())
        });
    }

    /// Noise sweep opening from dark to bright.
    pub fn riser(&mut self, t0: f64, t1: f64, amp: f64) {
        let n = samples(t1 - t0);
        if t1 - t0 <= 0.0 || n == 0 {
            return;
        }
        let x = self.rng.standard_normal_vec(n);
        self.queue(t0, n, 0.0, amp, move || {
            let k = linspace(0.0, 1.0, n);
            let (dark, bright) = with_fft(|fft| (fft.lowpass(&x, 400.0), fft.lowpass(&x, 6000.0)));
            let env = envelope(n, 0.1, 0.05);
            Sound::Owned(
                (0..n).map(|j| (dark[j] * (1.0 - k[j]) + bright[j] * k[j]) * k[j].powf(2.5) * env[j]).collect(),
            )
        });
    }

    /// Cinematic impact: falling sine plus a filtered noise burst.
    pub fn boom(&mut self, t0: f64, amp: f64) {
        let n = samples(3.0);
        let noise = self.rng.standard_normal_vec(n);
        self.queue(t0, n, 0.0, amp, move || {
            let t = times(n, SRF);
            let mut acc = 0.0;
            let phase: Vec<f64> = decay(&t, 6.0)
                .map(|e| {
                    acc += 30.0 + 70.0 * e;
                    TAU * acc / SRF
                })
                .collect();
            let noise = with_fft(|fft| fft.lowpass(&noise, 900.0));
            Sound::Owned(
                (0..n)
                    .map(|j| {
                        let tj = t[j];
                        phase[j].sin() * (-tj * 1.4).exp() + noise[j] * (-tj * 5.0).exp() * 0.5
                    })
                    .collect(),
            )
        });
    }

    /// Kick drum: a fast pitch drop.
    pub fn kick(&mut self, t0: f64, amp: f64) {
        let n = samples(0.25);
        self.queue(t0, n, 0.0, amp, move || {
            Sound::Owned(
                times(n, SRF)
                    .iter()
                    .map(|&t| (TAU * (45.0 + 40.0 * (-t * 30.0).exp()) * t).sin() * (-t * 14.0).exp())
                    .collect(),
            )
        });
    }

    /// Short metallic tick.
    pub fn tick(&mut self, t0: f64, freq: f64, amp: f64, pan: f64) {
        let n = samples(0.4);
        let w = TAU * freq;
        self.queue(t0, n, pan, amp, move || {
            Sound::Owned(times(n, SRF).iter().map(|&t| (w * t).sin() * (-t * 18.0).exp() * 0.4).collect())
        });
    }

    /// 16th-note arpeggio over the chords; `density + growth * k` is the probability of each note.
    #[allow(clippy::too_many_arguments)]
    pub fn arpeggio(&mut self, t0: f64, t1: f64, bpm: f64, amp: f64, density: f64, growth: f64) {
        let step = 60.0 / bpm / 4.0;
        let span = (t1 - t0).max(1e-6);
        for (i, t) in arange(t0, t1, step).into_iter().enumerate() {
            let k = (t - t0) / span;
            let chord = self.arpeggios[(k * 4.0) as usize % 4];
            if self.rng.random() < density + growth * k {
                let fade = 1.0f64.min((t - t0) / 1.5).min((t1 - t) / 1.5);
                let octave = if (i / chord.len()) % 2 == 1 { 12 } else { 0 };
                let note = f64::from(chord[i % chord.len()] + octave);
                let pan = (i as f64 * 1.3).sin() * 0.5;
                self.pluck(t, note, amp * fade.max(0.0), 0.3, pan);
            }
        }
    }

    /// One pad per bar, cycling through the chords, overlapping by 2 s.
    #[allow(clippy::too_many_arguments)]
    pub fn progression_pads(
        &mut self,
        t0: f64,
        t1: f64,
        bar: f64,
        chords: Option<&'static [Chord]>,
        amp: f64,
        cutoff: f64,
        attack: f64,
        release: f64,
    ) {
        let chords = chords.unwrap_or(self.progression);
        let (mut t, mut i) = (t0, 0);
        while t < t1 - 0.5 {
            let end = t1.min(t + bar);
            self.pad(t, end + 2.0, chords[i % chords.len()], amp, cutoff, attack, release);
            t = end;
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_shape() {
        let e = envelope(10, 2.0 / SRF, 3.0 / SRF);
        assert_eq!(e, [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.25, 0.0]);
        assert_eq!(envelope(3, 1.0, 1.0), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn add_pans_with_constant_power() {
        let mut s = Synth::new(0.0, 50, false, 7);
        s.add(0.0, &[1.0], -1.0, 1.0);
        s.add(-1.0, &[1.0], 0.0, 1.0);
        s.add(10.0, &[1.0], 0.0, 1.0);
        let (buffer, _) = s.finish();
        assert!((buffer[0][0] - SQRT_2).abs() < 1e-15 && buffer[1][0].abs() < 1e-15);
        assert_eq!(buffer[0].iter().filter(|v| **v != 0.0).count(), 1);
        assert!(buffer[1].iter().all(|v| v.abs() < 1e-15));
    }
}

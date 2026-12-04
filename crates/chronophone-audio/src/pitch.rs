//! Voice consistency check: every clip should be spoken by the same voice (port of `pitch.py`).
//!
//! A clip whose median pitch is more than ~30 % away from the others is almost certainly a
//! different speaker (what Fish Audio does when no fixed voice is given).

use std::path::PathBuf;

use chronophone_core::Result;

use crate::SR;
use crate::fft::Fft;
use crate::mix::read_pcm;
use crate::np::{median, nanmedian};

const FRAME: usize = 2048;
const HOP: usize = 1024;

/// Median fundamental frequency (Hz) by autocorrelation over voiced frames; NaN if none.
pub fn median_f0(x: &[f64], rate: usize) -> f64 {
    if x.len() <= FRAME {
        // numpy: no frame at all (np.stack of nothing fails for exactly one frame's length)
        return f64::NAN;
    }
    let mut fft = Fft::new();
    let (lo, hi) = (rate / 400, rate / 60);
    let mut f0 = Vec::new();
    // np.arange(0, len(x) - frame, hop)
    for start in (0..x.len() - FRAME).step_by(HOP) {
        let frame = &x[start..start + FRAME];
        let rms = (frame.iter().map(|v| v * v).sum::<f64>() / FRAME as f64).sqrt();
        if rms < 0.02 {
            continue;
        }
        // batched autocorrelation through the FFT (Wiener-Khinchin)
        let power: Vec<_> = fft
            .rfft(frame, 2 * FRAME)
            .iter()
            .map(|c| {
                let a = c.re.hypot(c.im);
                realfft::num_complex::Complex::new(a * a, 0.0)
            })
            .collect();
        let ac = fft.irfft(power, 2 * FRAME);
        // np.argmax: the first maximum
        let mut best = lo;
        for k in lo..hi.min(FRAME) {
            if ac[k] > ac[best] {
                best = k;
            }
        }
        if ac[best] > 0.3 * ac[0] {
            f0.push(rate as f64 / best as f64);
        }
    }
    median(&mut f0)
}

/// Result of [`check`].
#[derive(Debug, Clone)]
pub struct VoiceCheck {
    /// Each clip's median f0, in the order given.
    pub f0: Vec<(PathBuf, f64)>,
    /// Median of the medians.
    pub reference: f64,
    /// Clips more than `tolerance` away from the reference.
    pub suspicious: Vec<PathBuf>,
}

/// Each clip's median f0, the reference (median of medians) and the suspicious clips.
pub fn check(paths: &[PathBuf], tolerance: f64) -> Result<VoiceCheck> {
    let mut f0: Vec<(PathBuf, f64)> = Vec::new();
    for p in paths {
        let v = median_f0(&read_pcm(p)?, SR);
        // a dict keyed by path: a repeated path keeps its first place
        if let Some(slot) = f0.iter_mut().find(|(q, _)| q == p) {
            slot.1 = v;
        } else {
            f0.push((p.clone(), v));
        }
    }
    let values: Vec<f64> = f0.iter().map(|(_, v)| *v).collect();
    let reference = nanmedian(&values);
    let suspicious = f0
        .iter()
        .filter(|(_, v)| !v.is_nan() && (v - reference).abs() / reference > tolerance)
        .map(|(p, _)| p.clone())
        .collect();
    Ok(VoiceCheck { f0, reference, suspicious })
}

/// The report lines of `voicecheck`, as the Python package printed them.
pub fn report(result: &VoiceCheck) -> Vec<String> {
    use crate::np::{fixed, left};
    let mut lines: Vec<String> = result
        .f0
        .iter()
        .map(|(p, v)| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let flag = if result.suspicious.contains(p) { "  <-- autre voix ?" } else { "" };
            format!("{} f0 médiane {} Hz{flag}", left(&name, 24), fixed(*v, 6, 1))
        })
        .collect();
    let status = if result.suspicious.is_empty() {
        "OK".to_owned()
    } else {
        format!("{} clip(s) suspect(s) : chronophone tts <projet> --only <id>", result.suspicious.len())
    };
    lines.push(format!("référence {} Hz — {status}", fixed(result.reference, 0, 1)));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(f: f64, seconds: f64) -> Vec<f64> {
        let n = (seconds * SR as f64) as usize;
        (0..n)
            .map(|i| {
                let t = i as f64 / SR as f64;
                0.3 * (std::f64::consts::TAU * f * t).sin() + 0.15 * (std::f64::consts::TAU * 2.0 * f * t).sin()
            })
            .collect()
    }

    #[test]
    fn finds_the_pitch_of_a_harmonic_tone() {
        let f0 = median_f0(&voice(150.0, 1.0), SR);
        assert!((f0 - 150.0).abs() < 2.0, "{f0}");
        assert!(median_f0(&vec![0.0; 10_000], SR).is_nan());
        assert!(median_f0(&[0.1; 100], SR).is_nan());
    }
}

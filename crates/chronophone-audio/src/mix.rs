//! Reverb, voice track, side-chain ducking, fades, WAV files and the level report
//! (port of `mix.py`; the EBU R128 normalisation by ffmpeg is in [`crate::step`]).

use std::path::Path;

use chronophone_core::{Error, Result};
use realfft::num_complex::Complex;

use crate::np::{abs_max, linspace, percentile};
use crate::rng::Generator;
use crate::timeline::Timeline;
use crate::{SR, SRF};

/// Two channels of equal length.
pub type Stereo = [Vec<f64>; 2];

/// FFT size of the overlap-add convolution: blocks of `CONV_FFT - irn + 1` samples.
const CONV_FFT: usize = 1 << 18;

/// The first `x.len()` samples of the linear convolution `x * ir`, by overlap-add.
///
/// numpy computes it with one FFT of the next power of two above `n + irn` (2²³ samples for a
/// 100 s video); the blocks give the same convolution to within rounding, use the cache better
/// and run in parallel.
pub fn convolve(x: &[f64], ir: &[f64]) -> Vec<f64> {
    use rayon::prelude::*;
    let n = x.len();
    if n == 0 || ir.is_empty() {
        return vec![0.0; n];
    }
    let size = CONV_FFT.max((2 * ir.len()).next_power_of_two());
    let block = size - ir.len() + 1;
    let h = crate::fft::with_fft(|fft| fft.rfft(ir, size));
    let parts: Vec<(usize, Vec<f64>)> = (0..n.div_ceil(block))
        .into_par_iter()
        .map(|b| {
            let start = b * block;
            let chunk = &x[start..(start + block).min(n)];
            let y = crate::fft::with_fft(|fft| {
                let spectrum: Vec<Complex<f64>> = fft.rfft(chunk, size).iter().zip(&h).map(|(a, b)| a * b).collect();
                fft.irfft(spectrum, size)
            });
            (start, y)
        })
        .collect();
    let mut out = vec![0.0; n];
    for (start, y) in parts {
        let m = y.len().min(n - start);
        for (o, v) in out[start..start + m].iter_mut().zip(&y) {
            *o += v;
        }
    }
    out
}

/// FFT convolution with decaying noise, a different impulse per channel for width; the result is
/// normalised to a peak of 1. The impulses are drawn from `rng` left then right, as numpy does.
pub fn reverb(buffer: &Stereo, rng: &mut Generator, seconds: f64, wet: f64) -> Stereo {
    let irn = (seconds * SRF) as usize;
    let predelay = (0.02 * SRF) as usize;
    let impulses: [Vec<f64>; 2] = std::array::from_fn(|_| {
        let mut ir: Vec<f64> = rng
            .standard_normal_vec(irn)
            .into_iter()
            .enumerate()
            .map(|(i, x)| x * ((-(i as f64)) / SRF * 2.2).exp())
            .collect();
        ir[..predelay.min(irn)].fill(0.0);
        ir
    });
    let wet_channel = |x: &Vec<f64>, ir: &Vec<f64>| -> Vec<f64> {
        let tail = convolve(x, ir);
        let tail_max = abs_max(&tail) + 1e-9;
        let dry_max = abs_max(x);
        x.iter().zip(&tail).map(|(&d, &t)| d + wet * t / tail_max * dry_max).collect()
    };
    let (left, right) = rayon::join(|| wet_channel(&buffer[0], &impulses[0]), || wet_channel(&buffer[1], &impulses[1]));
    let mut out: Stereo = [left, right];
    let peak = abs_max(&out[0]).max(abs_max(&out[1])) + 1e-9;
    for c in &mut out {
        for v in c.iter_mut() {
            *v /= peak;
        }
    }
    out
}

/// Raw PCM s16le mono to floats in [-1, 1).
pub fn read_pcm(path: &Path) -> Result<Vec<f64>> {
    let bytes = std::fs::read(path).map_err(|e| Error::msg(format!("{}: {e}", path.display())))?;
    Ok(pcm_to_f64(&bytes))
}

fn pcm_to_f64(bytes: &[u8]) -> Vec<f64> {
    bytes.as_chunks::<2>().0.iter().map(|b| f64::from(i16::from_le_bytes(*b)) / 32768.0).collect()
}

/// Places every clip at its segment's voice time, silent where there is no clip; normalised to
/// a peak of 1.
pub fn voice_track(timeline: &Timeline, voice_dir: &Path, n: usize) -> Result<Vec<f64>> {
    let mut track = vec![0.0; n];
    for s in &timeline.segments {
        let clip = voice_dir.join(format!("{}.pcm", s.id));
        let Some(voice) = s.voice else { continue };
        if !clip.exists() {
            continue;
        }
        let x = read_pcm(&clip)?;
        let i = (voice * SRF) as usize;
        if i >= n {
            continue;
        }
        let m = x.len().min(n - i);
        for (t, v) in track[i..i + m].iter_mut().zip(&x) {
            *t += v;
        }
    }
    let peak = abs_max(&track);
    if peak > 0.0 {
        for v in &mut track {
            *v /= peak;
        }
    }
    Ok(track)
}

/// Centred moving average via cumulative sums: O(n) whatever the width.
pub fn moving_average(x: &[f64], width: usize) -> Vec<f64> {
    let n = x.len();
    let mut c = Vec::with_capacity(n + 1);
    c.push(0.0);
    let mut acc = 0.0;
    for &v in x {
        acc += v;
        c.push(acc);
    }
    let mut out = vec![0.0; width / 2];
    if n + 1 > width {
        let w = width as f64;
        out.extend((0..=n - width).map(|j| (c[j + width] - c[j]) / w));
    }
    out.resize(n, 0.0);
    out
}

/// Gain curve that dips the music by up to `depth` where the voice is loud.
pub fn duck_gain(voice: &[f64], depth: f64) -> Vec<f64> {
    let abs: Vec<f64> = voice.iter().map(|v| v.abs()).collect();
    let env = moving_average(&abs, (0.25 * SRF) as usize);
    let mut active: Vec<f64> = env.iter().copied().filter(|&e| e > 1e-4).collect();
    if active.is_empty() {
        return vec![1.0; voice.len()];
    }
    let reference = percentile(&mut active, 90.0) + 1e-9;
    env.iter().map(|&e| 1.0 - depth * (e / reference).clamp(0.0, 1.0)).collect()
}

/// Linear fade to silence over the last `seconds`.
pub fn fade_out(x: &mut [f64], seconds: f64) {
    let n = ((seconds * SRF) as usize).min(x.len());
    let len = x.len();
    for (v, g) in x[len - n..].iter_mut().zip(linspace(1.0, 0.0, n)) {
        *v *= g;
    }
}

/// 16-bit stereo WAV, samples clipped to [-1, 1] and truncated (`astype("<i2")`).
pub fn write_wav(path: &Path, x: &Stereo, rate: u32) -> Result<()> {
    let err = |e: &dyn std::fmt::Display| Error::msg(format!("{}: {e}", path.display()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| err(&e))?;
    }
    let spec =
        hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| err(&e))?;
    {
        let mut samples = w.get_i16_writer((x[0].len() * 2) as u32);
        for (l, r) in x[0].iter().zip(&x[1]) {
            samples.write_sample(to_i16(*l));
            samples.write_sample(to_i16(*r));
        }
        samples.flush().map_err(|e| err(&e))?;
    }
    w.finalize().map_err(|e| err(&e))
}

fn to_i16(v: f64) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0) as i16
}

/// A 16-bit WAV file as channels of floats in [-1, 1), with its sample rate.
pub fn read_wav(path: &Path) -> Result<(Vec<Vec<f64>>, u32)> {
    let err = |e: &dyn std::fmt::Display| Error::msg(format!("{}: {e}", path.display()));
    let mut r = hound::WavReader::open(path).map_err(|e| err(&e))?;
    let spec = r.spec();
    let channels = usize::from(spec.channels.max(1));
    let mut out = vec![Vec::with_capacity(r.duration() as usize); channels];
    for (i, s) in r.samples::<i16>().enumerate() {
        out[i % channels].push(f64::from(s.map_err(|e| err(&e))?) / 32768.0);
    }
    Ok((out, spec.sample_rate))
}

/// Loudness in dB of the samples of every channel together; NaN when empty.
pub fn rms_db(channels: &[&[f64]]) -> f64 {
    let count: usize = channels.iter().map(|c| c.len()).sum();
    if count == 0 {
        return f64::NAN;
    }
    let sum: f64 = channels.iter().map(|c| pairwise_sum_sq(c)).sum();
    20.0 * ((sum / count as f64).sqrt() + 1e-9).log10()
}

/// Sum of squares by halves, as accurate as numpy's pairwise summation.
fn pairwise_sum_sq(x: &[f64]) -> f64 {
    if x.len() <= 128 {
        return x.iter().map(|v| v * v).sum();
    }
    let (a, b) = x.split_at(x.len() / 2);
    pairwise_sum_sq(a) + pairwise_sum_sq(b)
}

/// Voice against music alone, per narrated segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    /// Segment id.
    pub segment: String,
    /// Loudness while the voice speaks.
    pub voice_db: f64,
    /// Loudness of the music after the voice.
    pub music_db: f64,
}

/// `x[a:b]` for non-negative bounds, clipped like a Python slice.
fn slice(x: &[f64], a: f64, b: f64) -> &[f64] {
    let a = (a.trunc().max(0.0) as usize).min(x.len());
    let b = (b.trunc().max(0.0) as usize).min(x.len());
    if b > a { &x[a..b] } else { &[] }
}

/// Voice and music-alone loudness per segment, to check the balance without listening.
pub fn levels(mix: &[Vec<f64>], rate: u32, timeline: &Timeline) -> Vec<Level> {
    let rate = f64::from(rate);
    timeline
        .segments
        .iter()
        .filter_map(|s| {
            let v = s.voice?;
            let voice: Vec<&[f64]> =
                mix.iter().map(|c| slice(c, (v + 0.5) * rate, (v + 0.6f64.max(s.dur - 0.5)) * rate)).collect();
            let music: Vec<&[f64]> = mix.iter().map(|c| slice(c, (v + s.dur + 0.3) * rate, s.t1 * rate)).collect();
            Some(Level { segment: s.id.clone(), voice_db: rms_db(&voice), music_db: rms_db(&music) })
        })
        .collect()
}

/// Sample count of the output: `int(duration * SR)`.
pub fn output_len(duration: f64) -> usize {
    (duration * SRF) as usize
}

/// The sample rate of the synthesiser.
pub const RATE: u32 = SR as u32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_add_equals_direct_convolution() {
        let x: Vec<f64> = (0..600_000).map(|i| (f64::from(i) * 0.37).sin()).collect();
        let ir: Vec<f64> = (0..300).map(|i| 1.0 / f64::from(i + 1)).collect();
        let y = convolve(&x, &ir);
        for i in [0, 1, 299, 300, 262_000, 262_143, 262_144, 599_999] {
            let direct: f64 = (0..=i.min(299)).map(|k| x[i - k] * ir[k]).sum();
            assert!((y[i] - direct).abs() < 1e-9, "{i}: {} vs {direct}", y[i]);
        }
    }

    #[test]
    fn moving_average_is_centred() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(moving_average(&x, 3), [0.0, 2.0, 3.0, 4.0, 0.0]);
        assert_eq!(moving_average(&x, 4), [0.0, 0.0, 2.5, 3.5, 0.0]);
        assert_eq!(moving_average(&x, 10), [0.0; 5]);
    }

    #[test]
    fn fade_reaches_silence() {
        let mut x = vec![1.0; 10];
        fade_out(&mut x, 3.0 / SRF);
        assert_eq!(&x[6..], [1.0, 1.0, 0.5, 0.0]);
    }

    #[test]
    fn wav_round_trip_truncates_like_numpy() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a/b.wav");
        write_wav(&f, &[vec![0.5, -1.5, 0.99999], vec![-0.5, 2.0, 0.0]], 44_100).unwrap();
        let bytes = std::fs::read(&f).unwrap();
        assert_eq!(bytes.len(), 44 + 12);
        let (x, rate) = read_wav(&f).unwrap();
        assert_eq!(rate, 44_100);
        let back: Vec<i32> = x[0].iter().map(|v| (v * 32768.0) as i32).collect();
        assert_eq!(back, [16383, -32767, 32766]);
    }

    #[test]
    fn rms_of_empty_is_nan() {
        assert!(rms_db(&[&[], &[]]).is_nan());
        assert!((rms_db(&[&[1.0, -1.0]]) - 0.0).abs() < 1e-6);
    }
}

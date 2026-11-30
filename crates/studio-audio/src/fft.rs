//! Real FFTs with numpy's conventions (`np.fft.rfft`, `np.fft.irfft`), on `realfft`.
//!
//! numpy uses pocketfft; both are exact algorithms of the same transform, so results differ
//! only in their last bits. Plans are cached by length: the synthesiser filters many signals of
//! the same few lengths. Only short lengths are cached: a plan holds tables of its length, and the
//! lengths of whole tracks differ from one project to the next, so caching them grew each worker
//! thread by gigabytes over a long-lived process (the audio parity suite reached 12 GB).

use realfft::RealFftPlanner;
use realfft::num_complex::Complex;

use crate::SR;

/// Complex spectrum of a real signal: `n / 2 + 1` bins.
pub type Spectrum = Vec<Complex<f64>>;

/// Longest transform whose plan is kept (2¹⁸ samples, about 6 s at 44.1 kHz).
const CACHED_MAX: usize = 1 << 18;

/// FFT plans, reused across calls.
pub struct Fft {
    planner: RealFftPlanner<f64>,
}

impl std::fmt::Debug for Fft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fft").finish_non_exhaustive()
    }
}

impl Default for Fft {
    fn default() -> Self {
        Self::new()
    }
}

thread_local! {
    static PLANS: std::cell::RefCell<Fft> = std::cell::RefCell::new(Fft::new());
}

/// Runs `f` with this thread's FFT plans (each worker thread keeps its own).
pub fn with_fft<R>(f: impl FnOnce(&mut Fft) -> R) -> R {
    PLANS.with(|p| f(&mut p.borrow_mut()))
}

impl Fft {
    /// No plan yet.
    pub fn new() -> Self {
        Self { planner: RealFftPlanner::new() }
    }

    /// `np.fft.rfft(x, size)`: `x` zero-padded (or cut) to `size` samples.
    pub fn rfft(&mut self, x: &[f64], size: usize) -> Spectrum {
        let plan = if size <= CACHED_MAX {
            self.planner.plan_fft_forward(size)
        } else {
            RealFftPlanner::new().plan_fft_forward(size)
        };
        let mut input = plan.make_input_vec();
        let m = x.len().min(size);
        input[..m].copy_from_slice(&x[..m]);
        let mut out = plan.make_output_vec();
        plan.process(&mut input, &mut out).expect("buffer sizes come from the plan");
        out
    }

    /// `np.fft.irfft(spectrum, size)`: the real signal of `size` samples, scaled by `1 / size`.
    /// The imaginary parts of the DC and Nyquist bins are ignored, as pocketfft ignores them.
    pub fn irfft(&mut self, mut spectrum: Spectrum, size: usize) -> Vec<f64> {
        let plan = if size <= CACHED_MAX {
            self.planner.plan_fft_inverse(size)
        } else {
            RealFftPlanner::new().plan_fft_inverse(size)
        };
        spectrum.resize(size / 2 + 1, Complex::new(0.0, 0.0));
        spectrum[0].im = 0.0;
        if size.is_multiple_of(2) {
            spectrum[size / 2].im = 0.0;
        }
        let mut out = plan.make_output_vec();
        plan.process(&mut spectrum, &mut out).expect("buffer sizes come from the plan");
        let scale = 1.0 / size as f64;
        for v in &mut out {
            *v *= scale;
        }
        out
    }

    /// `lowpass(x, cutoff)` of `synth.py`: the spectrum divided by `sqrt(1 + (f / cutoff)^4)`.
    pub fn lowpass(&mut self, x: &[f64], cutoff: f64) -> Vec<f64> {
        let n = x.len();
        if n == 0 {
            return Vec::new();
        }
        let mut spectrum = self.rfft(x, n);
        // np.fft.rfftfreq(n, 1 / SR): i * (1 / (n * d))
        let val = 1.0 / (n as f64 * (1.0 / SR as f64));
        for (i, c) in spectrum.iter_mut().enumerate() {
            let f = i as f64 * val;
            let h = (1.0 + (f / cutoff).powf(4.0)).sqrt();
            // numpy divides a complex by a real as by `h + 0j` (Smith's method): a product
            // with `1 / h`
            let scl = 1.0 / h;
            *c = Complex::new(c.re * scl, c.im * scl);
        }
        self.irfft(spectrum, n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut fft = Fft::new();
        let x: Vec<f64> = (0..1001).map(|i| f64::from(i).sin()).collect();
        let spectrum = fft.rfft(&x, 1001);
        let y = fft.irfft(spectrum, 1001);
        for (a, b) in x.iter().zip(&y) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    #[test]
    fn lowpass_keeps_dc_and_cuts_highs() {
        let mut fft = Fft::new();
        let n = 4410;
        let dc = vec![0.5; n];
        for v in fft.lowpass(&dc, 100.0) {
            assert!((v - 0.5).abs() < 1e-12);
        }
        let hi: Vec<f64> = (0..n).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
        let peak = fft.lowpass(&hi, 100.0).iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(peak < 1e-4, "{peak}");
    }
}

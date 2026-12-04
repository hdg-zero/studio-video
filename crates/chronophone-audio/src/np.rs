//! The few numpy and Python behaviours the audio code depends on, reproduced exactly.
//!
//! Each function names the numpy or Python expression it stands for. Exactness matters where a
//! value decides control flow (how many notes `arange` yields, which sample `int(t * SR)` is),
//! and is cheap elsewhere.

/// `np.arange(start, stop, step)` for floats: `ceil((stop - start) / step)` values, the second
/// one `start + step`, then `start + i * delta` with `delta = (start + step) - start`.
pub fn arange(start: f64, stop: f64, step: f64) -> Vec<f64> {
    let len = ((stop - start) / step).ceil();
    if len.is_nan() || len <= 0.0 {
        return Vec::new();
    }
    let len = len as usize;
    let mut out = Vec::with_capacity(len);
    out.push(start);
    if len > 1 {
        let second = start + step;
        out.push(second);
        let delta = second - start;
        out.extend((2..len).map(|i| start + i as f64 * delta));
    }
    out
}

/// `np.arange(n) / SR`: sample times.
pub fn times(n: usize, rate: f64) -> Vec<f64> {
    (0..n).map(|i| i as f64 / rate).collect()
}

/// `np.linspace(start, stop, n)`: `i * step + start`, the last value forced to `stop`.
pub fn linspace(start: f64, stop: f64, n: usize) -> Vec<f64> {
    match n {
        0 => Vec::new(),
        1 => vec![start],
        _ => {
            let step = (stop - start) / (n - 1) as f64;
            let mut out: Vec<f64> = (0..n).map(|i| i as f64 * step + start).collect();
            out[n - 1] = stop;
            out
        }
    }
}

/// `np.percentile(x, q)` (method "linear"); `x` is reordered. NaN for an empty slice.
pub fn percentile(x: &mut [f64], q: f64) -> f64 {
    let n = x.len();
    if n == 0 {
        return f64::NAN;
    }
    let virtual_index = (n - 1) as f64 * (q / 100.0);
    if virtual_index >= (n - 1) as f64 {
        return select(x, n - 1);
    }
    let previous = virtual_index.floor();
    let i = previous as usize;
    let gamma = virtual_index - previous;
    let a = select(x, i);
    let b = x[i + 1..].iter().copied().fold(f64::INFINITY, f64::min);
    lerp(a, b, gamma)
}

/// numpy's `_lerp`: from the nearer end, so that `gamma = 1` gives `b` exactly.
fn lerp(a: f64, b: f64, gamma: f64) -> f64 {
    let diff = b - a;
    if gamma >= 0.5 { b - diff * (1.0 - gamma) } else { a + diff * gamma }
}

/// The `k`-th smallest value; `x` is partitioned around it (no NaN expected).
fn select(x: &mut [f64], k: usize) -> f64 {
    *x.select_nth_unstable_by(k, f64::total_cmp).1
}

/// `np.median(x)`; `x` is reordered. NaN for an empty slice.
pub fn median(x: &mut [f64]) -> f64 {
    let n = x.len();
    if n == 0 {
        return f64::NAN;
    }
    let hi = select(x, n / 2);
    if n % 2 == 1 {
        return hi;
    }
    let lo = x[..n / 2].iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // np.mean of the two middle values; not f64::midpoint, which rounds differently
    #[allow(clippy::manual_midpoint)]
    let m = (lo + hi) / 2.0;
    m
}

/// `np.nanmedian(x)`: the median of the values that are not NaN.
pub fn nanmedian(x: &[f64]) -> f64 {
    let mut v: Vec<f64> = x.iter().copied().filter(|v| !v.is_nan()).collect();
    median(&mut v)
}

/// `max(abs(x))`, NaN-propagating like `np.abs(x).max()`; 0 for an empty slice is never
/// needed (numpy raises), so it returns 0.
pub fn abs_max(x: &[f64]) -> f64 {
    let mut m = 0.0f64;
    for &v in x {
        let a = v.abs();
        if a.is_nan() {
            return f64::NAN;
        }
        if a > m {
            m = a;
        }
    }
    m
}

/// Python's `round(x, 4)`: correctly rounded to 4 decimals (ties to even on the exact value).
pub fn round4(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.4}").parse().unwrap_or(x)
}

/// Python's `f"{x:{width}.{prec}f}"`: fixed point, right-aligned; `nan`, `inf` as Python spells them.
pub fn fixed(x: f64, width: usize, prec: usize) -> String {
    let s = if x.is_nan() {
        "nan".to_owned()
    } else if x.is_infinite() {
        if x > 0.0 { "inf".to_owned() } else { "-inf".to_owned() }
    } else {
        format!("{x:.prec$}")
    };
    format!("{s:>width$}")
}

/// Python's `f"{s:{width}s}"`: left-aligned, padded to `width` code points.
pub fn left(s: &str, width: usize) -> String {
    format!("{s:<width$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arange_matches_numpy() {
        assert_eq!(arange(0.0, 1.0, 0.25), [0.0, 0.25, 0.5, 0.75]);
        assert_eq!(arange(1.0, 1.0, 0.1), [] as [f64; 0]);
        assert_eq!(arange(2.0, 1.0, 0.1), [] as [f64; 0]);
        // np.arange(0.1, 0.4, 0.1) has 4 values: (0.4 - 0.1) / 0.1 == 3.0000000000000004
        assert_eq!(arange(0.1, 0.4, 0.1).len(), 4);
        // np.arange(1, 1.3, 0.1)[-1] == 1.3000000000000003
        assert_eq!(arange(1.0, 1.3, 0.1)[3], 1.300_000_000_000_000_3);
    }

    #[test]
    fn linspace_matches_numpy() {
        assert_eq!(linspace(0.0, 1.0, 5), [0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(linspace(1.0, 0.0, 3), [1.0, 0.5, 0.0]);
        assert_eq!(linspace(1.0, 0.0, 1), [1.0]);
        assert_eq!(linspace(0.0, 1.0, 0), [] as [f64; 0]);
    }

    #[test]
    fn percentile_and_median_match_numpy() {
        // np.percentile([1, 2, 3, 4, 10], 90) == 7.6, np.percentile(np.arange(11.), 90) == 9.0
        assert_eq!(percentile(&mut [10.0, 2.0, 4.0, 1.0, 3.0], 90.0), 7.600_000_000_000_000_5);
        let mut v: Vec<f64> = (0..11).map(f64::from).rev().collect();
        assert_eq!(percentile(&mut v, 90.0), 9.0);
        assert_eq!(percentile(&mut [5.0], 90.0), 5.0);
        assert!(percentile(&mut [], 90.0).is_nan());
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(nanmedian(&[f64::NAN, 1.0, 5.0]), 3.0);
        assert!(nanmedian(&[f64::NAN]).is_nan());
    }

    #[test]
    fn python_formatting() {
        assert_eq!(fixed(1.25, 6, 1), "   1.2");
        assert_eq!(fixed(-19.04, 6, 1), " -19.0");
        assert_eq!(fixed(f64::NAN, 6, 1), "   nan");
        assert_eq!(fixed(f64::NEG_INFINITY, 6, 1), "  -inf");
        assert_eq!(fixed(3.0, 7, 2), "   3.00");
        assert_eq!(left("calm", 10), "calm      ");
        assert_eq!(left("très-long-nom", 4), "très-long-nom");
        assert_eq!(round4(146.832_383_958_703_8), 146.8324);
    }
}

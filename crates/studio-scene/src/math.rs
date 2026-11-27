//! Pure numeric helpers shared by every scene (port of `math.ts`).
//!
//! Scenes are pure functions of time (frames are rendered out of order by parallel workers), so
//! randomness always comes from a seeded generator. [`create_rng`], [`hash_string`] and
//! [`random_table`] repeat the 32-bit operations of the TypeScript studio exactly: a scene draws
//! the same numbers as before its port.

/// Clamps `x` to `[min, max]` (`Math.min(max, Math.max(min, x))`).
pub fn clamp(x: f64, min: f64, max: f64) -> f64 {
    js_min(max, js_max(min, x))
}

/// [`clamp`] to `[0, 1]`.
pub fn clamp01(x: f64) -> f64 {
    clamp(x, 0.0, 1.0)
}

/// `Math.max` of two numbers (NaN wins, as in JavaScript).
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        // Math.max(-0, 0) is 0
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

/// `Math.min` of two numbers.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

/// Linear interpolation from `a` to `b`.
pub fn lerp(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}

/// Hermite smoothstep: 0 before `a`, 1 after `b`, smooth in between; `a > b` gives a
/// decreasing ramp.
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let k = clamp01((x - a) / (b - a));
    k * k * (3.0 - 2.0 * k)
}

/// 32-bit FNV-1a hash of a string's UTF-16 code units (`charCodeAt`).
pub fn hash_string(text: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for unit in text.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// A seed: a number (`seed >>> 0`) or a string (hashed).
#[derive(Debug, Clone, Copy)]
pub enum Seed<'a> {
    /// A number, reduced to 32 bits as JavaScript's `>>> 0` does.
    Number(f64),
    /// A string, hashed with [`hash_string`].
    Text(&'a str),
}

impl Seed<'_> {
    /// The 32-bit start state.
    fn state(self) -> u32 {
        match self {
            Seed::Number(n) => to_uint32(n),
            Seed::Text(t) => hash_string(t),
        }
    }
}

/// JavaScript's `ToUint32` (`x >>> 0`).
pub fn to_uint32(x: f64) -> u32 {
    if !x.is_finite() {
        return 0;
    }
    let t = x.trunc();
    (t.rem_euclid(4_294_967_296.0)) as u32
}

/// Mulberry32: floats in `[0, 1)`, the same sequence on every machine.
#[derive(Debug, Clone)]
pub struct Rng {
    s: u32,
}

impl Rng {
    /// Next value in `[0, 1)`.
    #[allow(clippy::should_implement_trait, reason = "the runtime's name: `rng.next()`")]
    pub fn next(&mut self) -> f64 {
        self.s = self.s.wrapping_add(0x6d2b_79f5);
        let mut t = self.s;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 0x3d));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// `createRng(seed)` with a string seed.
pub fn create_rng(seed: &str) -> Rng {
    Rng { s: Seed::Text(seed).state() }
}

/// `createRng(seed)` with a numeric seed.
pub fn create_rng_n(seed: f64) -> Rng {
    Rng { s: Seed::Number(seed).state() }
}

/// `n` precomputed random values in `[0, 1)`, stored as 32-bit floats (`Float32Array`), read
/// with wrapping indices.
#[derive(Debug, Clone)]
pub struct RandomTable {
    values: Vec<f32>,
}

impl RandomTable {
    /// `table(i)`; indices wrap around, negative ones too.
    pub fn get(&self, i: i64) -> f64 {
        let n = self.values.len() as i64;
        f64::from(self.values[i.rem_euclid(n) as usize])
    }
}

/// `randomTable(n, seed)` with a string seed.
pub fn random_table(n: usize, seed: &str) -> RandomTable {
    let mut rng = create_rng(seed);
    RandomTable { values: (0..n).map(|_| rng.next() as f32).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javascript_semantics() {
        assert_eq!(to_uint32(-1.0), 4_294_967_295);
        assert_eq!(to_uint32(4_294_967_297.5), 1);
        assert_eq!(smooth(0.0, 1.0, 0.5), 0.5);
        assert_eq!(smooth(1.0, 0.0, 0.25), 0.84375);
        assert!(clamp(f64::NAN, 0.0, 1.0).is_nan());
    }
}

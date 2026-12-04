//! numpy's default generator, bit for bit: `np.random.default_rng(seed)`.
//!
//! The soundtrack draws its random phases, notes and noise from it, so the same seed gives the
//! same music as the TypeScript studio's numpy engine. Three pieces are ported from numpy 2.x
//! (BSD-3-Clause, © NumPy Developers):
//!
//! - `SeedSequence` (`numpy/random/bit_generator.pyx`), which turns the seed into the state;
//! - `PCG64` (`numpy/random/src/pcg64`), the 128-bit XSL-RR generator;
//! - `random()` and `standard_normal()` (`numpy/random/src/distributions/distributions.c`),
//!   the latter by the 256-layer ziggurat of [`crate::ziggurat`].

use crate::ziggurat::{FI, KI, NOR_INV_R, NOR_R, WI};

const INIT_A: u32 = 0x43b0_d7e5;
const MULT_A: u32 = 0x931e_8875;
const INIT_B: u32 = 0x8b51_f9dd;
const MULT_B: u32 = 0x58f3_8ded;
const MIX_MULT_L: u32 = 0xca01_f9dd;
const MIX_MULT_R: u32 = 0x4973_f715;
const XSHIFT: u32 = 16;
const POOL_SIZE: usize = 4;

/// `PCG_DEFAULT_MULTIPLIER_128`.
const PCG_MULT: u128 = 0x2360_ED05_1FC6_5DA4_4385_DF64_9FCC_F645;

/// The 32-bit words of a non-negative seed, least significant first (`_int_to_uint32_array`).
fn seed_words(seed: u64) -> Vec<u32> {
    if seed == 0 {
        return vec![0];
    }
    let mut words = Vec::new();
    let mut n = seed;
    while n > 0 {
        words.push((n & 0xffff_ffff) as u32);
        n >>= 32;
    }
    words
}

/// The entropy pool of `SeedSequence(seed)` (no spawn key).
fn seed_pool(seed: u64) -> [u32; POOL_SIZE] {
    let entropy = seed_words(seed);
    let mut hash_const = INIT_A;
    let mut hashmix = |mut value: u32| {
        value ^= hash_const;
        hash_const = hash_const.wrapping_mul(MULT_A);
        value = value.wrapping_mul(hash_const);
        value ^ (value >> XSHIFT)
    };
    let mix = |x: u32, y: u32| {
        let r = MIX_MULT_L.wrapping_mul(x).wrapping_sub(MIX_MULT_R.wrapping_mul(y));
        r ^ (r >> XSHIFT)
    };
    let mut pool = [0u32; POOL_SIZE];
    for (i, slot) in pool.iter_mut().enumerate() {
        *slot = hashmix(entropy.get(i).copied().unwrap_or(0));
    }
    for src in 0..POOL_SIZE {
        for dst in 0..POOL_SIZE {
            if src != dst {
                let h = hashmix(pool[src]);
                pool[dst] = mix(pool[dst], h);
            }
        }
    }
    for &word in entropy.iter().skip(POOL_SIZE) {
        for slot in &mut pool {
            let h = hashmix(word);
            *slot = mix(*slot, h);
        }
    }
    pool
}

/// `SeedSequence(seed).generate_state(4, np.uint64)`.
fn generate_state(seed: u64) -> [u64; 4] {
    let pool = seed_pool(seed);
    let mut hash_const = INIT_B;
    let mut words = [0u32; 8];
    for (i, w) in words.iter_mut().enumerate() {
        let mut v = pool[i % POOL_SIZE] ^ hash_const;
        hash_const = hash_const.wrapping_mul(MULT_B);
        v = v.wrapping_mul(hash_const);
        *w = v ^ (v >> XSHIFT);
    }
    // the uint32 words are viewed as little-endian uint64
    std::array::from_fn(|k| u64::from(words[2 * k]) | (u64::from(words[2 * k + 1]) << 32))
}

/// `np.random.Generator(PCG64(seed))`: the generator `np.random.default_rng(seed)` returns.
#[derive(Debug, Clone)]
pub struct Generator {
    state: u128,
    inc: u128,
}

impl Generator {
    /// `np.random.default_rng(seed)`. numpy refuses negative seeds; so does the caller
    /// (the type makes it impossible here).
    pub fn new(seed: u64) -> Self {
        let s = generate_state(seed);
        let initstate = (u128::from(s[0]) << 64) | u128::from(s[1]);
        let initseq = (u128::from(s[2]) << 64) | u128::from(s[3]);
        let mut g = Self { state: 0, inc: (initseq << 1) | 1 };
        g.step();
        g.state = g.state.wrapping_add(initstate);
        g.step();
        g
    }

    fn step(&mut self) {
        self.state = self.state.wrapping_mul(PCG_MULT).wrapping_add(self.inc);
    }

    /// Next raw 64-bit output (step, then XSL-RR of the new state).
    pub fn next_u64(&mut self) -> u64 {
        self.step();
        let s = self.state;
        let xored = ((s >> 64) as u64) ^ (s as u64);
        xored.rotate_right((s >> 122) as u32)
    }

    /// `rng.random()`: uniform in [0, 1) with 53 random bits.
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    /// `rng.standard_normal()`, by numpy's ziggurat.
    pub fn standard_normal(&mut self) -> f64 {
        loop {
            let mut r = self.next_u64();
            let idx = (r & 0xff) as usize;
            r >>= 8;
            let negative = r & 1 == 1;
            let rabs = (r >> 1) & 0x000f_ffff_ffff_ffff;
            let mut x = rabs as f64 * WI[idx];
            if negative {
                x = -x;
            }
            if rabs < KI[idx] {
                return x; // 99.3 % of draws
            }
            if idx == 0 {
                loop {
                    // 1 - U avoids log(0) (numpy GH 13361)
                    let xx = -NOR_INV_R * (-self.random()).ln_1p();
                    let yy = -(-self.random()).ln_1p();
                    if yy + yy > xx * xx {
                        return if (rabs >> 8) & 1 == 1 { -(NOR_R + xx) } else { NOR_R + xx };
                    }
                }
            }
            // Rust never contracts `a * b + c` into a fused multiply-add: same rounding as C
            if ((FI[idx - 1] - FI[idx]) * self.random() + FI[idx]) < (-0.5 * x * x).exp() {
                return x;
            }
        }
    }

    /// `rng.standard_normal(n)`.
    pub fn standard_normal_vec(&mut self, n: usize) -> Vec<f64> {
        (0..n).map(|_| self.standard_normal()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_words_split_large_seeds() {
        assert_eq!(seed_words(0), [0]);
        assert_eq!(seed_words(7), [7]);
        assert_eq!(seed_words(1 << 40), [0, 256]);
    }

    #[test]
    fn known_numpy_values() {
        // np.random.default_rng(7).random(), .standard_normal() (numpy 2.5.3)
        let mut g = Generator::new(7);
        assert_eq!(g.random().to_bits(), 0.625_095_466_604_667_f64.to_bits());
        assert_eq!(g.standard_normal().to_bits(), 0.298_745_537_508_469_9_f64.to_bits());
    }
}

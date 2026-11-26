//! Audio engine of the video studio: numpy-compatible randomness, the soundtrack synthesiser and
//! its ten moods, the mix under the voice, and the voice consistency check.
//!
//! Port of the TypeScript studio's Python package (`packages/audio`, numpy). The same seed gives
//! the same music: the random draws are identical bit for bit, the signal is identical to within
//! rounding (FFT and `sin`/`exp` implementations differ in their last bits), well under one
//! 16-bit step.

// The code keeps the one-letter names of the numpy formulas it ports (`t`, `n`, `k`, `x`…).
#![allow(clippy::many_single_char_names, clippy::similar_names)]

pub mod fft;
pub mod mix;
pub mod moods;
pub mod np;
pub mod pitch;
pub mod rng;
pub mod step;
pub mod synth;
pub mod timeline;
pub mod ziggurat;

/// Sample rate of the synthesiser and of the voice clips.
pub const SR: usize = 44_100;
/// [`SR`] as a float.
pub const SRF: f64 = 44_100.0;

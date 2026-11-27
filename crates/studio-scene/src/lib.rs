//! SDK of the studio's scenes: what `@studio/runtime` and the used subset of three.js offered the
//! TypeScript scenes, with the same names and conventions so that a port is mechanical.
//!
//! Numbers follow JavaScript: scalars and vectors are `f64` (three.js computes in doubles),
//! vertex buffers are `f32` (`Float32Array`).

pub mod geometry;
pub mod js;
pub mod math;

/// The names a scene file imports (`use studio_scene::prelude::*`).
pub mod prelude {
    pub use crate::math::{RandomTable, Rng, clamp, clamp01, create_rng, create_rng_n, hash_string, lerp, random_table, smooth};
}

//! SDK of the studio's scenes: what `@studio/runtime` and the used subset of three.js offered the
//! TypeScript scenes, with the same names and conventions so that a port is mechanical.
//!
//! Numbers follow JavaScript: scalars and vectors are `f64` (three.js computes in doubles),
//! vertex buffers are `f32` (`Float32Array`).

// The ports keep three.js' names (a, b, c, x, y, z…) and its arithmetic (`(a + b) / 2`, not
// `midpoint`), so that each line can be checked against the original.
// Colours are written 0xRRGGBB, as in CSS and three.js.
#![allow(clippy::many_single_char_names, clippy::similar_names, clippy::manual_midpoint, clippy::unreadable_literal)]
// materials mirror three.js' flags one for one
#![allow(clippy::struct_excessive_bools)]

pub mod canvas;
pub mod capsule;
mod color_names;
pub mod curves;
pub mod earcut;
pub mod geometry;
pub mod helpers;
pub mod js;
pub mod math;
pub mod math3d;
pub mod render;
pub mod world;

/// The names a scene file imports (`use studio_scene::prelude::*`).
pub mod prelude {
    pub use crate::math::{
        RandomTable, Rng, clamp, clamp01, create_rng, create_rng_n, hash_string, lerp, random_table, smooth,
    };
}

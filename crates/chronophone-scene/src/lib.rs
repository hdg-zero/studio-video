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

/// The boundary with the studio (re-exported for the `capsule!` macro).
pub use chronophone_scene_abi as abi;

pub mod canvas;
pub mod capsule;
pub mod curves;
pub mod earcut;
pub mod geometry;
pub mod helpers;
pub mod js;
pub mod math;
pub mod math3d;
pub mod render;
pub mod world;

/// The names a scene file imports (`use chronophone_scene::prelude::*`).
pub mod prelude {
    pub use crate::canvas::{Align, Baseline, Canvas, Composite, Gradient};
    pub use crate::capsule::{CapsuleDef, Frame, Layout, SceneContext, SceneDef, Timeline, WorldContext, define_scene};
    pub use crate::curves::{CatmullRomCurve3, Curve, CurveType, LineCurve3, Path, QuadraticBezierCurve3, Shape};
    pub use crate::geometry::{self, Attribute, BufferGeometry};
    pub use crate::helpers::{
        DrawLines, SampleOptions, TextSpriteOptions, circle_segments, dot_texture, draw_lines, make_points,
        points_material, sample_points, starfield, text_sprite,
    };
    pub use crate::js::{PI, acos, asin, atan, atan2, ceil, cos, exp, floor, log, pow, round, sin, sqrt, tan};
    pub use crate::math::{
        RandomTable, Rng, clamp, clamp01, create_rng, create_rng_n, hash_string, lerp, random_table, smooth,
    };
    pub use crate::math3d::{Color, Euler, EulerOrder, Matrix4, Quaternion, Vector2, Vector3, vec3};
    pub use crate::world::{
        Blending, Bloom, ColorSpace, Filter, FogExp2, Geo, Image, Kind, Mat, Material, MaterialKind, Obj, Object3D,
        PerspectiveCamera, ShaderDef, Side, Tex, Texture, Uniform, World, Wrapping,
    };
}

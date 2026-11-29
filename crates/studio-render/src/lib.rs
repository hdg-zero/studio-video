//! Video rendering: chunk planning and cache, scene fingerprints, workers (scenes on the GPU, 2-D
//! layer, one ffmpeg per chunk), concatenation and soundtrack mux; `stills`, `check` and `doctor`.

pub mod check;
pub mod doctor;
pub mod encoder;
pub mod fingerprint;
pub mod plan;
pub mod render;
pub mod stage;
pub mod stills;

pub use render::{Quality, RenderOptions, RenderSummary, render};

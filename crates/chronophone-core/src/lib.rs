//! Core of the video studio: the capsule and its validation, the timeline, the project layout,
//! status, scaffolding and short videos. Nothing here renders.
//!
//! Every file this crate writes is byte-compatible with the TypeScript studio 1.x, so projects
//! and their caches move from one to the other without being rebuilt.

pub mod capsule;
pub mod env;
pub mod error;
pub mod fsx;
pub mod home;
pub mod js;
pub mod json;
pub mod log;
pub mod media;
pub mod project;
pub mod scaffold;
pub mod schema;
pub mod short;
pub mod status;
pub mod steps;
pub mod timeline;
pub mod util;
pub mod voice;

pub use error::{Error, Result};

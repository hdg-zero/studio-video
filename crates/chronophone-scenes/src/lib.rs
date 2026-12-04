//! A project's scene library: compiled by `chronophone build` ([`build`]), loaded once by the studio
//! and instantiated by each worker ([`Library`], [`Instance`]).
//!
//! The caller answers the library's requests (2-D drawing, text measurement, warnings) through a
//! [`HostHandler`], usually `chronophone_canvas2d::handle`.

mod build;
mod loader;

pub use build::{Built, CheckError, Diagnostic, build, cache_dir, check, sdk_dir, strip_ansi};
pub use loader::{HostHandler, Instance, Library};

/// Errors of building or running a scene library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The project has no `scenes/lib.rs`.
    #[error("pas de scènes Rust : {0} est absent")]
    NoScenes(String),
    /// A rule of the scene sources is broken.
    #[error("{0}")]
    Rules(String),
    /// cargo could not be run.
    #[error("{0}")]
    Cargo(String),
    /// The scenes do not compile.
    #[error("les scènes ne compilent pas ({count} erreur(s)) :\n{detail}")]
    Compile {
        /// Number of errors.
        count: usize,
        /// One line per error (`file:line: message`), or cargo's output.
        detail: String,
    },
    /// A file operation failed.
    #[error("{0}")]
    Io(String),
    /// The library cannot be loaded.
    #[error("{0}")]
    Load(String),
    /// The library reported an error (a panic in a scene, a bad configuration).
    #[error("{0}")]
    Scene(String),
}

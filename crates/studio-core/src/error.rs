//! The studio's error: a message meant for people, as the TypeScript studio threw them.

/// An error with a human-readable message, or a cancellation.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A failure, with its message.
    #[error("{0}")]
    Msg(String),
    /// The work was cancelled (Ctrl+C, cancel button).
    #[error("interrompu")]
    Aborted,
}

impl Error {
    /// An error with this message.
    pub fn msg(m: impl Into<String>) -> Self {
        Self::Msg(m.into())
    }

    /// Whether this is a cancellation.
    pub fn is_abort(&self) -> bool {
        matches!(self, Self::Aborted)
    }
}

impl From<crate::capsule::CapsuleError> for Error {
    fn from(e: crate::capsule::CapsuleError) -> Self {
        Self::Msg(e.to_string())
    }
}

/// Result with the studio's error.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Adds context to I/O errors: `"<what>: <cause>"`.
pub trait Context<T> {
    /// Wraps the error's message.
    fn context(self, what: impl FnOnce() -> String) -> Result<T>;
}

impl<T, E: std::fmt::Display> Context<T> for std::result::Result<T, E> {
    fn context(self, what: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|e| Error::Msg(format!("{}: {e}", what())))
    }
}

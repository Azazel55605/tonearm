//! Error type shared across crates.

/// Convenience result alias.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors that can cross crate boundaries.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The requested item does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// The input was rejected.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// The audio format is not supported by this build or device.
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
}

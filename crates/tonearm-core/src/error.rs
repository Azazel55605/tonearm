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
    /// A file or stream could not be read or decoded.
    #[error("couldn't read the audio: {0}")]
    Decode(String),
    /// Resolving more tracks would repeat the same account or provider error.
    #[error("{0}")]
    ProviderUnavailable(String),
    /// The server is unreachable and this queue entry has no completed download.
    #[error("Track is not downloaded and the server is offline.")]
    UnavailableOffline,
    /// The audio device failed or went away.
    #[error("audio device: {0}")]
    Device(String),
}

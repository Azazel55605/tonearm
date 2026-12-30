//! Shared domain models, API types and Signal Path types for Tonearm.
//!
//! This crate has no I/O and no platform dependencies so it can be used by
//! the server, the apps and the engine alike.

pub mod ambient;
pub mod diagnostics;
pub mod error;
pub mod glow;
pub mod loudness;
pub mod palette;
pub mod pulse;
pub mod radio;
pub mod scenes;
pub mod signal_path;
pub mod smart_fade;
pub mod tokens;

pub use error::{Error, Result};

pub mod sound;

/// Server-assigned catalogue IDs occupy the upper end of the exact JavaScript
/// integer range. Negative IDs remain exclusive to the device library.
#[must_use]
pub const fn is_provider_id(id: i64) -> bool {
    id >= 1 << 50
}

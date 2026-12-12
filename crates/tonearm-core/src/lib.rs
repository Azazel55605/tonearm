//! Shared domain models, API types and Signal Path types for Tonearm.
//!
//! This crate has no I/O and no platform dependencies so it can be used by
//! the server, the apps and the engine alike.

pub mod error;
pub mod palette;
pub mod signal_path;
pub mod tokens;

pub use error::{Error, Result};

pub mod sound;

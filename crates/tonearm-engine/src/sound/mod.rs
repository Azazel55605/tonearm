//! Optional playback processing at the device rate, with source-rate crossfade mixing.

pub(crate) mod chain;
mod crossfeed;
mod eq;
pub(crate) mod fade;
pub(crate) mod gain;
pub(crate) mod overlay;

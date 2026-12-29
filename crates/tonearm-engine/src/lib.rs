//! The Tonearm audio engine: decode, optional processing, output, and
//! Signal Path reporting.
//!
//! Platform audio APIs live behind [`AudioOutput`] so the engine can be tested
//! against an in-memory output. See ADR 0003 for the design.

#[cfg(target_os = "linux")]
pub mod alsa;
pub mod analysis;
pub use tonearm_decode as decode;
pub mod output;
#[cfg(all(target_os = "linux", feature = "pipewire"))]
pub mod pipewire;
pub mod player;
pub mod process;
pub mod report;
mod sound;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(windows)]
pub mod wasapi;

pub use decode::{Block, BufferMonitor, Decoder, SourceInfo, StreamOpener, StreamReader};
pub use output::{
    AudioOutput, MemoryLog, MemoryOutput, NullOutput, OutputRequest, OutputSession, Samples,
};
pub use player::{
    Command, Event, PlaybackState, Player, QueueEdit, Repeat, StopPoint, StopReason, TrackSource,
    TrackSpec,
};

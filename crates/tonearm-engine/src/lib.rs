//! The Tonearm audio engine: decode, optional processing, output, and
//! Signal Path reporting.
//!
//! Platform audio APIs live behind [`AudioOutput`] so the engine can be tested
//! against an in-memory output. Decoding and real outputs arrive in Phase 2;
//! see ADR 0003 for the design.

pub mod output;

pub use output::{AudioOutput, MemoryOutput, OutputRequest, OutputSession};

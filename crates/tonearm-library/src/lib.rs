//! Music library indexing: folder scanning, tag and CUE sheet parsing, and
//! artwork selection. Shared by the server and the desktop app; storage is
//! up to the caller.

pub mod artwork;
pub mod chapters;
pub mod credits;
pub mod cue;
pub mod directory;
pub mod lyrics;
pub mod materials;
pub mod scan;
pub mod tags;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

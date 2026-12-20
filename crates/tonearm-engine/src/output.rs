//! The output abstraction.
//!
//! An output is asked to open a stream in a requested format. It answers with
//! what it actually opened *and* what the OS or device reports, which becomes
//! the Output stage of the Signal Path. Outputs never convert silently: if the
//! device cannot take the requested format, `open` fails or returns a session
//! whose accepted format differs, and the engine decides what to do.

use std::sync::{Arc, Mutex, PoisonError};

use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};

use crate::process::Capabilities;

/// What the engine asks an output for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputRequest {
    /// Format the engine wants to deliver.
    pub format: AudioFormat,
    /// Whether exclusive (bypass-the-mixer) access is requested.
    pub exclusive: bool,
}

pub use tonearm_decode::Samples;

/// A live measurement of the PCM queue feeding the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputBuffer {
    pub queued_ms: Option<u64>,
    pub capacity_ms: Option<u64>,
    pub underruns: u64,
}

impl OutputBuffer {
    pub fn from_frames(
        queued: Option<u64>,
        capacity: Option<u64>,
        rate: u32,
        underruns: u64,
    ) -> Self {
        let ms = |frames: u64| frames.saturating_mul(1000) / u64::from(rate.max(1));
        Self {
            queued_ms: queued.map(ms),
            capacity_ms: capacity.map(ms),
            underruns,
        }
    }
}

/// Counts one interruption until audio becomes available again. Silence before
/// the first write, during a pause, or while draining is intentional.
#[cfg(any(windows, all(target_os = "linux", feature = "pipewire")))]
#[derive(Default)]
pub(crate) struct FeedStats {
    pub underruns: u64,
    playing: bool,
    pub draining: bool,
}

#[cfg(any(windows, all(target_os = "linux", feature = "pipewire")))]
impl FeedStats {
    pub fn callback(&mut self, received: usize, short: bool) {
        if short && self.playing && !self.draining {
            self.underruns += 1;
        }
        self.playing = received > 0 && !short;
    }
    pub fn reset(&mut self) {
        self.playing = false;
        self.draining = false;
    }
}

/// An opened output stream.
pub trait OutputSession: Send {
    /// Release this session when playback stops. Some devices hold a system-wide
    /// mixer preference for the lifetime of the stream. Pausing keeps the session.
    fn release_on_stop(&self) -> bool {
        false
    }

    /// The format the output accepted. Samples must be delivered in this format.
    fn accepted_format(&self) -> AudioFormat;

    /// Writes interleaved samples. Real devices block until there is room,
    /// which paces playback.
    ///
    /// # Errors
    /// Returns an error if the device rejects the write.
    fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()>;

    /// Pauses or resumes the device without dropping buffered audio.
    ///
    /// # Errors
    /// Returns an error if the device can't change state.
    fn set_paused(&mut self, _paused: bool) -> tonearm_core::Result<()> {
        Ok(())
    }

    /// Drops buffered audio, e.g. before a seek.
    ///
    /// # Errors
    /// Returns an error if the device can't be reset.
    fn flush(&mut self) -> tonearm_core::Result<()> {
        Ok(())
    }

    /// Waits until everything written has been played.
    ///
    /// # Errors
    /// Returns an error if the device fails while draining.
    fn drain(&mut self) -> tonearm_core::Result<()> {
        Ok(())
    }

    /// Buffer depth and interruptions reported by this backend.
    fn buffer_status(&self) -> Option<OutputBuffer> {
        None
    }

    /// Current playback delay when the backend measures it separately from `buffer_status`.
    /// Queried only while a visualizer is subscribed.
    fn playback_delay_ms(&self) -> Option<u64> {
        None
    }

    /// True once when a running output learns its route or its reported parameters change.
    fn take_report_change(&mut self) -> bool {
        false
    }

    /// True when a system-routed stream moved to a different device and should negotiate again.
    fn needs_reopen(&self) -> bool {
        false
    }

    /// Builds the Output stage of the Signal Path from configured and
    /// reported values.
    fn signal_path_stage(&self) -> Stage;
}

/// Only claim the standard surround positions. Eight ports could also
/// describe 5.1.2 or front-wide speakers. A zero mask is unspecified.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn supports_positions(mask: u32, channels: u16) -> bool {
    mask == 0
        || match channels {
            8 => mask & 0x63f == 0x63f,
            6 => mask & 0x3f == 0x3f || mask & 0x60f == 0x60f,
            _ => true,
        }
}

/// Map named ALSA and PipeWire ports to WAVE positions. Pro audio
/// interfaces exposing only numbered ports can still use their native order.
#[cfg(target_os = "linux")]
pub(crate) fn speaker_mask<'a>(labels: impl Iterator<Item = &'a str>) -> u32 {
    labels.fold(0, |mask, name| {
        mask | match name {
            "FL" => 1,
            "FR" => 2,
            "FC" => 4,
            "LFE" | "LFE1" => 8,
            "RL" => 16,
            "RR" => 32,
            "SL" => 512,
            "SR" => 1024,
            _ => 0,
        }
    })
}

/// A device the engine can play to.
pub trait AudioOutput: Send {
    /// A shared mixer may accept a surround stream while the routed device
    /// explicitly advertises stereo only. Unknown routes are probed by opening.
    fn supports_surround(&self, _channels: u16) -> bool {
        true
    }

    /// Opens a stream.
    ///
    /// # Errors
    /// Returns an error if the device cannot be opened in any acceptable format.
    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>>;

    /// What the device accepts with `channels` channels, so the engine can
    /// pick a fallback when it refuses the source format. `None` when the
    /// output can't tell (it then must take whatever it is given).
    fn capabilities(&mut self, _channels: u16) -> Option<Capabilities> {
        None
    }
}

/// Everything a [`MemoryOutput`] was asked to do.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryLog {
    /// Formats of every session opened, in order.
    pub opened: Vec<AudioFormat>,
    /// Every integer sample written.
    pub int: Vec<i32>,
    /// Every float sample written.
    pub float: Vec<f32>,
    /// How many times buffered audio was flushed.
    pub flushes: usize,
}

/// An output that records every sample written. Used for bit-perfect tests
/// and the self-test. Clones share the same log.
#[derive(Debug, Clone, Default)]
pub struct MemoryOutput {
    log: Arc<Mutex<MemoryLog>>,
    /// When set, formats outside these are refused, like a real device.
    limits: Option<Capabilities>,
}

impl MemoryOutput {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An output that only accepts what `limits` lists, for testing fallbacks.
    #[must_use]
    pub fn limited(limits: Capabilities) -> Self {
        Self {
            limits: Some(limits),
            ..Self::default()
        }
    }

    /// A copy of everything recorded so far.
    #[must_use]
    pub fn log(&self) -> MemoryLog {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Session produced by [`MemoryOutput`].
#[derive(Debug)]
struct MemorySession {
    request: OutputRequest,
    log: Arc<Mutex<MemoryLog>>,
}

impl AudioOutput for MemoryOutput {
    fn capabilities(&mut self, _channels: u16) -> Option<Capabilities> {
        self.limits.clone()
    }

    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
        if let Some(l) = &self.limits {
            let f = request.format;
            let ok = l.rates.contains(&f.sample_rate)
                && match f.encoding {
                    SampleEncoding::PcmFloat => l.float,
                    _ => l.int_bits.contains(&f.bit_depth),
                };
            if !ok {
                return Err(tonearm_core::Error::UnsupportedFormat(format!(
                    "memory output limited to {l:?}"
                )));
            }
        }
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .opened
            .push(request.format);
        Ok(Box::new(MemorySession {
            request,
            log: Arc::clone(&self.log),
        }))
    }
}

impl OutputSession for MemorySession {
    fn accepted_format(&self) -> AudioFormat {
        self.request.format
    }

    fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()> {
        let mut log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        match samples {
            Samples::Int(s) => log.int.extend_from_slice(s),
            Samples::Float(s) => log.float.extend_from_slice(s),
        }
        Ok(())
    }

    fn flush(&mut self) -> tonearm_core::Result<()> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .flushes += 1;
        Ok(())
    }

    fn signal_path_stage(&self) -> Stage {
        let f = self.request.format;
        let mut stage = Stage::new(StageKind::Output, StageStatus::BitPerfect, "Memory output");
        stage.input = Some(f);
        stage.output = Some(f);
        let rate = f.sample_rate.to_string();
        let bits = f.bit_depth.to_string();
        stage.properties.push(StageProperty::new(
            "sampleRate",
            Some(rate.clone()),
            Some(rate),
        ));
        stage.properties.push(StageProperty::new(
            "bitDepth",
            Some(bits.clone()),
            Some(bits),
        ));
        stage
    }
}

/// An output that discards audio at the speed it would play, so the player
/// behaves as with a real device. For trying the app without sound and on
/// platforms that don't have a real output yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullOutput;

#[derive(Debug)]
struct NullSession {
    request: OutputRequest,
    /// When the audio written so far will have finished playing.
    until: Option<std::time::Instant>,
}

impl AudioOutput for NullOutput {
    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
        Ok(Box::new(NullSession {
            request,
            until: None,
        }))
    }
}

impl OutputSession for NullSession {
    fn accepted_format(&self) -> AudioFormat {
        self.request.format
    }

    fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()> {
        let f = self.request.format;
        let frames = samples.len() as u64 / u64::from(f.channels.max(1));
        let secs = std::time::Duration::from_nanos(
            frames * 1_000_000_000 / u64::from(f.sample_rate.max(1)),
        );
        let now = std::time::Instant::now();
        let until = self.until.filter(|u| *u > now).unwrap_or(now) + secs;
        self.until = Some(until);
        // Keep about a quarter of a second "buffered", like a device would.
        let ahead = until.saturating_duration_since(now);
        if let Some(wait) = ahead.checked_sub(std::time::Duration::from_millis(250)) {
            std::thread::sleep(wait);
        }
        Ok(())
    }

    fn flush(&mut self) -> tonearm_core::Result<()> {
        self.until = None;
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) -> tonearm_core::Result<()> {
        if paused {
            self.until = None;
        }
        Ok(())
    }

    fn signal_path_stage(&self) -> Stage {
        let f = self.request.format;
        let mut stage = Stage::new(StageKind::Output, StageStatus::Unknown, "Silent output");
        stage.input = Some(f);
        stage
            .notes
            .push("Audio is discarded. Choose a real output to hear it.".into());
        stage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::signal_path::SampleEncoding;

    #[test]
    fn memory_output_is_bit_perfect() {
        let format = AudioFormat {
            sample_rate: 96_000,
            bit_depth: 24,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        let mut out = MemoryOutput::new();
        let mut session = out
            .open(OutputRequest {
                format,
                exclusive: true,
            })
            .unwrap();
        let input: Vec<i32> = (0..1024).map(|i| (i * 7919) % (1 << 23)).collect();
        session.write(Samples::Int(&input)).unwrap();
        let log = out.log();
        assert_eq!(log.int, input);
        assert_eq!(log.opened, [format]);
        assert_eq!(session.accepted_format(), format);
        assert_eq!(
            session.signal_path_stage().effective_status(),
            StageStatus::BitPerfect
        );
    }

    #[test]
    fn null_output_paces_like_a_device() {
        let format = AudioFormat {
            sample_rate: 1000,
            bit_depth: 16,
            channels: 1,
            encoding: SampleEncoding::PcmInt,
        };
        let mut session = NullOutput
            .open(OutputRequest {
                format,
                exclusive: false,
            })
            .unwrap();
        let start = std::time::Instant::now();
        // 0.6 s of audio: the write returns once 0.25 s remains "buffered".
        session.write(Samples::Int(&[0; 600])).unwrap();
        let took = start.elapsed();
        assert!(took >= std::time::Duration::from_millis(300), "{took:?}");
        assert!(took < std::time::Duration::from_millis(500), "{took:?}");
    }
}

#[cfg(all(test, any(windows, all(target_os = "linux", feature = "pipewire"))))]
mod feed_tests {
    #[test]
    fn counts_starvation_once_and_excludes_startup_pause_and_drain() {
        let mut stats = super::FeedStats::default();
        for (samples, short) in [
            (0, true),
            (512, false),
            (100, true),
            (0, true),
            (512, false),
        ] {
            stats.callback(samples, short);
        }
        assert_eq!(stats.underruns, 1);
        stats.draining = true;
        stats.callback(0, true);
        stats.reset();
        stats.callback(0, true);
        stats.callback(512, false);
        stats.callback(0, true);
        assert_eq!(stats.underruns, 2);
    }
}

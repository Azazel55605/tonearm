//! The output abstraction.
//!
//! An output is asked to open a stream in a requested format. It answers with
//! what it actually opened *and* what the OS or device reports, which becomes
//! the Output stage of the Signal Path. Outputs never convert silently: if the
//! device cannot take the requested format, `open` fails or returns a session
//! whose accepted format differs, and the engine decides whether to resample.

use tonearm_core::signal_path::{AudioFormat, Stage, StageKind, StageProperty, StageStatus};

/// What the engine asks an output for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputRequest {
    /// Format the engine wants to deliver.
    pub format: AudioFormat,
    /// Whether exclusive (bypass-the-mixer) access is requested.
    pub exclusive: bool,
}

/// An opened output stream.
pub trait OutputSession: Send {
    /// The format the output accepted. Samples must be delivered in this format.
    fn accepted_format(&self) -> AudioFormat;

    /// Writes interleaved samples, each stored in the low bits of an `i32`.
    ///
    /// # Errors
    /// Returns an error if the device rejects the write.
    fn write(&mut self, samples: &[i32]) -> tonearm_core::Result<()>;

    /// Builds the Output stage of the Signal Path from configured and
    /// reported values.
    fn signal_path_stage(&self) -> Stage;
}

/// A device the engine can play to.
pub trait AudioOutput {
    /// The session type this output produces.
    type Session: OutputSession;

    /// Opens a stream.
    ///
    /// # Errors
    /// Returns an error if the device cannot be opened in any acceptable format.
    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Self::Session>;
}

/// An output that records every sample written. Used for bit-perfect tests.
#[derive(Debug, Default)]
pub struct MemoryOutput;

/// Session produced by [`MemoryOutput`].
#[derive(Debug)]
pub struct MemorySession {
    request: OutputRequest,
    /// Every sample written so far.
    pub samples: Vec<i32>,
}

impl AudioOutput for MemoryOutput {
    type Session = MemorySession;

    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<MemorySession> {
        Ok(MemorySession {
            request,
            samples: Vec::new(),
        })
    }
}

impl OutputSession for MemorySession {
    fn accepted_format(&self) -> AudioFormat {
        self.request.format
    }

    fn write(&mut self, samples: &[i32]) -> tonearm_core::Result<()> {
        self.samples.extend_from_slice(samples);
        Ok(())
    }

    fn signal_path_stage(&self) -> Stage {
        let rate = self.request.format.sample_rate.to_string();
        let mut stage = Stage::new(StageKind::Output, StageStatus::BitPerfect, "Memory output");
        stage.input = Some(self.request.format);
        stage.output = Some(self.request.format);
        stage.properties.push(StageProperty::new(
            "sampleRate",
            Some(rate.clone()),
            Some(rate),
        ));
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
        let mut session = MemoryOutput
            .open(OutputRequest {
                format,
                exclusive: true,
            })
            .unwrap();
        let input: Vec<i32> = (0..1024).map(|i| (i * 7919) % (1 << 23)).collect();
        session.write(&input).unwrap();
        assert_eq!(session.samples, input);
        assert_eq!(session.accepted_format(), format);
        assert_eq!(
            session.signal_path_stage().effective_status(),
            StageStatus::BitPerfect
        );
    }
}

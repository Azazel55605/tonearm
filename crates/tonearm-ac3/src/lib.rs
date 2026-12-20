//! Encode the final 5.1 mix for TV HDMI routes that cannot take six-channel PCM.
//! Android takes raw AC-3 syncframes and handles the HDMI transport itself.
mod mdct;
mod worker;

// Preserve the upstream encoder and its lookup tables apart from the new
// transforms. See vendor/oxideav-ac3/README.md for the source and license.
#[path = "../vendor/oxideav-ac3/mod.rs"]
#[allow(clippy::all, clippy::pedantic, dead_code, missing_debug_implementations)]
#[rustfmt::skip]
mod vendor;
use vendor::{CODEC_ID_STR, audblk, crc, decoder, encoder, tables};

use tonearm_core::{Error, Result};

pub const RATE: u32 = 48_000;
pub const BITRATE: u64 = 640_000;
const CHANNELS: usize = 6;
const FRAMES: usize = 1536;
const OVERLAP: usize = 256;
const STRIDE: usize = CHANNELS * size_of::<f32>();
const PACKET_BYTES: usize = 2560;

/// One continuous 5.1 stream with a single packet of lookahead.
#[derive(Debug)]
pub struct Ac3 {
    worker: worker::Worker,
    pcm: Vec<u8>,
    packets: Vec<u8>,
    active: bool,
}

impl Ac3 {
    /// Start a dedicated encoder for an accepted direct output.
    ///
    /// # Errors
    /// Returns a device error if the codec or worker could not start.
    pub fn new() -> Result<Self> {
        Ok(Self {
            worker: worker::Worker::new()?,
            pcm: Vec::with_capacity(FRAMES * STRIDE),
            packets: Vec::with_capacity(PACKET_BYTES * 3),
            active: false,
        })
    }

    /// Accept complete interleaved WAVE frames and return ready AC-3 packets.
    ///
    /// # Errors
    /// Returns a device error on misaligned input or a failed encode.
    pub fn push(&mut self, input: &[f32]) -> Result<&[u8]> {
        self.packets.clear();
        let (mut frames, tail) = input.as_chunks::<CHANNELS>();
        if !tail.is_empty() {
            return Err(Error::Device("Incomplete 5.1 PCM sample".into()));
        }
        self.active |= !frames.is_empty();
        while !frames.is_empty() {
            let buffer = &mut self.pcm;
            let count = frames.len().min(FRAMES - buffer.len() / STRIDE);
            for frame in &frames[..count] {
                // WAVE FL FR FC LFE BL BR -> AC-3 3/2 FL FC FR SL SR LFE.
                for i in [0, 2, 1, 4, 5, 3] {
                    let v = frame[i];
                    let sample = if v.is_finite() {
                        v.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                    buffer.extend_from_slice(&sample.to_le_bytes());
                }
            }
            frames = &frames[count..];
            if buffer.len() == FRAMES * STRIDE {
                self.worker.submit(&mut self.pcm, &mut self.packets)?;
            }
        }
        Ok(&self.packets)
    }

    /// Includes the input buffer, outstanding packet and transform overlap.
    pub fn delay_ms(&self) -> u64 {
        let frames =
            self.pcm.len() / STRIDE + self.worker.queued() + usize::from(self.active) * OVERLAP;
        frames as u64 * 1000 / u64::from(RATE)
    }

    /// Seeking discards the transform history as well as any partial frame.
    ///
    /// # Errors
    /// Returns a device error if the worker cannot reinitialize.
    pub fn reset(&mut self) -> Result<()> {
        self.pcm.clear();
        self.packets.clear();
        if self.active {
            self.worker.reset(None)?;
            self.active = false;
        }
        Ok(())
    }

    /// Flush the last transform overlap, even at an exact syncframe boundary.
    /// Only pad PCM here. Zero bytes are never a valid compressed silent frame.
    ///
    /// # Errors
    /// Returns a device error if the last packet cannot be encoded.
    pub fn finish(&mut self) -> Result<&[u8]> {
        self.packets.clear();
        if self.active {
            let count = (self.pcm.len() / STRIDE + OVERLAP).div_ceil(FRAMES);
            for _ in 0..count {
                self.pcm.resize(FRAMES * STRIDE, 0);
                self.worker.submit(&mut self.pcm, &mut self.packets)?;
            }
            self.worker.reset(Some(&mut self.packets))?;
            self.active = false;
        }
        Ok(&self.packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn packet_boundaries_tail_and_discontinuities() {
        let mut ac3 = Ac3::new().unwrap();
        let data = vec![0.1; FRAMES * CHANNELS];
        assert!(ac3.push(&[0.0]).is_err());
        assert_eq!(ac3.delay_ms(), 0);
        assert_eq!(ac3.finish().unwrap(), [0_u8; 0]);
        assert_eq!(ac3.push(&data[..512 * CHANNELS]).unwrap(), [0_u8; 0]);
        assert_eq!(ac3.delay_ms(), 16);
        assert_eq!(ac3.push(&data[512 * CHANNELS..]).unwrap(), [0_u8; 0]);
        assert_eq!(ac3.delay_ms(), 37);
        let first = ac3.push(&data).unwrap().to_vec();
        assert_eq!(first.len(), PACKET_BYTES);
        assert_eq!(ac3.finish().unwrap().len(), 2 * PACKET_BYTES);
        assert_eq!(ac3.finish().unwrap(), [0_u8; 0]);
        assert_eq!(ac3.delay_ms(), 0);
        assert_eq!(ac3.push(&data).unwrap(), [0_u8; 0]);
        assert_eq!(ac3.push(&data).unwrap(), first);
        ac3.push(&data[CHANNELS..]).unwrap();
        ac3.reset().unwrap();
        assert_eq!(ac3.push(&data).unwrap(), [0_u8; 0]);
        assert_eq!(ac3.push(&data).unwrap(), first);
        ac3.push(&data[CHANNELS..]).unwrap();
        assert_eq!(ac3.finish().unwrap().len(), 3 * PACKET_BYTES);
        ac3.push(&data[..CHANNELS]).unwrap();
        assert_eq!(ac3.finish().unwrap().len(), PACKET_BYTES);
    }

    #[test]
    fn independent_decoder_recovers_all_six_speakers_in_wave_order() {
        const SLOT: usize = FRAMES * 3;
        let mut ac3 = Ac3::new().unwrap();
        let mut packets = vec![];
        for speaker in 0..CHANNELS {
            let mut pcm = vec![0.0; SLOT * CHANNELS];
            let hz = if speaker == 3 { 55.0 } else { 440.0 };
            for (i, frame) in pcm.as_chunks_mut::<CHANNELS>().0.iter_mut().enumerate() {
                let t = f32::from(u16::try_from(i).unwrap()) / 48_000.0;
                frame[speaker] = (t * hz * std::f32::consts::TAU).sin() * 0.18;
            }
            packets.extend_from_slice(ac3.push(&pcm).unwrap());
        }
        packets.extend_from_slice(ac3.finish().unwrap());
        assert_eq!(packets.len(), (3 * CHANNELS + 1) * PACKET_BYTES);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("speakers.ac3");
        std::fs::write(&path, packets).unwrap();
        let result = Command::new("ffmpeg")
            .args(["-v", "error", "-err_detect", "explode", "-f", "ac3", "-i"])
            .arg(path)
            .args(["-f", "f32le", "pipe:1"])
            .output();
        if result
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            eprintln!("FFmpeg unavailable, skipping independent decode");
            return;
        }
        let result = result.unwrap();
        assert!(
            result.status.success() && result.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout.len(), (CHANNELS * SLOT + FRAMES) * STRIDE);
        for speaker in 0..CHANNELS {
            let mut energy = [0.0; CHANNELS];
            let start = (speaker * SLOT + OVERLAP + FRAMES) * STRIDE;
            for frame in result.stdout[start..start + FRAMES * STRIDE]
                .as_chunks::<STRIDE>()
                .0
            {
                for (e, sample) in energy.iter_mut().zip(frame.as_chunks::<4>().0) {
                    *e += f32::from_le_bytes(*sample).powi(2);
                }
            }
            assert!(
                energy[speaker] > 1.0,
                "missing speaker {speaker}: {energy:?}"
            );
            for (ch, e) in energy.iter().enumerate() {
                assert!(
                    ch == speaker || *e < energy[speaker] * 0.001,
                    "speaker {speaker}: {energy:?}"
                );
            }
        }
    }
}

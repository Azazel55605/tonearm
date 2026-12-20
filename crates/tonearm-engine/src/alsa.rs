//! ALSA output for Linux.
//!
//! With a `hw:` device the samples go straight to the hardware: no mixer, no
//! resampling, no format conversion, and other programs can't use the device
//! while it is open. The engine picks a container format that holds the
//! source's samples unchanged (16-bit in `S16_LE`; 24-bit in `S32_LE`,
//! `S24_3LE` or `S24_LE`; 32-bit in `S32_LE`) and reads back what the driver
//! accepted. Other ALSA devices (`default`, `plughw:`, PipeWire's ALSA plugin)
//! may convert, so their Output stage is `Unknown` rather than `BitPerfect`.

use alsa::pcm::{Access, Chmap, ChmapPosition, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use tonearm_core::Error;
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};

use crate::output::{AudioOutput, OutputRequest, OutputSession, Samples};
use crate::process::{Capabilities, STANDARD_RATES};

/// A playback device ALSA knows about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlsaDevice {
    /// What to pass to [`AlsaOutput::new`], e.g. `hw:CARD=Generic,DEV=0`.
    pub id: String,
    /// First line of ALSA's description, e.g. `HD-Audio Generic, ALC256 Analog`.
    pub name: String,
    /// True for `hw:` devices, which bypass all conversion.
    pub direct: bool,
}

/// Lists playback devices: every card's hardware devices (`hw:`) first,
/// then ALSA's named devices (`default`, `pipewire`, …).
#[must_use]
pub fn devices() -> Vec<AlsaDevice> {
    let mut out = hardware_devices();
    if let Ok(hints) = alsa::device_name::HintIter::new_str(None, "pcm") {
        out.extend(
            hints
                .filter(|h| h.direction != Some(Direction::Capture))
                .filter_map(|h| {
                    let id = h.name?;
                    let name = h
                        .desc
                        .as_deref()
                        .unwrap_or(&id)
                        .lines()
                        .collect::<Vec<_>>()
                        .join(", ");
                    Some(AlsaDevice {
                        direct: id.starts_with("hw:"),
                        id,
                        name,
                    })
                }),
        );
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|d| seen.insert(d.id.clone()));
    out
}

/// `hw:CARD=…,DEV=…` for each playback device of each sound card. ALSA's
/// name hints leave these out unless extended hints are configured.
fn hardware_devices() -> Vec<AlsaDevice> {
    let mut out = Vec::new();
    for card in alsa::card::Iter::new().flatten() {
        let Ok(ctl) = alsa::Ctl::from_card(&card, false) else {
            continue;
        };
        let Ok(info) = ctl.card_info() else {
            continue;
        };
        let card_id = info.get_id().unwrap_or_default().to_owned();
        let card_name = info.get_name().unwrap_or_default().to_owned();
        for dev in alsa::ctl::DeviceIter::new(&ctl) {
            let Ok(dev_u) = u32::try_from(dev) else {
                continue;
            };
            let Ok(pcm) = ctl.pcm_info(dev_u, 0, Direction::Playback) else {
                continue;
            };
            out.push(AlsaDevice {
                id: format!("hw:CARD={card_id},DEV={dev}"),
                name: format!("{card_name}, {}", pcm.get_name().unwrap_or_default()),
                direct: true,
            });
        }
    }
    out
}

/// Plays to one ALSA device.
#[derive(Debug, Clone)]
pub struct AlsaOutput {
    device: String,
}

impl AlsaOutput {
    /// An output for `device`, e.g. `hw:1,0`, `hw:CARD=Generic,DEV=0` or `default`.
    #[must_use]
    pub fn new(device: impl Into<String>) -> Self {
        Self {
            device: device.into(),
        }
    }
}

/// Container formats that hold `bits`-bit integer samples unchanged, best first.
fn containers(format: AudioFormat) -> &'static [Format] {
    match (format.encoding, format.bit_depth) {
        (SampleEncoding::PcmInt, 1..=16) => &[Format::S16LE, Format::S32LE],
        (SampleEncoding::PcmInt, 17..=24) => &[Format::S32LE, Format::S243LE, Format::S24LE],
        (SampleEncoding::PcmInt, 25..=32) => &[Format::S32LE],
        (SampleEncoding::PcmFloat, _) => &[Format::FloatLE],
        _ => &[],
    }
}

fn device_error(device: &str, e: &alsa::Error) -> Error {
    let hint = match e.errno() {
        16 => " The device is in use by another program (for example PipeWire or PulseAudio).",
        2 | 19 => " The device doesn't exist or was unplugged.",
        _ => "",
    };
    Error::Device(format!("{device}: {e}.{hint}"))
}

/// Puts each sample into the device's container format, little endian.
/// Only shifts and byte packing: the sample values themselves never change.
fn pack(container: Format, bits: u8, samples: Samples<'_>, out: &mut Vec<u8>) {
    out.clear();
    match samples {
        Samples::Int(s) => match container {
            Format::S16LE => {
                let shift = 16 - u32::from(bits);
                for v in s {
                    let v = i16::try_from(*v << shift).unwrap_or(0);
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            Format::S32LE => {
                let shift = 32 - u32::from(bits);
                for v in s {
                    out.extend_from_slice(&(v << shift).to_le_bytes());
                }
            }
            Format::S243LE => {
                let shift = 24 - u32::from(bits.min(24));
                for v in s {
                    out.extend_from_slice(&(v << shift).to_le_bytes()[..3]);
                }
            }
            Format::S24LE => {
                // Low 24 bits of a 32-bit word, sign extended.
                let shift = 24 - u32::from(bits.min(24));
                for v in s {
                    out.extend_from_slice(&(v << shift).to_le_bytes());
                }
            }
            _ => {}
        },
        Samples::Float(s) => {
            for v in s {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

/// HDMI and USB interfaces can advertise different orders. Keep the
/// engine in WAVE order and route the packed samples at the last step.
fn surround_order(map: &Chmap, channels: usize) -> Option<Vec<usize>> {
    // ALSA's short labels also handle driver-specific positions that
    // cannot be converted into ChmapPosition by the Rust bindings.
    let labels = map.to_string();
    let mut positions = labels.split_ascii_whitespace();
    let mut seen = [false; 8];
    let mut order = vec![0; channels];
    for channel in &mut order {
        *channel = match positions.next()? {
            "FL" => 0,
            "FR" => 1,
            "FC" => 2,
            "LFE" => 3,
            "SL" if channels == 8 => 6,
            "SR" if channels == 8 => 7,
            "RL" | "SL" => 4,
            "RR" | "SR" => 5,
            _ => return None,
        };
        if std::mem::replace(&mut seen[*channel], true) {
            return None;
        }
    }
    positions.next().is_none().then_some(order)
}

fn route_surround(bytes: &mut [u8], frame_bytes: usize, order: &[usize]) {
    let width = frame_bytes / order.len();
    let mut original = [0; 32];
    for frame in bytes.chunks_exact_mut(frame_bytes) {
        original[..frame_bytes].copy_from_slice(frame);
        for (sample, channel) in frame.chunks_exact_mut(width).zip(order) {
            sample.copy_from_slice(&original[channel * width..(channel + 1) * width]);
        }
    }
}

struct AlsaSession {
    pcm: PCM,
    device: String,
    request: OutputRequest,
    container: Format,
    reported_rate: Option<u32>,
    reported_format: Option<Format>,
    reported_channels: Option<u32>,
    surround: Option<Vec<usize>>,
    buffer_frames: Option<i64>,
    can_pause: bool,
    underruns: u64,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for AlsaSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlsaSession")
            .field("device", &self.device)
            .field("container", &self.container)
            .finish_non_exhaustive()
    }
}

impl AudioOutput for AlsaOutput {
    /// Asks the driver which standard rates and sample formats the device
    /// takes with `channels` channels, without plugin resampling.
    fn capabilities(&mut self, channels: u16) -> Option<Capabilities> {
        let pcm = PCM::new(&self.device, Direction::Playback, false).ok()?;
        let hwp = HwParams::any(&pcm).ok()?;
        let _ = hwp.set_rate_resample(false);
        hwp.set_channels(u32::from(channels)).ok()?;
        let has = |f: Format| hwp.test_format(f).is_ok();
        let mut int_bits = Vec::new();
        if has(Format::S16LE) || has(Format::S32LE) {
            int_bits.push(16);
        }
        if has(Format::S32LE) || has(Format::S243LE) || has(Format::S24LE) {
            int_bits.push(24);
        }
        if has(Format::S32LE) {
            int_bits.push(32);
        }
        Some(Capabilities {
            rates: STANDARD_RATES
                .iter()
                .copied()
                .filter(|r| hwp.test_rate(*r).is_ok())
                .collect(),
            int_bits,
            float: has(Format::FloatLE),
        })
    }

    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
        let f = request.format;
        let pcm = PCM::new(&self.device, Direction::Playback, false)
            .map_err(|e| device_error(&self.device, &e))?;
        let container = {
            let hwp = HwParams::any(&pcm).map_err(|e| device_error(&self.device, &e))?;
            containers(f)
                .iter()
                .copied()
                .find(|c| hwp.test_format(*c).is_ok())
                .ok_or_else(|| {
                    Error::UnsupportedFormat(format!(
                        "{} doesn't accept {}-bit samples",
                        self.device, f.bit_depth
                    ))
                })?
        };
        {
            let hwp = HwParams::any(&pcm).map_err(|e| device_error(&self.device, &e))?;
            let fail = |what: &str| {
                Error::UnsupportedFormat(format!("{} doesn't accept {what}", self.device))
            };
            // Never let ALSA plugins resample behind our back.
            let _ = hwp.set_rate_resample(false);
            hwp.set_access(Access::RWInterleaved)
                .map_err(|e| device_error(&self.device, &e))?;
            hwp.set_format(container)
                .map_err(|_| fail(&format!("{container}")))?;
            hwp.set_channels(u32::from(f.channels))
                .map_err(|_| fail(&format!("{} channels", f.channels)))?;
            hwp.set_rate(f.sample_rate, ValueOr::Nearest)
                .map_err(|_| fail(&format!("{} Hz", f.sample_rate)))?;
            // About half a second of buffer: enough to ride out opening the next file.
            let _ = hwp.set_buffer_time_near(500_000, ValueOr::Nearest);
            pcm.hw_params(&hwp)
                .map_err(|e| device_error(&self.device, &e))?;
        }
        let current = pcm.hw_params_current().ok();
        let reported_rate = current.as_ref().and_then(|h| h.get_rate().ok());
        if reported_rate.is_some_and(|r| r != f.sample_rate) {
            return Err(Error::UnsupportedFormat(format!(
                "{} runs at {} Hz instead of {} Hz",
                self.device,
                reported_rate.unwrap_or(0),
                f.sample_rate
            )));
        }
        let reported_format = current.as_ref().and_then(|h| h.get_format().ok());
        let reported_channels = current.as_ref().and_then(|h| h.get_channels().ok());
        let buffer_frames = current.as_ref().and_then(|h| h.get_buffer_size().ok());
        let can_pause = current.as_ref().is_some_and(HwParams::can_pause);
        drop(current);
        let surround = if matches!(f.channels, 6 | 8) {
            use ChmapPosition::{FC, FL, FR, LFE, RL, RR, SL, SR};
            let n = usize::from(f.channels);
            let _ = pcm.set_chmap(&Chmap::from(&[FL, FR, FC, LFE, RL, RR, SL, SR][..n]));
            let map = pcm.get_chmap().ok();
            if let Some(map) = &map {
                let mask = crate::output::speaker_mask(map.to_string().split_ascii_whitespace());
                if !crate::output::supports_positions(mask, f.channels) {
                    return Err(Error::UnsupportedFormat(
                        "ALSA reports a different speaker layout.".into(),
                    ));
                }
            }
            map.and_then(|m| surround_order(&m, n))
                .filter(|order| !order.iter().copied().eq(0..n))
        } else {
            None
        };
        let session = AlsaSession {
            surround,
            reported_format,
            reported_channels,
            buffer_frames,
            can_pause,
            underruns: 0,
            reported_rate,
            pcm,
            device: self.device.clone(),
            request,
            container,
            bytes: Vec::new(),
        };
        Ok(Box::new(session))
    }
}

impl AlsaSession {
    fn direct(&self) -> bool {
        self.device.starts_with("hw:")
    }
}

impl OutputSession for AlsaSession {
    fn release_on_stop(&self) -> bool {
        self.direct()
    }

    fn accepted_format(&self) -> AudioFormat {
        self.request.format
    }

    fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()> {
        let mut bytes = std::mem::take(&mut self.bytes);
        pack(
            self.container,
            self.request.format.bit_depth,
            samples,
            &mut bytes,
        );
        let frame_bytes = usize::try_from(self.pcm.frames_to_bytes(1))
            .unwrap_or(1)
            .max(1);
        if let Some(order) = self.surround.as_deref() {
            if !frame_bytes.is_multiple_of(order.len())
                || !(2..=4).contains(&(frame_bytes / order.len()))
            {
                return Err(Error::UnsupportedFormat(
                    "Unexpected surround sample size".into(),
                ));
            }
            route_surround(&mut bytes, frame_bytes, order);
        }
        let mut offset = 0;
        let io = self.pcm.io_bytes();
        let result = loop {
            if offset >= bytes.len() {
                break Ok(());
            }
            match io.writei(&bytes[offset..]) {
                Ok(frames) => offset += frames * frame_bytes,
                // Underrun or suspend: recover and carry on.
                Err(e) => {
                    if e.errno() == 32 {
                        self.underruns += 1;
                    } // EPIPE (playback underrun)
                    if let Err(e) = self.pcm.try_recover(e, true) {
                        break Err(device_error(&self.device, &e));
                    }
                }
            }
        };
        self.bytes = bytes;
        result
    }

    fn set_paused(&mut self, paused: bool) -> tonearm_core::Result<()> {
        if self.can_pause {
            self.pcm
                .pause(paused)
                .map_err(|e| device_error(&self.device, &e))
        } else if paused {
            // Without hardware pause, stop now; the next write restarts.
            self.flush()
        } else {
            Ok(())
        }
    }

    fn flush(&mut self) -> tonearm_core::Result<()> {
        self.pcm
            .drop()
            .and_then(|()| self.pcm.prepare())
            .map_err(|e| device_error(&self.device, &e))
    }

    fn drain(&mut self) -> tonearm_core::Result<()> {
        self.pcm.drain().map_err(|e| device_error(&self.device, &e))
    }

    fn buffer_status(&self) -> Option<crate::output::OutputBuffer> {
        Some(crate::output::OutputBuffer::from_frames(
            self.pcm
                .delay()
                .ok()
                .and_then(|n| u64::try_from(n.max(0)).ok()),
            self.buffer_frames.and_then(|n| u64::try_from(n).ok()),
            self.request.format.sample_rate,
            self.underruns,
        ))
    }

    fn signal_path_stage(&self) -> Stage {
        let f = self.request.format;
        let direct = self.direct();
        let mut stage = Stage::new(
            StageKind::Output,
            if direct {
                StageStatus::BitPerfect
            } else {
                StageStatus::Unknown
            },
            format!("ALSA · {}", self.device),
        );
        stage.input = Some(f);
        stage.output = Some(AudioFormat {
            sample_rate: self.reported_rate.unwrap_or(f.sample_rate),
            channels: self
                .reported_channels
                .and_then(|c| u16::try_from(c).ok())
                .unwrap_or(f.channels),
            ..f
        });
        stage.properties.push(StageProperty::new(
            "sampleRate",
            Some(f.sample_rate.to_string()),
            self.reported_rate.map(|r| r.to_string()),
        ));
        stage.properties.push(StageProperty::new(
            "sampleFormat",
            Some(self.container.to_string()),
            self.reported_format.map(|r| r.to_string()),
        ));
        stage.properties.push(StageProperty::new(
            "exclusiveMode",
            Some(if self.request.exclusive { "on" } else { "off" }),
            direct.then_some("on"),
        ));
        if let Some(b) = self.buffer_frames {
            stage.properties.push(StageProperty::new(
                "bufferFrames",
                None::<String>,
                Some(b.to_string()),
            ));
        }
        if !direct {
            stage.notes.push(
                "This ALSA device may mix or convert the audio. Choose a hw: device for bit-perfect output."
                    .into(),
            );
        }
        stage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surround_follows_hardware_order_without_changing_samples() {
        use ChmapPosition::{FC, FL, FR, LFE, RL, RR, SL, SR};
        let map = Chmap::from(&[FL, FR, RL, RR, FC, LFE][..]);
        let order = surround_order(&map, 6).unwrap();
        assert_eq!(order, [0, 1, 4, 5, 2, 3]);
        let mut bytes = vec![];
        pack(
            Format::S243LE,
            24,
            Samples::Int(&[1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16]),
            &mut bytes,
        );
        route_surround(&mut bytes, 18, &order);
        let mut expected = vec![];
        pack(
            Format::S243LE,
            24,
            Samples::Int(&[1, 2, 5, 6, 3, 4, 11, 12, 15, 16, 13, 14]),
            &mut expected,
        );
        assert_eq!(bytes, expected);
        let map = Chmap::from(&[FL, FR, FC, LFE, SL, SR][..]);
        assert_eq!(surround_order(&map, 6), Some(vec![0, 1, 2, 3, 4, 5]));
        let wide = Chmap::from(&[FL, FR, RL, RR, FC, LFE, SL, SR][..]);
        assert_eq!(surround_order(&wide, 8).unwrap(), [0, 1, 4, 5, 2, 3, 6, 7]);
    }

    #[test]
    fn packing_only_shifts() {
        let mut out = Vec::new();
        pack(
            Format::S32LE,
            24,
            Samples::Int(&[0x7F_FFFF, -0x80_0000, -1]),
            &mut out,
        );
        assert_eq!(
            out,
            [
                0x00, 0xFF, 0xFF, 0x7F, //
                0x00, 0x00, 0x00, 0x80, //
                0x00, 0xFF, 0xFF, 0xFF,
            ]
        );
        pack(Format::S243LE, 24, Samples::Int(&[0x12_3456, -2]), &mut out);
        assert_eq!(out, [0x56, 0x34, 0x12, 0xFE, 0xFF, 0xFF]);
        pack(Format::S16LE, 16, Samples::Int(&[-32768, 1]), &mut out);
        assert_eq!(out, [0x00, 0x80, 0x01, 0x00]);
        pack(Format::S24LE, 24, Samples::Int(&[-1]), &mut out);
        assert_eq!(out, [0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn picks_containers_that_hold_the_samples() {
        let f = |bits, encoding| AudioFormat {
            sample_rate: 44_100,
            bit_depth: bits,
            channels: 2,
            encoding,
        };
        assert_eq!(containers(f(16, SampleEncoding::PcmInt))[0], Format::S16LE);
        assert_eq!(containers(f(24, SampleEncoding::PcmInt))[0], Format::S32LE);
        assert_eq!(
            containers(f(32, SampleEncoding::PcmFloat)),
            &[Format::FloatLE]
        );
        assert_eq!(containers(f(1, SampleEncoding::Dsd)), &[] as &[Format]);
    }

    /// ALSA's `null` device accepts any format and discards it, which runs
    /// the whole open/write/drain path without making a sound.
    #[test]
    fn plays_to_the_null_device() {
        let format = AudioFormat {
            sample_rate: 96_000,
            bit_depth: 24,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        let mut out = AlsaOutput::new("null");
        let mut session = match out.open(OutputRequest {
            format,
            exclusive: false,
        }) {
            Ok(s) => s,
            Err(e) if std::env::var_os("CI").is_none() => {
                eprintln!("skipped: ALSA null device unavailable: {e}");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        let samples = crate::testing::signal(48_000, 2, 24, 1);
        session.write(Samples::Int(&samples)).unwrap();
        session.drain().unwrap();
        let stage = session.signal_path_stage();
        // Not a hw: device, so the engine can't vouch for it.
        assert_eq!(stage.effective_status(), StageStatus::Unknown);
        assert!(stage.summary.contains("null"));
    }
}

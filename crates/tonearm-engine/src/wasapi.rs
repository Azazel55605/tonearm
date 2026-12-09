//! WASAPI output for Windows.
//!
//! Exclusive mode hands the samples to the device driver untouched: no mixer,
//! no resampling, other apps can't play through the device meanwhile. The
//! device is asked for the source format (24-bit samples packed in 3 bytes or
//! in a 32-bit container, whichever the driver takes); what it accepts is
//! reported in the Signal Path. Shared mode goes through the Windows mixer
//! and is never reported as bit-perfect.
//!
//! COM objects stay on one thread, which fills the device buffer each time
//! the device signals; writes pass through a bounded buffer so they pace like
//! a device's.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tonearm_core::Error;
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

use crate::output::{AudioOutput, OutputRequest, OutputSession, Samples};
use crate::process::{Capabilities, STANDARD_RATES};

/// How much audio may wait in the buffer, in milliseconds.
const BUFFER_MS: u64 = 300;

/// A playback device Windows knows about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasapiDevice {
    /// Endpoint id, for [`WasapiOutput::new`].
    pub id: String,
    pub name: String,
}

fn device_error(e: impl std::fmt::Display) -> Error {
    Error::Device(format!("WASAPI: {e}"))
}

/// Lists playback endpoints.
#[must_use]
pub fn devices() -> Vec<WasapiDevice> {
    let _ = wasapi::initialize_mta();
    let Ok(enumerator) = DeviceEnumerator::new() else {
        return Vec::new();
    };
    let Ok(collection) = enumerator.get_device_collection(Direction::Render) else {
        return Vec::new();
    };
    (&collection)
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|d| {
            Some(WasapiDevice {
                id: d.get_id().ok()?,
                name: d.get_friendlyname().ok()?,
            })
        })
        .collect()
}

/// Plays to a Windows endpoint, exclusively or through the mixer.
#[derive(Debug, Clone)]
pub struct WasapiOutput {
    /// Endpoint id; `None` for the default playback device.
    device: Option<String>,
    exclusive: bool,
}

impl WasapiOutput {
    /// An output for an endpoint (`None`: the default device).
    #[must_use]
    pub fn new(device: Option<String>, exclusive: bool) -> Self {
        Self { device, exclusive }
    }
}

/// The containers to try for a bit depth, best first: (stored bits, valid bits).
fn containers(bits: u8) -> &'static [(usize, usize)] {
    match bits {
        1..=16 => &[(16, 16), (32, 16)],
        17..=24 => &[(24, 24), (32, 24)],
        _ => &[(32, 32)],
    }
}

fn wave(stored: usize, valid: usize, float: bool, rate: u32, channels: u16) -> WaveFormat {
    WaveFormat::new(
        stored,
        valid,
        if float {
            SampleType::Float
        } else {
            SampleType::Int
        },
        rate as usize,
        usize::from(channels),
        None,
    )
}

fn open_device(id: Option<&str>) -> Result<wasapi::Device, Error> {
    wasapi::initialize_mta()
        .ok()
        .map_err(|e| device_error(format!("COM: {e}")))?;
    let enumerator = DeviceEnumerator::new().map_err(device_error)?;
    match id {
        Some(id) => enumerator.get_device(id),
        None => enumerator.get_default_device(Direction::Render),
    }
    .map_err(device_error)
}

/// Packs samples into the stored layout: integer samples are only shifted
/// into a larger container, never changed.
fn pack(stored: usize, valid: usize, samples: Samples<'_>, out: &mut Vec<u8>) {
    out.clear();
    match samples {
        Samples::Int(s) => {
            let bytes = stored / 8;
            let shift = u32::try_from(stored.saturating_sub(valid)).unwrap_or(0);
            for v in s {
                let w = v << shift;
                out.extend_from_slice(&w.to_le_bytes()[..bytes.min(4)]);
            }
        }
        Samples::Float(s) => {
            for v in s {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

#[derive(Default)]
struct Ring {
    bytes: VecDeque<u8>,
    capacity: usize,
    ready: bool,
    error: Option<String>,
    paused: bool,
    quit: bool,
    /// What the device accepted: (stored bits, valid bits, rate).
    accepted: Option<(usize, usize, u32)>,
}

struct Shared {
    ring: Mutex<Ring>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Ring> {
        self.ring.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct WasapiSession {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    request: OutputRequest,
    exclusive: bool,
    stored: usize,
    valid: usize,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for WasapiSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasapiSession")
            .field("exclusive", &self.exclusive)
            .finish_non_exhaustive()
    }
}

impl AudioOutput for WasapiOutput {
    fn capabilities(&mut self, channels: u16) -> Option<Capabilities> {
        if !self.exclusive {
            return None;
        }
        let device = open_device(self.device.as_deref()).ok()?;
        let client = device.get_iaudioclient().ok()?;
        let mut caps = Capabilities::default();
        for &rate in STANDARD_RATES {
            let mut any = false;
            for bits in [16u8, 24, 32] {
                let ok = containers(bits).iter().any(|&(s, v)| {
                    client
                        .is_supported_exclusive_with_quirks(&wave(s, v, false, rate, channels))
                        .is_ok()
                });
                if ok {
                    any = true;
                    if !caps.int_bits.contains(&bits) {
                        caps.int_bits.push(bits);
                    }
                }
            }
            if client
                .is_supported_exclusive_with_quirks(&wave(32, 32, true, rate, channels))
                .is_ok()
            {
                any = true;
                caps.float = true;
            }
            if any {
                caps.rates.push(rate);
            }
        }
        Some(caps)
    }

    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
        let f = request.format;
        let float = f.encoding == SampleEncoding::PcmFloat;
        if !matches!(
            f.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        ) {
            return Err(Error::UnsupportedFormat(
                "WASAPI output takes PCM only".into(),
            ));
        }
        let shared = Arc::new(Shared {
            ring: Mutex::new(Ring::default()),
            changed: Condvar::new(),
        });
        let thread_shared = Arc::clone(&shared);
        let device = self.device.clone();
        let exclusive = self.exclusive;
        let thread = std::thread::Builder::new()
            .name("tonearm-wasapi".into())
            .spawn(move || {
                if let Err(e) = run(&thread_shared, device.as_deref(), exclusive, f, float) {
                    thread_shared.lock().error = Some(e);
                    thread_shared.changed.notify_all();
                }
            })
            .map_err(device_error)?;

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut r = shared.lock();
        while !r.ready && r.error.is_none() && Instant::now() < deadline {
            r = shared
                .changed
                .wait_timeout(r, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let failed = r
            .error
            .clone()
            .or_else(|| (!r.ready).then(|| "the device didn't start".to_owned()));
        let accepted = r.accepted;
        drop(r);
        if let Some(e) = failed {
            shared.lock().quit = true;
            shared.changed.notify_all();
            let _ = thread.join();
            // An unsupported format lets the engine pick another one.
            return Err(if e.contains("format") {
                Error::UnsupportedFormat(e)
            } else {
                device_error(e)
            });
        }
        let (stored, valid, _) = accepted.unwrap_or((32, 32, f.sample_rate));
        Ok(Box::new(WasapiSession {
            shared,
            thread: Some(thread),
            request,
            exclusive: self.exclusive,
            stored,
            valid,
            bytes: Vec::new(),
        }))
    }
}

/// The format to open the device with: the source's own layout in exclusive
/// mode (packed first, then a 32-bit container), float for the mixer.
fn pick_format(
    client: &wasapi::AudioClient,
    exclusive: bool,
    f: AudioFormat,
    float: bool,
) -> Result<WaveFormat, String> {
    if exclusive {
        let candidates: Vec<(usize, usize)> = if float {
            vec![(32, 32)]
        } else {
            containers(f.bit_depth).to_vec()
        };
        return candidates
            .into_iter()
            .find_map(|(s, v)| {
                client
                    .is_supported_exclusive_with_quirks(&wave(
                        s,
                        v,
                        float,
                        f.sample_rate,
                        f.channels,
                    ))
                    .ok()
            })
            .ok_or_else(|| {
                format!(
                    "the device doesn't take this format exclusively ({} Hz, {}-bit)",
                    f.sample_rate, f.bit_depth
                )
            });
    }
    // Shared mode: Windows converts to its mix format.
    Ok(wave(32, 32, true, f.sample_rate, f.channels))
}

/// Opens the device, then feeds it from the buffer until told to quit.
fn run(
    shared: &Arc<Shared>,
    device: Option<&str>,
    exclusive: bool,
    f: AudioFormat,
    float: bool,
) -> Result<(), String> {
    let device = open_device(device).map_err(|e| e.to_string())?;
    let mut client = device.get_iaudioclient().map_err(|e| e.to_string())?;

    let format = pick_format(&client, exclusive, f, float)?;
    let stored = usize::from(format.get_bitspersample());
    let valid = usize::from(format.get_validbitspersample());
    let block = format.get_blockalign() as usize;

    let (default_period, min_period) = client.get_device_period().map_err(|e| e.to_string())?;
    let mode = if exclusive {
        let period = client
            .calculate_aligned_period_near(3 * min_period / 2, Some(128), &format)
            .unwrap_or(default_period);
        StreamMode::EventsExclusive { period_hns: period }
    } else {
        StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: default_period,
        }
    };
    if let Err(e) = client.initialize_client(&format, Direction::Render, mode, None) {
        // Some drivers want the buffer aligned; retry once with their size.
        let size = client.get_buffer_size().map_err(|_| e.to_string())?;
        let period = wasapi::calculate_period_100ns(i64::from(size), i64::from(f.sample_rate));
        client = device.get_iaudioclient().map_err(|e| e.to_string())?;
        client
            .initialize_client(
                &format,
                Direction::Render,
                StreamMode::EventsExclusive { period_hns: period },
                None,
            )
            .map_err(|e| format!("couldn't open the device: {e}"))?;
    }
    let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
    let render = client.get_audiorenderclient().map_err(|e| e.to_string())?;

    {
        let mut r = shared.lock();
        r.capacity = usize::try_from(u64::from(f.sample_rate) * BUFFER_MS / 1000)
            .unwrap_or(usize::MAX)
            .saturating_mul(block);
        r.accepted = Some((stored, valid, format.get_samplespersec()));
        r.ready = true;
    }
    shared.changed.notify_all();

    let mut started = false;
    let mut chunk = Vec::new();
    loop {
        let (quit, paused) = {
            let r = shared.lock();
            (r.quit, r.paused)
        };
        if quit {
            break;
        }
        if paused {
            if started {
                let _ = client.stop_stream();
                started = false;
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let frames = client
            .get_available_space_in_frames()
            .map_err(|e| e.to_string())? as usize;
        if frames > 0 {
            chunk.clear();
            chunk.resize(frames * block, 0);
            let mut r = shared.lock();
            let n = (frames * block).min(r.bytes.len() - r.bytes.len() % block);
            for (dst, src) in chunk[..n].iter_mut().zip(r.bytes.drain(..n)) {
                *dst = src;
            }
            drop(r);
            shared.changed.notify_all();
            // What isn't there yet plays as silence (the buffer must be full).
            render
                .write_to_device(&chunk, None)
                .map_err(|e| e.to_string())?;
        }
        if !started {
            client.start_stream().map_err(|e| e.to_string())?;
            started = true;
        }
        let _ = event.wait_for_event(1000);
    }
    let _ = client.stop_stream();
    Ok(())
}

impl OutputSession for WasapiSession {
    fn accepted_format(&self) -> AudioFormat {
        self.request.format
    }

    fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()> {
        let mut bytes = std::mem::take(&mut self.bytes);
        pack(self.stored, self.valid, samples, &mut bytes);
        let mut offset = 0;
        let result = loop {
            if offset >= bytes.len() {
                break Ok(());
            }
            let mut r = self.shared.lock();
            if let Some(e) = r.error.clone() {
                break Err(device_error(e));
            }
            let room = r.capacity.saturating_sub(r.bytes.len());
            if room == 0 {
                let _ = self
                    .shared
                    .changed
                    .wait_timeout(r, Duration::from_millis(200))
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            let n = room.min(bytes.len() - offset);
            r.bytes.extend(&bytes[offset..offset + n]);
            offset += n;
        };
        self.bytes = bytes;
        result
    }

    fn set_paused(&mut self, paused: bool) -> tonearm_core::Result<()> {
        self.shared.lock().paused = paused;
        Ok(())
    }

    fn flush(&mut self) -> tonearm_core::Result<()> {
        self.shared.lock().bytes.clear();
        Ok(())
    }

    fn drain(&mut self) -> tonearm_core::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut r = self.shared.lock();
        while !r.bytes.is_empty() && r.error.is_none() && Instant::now() < deadline {
            r = self
                .shared
                .changed
                .wait_timeout(r, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        Ok(())
    }

    fn signal_path_stage(&self) -> Stage {
        let f = self.request.format;
        let accepted_rate = self.shared.lock().accepted.map(|a| a.2);
        let mut stage = Stage::new(
            StageKind::Output,
            if self.exclusive {
                StageStatus::BitPerfect
            } else {
                StageStatus::Unknown
            },
            if self.exclusive {
                "WASAPI · exclusive"
            } else {
                "WASAPI · shared (Windows mixer)"
            },
        );
        stage.input = Some(f);
        stage.output = Some(f);
        stage.properties.push(StageProperty::new(
            "sampleRate",
            Some(f.sample_rate.to_string()),
            accepted_rate.map(|r| r.to_string()),
        ));
        stage.properties.push(StageProperty::new(
            "sampleFormat",
            None::<String>,
            Some(format!("{}-bit in {}-bit", self.valid, self.stored)),
        ));
        stage.properties.push(StageProperty::new(
            "exclusiveMode",
            Some(if self.request.exclusive { "on" } else { "off" }),
            Some(if self.exclusive { "on" } else { "off" }),
        ));
        if !self.exclusive {
            stage.notes.push(
                "The Windows mixer may resample and mix the audio. Choose the exclusive version of the device for bit-perfect output."
                    .into(),
            );
        }
        stage
    }
}

impl Drop for WasapiSession {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.changed.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_only_shifts_into_the_container() {
        let mut out = Vec::new();
        pack(24, 24, Samples::Int(&[0x12_3456, -1]), &mut out);
        assert_eq!(out, [0x56, 0x34, 0x12, 0xFF, 0xFF, 0xFF]);
        pack(32, 24, Samples::Int(&[1]), &mut out);
        assert_eq!(out, [0x00, 0x01, 0x00, 0x00]);
        pack(16, 16, Samples::Int(&[-2]), &mut out);
        assert_eq!(out, [0xFE, 0xFF]);
    }
}

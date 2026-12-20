//! Native PipeWire output for Linux.
//!
//! Plays through the PipeWire graph without taking the device exclusively:
//! other apps keep sound. The stream asks the graph for the source rate
//! (`node.rate`), which PipeWire honours when the rate is in
//! `default.clock.allowed-rates` and nothing else is playing at another
//! rate. The rate the graph actually runs at is read back for the Signal
//! Path. PipeWire mixes in 32-bit float, so this path is never reported as
//! bit-perfect: `Unknown` when the rates match, `Modified` when PipeWire
//! resamples.
//!
//! A thread runs PipeWire's main loop. Samples pass through a bounded byte
//! buffer that the realtime callback drains, so writes block like a device's.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::stream::StreamState;
use tonearm_core::Error;
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};

use crate::output::{AudioOutput, OutputRequest, OutputSession, Samples};

/// The id the app lists this output under.
pub const DEVICE_ID: &str = "pw:default";

/// How much audio may wait in the buffer, in milliseconds.
const BUFFER_MS: u64 = 300;

/// Sample layout on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    S16,
    /// 24 bits in the low bytes of a 32-bit word, sign-extended.
    S24In32,
    S32,
    F32,
}

impl Wire {
    fn for_format(f: AudioFormat) -> tonearm_core::Result<Self> {
        Ok(match (f.encoding, f.bit_depth) {
            (SampleEncoding::PcmInt, 1..=16) => Self::S16,
            (SampleEncoding::PcmInt, 17..=24) => Self::S24In32,
            (SampleEncoding::PcmInt, 25..=32) => Self::S32,
            (SampleEncoding::PcmFloat, _) => Self::F32,
            _ => {
                return Err(Error::UnsupportedFormat(
                    "PipeWire output takes PCM only".into(),
                ));
            }
        })
    }

    fn bytes(self) -> usize {
        if self == Self::S16 { 2 } else { 4 }
    }

    fn spa(self) -> spa::param::audio::AudioFormat {
        use spa::param::audio::AudioFormat as F;
        match self {
            Self::S16 => F::S16LE,
            Self::S24In32 => F::S24_32LE,
            Self::S32 => F::S32LE,
            Self::F32 => F::F32LE,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::S16 => "S16_LE",
            Self::S24In32 => "S24_32_LE",
            Self::S32 => "S32_LE",
            Self::F32 => "F32_LE",
        }
    }
}

/// Puts samples into the wire layout. Integer samples only move between
/// containers; their values don't change.
fn pack(wire: Wire, bits: u8, samples: Samples<'_>, out: &mut Vec<u8>) {
    out.clear();
    match samples {
        Samples::Int(s) => {
            for v in s {
                match wire {
                    Wire::S16 => {
                        let shifted = v << (16 - u32::from(bits.min(16)));
                        let v16 = i16::try_from(shifted).unwrap_or(0);
                        out.extend_from_slice(&v16.to_le_bytes());
                    }
                    Wire::S24In32 => {
                        out.extend_from_slice(&(v << (24 - u32::from(bits.min(24)))).to_le_bytes());
                    }
                    Wire::S32 => {
                        out.extend_from_slice(&(v << (32 - u32::from(bits.min(32)))).to_le_bytes());
                    }
                    Wire::F32 => {}
                }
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
    graph_rate: Option<u32>,
    feed: crate::output::FeedStats,
    state: Option<String>,
    error: Option<String>,
    ready: bool,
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

enum Ctl {
    Active(bool),
    Flush,
    Quit,
}

/// Named playback sinks currently advertised by the PipeWire registry. Node names remain
/// usable across reconnects, while the numeric object IDs are assigned on every connection.
pub fn sinks() -> Option<Vec<(String, String)>> {
    let mut list: Vec<_> = outputs(false)?.sinks.into_values().collect();
    list.sort();
    Some(list)
}

#[derive(Default)]
struct Outputs {
    sinks: std::collections::HashMap<u32, (String, String)>,
    inputs: std::collections::HashMap<u32, Vec<String>>,
    default: Option<String>,
}

impl Outputs {
    /// A multichannel stream can open on a stereo node. Check the actual
    /// playback ports so we can synthesize for that node directly. An
    /// opaque or inactive node without visible ports is still worth probing.
    fn surround(&self, target: Option<&str>, channels: u16) -> bool {
        let name = target.or(self.default.as_deref());
        self.sinks
            .iter()
            .find(|(_, (node, _))| Some(node.as_str()) == name)
            .and_then(|(id, _)| self.inputs.get(id))
            .is_none_or(|labels| {
                let mask = crate::output::speaker_mask(labels.iter().map(String::as_str));
                labels.len() >= usize::from(channels)
                    && crate::output::supports_positions(mask, channels)
            })
    }
}

fn outputs(lookup_default: bool) -> Option<Outputs> {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).ok()?;
    let context = pw::context::ContextRc::new(&mainloop, None).ok()?;
    let core = context.connect_rc(None).ok()?;
    let registry = core.get_registry_rc().ok()?;
    let nodes = Rc::new(RefCell::new(Outputs::default()));
    let list = nodes.clone();
    let bind = registry.clone();
    let default_listener = RefCell::new(None);
    let _registry = registry
        .add_listener_local()
        .global(move |g| {
            let Some(p) = g.props.as_ref() else { return };
            if p.get("media.class") == Some("Audio/Sink")
                && let Some(name) = p.get("node.name")
            {
                list.borrow_mut().sinks.insert(
                    g.id,
                    (
                        name.to_owned(),
                        p.get("node.description")
                            .or_else(|| p.get("node.nick"))
                            .unwrap_or(name)
                            .to_owned(),
                    ),
                );
            } else if p.get("port.direction") == Some("in")
                && let Some(label) = p.get("audio.channel")
                && let Some(id) = p.get("node.id").and_then(|s| s.parse().ok())
            {
                list.borrow_mut()
                    .inputs
                    .entry(id)
                    .or_default()
                    .push(label.to_owned());
            } else if lookup_default
                && p.get("metadata.name") == Some("default")
                && let Ok(proxy) = bind.bind::<pw::metadata::Metadata, _>(g)
            {
                let result = list.clone();
                let listener = proxy
                    .add_listener_local()
                    .property(move |subject, key, _, value| {
                        if subject == 0 && key == Some("default.audio.sink") {
                            result.borrow_mut().default = value
                                .and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok())
                                .and_then(|v| v["name"].as_str().map(str::to_owned));
                        }
                        0
                    })
                    .register();
                default_listener.replace(Some((listener, proxy)));
            }
        })
        .register();
    let done = Rc::new(Cell::new(None));
    let finished = done.clone();
    let _core = core
        .add_listener_local()
        .done(move |id, reply| {
            if id == pw::core::PW_ID_CORE {
                finished.set(Some(reply));
            }
        })
        .register();
    let end = Instant::now() + Duration::from_millis(450);
    // The metadata binding is made during registry enumeration. Its
    // properties arrive on a second round trip to the same daemon.
    for _ in 0..=u8::from(lookup_default) {
        let seq = core.sync(0).ok()?;
        while done.get() != Some(seq) {
            if Instant::now() >= end
                || mainloop
                    .loop_()
                    .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(50)))
                    < 0
            {
                return None;
            }
        }
    }
    Some(nodes.take())
}

/// Plays through PipeWire, to the default sink or a named target node.
#[derive(Debug, Clone, Default)]
pub struct PipeWireOutput {
    target: Option<String>,
}

impl PipeWireOutput {
    /// The default sink.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A specific sink, by node name.
    #[must_use]
    pub fn to_target(target: impl Into<String>) -> Self {
        Self {
            target: Some(target.into()),
        }
    }
}

struct PipeWireSession {
    shared: Arc<Shared>,
    ctl: pw::channel::Sender<Ctl>,
    thread: Option<JoinHandle<()>>,
    request: OutputRequest,
    wire: Wire,
    last_rate: Option<u32>,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for PipeWireSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipeWireSession")
            .field("wire", &self.wire)
            .finish_non_exhaustive()
    }
}

fn device_error(e: impl std::fmt::Display) -> Error {
    Error::Device(format!("PipeWire: {e}"))
}

impl AudioOutput for PipeWireOutput {
    fn supports_surround(&self, channels: u16) -> bool {
        outputs(self.target.is_none())
            .is_none_or(|list| list.surround(self.target.as_deref(), channels))
    }

    fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
        let f = request.format;
        let wire = Wire::for_format(f)?;
        let frame = wire.bytes() * usize::from(f.channels.max(1));
        let capacity = usize::try_from(u64::from(f.sample_rate) * BUFFER_MS / 1000)
            .unwrap_or(usize::MAX)
            .saturating_mul(frame);
        let shared = Arc::new(Shared {
            ring: Mutex::new(Ring {
                capacity,
                ..Ring::default()
            }),
            changed: Condvar::new(),
        });
        let (ctl, ctl_rx) = pw::channel::channel::<Ctl>();
        let thread_shared = Arc::clone(&shared);
        let target = self.target.clone();
        let thread = std::thread::Builder::new()
            .name("tonearm-pipewire".into())
            .spawn(move || {
                if let Err(e) = run(&thread_shared, ctl_rx, f, wire, frame, target.as_deref()) {
                    let mut r = thread_shared.lock();
                    r.error = Some(e.to_string());
                    drop(r);
                    thread_shared.changed.notify_all();
                }
            })
            .map_err(device_error)?;

        // Wait until the stream is linked (or fails).
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut r = shared.lock();
        while !r.ready && r.error.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                r.error = Some("the stream didn't start".into());
                break;
            }
            r = shared
                .changed
                .wait_timeout(r, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if let Some(e) = r.error.clone() {
            drop(r);
            let _ = ctl.send(Ctl::Quit);
            let _ = thread.join();
            return Err(device_error(e));
        }
        drop(r);
        Ok(Box::new(PipeWireSession {
            shared,
            ctl,
            thread: Some(thread),
            request,
            wire,
            last_rate: None,
            bytes: Vec::new(),
        }))
    }
}

/// Stream properties: what it is, and the rate and latency to ask the graph for.
fn stream_props(f: AudioFormat, target: Option<&str>) -> pw::properties::PropertiesBox {
    let rate = format!("1/{}", f.sample_rate);
    let latency = format!("{}/{}", f.sample_rate / 20, f.sample_rate);
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_ROLE => "Music",
        *pw::keys::MEDIA_CATEGORY => "Playback",
        *pw::keys::APP_NAME => "Tonearm",
        *pw::keys::NODE_NAME => "tonearm",
        *pw::keys::NODE_RATE => rate.as_str(),
        *pw::keys::NODE_LATENCY => latency.as_str(),
    };
    if let Some(t) = target {
        props.insert(*pw::keys::TARGET_OBJECT, t);
    }
    props
}

/// The one format the stream offers: the source's own rate and layout.
fn format_pod(f: AudioFormat, wire: Wire) -> Result<Vec<u8>, pw::Error> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(wire.spa());
    info.set_rate(f.sample_rate);
    info.set_channels(u32::from(f.channels));
    if matches!(f.channels, 6 | 8) {
        // Label the ports so the graph can route them to a physical
        // sink or a virtual surround processor even if its order differs.
        use spa::sys as s;
        let mut positions = [0; s::SPA_AUDIO_MAX_CHANNELS as usize];
        positions[..6].copy_from_slice(&[
            s::SPA_AUDIO_CHANNEL_FL,
            s::SPA_AUDIO_CHANNEL_FR,
            s::SPA_AUDIO_CHANNEL_FC,
            s::SPA_AUDIO_CHANNEL_LFE,
            s::SPA_AUDIO_CHANNEL_RL,
            s::SPA_AUDIO_CHANNEL_RR,
        ]);
        if f.channels == 8 {
            positions[6] = s::SPA_AUDIO_CHANNEL_SL;
            positions[7] = s::SPA_AUDIO_CHANNEL_SR;
        }
        info.set_position(positions);
    }
    Ok(spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: spa::sys::SPA_TYPE_OBJECT_Format,
            id: spa::sys::SPA_PARAM_EnumFormat,
            properties: info.into(),
        }),
    )
    .map_err(|_| pw::Error::CreationFailed)?
    .0
    .into_inner())
}

/// Runs PipeWire's main loop with one playback stream until told to quit.
fn run(
    shared: &Arc<Shared>,
    ctl: pw::channel::Receiver<Ctl>,
    f: AudioFormat,
    wire: Wire,
    frame: usize,
    target: Option<&str>,
) -> Result<(), pw::Error> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let stream = pw::stream::StreamRc::new(core.clone(), "Tonearm", stream_props(f, target))?;

    let process_shared = Arc::clone(shared);
    let state_shared = Arc::clone(shared);
    let _listener = stream
        .add_local_listener_with_user_data(())
        .state_changed(move |_, (), _, new| {
            let mut r = state_shared.lock();
            r.state = Some(format!("{new:?}"));
            match new {
                StreamState::Error(e) => r.error = Some(e),
                StreamState::Paused | StreamState::Streaming => r.ready = true,
                _ => {}
            }
            drop(r);
            state_shared.changed.notify_all();
        })
        .process(move |stream, ()| {
            let graph_rate = stream
                .time()
                .ok()
                .map(|t| t.rate().denom)
                .filter(|d| *d > 0);
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let requested = usize::try_from(buffer.requested()).unwrap_or(usize::MAX);
            let datas = buffer.datas_mut();
            let Some(data) = datas.first_mut() else {
                return;
            };
            let mut written = 0;
            if let Some(slice) = data.data() {
                let available = slice.len() / frame;
                let want = if requested == 0 {
                    available
                } else {
                    requested.min(available)
                } * frame;
                let mut r = process_shared.lock();
                if graph_rate.is_some() {
                    r.graph_rate = graph_rate;
                }
                let n = want.min(r.bytes.len() - r.bytes.len() % frame);
                r.feed
                    .callback(n, if requested == 0 { n == 0 } else { n < want });
                for (dst, src) in slice[..n].iter_mut().zip(r.bytes.drain(..n)) {
                    *dst = src;
                }
                drop(r);
                process_shared.changed.notify_all();
                // Silence for what isn't there yet (underrun or draining).
                written = if requested != 0 {
                    want
                } else {
                    n.max(frame.min(want))
                };
                slice[n..written].fill(0);
            }
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = i32::try_from(frame).unwrap_or(0);
            *chunk.size_mut() = u32::try_from(written).unwrap_or(0);
        })
        .register()?;

    let values = format_pod(f, wire)?;
    let pod = spa::pod::Pod::from_bytes(&values).ok_or(pw::Error::CreationFailed)?;
    stream.connect(
        spa::utils::Direction::Output,
        None,
        pw::stream::StreamFlags::AUTOCONNECT
            | pw::stream::StreamFlags::MAP_BUFFERS
            | pw::stream::StreamFlags::RT_PROCESS,
        &mut [pod],
    )?;

    let ml = mainloop.clone();
    let ctl_stream = stream.clone();
    let _ctl = ctl.attach(mainloop.loop_(), move |c| match c {
        Ctl::Active(on) => {
            let _ = ctl_stream.set_active(on);
        }
        Ctl::Flush => {
            let _ = ctl_stream.flush(false);
        }
        Ctl::Quit => ml.quit(),
    });
    mainloop.run();
    let _ = stream.disconnect();
    Ok(())
}

impl OutputSession for PipeWireSession {
    fn accepted_format(&self) -> AudioFormat {
        self.request.format
    }

    fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()> {
        self.shared.lock().feed.draining = false;
        let mut bytes = std::mem::take(&mut self.bytes);
        pack(
            self.wire,
            self.request.format.bit_depth,
            samples,
            &mut bytes,
        );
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
        self.shared.lock().feed.reset();
        let _ = self.ctl.send(Ctl::Active(!paused));
        Ok(())
    }

    fn flush(&mut self) -> tonearm_core::Result<()> {
        self.shared.lock().feed.reset();
        self.shared.lock().bytes.clear();
        let _ = self.ctl.send(Ctl::Flush);
        Ok(())
    }

    fn drain(&mut self) -> tonearm_core::Result<()> {
        self.shared.lock().feed.draining = true;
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

    fn buffer_status(&self) -> Option<crate::output::OutputBuffer> {
        let r = self.shared.lock();
        let stride = self.wire.bytes() * usize::from(self.request.format.channels.max(1));
        Some(crate::output::OutputBuffer::from_frames(
            Some((r.bytes.len() / stride) as u64),
            Some((r.capacity / stride) as u64),
            self.request.format.sample_rate,
            r.feed.underruns,
        ))
    }

    fn take_report_change(&mut self) -> bool {
        let current = self.shared.lock().graph_rate;
        std::mem::replace(&mut self.last_rate, current) != current
    }

    fn signal_path_stage(&self) -> Stage {
        let f = self.request.format;
        let graph = self.shared.lock().graph_rate;
        let resampled = graph.is_some_and(|g| g != f.sample_rate);
        let mut stage = Stage::new(
            StageKind::Output,
            if resampled {
                StageStatus::Modified
            } else {
                StageStatus::Unknown
            },
            "PipeWire · system output",
        );
        stage.input = Some(f);
        stage.properties.push(StageProperty::new(
            "sampleFormat",
            Some(self.wire.name()),
            None::<String>,
        ));
        stage.properties.push(StageProperty::new(
            "graphRate",
            Some(f.sample_rate.to_string()),
            graph.map(|g| g.to_string()),
        ));
        stage.properties.push(StageProperty::new(
            "exclusiveMode",
            Some("off"),
            Some("off"),
        ));
        if resampled {
            stage.notes.push(format!(
                "PipeWire runs at {} Hz and resamples this {} Hz track. Allow the rate in default.clock.allowed-rates, or choose a hw: device for bit-perfect output.",
                graph.unwrap_or(0),
                f.sample_rate
            ));
        } else {
            stage.notes.push(
                "PipeWire mixes in floating point and may share the device with other apps. Choose a hw: device for bit-perfect output."
                    .into(),
            );
        }
        stage
    }
}

impl Drop for PipeWireSession {
    fn drop(&mut self) {
        let _ = self.ctl.send(Ctl::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_sink_takes_priority_over_default_and_unknown_is_probed() {
        let ports = |names: &str| {
            names
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let mut outputs = Outputs {
            sinks: [
                (32, ("headset".to_owned(), "Headset".to_owned())),
                (40, ("virtualizer".to_owned(), "Headphones".to_owned())),
            ]
            .into(),
            inputs: [(32, ports("FL FR")), (40, ports("FL FR FC LFE RL RR"))].into(),
            default: Some("headset".into()),
        };
        assert!(!outputs.surround(None, 6));
        assert!(outputs.surround(Some("virtualizer"), 6));
        assert!(outputs.surround(Some("unknown"), 6));
        outputs.default = Some("virtualizer".into());
        assert!(outputs.surround(None, 6));
        assert!(!outputs.surround(Some("headset"), 6));
        assert!(!outputs.surround(None, 8));
        outputs
            .inputs
            .insert(40, ports("FL FR FC LFE SL SR TFL TFR"));
        assert!(!outputs.surround(None, 8));
        assert!(outputs.surround(None, 6));
        outputs.inputs.insert(40, ports("FL FR FC LFE RL RR SL SR"));
        assert!(outputs.surround(None, 8));
        outputs
            .inputs
            .insert(40, ports("AUX0 AUX1 AUX2 AUX3 AUX4 AUX5 AUX6 AUX7"));
        assert!(outputs.surround(None, 8));
        outputs.inputs.clear();
        assert!(outputs.surround(Some("headset"), 6));
    }

    #[test]
    fn surround_ports_match_the_pcm_order() {
        let format = AudioFormat {
            sample_rate: 48_000,
            bit_depth: 16,
            channels: 6,
            encoding: SampleEncoding::PcmInt,
        };
        let bytes = format_pod(format, Wire::S16).unwrap();
        let mut raw = spa::param::audio::AudioInfoRaw::new();
        raw.parse(spa::pod::Pod::from_bytes(&bytes).unwrap())
            .unwrap();
        let eight = format_pod(
            AudioFormat {
                channels: 8,
                ..format
            },
            Wire::S16,
        )
        .unwrap();
        let mut wide = spa::param::audio::AudioInfoRaw::new();
        wide.parse(spa::pod::Pod::from_bytes(&eight).unwrap())
            .unwrap();
        assert_eq!(wide.channels(), 8);
        assert_eq!(&wide.position()[..6], &raw.position()[..6]);
        assert_eq!(
            &wide.position()[6..8],
            &[
                spa::sys::SPA_AUDIO_CHANNEL_SL,
                spa::sys::SPA_AUDIO_CHANNEL_SR
            ]
        );
        assert_eq!(raw.channels(), 6);
        assert_eq!(
            &raw.position()[..6],
            &[
                spa::sys::SPA_AUDIO_CHANNEL_FL,
                spa::sys::SPA_AUDIO_CHANNEL_FR,
                spa::sys::SPA_AUDIO_CHANNEL_FC,
                spa::sys::SPA_AUDIO_CHANNEL_LFE,
                spa::sys::SPA_AUDIO_CHANNEL_RL,
                spa::sys::SPA_AUDIO_CHANNEL_RR,
            ]
        );
    }

    #[test]
    fn packing_keeps_sample_values() {
        let mut out = Vec::new();
        pack(Wire::S24In32, 24, Samples::Int(&[-1, 0x7F_FFFF]), &mut out);
        assert_eq!(out, [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 0x00]);
        pack(Wire::S16, 16, Samples::Int(&[-32768]), &mut out);
        assert_eq!(out, [0x00, 0x80]);
        pack(Wire::S32, 24, Samples::Int(&[1]), &mut out);
        assert_eq!(out, [0x00, 0x01, 0x00, 0x00]);
    }

    #[test]
    fn picks_a_wire_format_per_depth() {
        let f = |bits, encoding| AudioFormat {
            sample_rate: 48_000,
            bit_depth: bits,
            channels: 2,
            encoding,
        };
        assert_eq!(
            Wire::for_format(f(16, SampleEncoding::PcmInt)).unwrap(),
            Wire::S16
        );
        assert_eq!(
            Wire::for_format(f(24, SampleEncoding::PcmInt)).unwrap(),
            Wire::S24In32
        );
        assert_eq!(
            Wire::for_format(f(32, SampleEncoding::PcmFloat)).unwrap(),
            Wire::F32
        );
    }
}

#[cfg(test)]
mod live {
    use super::*;
    use crate::testing::signal;

    /// Plays to the PipeWire sink named in `TONEARM_PW_TARGET` (create a
    /// silent one with `pactl load-module module-null-sink
    /// sink_name=tonearm_test`). Run with `cargo test -p tonearm-engine
    /// --features pipewire -- --ignored pipewire_live`.
    #[test]
    #[ignore = "needs a PipeWire session"]
    fn pipewire_live() {
        let target = std::env::var("TONEARM_PW_TARGET").unwrap_or_else(|_| "tonearm_test".into());
        let format = AudioFormat {
            sample_rate: 48_000,
            bit_depth: 24,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        let mut out = PipeWireOutput::to_target(target);
        let mut session = out
            .open(OutputRequest {
                format,
                exclusive: false,
            })
            .expect("stream opens");
        let one_second = signal(48_000, 2, 24, 3);
        let start = Instant::now();
        session.write(Samples::Int(&one_second)).unwrap();
        session.write(Samples::Int(&one_second)).unwrap();
        session.drain().unwrap();
        let took = start.elapsed();
        // Two seconds of audio take about two seconds to play.
        assert!(took >= Duration::from_millis(1500), "too fast: {took:?}");
        assert!(took < Duration::from_secs(4), "too slow: {took:?}");
        let stage = session.signal_path_stage();
        let graph = stage
            .properties
            .iter()
            .find(|p| p.key == "graphRate")
            .and_then(|p| p.reported.clone());
        eprintln!(
            "graph rate {graph:?}, status {:?}",
            stage.effective_status()
        );
        assert!(graph.is_some(), "the graph rate is reported");
    }
}

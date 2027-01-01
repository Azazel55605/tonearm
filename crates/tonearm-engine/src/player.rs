//! The player: a queue played on a dedicated thread.
//!
//! UIs send [`Command`]s and receive [`Event`]s; they never touch samples.
//! Consecutive tracks in the same format are written to the same output
//! session without reopening it, so albums play without gaps. A format change
//! drains the session, opens a new one and reports a new Signal Path.

mod input;
mod smart;
use input::Input;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use tonearm_core::ambient::Mix;
use tonearm_core::loudness::{Loudness, Normalization, ReplayGain};
use tonearm_core::radio;

use tonearm_core::signal_path::{AudioFormat, SignalPath, Stage, StageKind, StageStatus};
use tonearm_core::sound::SoundSettings;

use crate::decode::{Block, Decoder, StreamOpener};
use crate::output::{AudioOutput, OutputRequest, OutputSession};
use crate::process::{Converter, choose_format};
use crate::report;
use crate::sound::chain::Chain;
use crate::sound::fade::{FadeCheck, FadeMix, Mode as FadeMode, fade_frames};
use crate::sound::overlay::Overlay;

/// Where a track's audio comes from.
#[derive(Clone)]
#[non_exhaustive]
pub enum TrackSource {
    /// A local, seekable soundscape.
    Ambient(Box<Mix>),
    /// A file on this device.
    File(PathBuf),
    /// A seekable stream, e.g. a file on a Tonearm server read with Range requests.
    Stream(Arc<dyn StreamOpener>),
}

impl std::fmt::Debug for TrackSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ambient(m) => f.debug_tuple("Ambient").field(m).finish(),
            Self::File(p) => f.debug_tuple("File").field(p).finish(),
            Self::Stream(s) => f.debug_tuple("Stream").field(&s.describe()).finish(),
        }
    }
}

impl PartialEq for TrackSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ambient(a), Self::Ambient(b)) => a == b,
            (Self::File(a), Self::File(b)) => a == b,
            (Self::Stream(a), Self::Stream(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// One entry in the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackSpec {
    /// The caller's id for the track, echoed in events.
    pub id: String,
    pub source: TrackSource,
    /// Where the track starts in the file, for CUE sheets.
    pub start_ms: u64,
    /// Where it ends in the file (exclusive), for CUE sheets.
    pub end_ms: Option<u64>,
    /// Album identity for gapless album playback.
    pub album_id: Option<String>,
    /// Cached measurements and file tags, never fetched on the playback thread.
    pub loudness: Loudness,
    pub replay_gain: ReplayGain,
}

impl TrackSpec {
    /// A whole local file.
    #[must_use]
    pub fn file(id: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            id: id.into(),
            source: TrackSource::File(path.into()),
            start_ms: 0,
            end_ms: None,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

/// Something for the player to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Mark edits received from a second controller as a history boundary.
    External(Box<Command>),
    AdoptRadio(radio::Continuation),
    /// Start a generated queue. Ordinary loads supersede it.
    Radio {
        station: radio::Station,
        queue: Vec<TrackSpec>,
    },
    /// Switch on continuation for this queue, or change a station's balance.
    ContinueRadio(u8),
    StopRadio,
    /// Default for ordinary local loads. Mirrored restores never opt in.
    AutoRadio(Option<u8>),
    /// Blend a session-only soundscape with music on the local output.
    /// A missing mix or zero level restores the dry path.
    SetAmbientOverlay {
        mix: Option<Box<Mix>>,
        level: u8,
    },
    /// Audition layer edits on the current soundscape without changing the saved queue.
    PreviewAmbient {
        id: String,
        mix: Option<Box<Mix>>,
    },
    /// EQ and crossfeed for the current output. Applies at the next block.
    SetSound(SoundSettings),
    SetNormalization(Normalization),
    /// Player gain in percent. Zero mutes, 100 bypasses volume processing.
    SetVolume(u8),
    /// Fade length in seconds for automatic track changes, or `None` for no crossfade.
    SetCrossfade(Option<u32>),
    /// Beat-aligned transitions with the maximum and fallback in seconds.
    SetSmartCrossfade(u32),
    /// Refresh a scheduled station's rolling window without seeking the
    /// current track. Ignore a late response if the decoder advanced meanwhile.
    Programme {
        index: usize,
        queue: Vec<TrackSpec>,
    },
    /// Return transition timing to this player after leaving a shared room.
    LeaveMirror,

    /// Restore the exact play order. Unlike Load, never skip a broken entry
    /// or shuffle a queue a second time during a handoff.
    Restore {
        continuation: Option<radio::Continuation>,
        edit: QueueEdit,
        expected: Option<u64>,
        queue: Vec<TrackSpec>,
        index: usize,
        position_ms: u64,
        play: bool,
        shuffle: bool,
        repeat: Repeat,
        /// A room follower takes its track changes from the leader.
        mirror: bool,
        deadline: std::time::Instant,
    },
    /// Acknowledge prior commands in order on the event channel.
    Fence(u64),
    /// Replaces the queue and moves to `start`.
    Load {
        queue: Vec<TrackSpec>,
        start: usize,
        play: bool,
    },
    Play,
    Pause,
    Stop,
    /// Moves within the current track, in milliseconds from its start.
    Seek(u64),
    /// Loop [A, B) in milliseconds relative to this track. A stale command cannot
    /// start a loop on the next track.
    Passage {
        id: String,
        range: Option<(u64, u64)>,
    },
    Next,
    /// Restarts the current track, or goes to the previous one near its start.
    Previous,
    /// Plays the track at this position in the queue.
    Jump(usize),
    /// Puts tracks into the queue before position `at` (the end if past it).
    Insert {
        at: usize,
        tracks: Vec<TrackSpec>,
    },
    /// Takes the track at this position out of the queue. Removing the
    /// current track moves on to the next one.
    Remove(usize),
    /// Moves a queued track from one position to another.
    Move {
        from: usize,
        to: usize,
    },
    /// Removes everything after the current track.
    ClearUpcoming,
    /// Shuffles what comes after the current track; off restores the order.
    SetShuffle(bool),
    SetRepeat(Repeat),
    /// Stop at the next track or album boundary, or `None` to play on. Kept until it is reached
    /// or the queue ends.
    StopAfter(Option<StopPoint>),
    /// Fades out over 10 s, then pauses. Pause, Stop, Seek, Next, Previous, Jump or Load cancel
    /// the fade. Native DSD and DoP pause at once.
    SleepFade,
}

impl Command {
    fn cancels_sleep_fade(&self) -> bool {
        matches!(
            self,
            Self::Pause
                | Self::Stop
                | Self::Seek(_)
                | Self::Next
                | Self::Previous
                | Self::Jump(_)
                | Self::Radio { .. }
                | Self::Load { .. }
                | Self::Restore { .. }
        )
    }
}

/// What happens at the end of a track or of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    /// Stop after the last track.
    #[default]
    Off,
    /// Start the queue again after the last track.
    All,
    /// Play the current track again.
    One,
}

/// Where a sleep timer stops playback in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopPoint {
    /// When the current track ends.
    Track,
    /// When the last queued track of the current album ends.
    Album,
}

/// Why the player paused by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// A stop point was reached; the next track waits at its start.
    StopPoint,
    /// A sleep fade finished.
    SleepFade,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueEdit {
    Local,
    External,
    Undo,
    Redo,
    Recover,
    Refill,
}

/// What the player reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Passage(Option<(String, u64, u64)>),
    Edited {
        kind: QueueEdit,
        revision: u64,
    },
    Continuation(Option<radio::Continuation>),
    Diagnostic(tonearm_core::diagnostics::Metric, u64),
    Radio(Option<radio::Status>),
    Fence(u64),
    /// A decoder reached a natural boundary, including crossfade transitions.
    TrackEnded,
    State(PlaybackState),
    /// The current track changed.
    Track {
        index: usize,
        id: String,
    },
    /// Playback position in the current track, a few times a second.
    Position {
        ms: u64,
    },
    /// Estimated buffered end in this track, based on contiguous downloaded bytes.
    Buffered {
        ms: u64,
    },
    /// Live PCM buffer at the local output.
    OutputBuffer(crate::output::OutputBuffer),
    /// How the current track reaches the output.
    SignalPath(SignalPath),
    /// A track couldn't be played; the player moves on to the next one.
    Error {
        index: Option<usize>,
        message: String,
    },
    /// One notice for the unavailable remainder of a mixed queue.
    SkippedOffline(usize),
    /// The last track in the queue finished.
    QueueEnded,
    /// The player paused by itself, for a sleep timer.
    Stopped(StopReason),
    /// The queue was edited: the track ids in order and where playback is.
    Queue {
        ids: Vec<String>,
        index: usize,
    },
    /// Shuffle or repeat changed.
    Modes {
        shuffle: bool,
        repeat: Repeat,
    },
}

/// Handle to the player thread. Dropping it stops playback.
#[derive(Debug)]
pub struct Player {
    tap: Arc<crate::analysis::Tap>,
    tx: Option<Sender<PlayerMessage>>,
    thread: Option<JoinHandle<()>>,
}

enum PlayerMessage {
    RadioSource(radio::Source<TrackSpec>),
    Control(Command),
    Output(Box<dyn AudioOutput>, Option<SoundSettings>),
}

impl Player {
    /// Starts the player thread with an output.
    ///
    /// # Panics
    /// Panics if the OS can't start a thread.
    #[must_use]
    pub fn spawn(output: Box<dyn AudioOutput>) -> (Self, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let (events, event_rx) = mpsc::channel();
        let tap = Arc::new(crate::analysis::Tap::default());
        let engine_tap = Arc::clone(&tap);
        let thread = std::thread::Builder::new()
            .name("tonearm-player".into())
            .spawn(move || Engine::new(output, events, engine_tap).run(&rx))
            .expect("start the player thread");
        (
            Self {
                tap,
                tx: Some(tx),
                thread: Some(thread),
            },
            event_rx,
        )
    }

    /// Read-only analysis of PCM accepted by the current output.
    #[must_use]
    pub fn tap(&self) -> Arc<crate::analysis::Tap> {
        Arc::clone(&self.tap)
    }

    /// Fetches suggestions on a separate thread, never on the audio thread.
    pub fn set_radio_source(&self, source: radio::Source<TrackSpec>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PlayerMessage::RadioSource(source));
        }
    }

    /// Sends a command. Commands after the thread stopped are ignored.
    pub fn send(&self, command: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PlayerMessage::Control(command));
        }
    }

    /// Hands the current decoder and queue over to another output on the audio thread.
    pub fn set_output(&self, output: Box<dyn AudioOutput>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PlayerMessage::Output(output, None));
        }
    }
    /// Switches device and its stored sound settings together, before the next write.
    pub fn set_output_with_sound(&self, output: Box<dyn AudioOutput>, sound: SoundSettings) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PlayerMessage::Output(output, Some(sound)));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Closing the channel ends the thread's loop.
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// How often position events are sent, in milliseconds of audio.
const POSITION_EVERY_MS: u64 = 250;
/// Previous restarts the track when it has played longer than this.
const RESTART_AFTER_MS: u64 = 3000;
/// How long a sleep timer's fade-out lasts.
const SLEEP_FADE_SECONDS: u64 = 10;

struct Current {
    decoder: Input,
    loudness: Option<Loudness>,
    start_frame: u64,
    buffer: Option<crate::BufferMonitor>,
    last_buffered_ms: Option<u64>,
    /// Require progress between retries so a damaged block cannot cause a loop.
    retry_after: u64,
}

/// The next decoder opens in the background. A crossfade may inspect it before the gapless join.
struct Prepared {
    // Dropping or consuming the prepared decoder cancels speculative work.
    _lifetime: Arc<()>,
    index: usize,
    receiver: Receiver<tonearm_core::Result<Current>>,
    ready: Option<tonearm_core::Result<Current>>,
    lookup: Option<smart::Lookup>,
}

impl Prepared {
    fn peek(&mut self) -> Option<&Current> {
        if self.ready.is_none() {
            self.ready = self.receiver.try_recv().ok();
        }
        self.ready.as_ref()?.as_ref().ok()
    }

    fn finish(self) -> Option<Current> {
        self.ready.or_else(|| self.receiver.recv().ok())?.ok()
    }
}

/// An open output and, if the device needs it, the conversion in front of it.
struct Sink {
    /// The decoded format this sink was opened for.
    source: AudioFormat,
    accepted: AudioFormat,
    session: Box<dyn OutputSession>,
    converter: Option<Converter>,
    /// Why conversion is needed, for the Signal Path.
    reason: String,
    chain: Chain,
    scratch: Vec<f64>,
}

impl Sink {
    /// Once the real route is known, render directly for its speakers.
    /// Explicit quality settings keep their precision; Auto follows the DAC.
    fn adapt_ambient(&mut self, cur: &mut Current) -> tonearm_core::Result<()> {
        let before = cur.decoder.info().format;
        cur.decoder.adapt(self.accepted)?;
        let source = cur.decoder.info().format;
        cur.start_frame = (cur.start_frame * u64::from(source.sample_rate))
            .div_ceil(u64::from(before.sample_rate));
        if source != self.source {
            self.converter = (source != self.accepted)
                .then(|| Converter::new(source, self.accepted))
                .transpose()?;
            self.source = source;
        }
        if let Some(converter) = &mut self.converter {
            converter.set_scene(true);
        }
        Ok(())
    }

    fn write(&mut self, block: &Block, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if self.chain.active() {
            self.chain.check_volume()?;
            let mut buf = std::mem::take(&mut self.scratch);
            buf.clear();
            let mut dry_tail = None;
            if let Some(c) = &mut self.converter {
                c.process_adjusted(block.samples(), &mut buf, |pcm| {
                    self.chain.normalize(pcm, usize::from(self.source.channels));
                });
            } else {
                let (processed, dry) = block
                    .samples()
                    .split_at(self.chain.processed_prefix(block.len()));
                crate::process::to_f64(processed, self.source.bit_depth, &mut buf);
                self.chain
                    .normalize(&mut buf, usize::from(self.source.channels));
                if !dry.is_empty() {
                    dry_tail = Some(dry);
                }
            }
            let result = self.emit(&mut buf, tap);
            self.scratch = buf;
            result?;
            if let Some(dry) = dry_tail {
                self.write_samples(dry, tap)?;
            }
            return Ok(());
        }
        let converted;
        let samples = if let Some(converter) = &mut self.converter {
            converted = converter.process(block);
            if converted.is_empty() {
                return Ok(());
            }
            converted.samples()
        } else {
            block.samples()
        };
        self.write_samples(samples, tap)
    }

    fn write_samples(
        &mut self,
        samples: crate::Samples<'_>,
        tap: &crate::analysis::Tap,
    ) -> tonearm_core::Result<()> {
        self.session.write(samples)?;
        tap.push(samples, self.accepted);
        Ok(())
    }

    /// Runs float samples through the chain and writes them.
    fn emit(&mut self, buf: &mut [f64], tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if buf.is_empty() {
            return Ok(());
        }
        let out = self.chain.process(buf);
        self.write_samples(out.samples(), tap)
    }

    /// A crossfade is still in source-rate float until this output performs its one final quantization.
    fn write_mix(
        &mut self,
        mixed: &mut [f64],
        tap: &crate::analysis::Tap,
    ) -> tonearm_core::Result<()> {
        let Some(converter) = &mut self.converter else {
            return self.emit(mixed, tap);
        };
        let mut buf = std::mem::take(&mut self.scratch);
        buf.clear();
        converter.process_mix(mixed, &mut buf);
        let result = self.emit(&mut buf, tap);
        self.scratch = buf;
        result
    }

    /// Drops buffered audio (seek, skip, stop).
    fn flush(&mut self) {
        self.chain.reset();
        if let Some(c) = self.converter.as_mut() {
            c.reset();
        }
        let _ = self.session.flush();
    }

    /// Plays out everything, including the converter's tail.
    fn drain(&mut self, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if self.chain.active() {
            if let Some(c) = self.converter.as_mut() {
                let mut buf = std::mem::take(&mut self.scratch);
                buf.clear();
                c.flush_f64(&mut buf);
                let result = self.emit(&mut buf, tap);
                self.scratch = buf;
                result?;
            }
        } else if let Some(c) = self.converter.as_mut() {
            let tail = c.flush();
            if !tail.is_empty() {
                self.session.write(tail.samples())?;
                tap.push(tail.samples(), self.accepted);
            }
        }
        self.session.drain()
    }
}

/// The Processing stage: conversion, the sound chain and a running crossfade, or `None` when
/// samples pass through untouched.
fn processing_stage(k: &Sink, fading: Option<FadeMode>) -> Option<Stage> {
    let parts = k.chain.describe(fading);
    let converted = k.converter.as_ref().map(|c| c.stage(&k.reason));
    if parts.is_empty() {
        return converted;
    }
    let extra = parts.join(" · ");
    let mut stage = if let Some(mut stage) = converted {
        stage.summary.push_str(" · ");
        stage.summary.push_str(&extra);
        stage
    } else {
        let mut stage = Stage::new(StageKind::Processing, StageStatus::Modified, extra);
        stage.input = Some(k.source);
        stage.output = Some(k.accepted);
        stage
    };
    match fading {
        Some(FadeMode::Aligned(plan)) => {
            let aligned = if plan.downbeat { "Downbeats" } else { "Beats" };
            stage.notes.push(format!(
                "{aligned} aligned with {:.0}% confidence. Playback speed is unchanged.",
                plan.confidence * 100.
            ));
        }
        Some(FadeMode::Fallback) => stage.notes.push(
            "Using a standard crossfade because reliable beat alignment was unavailable.".into(),
        ),
        _ => {}
    }
    if let Some(gain) = k.chain.gain.applied() {
        let source = match gain.source {
            tonearm_core::loudness::GainSource::ReplayGain => "ReplayGain",
            tonearm_core::loudness::GainSource::Measured => "Measured",
        };
        stage
            .properties
            .push(tonearm_core::signal_path::StageProperty::new(
                "Normalization source",
                None::<&str>,
                Some(source),
            ));
    }
    Some(stage)
}

struct Engine {
    radio: radio::Runner<TrackSpec>,
    radio_report: Option<radio::Status>,
    edit_revision: u64,
    radio_version: u64,
    auto_radio: Option<u8>,
    sound: SoundSettings,
    normalization: Normalization,
    volume: u8,
    crossfade: Option<u32>,
    smart: Option<smart::Planner>,
    /// Separate from user preferences so edits made while following apply
    /// to the next independent queue, without advancing this one early.
    mirror: bool,
    /// A sleep timer's stop point.
    stop_after: Option<StopPoint>,
    passage: Option<(u64, u64)>,
    /// Holds the ramp between closing one output and opening its replacement.
    pending_sleep: Option<crate::sound::chain::SleepFade>,
    /// The live chain owns this while an output is open.
    pending_overlay: Overlay,
    fade: Option<(Current, FadeMix)>,
    tap: Arc<crate::analysis::Tap>,
    output: Box<dyn AudioOutput>,
    events: Sender<Event>,
    queue: Vec<TrackSpec>,
    index: usize,
    current: Option<Current>,
    sink: Option<Sink>,
    state: PlaybackState,
    last_position_ms: Option<u64>,
    /// The next track, being opened in the background so it's ready (with its
    /// stream already buffering) when the current one ends.
    prepared: Option<Prepared>,
    shuffle: bool,
    repeat: Repeat,
    /// The queue in its order before shuffling, to restore it.
    unshuffled: Option<Vec<TrackSpec>>,
    /// Seed for shuffling (xorshift).
    seed: u64,
}

fn ms_to_frames(ms: u64, rate: u32) -> u64 {
    ms * u64::from(rate) / 1000
}

impl Engine {
    fn new(
        output: Box<dyn AudioOutput>,
        events: Sender<Event>,
        tap: Arc<crate::analysis::Tap>,
    ) -> Self {
        Self {
            tap,
            sound: SoundSettings::default(),
            normalization: Normalization::default(),
            volume: 100,
            radio: radio::Runner::default(),
            radio_report: None,
            edit_revision: 0,
            radio_version: 0,
            auto_radio: None,
            crossfade: None,
            smart: None,
            mirror: false,
            stop_after: None,
            passage: None,
            pending_sleep: None,
            pending_overlay: Overlay::default(),
            fade: None,
            output,
            events,
            queue: Vec::new(),
            index: 0,
            current: None,
            sink: None,
            state: PlaybackState::Stopped,
            last_position_ms: None,
            prepared: None,
            shuffle: false,
            repeat: Repeat::Off,
            unshuffled: None,
            seed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9E37_79B9, |d| u64::from(d.subsec_nanos()) ^ d.as_secs())
                | 1,
        }
    }

    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    fn set_state(&mut self, s: PlaybackState) {
        if s == PlaybackState::Stopped {
            self.clear_passage();
            self.mirror = false;
        }
        if self.state != s {
            self.state = s;
            self.tap.set_playing(s == PlaybackState::Playing);
            if s == PlaybackState::Stopped
                && self
                    .sink
                    .as_ref()
                    .is_some_and(|k| k.session.release_on_stop())
            {
                let _ = self.close_sink(false);
            } else if let Some(k) = self.sink.as_mut() {
                let _ = k.session.set_paused(s == PlaybackState::Paused);
            }
            self.emit(Event::State(s));
        }
    }

    fn run(mut self, rx: &Receiver<PlayerMessage>) {
        loop {
            let command = if self.state == PlaybackState::Playing {
                match rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            };
            match command {
                Some(PlayerMessage::RadioSource(source)) => self.radio.source = Some(source),
                Some(PlayerMessage::Control(c)) => self.handle(c),
                Some(PlayerMessage::Output(output, sound)) => {
                    self.change_output(output);
                    if let Some(s) = sound {
                        self.sound = s;
                    }
                }
                None => self.pump(),
            }
            self.refill();
        }
        // Let what was written finish before the session closes.
        if let Some(mut k) = self.sink.take() {
            let _ = k.drain(&self.tap);
        }
    }

    fn close_sink(&mut self, drain: bool) -> tonearm_core::Result<()> {
        if let Some(mut old) = self.sink.take() {
            let result = if drain {
                let result = old.drain(&self.tap);
                self.pending_sleep = old.chain.sleep_fade();
                result
            } else {
                Ok(())
            };
            self.tap.clear();
            self.pending_overlay = old.chain.overlay;
            self.pending_overlay.bind(None);
            result?;
        }
        Ok(())
    }

    fn change_output(&mut self, output: Box<dyn AudioOutput>) {
        let _ = self.close_sink(self.state == PlaybackState::Playing);
        self.last_position_ms = None;
        self.output = output;
    }

    /// Validate the requested decoder and first block before touching the old
    /// queue. A successful playing restore also requires a working output.
    #[allow(clippy::too_many_arguments)]
    fn restore(
        &mut self,
        queue: Vec<TrackSpec>,
        index: usize,
        ms: u64,
        play: bool,
        shuffle: bool,
        repeat: Repeat,
        mirror: bool,
        deadline: std::time::Instant,
        edit: QueueEdit,
        continuation: Option<radio::Continuation>,
    ) -> tonearm_core::Result<()> {
        use tonearm_core::Error;
        let spec = queue
            .get(index)
            .ok_or_else(|| Error::InvalidInput("Missing queue entry".into()))?;
        let ms = if matches!(&spec.source, TrackSource::Stream(s) if s.live()) {
            0
        } else {
            ms
        };
        let mut current = open_track(spec)?;
        let format = current.decoder.info().format;
        if ms > 0 {
            current.decoder.seek(
                current
                    .start_frame
                    .saturating_add(ms_to_frames(ms, format.sample_rate)),
            )?;
        }
        let mut block = if play {
            Some(
                current
                    .decoder
                    .next_block()?
                    .ok_or_else(|| Error::Decode("No audio at the requested position.".into()))?,
            )
        } else {
            None
        };
        if std::time::Instant::now() >= deadline {
            return Err(Error::Device("Playback request expired.".into()));
        }
        if play {
            if let Some(request) = current.decoder.ambient_request(true) {
                self.ensure_session(request)?;
                self.sink
                    .as_mut()
                    .expect("open output")
                    .adapt_ambient(&mut current)?;
                let accepted = current.decoder.info().format;
                if accepted != format {
                    // The validation block belongs to the old layout or clock.
                    current
                        .decoder
                        .seek(current.start_frame + ms_to_frames(ms, accepted.sample_rate))?;
                    block = current.decoder.next_block()?;
                }
            } else {
                self.ensure_session(format)?;
            }
        }
        self.edited(edit);
        self.flush();
        self.radio.clear();
        if !mirror && let Some(c) = continuation {
            self.radio.start(c.station, None, c.continuing);
        }
        self.queue = queue;
        self.prepared = None;
        self.unshuffled = None;
        self.index = index;
        self.shuffle = shuffle;
        self.repeat = repeat;
        self.mirror = mirror;
        self.emit_queue();
        self.emit_modes();
        self.became_current(current);
        self.emit(Event::Position { ms });
        self.set_state(if play {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        });
        if let Some(first) = block
            && let Err(e) = self.write_track_block(first)
        {
            self.set_state(PlaybackState::Paused);
            return Err(e);
        }
        Ok(())
    }

    fn load(&mut self, queue: Vec<TrackSpec>, start: usize, play: bool) {
        self.mirror = false;
        self.radio.clear();
        self.queue = queue;
        self.prepared = None;
        self.current = None;
        self.unshuffled = None;
        self.flush();
        if self.queue.is_empty() {
            self.index = 0;
            self.emit_queue();
            self.set_state(PlaybackState::Stopped);
            return;
        }
        self.index = start.min(self.queue.len() - 1);
        if self.shuffle {
            // Start with the chosen track; the rest follows in random order.
            self.unshuffled = Some(self.queue.clone());
            let first = self.queue.remove(self.index);
            self.shuffle_slice(0);
            self.queue.insert(0, first);
            self.index = 0;
        }
        self.emit_queue();
        self.open_current();
        if self.current.is_none() {
            return;
        }
        self.set_state(if play {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        });
    }

    fn play_current(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.current.is_none() {
            self.open_current();
        }
        if self.current.is_some() {
            self.set_state(PlaybackState::Playing);
        }
    }

    fn preview_ambient(&mut self, id: &str, mix: Option<&Mix>) {
        if self.queue.get(self.index).is_some_and(|t| t.id == id)
            && let Some(cur) = &mut self.current
        {
            cur.decoder.preview(mix);
        }
    }

    fn edited(&mut self, kind: QueueEdit) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.emit(Event::Edited {
            kind,
            revision: self.edit_revision,
        });
    }

    #[allow(clippy::too_many_lines)]
    fn handle(&mut self, command: Command) {
        let (command, kind) = match command {
            Command::External(c) => (*c, QueueEdit::External),
            other => (other, QueueEdit::Local),
        };
        let changes = match &command {
            Command::Load { .. } | Command::Radio { .. } => true,
            Command::Remove(i) => *i < self.queue.len(),
            Command::Insert { tracks, .. } => !tracks.is_empty(),
            Command::Move { from, to } => {
                from != to && *from < self.queue.len() && *to < self.queue.len()
            }
            Command::ClearUpcoming => self.index + 1 < self.queue.len(),
            Command::SetShuffle(on) => self.shuffle != *on && !self.queue.is_empty(),
            Command::SetRepeat(mode) => self.repeat != *mode && !self.queue.is_empty(),
            Command::ContinueRadio(_) | Command::StopRadio | Command::AdoptRadio(_) => {
                kind == QueueEdit::External
            }
            _ => false,
        };
        if changes {
            self.edited(kind);
        }
        if command.cancels_sleep_fade() {
            self.cancel_sleep_fade();
        }
        match command {
            c @ (Command::Radio { .. }
            | Command::ContinueRadio(_)
            | Command::AutoRadio(_)
            | Command::StopRadio) => self.handle_radio(c),
            Command::Fence(id) => self.emit(Event::Fence(id)),
            Command::External(_) => (),
            Command::AdoptRadio(c) => {
                if !self.mirror && !self.queue.is_empty() && c.station.valid() {
                    self.radio.start(c.station, None, c.continuing);
                }
            }
            Command::Programme { index, queue } => self.programme(index, queue),
            Command::LeaveMirror => self.mirror = false,
            Command::Restore {
                expected,
                edit,
                continuation,
                queue,
                index,
                position_ms,
                play,
                shuffle,
                repeat,
                mirror,
                deadline,
            } => {
                if expected.is_some_and(|expected| self.edit_revision != expected) {
                    self.emit(Event::Error {
                        index: None,
                        message: "The queue changed. Try again.".into(),
                    });
                    return;
                }
                if queue.is_empty() && matches!(edit, QueueEdit::Undo | QueueEdit::Redo) {
                    self.edited(edit);
                    self.load(queue, 0, false);
                    return;
                }
                if let Err(e) = self.restore(
                    queue,
                    index,
                    position_ms,
                    play,
                    shuffle,
                    repeat,
                    mirror,
                    deadline,
                    edit,
                    continuation,
                ) {
                    self.emit(Event::Error {
                        index: Some(index),
                        message: e.to_string(),
                    });
                }
            }
            Command::StopAfter(point) => self.stop_after = point,
            Command::SetAmbientOverlay { mix, level } => self.set_overlay(mix, level),
            Command::PreviewAmbient { id, mix } => self.preview_ambient(&id, mix.as_deref()),
            Command::SleepFade => self.sleep_fade(),
            Command::SetSound(settings) => self.set_sound(settings),
            Command::SetNormalization(settings) => {
                self.normalization = settings.clamped();
                self.apply_normalization(true);
                self.report();
            }
            Command::SetVolume(level) => self.set_volume(level),
            Command::SetCrossfade(seconds) => self.set_crossfade(seconds, false),
            Command::SetSmartCrossfade(seconds) => self.set_crossfade(Some(seconds), true),
            Command::Load { queue, start, play } => {
                self.load(queue, start, play);
                if let Some(level) = self.auto_radio {
                    self.continue_radio(level);
                }
            }
            Command::Play => self.play_current(),
            Command::Pause => {
                if self.state == PlaybackState::Playing {
                    self.set_state(PlaybackState::Paused);
                }
            }
            Command::Stop => {
                self.radio.clear();
                self.flush();
                self.report();
                self.current = None;
                self.prepared = None;
                self.set_state(PlaybackState::Stopped);
            }
            Command::Seek(ms) => self.seek(ms),
            Command::Passage { id, range } => self.set_passage(id, range),
            Command::Next => self.skip_next(),
            edit @ (Command::Jump(_)
            | Command::Insert { .. }
            | Command::Remove(_)
            | Command::Move { .. }
            | Command::ClearUpcoming
            | Command::SetShuffle(_)
            | Command::SetRepeat(_)) => self.handle_edit(edit),
            Command::Previous => {
                self.radio.invalidate();
                if self.index == 0
                    || (self.position_ms() > RESTART_AFTER_MS && !self.current_live())
                {
                    self.seek(0);
                } else {
                    self.flush();
                    self.index -= 1;
                    self.open_current();
                }
            }
        }
    }

    fn programme(&mut self, index: usize, queue: Vec<TrackSpec>) {
        if !self.mirror || index != self.index || self.current.is_none() {
            return;
        }
        let Some((now, first)) = self.queue.get(index).zip(queue.first()) else {
            return;
        };
        let same = |a: &TrackSpec, b: &TrackSpec| {
            a.id == b.id && a.start_ms == b.start_ms && a.end_ms == b.end_ms
        };
        if !same(now, first) {
            return;
        }
        // Preserve the decoder for the active track. A changed successor
        // invalidates any speculative open for the previous schedule.
        if !self
            .queue
            .get(index + 1)
            .zip(queue.get(1))
            .is_some_and(|(a, b)| same(a, b))
        {
            self.prepared = None;
        } else if let Some(prepared) = &mut self.prepared {
            prepared.index = 1;
        }
        self.queue = queue;
        self.index = 0;
        if self.prepared.is_none() {
            self.prepare_next();
        }
        self.emit_queue();
    }

    /// Next skips the track even when repeating it.
    fn skip_next(&mut self) {
        let next = if self.index + 1 < self.queue.len() {
            Some(self.index + 1)
        } else {
            (self.repeat != Repeat::Off && !self.queue.is_empty()).then_some(0)
        };
        if let Some(n) = next {
            self.flush();
            self.index = n;
            self.prepared = None;
            self.open_current();
        } else if self.fade.take().is_some() {
            self.report();
        }
    }

    fn handle_radio(&mut self, command: Command) {
        match command {
            Command::Radio { station, queue } => {
                self.repeat = Repeat::Off;
                self.shuffle = false;
                self.emit_modes();
                self.load(queue, 0, true);
                if self.current.is_some() {
                    self.radio.start(station, None, false);
                }
            }
            Command::ContinueRadio(level) => self.continue_radio(level),
            Command::StopRadio => self.radio.clear(),
            Command::AutoRadio(level) => {
                self.auto_radio = level;
                if self.radio.status().is_none_or(|s| s.continuing) {
                    if let Some(level) = level {
                        self.continue_radio(level);
                    } else {
                        self.radio.clear();
                    }
                }
            }
            _ => unreachable!("radio commands only"),
        }
    }

    fn continue_radio(&mut self, level: u8) {
        if self.radio.status().is_some() {
            self.radio.balance(level);
        } else if self.current.is_some()
            && let Some(station) = self
                .queue
                .last()
                .and_then(|t| t.id.parse().ok())
                .and_then(|id| radio::Station::from_track(id, level))
        {
            self.radio.start(station, None, true);
        }
    }

    fn refill(&mut self) {
        if self.radio.status().is_none() && self.radio_report.is_none() {
            return;
        }
        if self.state == PlaybackState::Playing
            && self.repeat == Repeat::Off
            && self.stop_after.is_none()
            && self.pending_sleep.is_none()
            && !self.sink.as_ref().is_some_and(|s| s.chain.sleeping())
            && let Some(tracks) = self.radio.poll(self.index, self.queue.len(), |i| {
                self.queue[i].id.parse().unwrap_or_default()
            })
        {
            self.edited(QueueEdit::Refill);
            // Retain a bounded Back history without disturbing pending user edits.
            if self.index > radio::HISTORY * 2 {
                self.queue.drain(..self.index - radio::HISTORY);
                self.index = radio::HISTORY;
                self.prepared = None;
            }
            self.queue.extend(tracks);
            if self.prepared.is_none() {
                self.prepare_next();
            }
            self.emit_queue();
        }
        if self.radio.version() != self.radio_version
            || self.radio.status() != self.radio_report.as_ref()
        {
            self.radio_version = self.radio.version();
            self.radio_report = self.radio.status().cloned();
            self.emit(Event::Continuation(self.radio.continuation()));
            self.emit(Event::Radio(self.radio_report.clone()));
        }
    }

    fn sleep_fade(&mut self) {
        if self.state != PlaybackState::Playing {
            return;
        }
        let started = self.sink.as_mut().is_some_and(|k| {
            k.chain
                .start_sleep_fade(SLEEP_FADE_SECONDS * u64::from(k.accepted.sample_rate))
        });
        if started {
            self.report();
        } else {
            self.set_state(PlaybackState::Paused);
            self.emit(Event::Stopped(StopReason::SleepFade));
        }
    }

    fn cancel_sleep_fade(&mut self) {
        self.pending_sleep = None;
        if let Some(k) = self.sink.as_mut().filter(|k| k.chain.sleeping()) {
            k.chain.stop_sleep_fade();
            self.report();
        }
    }

    fn set_overlay(&mut self, mix: Option<Box<Mix>>, level: u8) {
        if let Some(error) = mix.as_deref().and_then(|m| m.validate().err()) {
            self.emit(Event::Error {
                index: None,
                message: error.into(),
            });
            return;
        }
        let overlay = self
            .sink
            .as_mut()
            .map_or(&mut self.pending_overlay, |k| &mut k.chain.overlay);
        overlay.set(mix, level, self.state == PlaybackState::Playing);
        self.report();
    }

    fn set_volume(&mut self, level: u8) {
        let level = level.min(100);
        if self.volume != level {
            self.volume = level;
            if let Some(sink) = &mut self.sink {
                sink.chain
                    .set_volume(level, self.state == PlaybackState::Playing);
            }
            self.report();
        }
    }

    fn apply_normalization(&mut self, live: bool) {
        let (Some(sink), Some(track)) = (&mut self.sink, self.queue.get(self.index)) else {
            return;
        };
        if let Some(converter) = &mut sink.converter {
            converter.set_scene(match &track.source {
                TrackSource::Ambient(_) => true,
                TrackSource::Stream(stream) => stream.ambient(),
                TrackSource::File(_) => false,
            });
        }
        let same_album = |i| {
            self.queue.get(i).is_some_and(|other: &TrackSpec| {
                other.id != track.id && track.album_id.is_some() && other.album_id == track.album_id
            })
        };
        let album_run = !self.shuffle
            && (self.index.checked_sub(1).is_some_and(same_album) || same_album(self.index + 1));
        let pcm = matches!(
            sink.source.encoding,
            tonearm_core::signal_path::SampleEncoding::PcmFloat
                | tonearm_core::signal_path::SampleEncoding::PcmInt
        );
        let gain = if pcm && !matches!(track.source, TrackSource::Ambient(_)) {
            self.normalization
                .resolve(track.loudness, track.replay_gain, album_run)
        } else {
            None
        };
        let ramp = if live && self.state == PlaybackState::Playing {
            sink.source.sample_rate / 100
        } else {
            0
        };
        sink.chain.gain.set(gain, ramp);
    }

    fn set_sound(&mut self, settings: SoundSettings) {
        if self.sound == settings {
            return;
        }
        if self.sound.channels != settings.channels
            && self.sink.as_ref().is_some_and(|s| {
                s.source.channels >= 6
                    || self
                        .current
                        .as_ref()
                        .and_then(|cur| cur.decoder.ambient_channels())
                        .is_some_and(|n| n >= 6)
            })
        {
            // Reopen at the next block just like a physical route change.
            let _ = self.close_sink(self.state == PlaybackState::Playing);
            self.last_position_ms = None;
        } else if let Some(sink) = &mut self.sink {
            sink.chain.update(&settings);
        }
        self.sound = settings;
        self.report();
    }

    /// Queue edits, shuffle and repeat.
    fn handle_edit(&mut self, command: Command) {
        self.radio.invalidate();
        match command {
            Command::Jump(i) => {
                if i < self.queue.len() {
                    self.flush();
                    self.index = i;
                    self.prepared = None;
                    self.open_current();
                    if self.current.is_some() && self.state != PlaybackState::Playing {
                        self.set_state(PlaybackState::Playing);
                    }
                }
            }
            Command::Insert { at, tracks } => {
                let at = at.min(self.queue.len());
                let n = tracks.len();
                self.queue.splice(at..at, tracks);
                if self.current.is_some() && at <= self.index {
                    self.index += n;
                }
                self.queue_changed();
            }
            Command::Remove(i) => self.remove(i),
            Command::Move { from, to } => {
                if from < self.queue.len() && to < self.queue.len() && from != to {
                    let t = self.queue.remove(from);
                    self.queue.insert(to, t);
                    self.index = moved_index(self.index, from, to);
                    self.queue_changed();
                }
            }
            Command::SetShuffle(on) => {
                if on != self.shuffle {
                    self.shuffle = on;
                    if on {
                        self.unshuffled = Some(self.queue.clone());
                        self.shuffle_slice(self.index + 1);
                    } else {
                        self.restore_order();
                    }
                    if !self.queue.is_empty() {
                        self.queue_changed();
                    }
                }
                self.apply_normalization(true);
                self.report();
                self.emit_modes();
            }
            Command::SetRepeat(r) => {
                self.repeat = r;
                if r == Repeat::One && self.fade.take().is_some() {
                    self.report();
                }
                // The next track to prepare may have changed.
                self.prepared = None;
                if self.current.is_some() {
                    self.prepare_next();
                }
                self.emit_modes();
            }
            Command::ClearUpcoming => {
                self.radio.clear();
                self.queue.truncate(self.index + 1);
                self.queue_changed();
            }
            _ => {}
        }
    }

    fn emit_modes(&self) {
        self.emit(Event::Modes {
            shuffle: self.shuffle,
            repeat: self.repeat,
        });
    }

    fn emit_queue(&self) {
        self.emit(Event::Queue {
            ids: self.queue.iter().map(|t| t.id.clone()).collect(),
            index: self.index,
        });
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// Fisher–Yates over the queue from `from` on.
    fn shuffle_slice(&mut self, from: usize) {
        let n = self.queue.len();
        for i in (from + 1..n).rev() {
            let span = u64::try_from(i - from + 1).unwrap_or(1);
            let j = from + usize::try_from(self.random() % span).unwrap_or(0);
            self.queue.swap(i, j);
        }
    }

    /// Puts what follows the current track back in its pre-shuffle order.
    fn restore_order(&mut self) {
        let Some(original) = self.unshuffled.take() else {
            return;
        };
        let upcoming: Vec<TrackSpec> = self.queue.drain(self.index + 1..).collect();
        let mut used = vec![false; original.len()];
        let mut keyed: Vec<(usize, TrackSpec)> = upcoming
            .into_iter()
            .map(|t| {
                let pos = original
                    .iter()
                    .enumerate()
                    .position(|(k, o)| !used[k] && *o == t)
                    .unwrap_or(usize::MAX);
                if let Some(u) = used.get_mut(pos) {
                    *u = true;
                }
                (pos, t)
            })
            .collect();
        keyed.sort_by_key(|(pos, _)| *pos);
        self.queue.extend(keyed.into_iter().map(|(_, t)| t));
    }

    /// Whether the stop point ends playback before the track at `next`.
    fn stop_applies(&self, next: usize) -> bool {
        match self.stop_after {
            None => false,
            Some(StopPoint::Track) => true,
            Some(StopPoint::Album) => {
                let album = |i: usize| self.queue.get(i).and_then(|t| t.album_id.as_deref());
                next <= self.index
                    || album(self.index).is_none()
                    || album(self.index) != album(next)
            }
        }
    }

    /// The track that follows the current one, given the repeat mode.
    fn next_index(&self) -> Option<usize> {
        match self.repeat {
            Repeat::One => Some(self.index),
            _ if self.index + 1 < self.queue.len() => Some(self.index + 1),
            Repeat::All if !self.queue.is_empty() => Some(0),
            _ => None,
        }
    }

    /// After an edit: tell the UI, and open the new next track early.
    fn queue_changed(&mut self) {
        self.prepared = None;
        if self.current.is_some() {
            self.prepare_next();
        }
        self.emit_queue();
    }

    fn remove(&mut self, i: usize) {
        if i >= self.queue.len() {
            return;
        }
        self.queue.remove(i);
        if i < self.index {
            self.index -= 1;
            self.queue_changed();
        } else if i == self.index && self.current.is_some() {
            // The current track went: play what now sits in its place.
            self.flush();
            self.prepared = None;
            self.current = None;
            let ended = self.index >= self.queue.len();
            self.index = self.index.min(self.queue.len().saturating_sub(1));
            self.queue_changed();
            if ended {
                self.finish_queue();
            } else {
                self.open_current();
            }
        } else {
            self.index = self.index.min(self.queue.len().saturating_sub(1));
            self.queue_changed();
        }
    }

    fn flush(&mut self) {
        self.fade = None;
        self.tap.clear();
        if let Some(k) = self.sink.as_mut() {
            k.flush();
        }
    }

    fn current_live(&self) -> bool {
        self.queue
            .get(self.index)
            .is_some_and(|t| matches!(&t.source,TrackSource::Stream(s) if s.live()))
    }

    fn clear_passage(&mut self) {
        if self.passage.take().is_some() {
            self.emit(Event::Passage(None));
        }
    }

    fn set_passage(&mut self, id: String, range: Option<(u64, u64)>) {
        if self.queue.get(self.index).is_none_or(|t| t.id != id) {
            return;
        }
        let Some((a, b)) = range else {
            self.clear_passage();
            return;
        };
        let Some(cur) = self.current.as_ref() else {
            return;
        };
        let rate = cur.decoder.info().format.sample_rate;
        let end = cur.decoder.end().or(cur.decoder.info().total_frames);
        if self.mirror
            || self.current_live()
            || !matches!(cur.decoder, Input::File(_))
            || b.saturating_sub(a) < 100
            || b > u64::MAX / u64::from(rate.max(1))
            || end.is_none_or(|limit| ms_to_frames(b, rate) > limit.saturating_sub(cur.start_frame))
        {
            self.emit(Event::Error {
                index: Some(self.index),
                message: "Choose a passage of at least 100 ms within a seekable track.".into(),
            });
            return;
        }
        let start = cur.start_frame + ms_to_frames(a, rate);
        let cur = self.current.as_mut().expect("active decoder");
        if let Err(e) = cur.decoder.seek(start) {
            self.emit(Event::Error {
                index: Some(self.index),
                message: e.to_string(),
            });
            return;
        }
        self.flush();
        self.passage = Some((a, b));
        self.last_position_ms = None;
        self.emit(Event::Passage(Some((id, a, b))));
        self.emit(Event::Position { ms: a });
        self.report();
    }

    // Temporarily narrow the decoder's CUE limit. Rewind before accepting
    // another command, without flushing the output or dropping the tail at B.
    fn passage_block(cur: &mut Current, a: u64, b: u64) -> tonearm_core::Result<Option<Block>> {
        let rate = cur.decoder.info().format.sample_rate;
        let end = cur.start_frame + ms_to_frames(b, rate);
        let original = cur.decoder.end();
        cur.decoder.set_end(Some(end));
        let block = cur.decoder.next_block();
        cur.decoder.set_end(original);
        if matches!(block, Ok(Some(_))) && cur.decoder.position() >= end {
            cur.decoder.seek(cur.start_frame + ms_to_frames(a, rate))?;
            cur.last_buffered_ms = None;
        }
        block
    }

    fn seek(&mut self, ms: u64) {
        if self.passage.is_some_and(|(a, b)| !(a..b).contains(&ms)) {
            self.clear_passage();
        }
        if self.current_live() {
            return;
        }
        let Some(cur) = self.current.as_mut() else {
            return;
        };
        let rate = cur.decoder.info().format.sample_rate;
        let target = cur.start_frame + ms_to_frames(ms, rate);
        match cur.decoder.seek(target) {
            Ok(()) => {
                cur.last_buffered_ms = None;
                self.flush();
                self.last_position_ms = None;
                self.emit(Event::Position { ms });
                self.report();
                self.report_buffer();
            }
            Err(e) => self.emit(Event::Error {
                index: Some(self.index),
                message: e.to_string(),
            }),
        }
    }

    fn report_output_buffer(&self) {
        let Some(sink) = &self.sink else { return };
        let levels = sink.session.buffer_status();
        let depth = levels.and_then(|b| b.queued_ms).or_else(|| {
            if self.tap.active() {
                sink.session.playback_delay_ms()
            } else {
                None
            }
        });
        self.tap.set_delay_ms(depth);
        if let Some(levels) = levels {
            self.emit(Event::OutputBuffer(levels));
        }
    }

    fn report_buffer(&mut self) {
        let Some(cur) = &mut self.current else { return };
        let Some((end, size)) = cur.buffer.as_ref().and_then(|read| read()) else {
            return;
        };
        let info = cur.decoder.info();
        let Some(total) = info.total_frames else {
            return;
        };
        if size == 0 {
            return;
        }
        // Byte-to-time mapping is approximate for variable bitrate recordings.
        // Clip the estimate to the current track when a CUE shares one file.
        let frame = u64::try_from(u128::from(total) * u128::from(end.min(size)) / u128::from(size))
            .unwrap_or(total);
        let frame = frame
            .min(cur.decoder.end().unwrap_or(total))
            .saturating_sub(cur.start_frame);
        let ms = frame.saturating_mul(1000) / u64::from(info.format.sample_rate.max(1));
        if cur.last_buffered_ms != Some(ms) {
            cur.last_buffered_ms = Some(ms);
            self.emit(Event::Buffered { ms });
        }
    }

    fn position_ms(&self) -> u64 {
        self.current.as_ref().map_or(0, |c| {
            let rate = u64::from(c.decoder.info().format.sample_rate);
            c.decoder.position().saturating_sub(c.start_frame) * 1000 / rate.max(1)
        })
    }

    fn skip_offline(&mut self) {
        self.fade = None;
        // Keep played history and available upcoming entries, in their current order.
        let mut tail = self.queue.split_off(self.index);
        let before = tail.len();
        let mut entries = tail.drain(..);
        entries.next(); // The current open already confirmed this entry is unavailable.
        self.queue
            .extend(entries.filter(
                |t| !matches!(&t.source,TrackSource::Stream(s) if s.unavailable_offline()),
            ));
        self.prepared = None;
        let skipped = before - (self.queue.len() - self.index);
        self.emit(Event::SkippedOffline(skipped));
        self.emit(Event::Queue {
            ids: self.queue.iter().map(|t| t.id.clone()).collect(),
            index: self.index.min(self.queue.len().saturating_sub(1)),
        });
    }

    /// Opens the track at `self.index`, skipping tracks that fail to open.
    fn open_current(&mut self) {
        while self.index < self.queue.len() {
            let spec = self.queue[self.index].clone();
            let opened = match self.prepared.take() {
                // An early open that failed (say the server was busy) gets a
                // second chance now.
                Some(next) if next.index == self.index => {
                    next.finish().map_or_else(|| open_track(&spec), Ok)
                }
                _ => open_track(&spec),
            };
            // Streams get one more try: a busy server or a dropped connection
            // shouldn't skip the track.
            let opened = match opened {
                Err(
                    error @ (tonearm_core::Error::ProviderUnavailable(_)
                    | tonearm_core::Error::UnavailableOffline),
                ) => Err(error),
                Err(_) if matches!(spec.source, TrackSource::Stream(_)) => {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    open_track(&spec)
                }
                other => other,
            };
            match opened {
                Ok(cur) => {
                    self.became_current(cur);
                    return;
                }
                Err(tonearm_core::Error::ProviderUnavailable(message)) => {
                    // A disabled source, expired account or throttling applies
                    // to the queue. Leave it intact for retry after relinking.
                    self.current = None;
                    self.emit(Event::Error {
                        index: Some(self.index),
                        message,
                    });
                    self.set_state(PlaybackState::Stopped);
                    return;
                }
                Err(tonearm_core::Error::UnavailableOffline) => self.skip_offline(),
                Err(e) => {
                    self.emit(Event::Error {
                        index: Some(self.index),
                        message: e.to_string(),
                    });
                    self.index += 1;
                }
            }
        }
        self.current = None;
        self.finish_queue();
    }

    /// Makes `cur` the playing track at `self.index`.
    fn became_current(&mut self, cur: Current) {
        self.clear_passage();
        self.radio.advance();
        if let Some(sink) = &mut self.sink {
            sink.chain.clear_clip();
        }
        // A PCM fade cannot cross into DSD. Pause before decoding its first block.
        if (self.pending_sleep.is_some() || self.sink.as_ref().is_some_and(|k| k.chain.sleeping()))
            && !matches!(
                cur.decoder.info().format.encoding,
                tonearm_core::signal_path::SampleEncoding::PcmInt
                    | tonearm_core::signal_path::SampleEncoding::PcmFloat
            )
        {
            if let Some(k) = self.sink.as_mut() {
                let _ = k.drain(&self.tap);
            }
            self.cancel_sleep_fade();
            self.set_state(PlaybackState::Paused);
            self.emit(Event::Stopped(StopReason::SleepFade));
        }
        if let Some(levels) = cur.loudness {
            self.queue[self.index].loudness = levels;
        }
        self.current = Some(cur);
        self.apply_normalization(false);
        self.bind_overlay();
        self.last_position_ms = None;
        self.emit(Event::Track {
            index: self.index,
            id: self.queue[self.index].id.clone(),
        });
        self.report();
        self.prepare_next();
    }

    fn bind_overlay(&mut self) {
        if let Some(sink) = &mut self.sink {
            let music = self.queue.get(self.index).is_some_and(|t| match &t.source {
                TrackSource::Ambient(_) => false,
                TrackSource::Stream(stream) => !stream.ambient(),
                TrackSource::File(_) => true,
            });
            sink.chain.overlay.bind(music.then_some(sink.accepted));
        }
    }

    /// Starts opening the track after the current one.
    fn prepare_next(&mut self) {
        if self.current_live() {
            return;
        }
        let Some(next) = self.next_index() else {
            return;
        };
        let Some(spec) = self.queue.get(next).cloned() else {
            return;
        };
        if matches!(&spec.source, TrackSource::Stream(s) if s.live()) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let follow = self
            .queue
            .get(next + 1)
            .and_then(|track| match &track.source {
                TrackSource::Stream(s)
                    if self.repeat != Repeat::One
                        && !s.live()
                        && track.id != spec.id
                        && track.id != self.queue[self.index].id =>
                {
                    Some(s.clone())
                }
                _ => None,
            });
        let lifetime = Arc::new(());
        let alive = Arc::downgrade(&lifetime);
        let started = std::thread::Builder::new()
            .name("tonearm-prepare".into())
            .spawn(move || {
                let result = open_track(&spec);
                let ready = result.is_ok();
                if tx.send(result).is_ok()
                    && ready
                    && let Some(s) = follow
                {
                    s.prefetch(&|| alive.strong_count() != 0);
                }
            });
        if started.is_ok() {
            self.prepared = Some(Prepared {
                _lifetime: lifetime,
                index: next,
                receiver: rx,
                ready: None,
                lookup: None,
            });
        }
    }

    fn finish_queue(&mut self) {
        self.radio.clear();
        self.stop_after = None;
        if let Some(k) = self.sink.as_mut() {
            let _ = k.drain(&self.tap);
        }
        self.cancel_sleep_fade();
        self.index = self.queue.len().saturating_sub(1);
        self.set_state(PlaybackState::Stopped);
        self.emit(Event::QueueEnded);
    }

    /// Reports the Signal Path for the current track, if the sink that will
    /// play it is known.
    fn report(&self) {
        if let (Some(cur), Some(k)) = (&self.current, &self.sink)
            && k.source == cur.decoder.info().format
        {
            let spec = &self.queue[self.index];
            let processing = processing_stage(k, self.fade.as_ref().map(|(_, mix)| mix.mode));
            let mut path = report::build(
                &spec.source,
                cur.decoder.info(),
                processing,
                k.session.as_ref(),
            );
            if let Some(requested) = cur.decoder.ambient_channels()
                && let Some(decoder) = path
                    .stages
                    .iter_mut()
                    .find(|s| s.kind == StageKind::Decoder)
            {
                let channels = k.source.channels;
                if channels == 8 {
                    decoder.summary.push_str(" · 7.1 PCM");
                } else if channels == 6 {
                    decoder.summary.push_str(" · 5.1 PCM");
                } else if requested >= 6 {
                    decoder.summary.push_str(" · stereo fallback");
                }
                if requested > channels {
                    decoder.status = StageStatus::Modified;
                    decoder.notes.push(format!(
                        "Rendered for the active {channels}-channel output and speaker settings."
                    ));
                }
            }
            self.emit(Event::SignalPath(path));
        }
    }

    /// Try all usable depths and rates before falling back to fewer speakers.
    fn open_layout(
        &mut self,
        format: AudioFormat,
    ) -> tonearm_core::Result<(Box<dyn OutputSession>, String)> {
        let request = |format| OutputRequest {
            format,
            exclusive: true,
        };
        match self.output.open(request(format)) {
            Ok(session) => Ok((session, String::new())),
            Err(tonearm_core::Error::UnsupportedFormat(why)) => {
                let target = self
                    .output
                    .capabilities(format.channels)
                    .and_then(|caps| choose_format(format, &caps))
                    .filter(|target| *target != format)
                    .ok_or_else(|| tonearm_core::Error::UnsupportedFormat(why.clone()))?;
                Ok((self.output.open(request(target))?, why))
            }
            Err(error) => Err(error),
        }
    }

    fn open_output(
        &mut self,
        mut format: AudioFormat,
    ) -> tonearm_core::Result<(Box<dyn OutputSession>, String)> {
        use tonearm_core::signal_path::SampleEncoding::{PcmFloat, PcmInt};
        let source = format.channels;
        if !matches!(source, 6 | 8) || !matches!(format.encoding, PcmInt | PcmFloat) {
            return self.open_layout(format);
        }
        let limit = u16::from(self.sound.channels.limit());
        for channels in [8, 6, 2] {
            if channels > source.min(limit)
                || (channels > 2 && !self.output.supports_surround(channels))
            {
                continue;
            }
            format.channels = channels;
            match self.open_layout(format) {
                Ok((session, mut reason)) => {
                    if channels < source {
                        reason = if limit < source && channels == limit {
                            format!("The output profile limits playback to {channels} channels.")
                        } else {
                            format!("The route accepted {channels} of {source} channels.")
                        };
                    }
                    return Ok((session, reason));
                }
                Err(error) if channels > 2 => {
                    tracing::debug!(%error, channels, "retrying with fewer speakers");
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("stereo is always attempted")
    }

    /// Makes sure an output for `format` is open: as it is if the device takes
    /// it, otherwise converted to the closest format the device supports.
    fn ensure_session(&mut self, format: AudioFormat) -> tonearm_core::Result<()> {
        if self
            .sink
            .as_ref()
            .is_some_and(|k| k.source == format && !k.session.needs_reopen())
        {
            return Ok(());
        }
        self.close_sink(true)?;
        let (session, reason) = self.open_output(format)?;
        let accepted = session.accepted_format();
        let converter = (accepted != format)
            .then(|| Converter::new(format, accepted))
            .transpose()?;
        let mut chain = Chain::new(accepted);
        chain.set(&self.sound);
        chain.set_volume(self.volume, false);
        chain.check_volume()?;
        if let Some(fade) = self.pending_sleep.take() {
            chain.resume_sleep_fade(fade, SLEEP_FADE_SECONDS * u64::from(accepted.sample_rate));
        }
        chain.overlay = std::mem::take(&mut self.pending_overlay);
        self.sink = Some(Sink {
            chain,
            scratch: Vec::new(),
            source: format,
            accepted,
            session,
            converter,
            reason: if reason.is_empty() {
                format!(
                    "The output accepted a different format than {}.",
                    report::describe(&format)
                )
            } else {
                format!(
                    "The output could not play {} directly. {reason}",
                    report::describe(&format)
                )
            },
        });
        self.bind_overlay();
        self.apply_normalization(false);
        // Generated sources adapt to the accepted layout immediately
        // after opening. Only publish the final path from negotiate_ambient.
        if !self
            .current
            .as_ref()
            .is_some_and(|cur| matches!(cur.decoder, Input::Generated(_)))
        {
            self.report();
        }
        Ok(())
    }

    fn set_crossfade(&mut self, seconds: Option<u32>, smart: bool) {
        self.crossfade = seconds.map(|s| s.clamp(1, 15));
        if let Some(prepared) = self.prepared.as_mut() {
            prepared.lookup = None;
        }
        if !smart {
            self.smart = None;
        } else if self.smart.is_none() {
            self.smart = smart::Planner::start();
        }
        if self.crossfade.is_none() && self.fade.take().is_some() {
            self.report();
        }
    }

    /// If this block crosses the precise fade boundary, take the already-open next track.
    /// A slow or failed prefetch leaves the ordinary gapless transition in charge.
    fn next_fade(&mut self, frames: usize) -> Option<(usize, usize, Current, FadeMix)> {
        if self.mirror || self.passage.is_some() {
            return None;
        }
        let seconds = self.crossfade?;
        let cur = self.current.as_ref()?;
        let next = self.next_index()?;
        if self.stop_applies(next) {
            return None;
        }
        let (from, to) = (&self.queue[self.index], &self.queue[next]);
        if self.repeat == Repeat::One || from.album_id.is_some() && from.album_id == to.album_id {
            return None;
        }
        let info = cur.decoder.info();
        let format = info.format;
        let end = cur.decoder.end().or(info.total_frames)?;
        let length = end.saturating_sub(cur.start_frame);
        let rate = u64::from(format.sample_rate);
        let total = u64::from(seconds) * rate;
        if length < 2 * total {
            return None;
        }
        let earliest = end - total;
        let after = cur.decoder.position();
        let before = after.saturating_sub(frames as u64);
        if self.smart.is_none() && !(before..after).contains(&earliest) {
            return None;
        }
        let prepared = self.prepared.as_mut().filter(|p| p.index == next)?;
        let next_track = prepared.peek()?;
        let in_info = next_track.decoder.info();
        let in_length = next_track
            .decoder
            .end()
            .or(in_info.total_frames)
            .map(|n| n.saturating_sub(next_track.start_frame));
        let mut count = fade_frames(&FadeCheck {
            seconds: Some(seconds),
            repeat_one: false,
            albums: (from.album_id.as_deref(), to.album_id.as_deref()),
            formats: (format, in_info.format),
            lengths: (Some(length), in_length),
        })?;
        let mut mode = FadeMode::Fixed;
        if let Some(planner) = &self.smart {
            if prepared.lookup.is_none() && before < earliest {
                let durations = (
                    length.checked_mul(1000)? / rate,
                    in_length?.checked_mul(1000)? / rate,
                );
                prepared.lookup = planner.request(from, to, durations, seconds * 1000);
            }
            if after <= earliest {
                return None;
            }
            mode = if let Some(plan) = prepared.lookup.as_mut().and_then(smart::Lookup::transition)
            {
                count = ms_to_frames(u64::from(plan.length_ms), format.sample_rate);
                FadeMode::Aligned(plan)
            } else {
                FadeMode::Fallback
            };
        }
        let boundary = end - count;
        if !(before..after).contains(&boundary) {
            return None;
        }
        let prefix = usize::try_from(boundary - before).ok()? * usize::from(format.channels);
        let mut mix = FadeMix::new(format, count);
        mix.mode = mode;
        Some((prefix, next, self.prepared.take()?.finish()?, mix))
    }

    fn write_track_block(&mut self, mut block: Block) -> tonearm_core::Result<()> {
        let channels = usize::from(self.sink.as_ref().expect("open output").source.channels);
        let frames = block.len() / channels;
        if let Some((outgoing, mix)) = self.fade.as_mut() {
            let overlap = frames.min(usize::try_from(mix.remaining()).unwrap_or(usize::MAX));
            let tail = (overlap < frames).then(|| block.split_off(overlap * channels));
            while mix.wants_outgoing(overlap) {
                match outgoing.decoder.next_block() {
                    Ok(Some(b)) => mix.push_outgoing(&b),
                    Ok(None) | Err(_) => mix.outgoing_ended(),
                }
            }
            let sink = self.sink.as_mut().expect("open output");
            let mixed = mix.mix(&block, &mut sink.chain.gain);
            sink.write_mix(mixed, &self.tap)?;
            if mix.finished() {
                if sink.chain.take_report_change() {
                    self.report();
                }
                self.fade = None;
                self.report();
            }
            if let Some(tail) = tail {
                return self.write_track_block(tail);
            }
        } else if let Some((prefix, next, incoming, mut mix)) = self.next_fade(frames) {
            let overlap = block.split_off(prefix);
            if !block.is_empty() {
                self.sink
                    .as_mut()
                    .expect("open output")
                    .write(&block, &self.tap)?;
            }
            mix.gain = self.sink.as_ref().expect("open output").chain.gain;
            mix.push_outgoing(&overlap);
            self.fade = self.current.take().map(|old| (old, mix));
            self.emit(Event::TrackEnded);
            self.index = next;
            // The position update at the end of this pump now belongs to the incoming track.
            self.became_current(incoming);
        } else {
            self.sink
                .as_mut()
                .expect("open output")
                .write(&block, &self.tap)?;
        }
        Ok(())
    }

    fn output_failed(&mut self, e: &tonearm_core::Error) {
        self.cancel_sleep_fade();
        self.emit(Event::Error {
            index: Some(self.index),
            message: e.to_string(),
        });
        if matches!(e, tonearm_core::Error::Device(_)) {
            self.emit(Event::Diagnostic(
                tonearm_core::diagnostics::Metric::Disconnected,
                0,
            ));
            // A disconnected device can fail before the platform reports its removal.
            // Keep the decoder and queue ready for Play on the replacement output.
            let _ = self.close_sink(false);
            self.set_state(PlaybackState::Paused);
        } else {
            self.current = None;
            self.set_state(PlaybackState::Stopped);
        }
    }

    /// Unlike files we can render generated sources directly for a smaller
    /// speaker layout. Stereo folds the full scene down, see `Input::adapt`.
    fn negotiate_ambient(&mut self) -> tonearm_core::Result<()> {
        let Some(cur) = &self.current else {
            return Ok(());
        };
        if !matches!(cur.decoder, Input::Generated(_)) || self.fade.is_some() {
            return Ok(());
        }
        let reset = self.sink.as_ref().is_none_or(|s| s.session.needs_reopen());
        let Some(request) = cur.decoder.ambient_request(reset) else {
            return Ok(());
        };
        self.ensure_session(request)?;
        let sink = self.sink.as_mut().expect("open output");
        let cur = self.current.as_mut().expect("current sound");
        sink.adapt_ambient(cur)?;
        self.report();
        Ok(())
    }

    /// Decodes and writes one block, or moves to the next track.
    fn pump(&mut self) {
        if let Err(e) = self.negotiate_ambient() {
            self.output_failed(&e);
            return;
        }
        if self.current.is_none() {
            self.set_state(PlaybackState::Stopped);
            return;
        }
        if matches!(&self.queue[self.index].source,TrackSource::Stream(s) if s.prefer_local()) {
            self.reopen();
        }
        let cur = self.current.as_mut().expect("active decoder");
        let started = std::time::Instant::now();
        let block = if let Some((a, b)) = self.passage {
            Self::passage_block(cur, a, b)
        } else {
            cur.decoder.next_block()
        };
        let elapsed = started.elapsed();
        if elapsed.as_millis() >= 250 {
            let _ = self.events.send(Event::Diagnostic(
                tonearm_core::diagnostics::Metric::ReadStallMs,
                u64::try_from(elapsed.as_millis()).unwrap_or_default(),
            ));
        }
        match block {
            Ok(Some(block)) => {
                let format = cur.decoder.info().format;
                let result = self
                    .ensure_session(format)
                    .and_then(|()| self.write_track_block(block));
                if let Err(e) = result {
                    self.output_failed(&e);
                    return;
                }
                if self.sink.as_ref().is_some_and(|k| k.chain.sleep_faded()) {
                    if let Some(k) = self.sink.as_mut() {
                        // Play the buffered ramp before pausing. The converter is
                        // mid-track, so keep its pending input for resume.
                        let _ = k.session.drain();
                        // Some backends need re-arming after a drain.
                        let _ = k.session.flush();
                        k.chain.stop_sleep_fade();
                    }
                    self.report();
                    self.set_state(PlaybackState::Paused);
                    self.emit(Event::Stopped(StopReason::SleepFade));
                    return;
                }
                if self
                    .sink
                    .as_mut()
                    .is_some_and(|k| k.session.take_report_change() | k.chain.take_report_change())
                {
                    self.report();
                }
                let ms = self.position_ms();
                if self
                    .last_position_ms
                    .is_none_or(|last| ms < last || ms >= last + POSITION_EVERY_MS)
                {
                    self.last_position_ms = Some(ms);
                    self.emit(Event::Position { ms });
                    self.report_output_buffer();
                    self.report_buffer();
                }
            }
            Ok(None) => {
                // A sleep fade can span the last few frames of a short queue.
                // Don't let an automatic end action start it up again.
                if !self.sink.as_ref().is_some_and(|k| k.chain.sleeping())
                    || self.next_index().is_some()
                {
                    self.emit(Event::TrackEnded);
                }
                self.advance();
            }
            Err(e) => {
                self.emit(Event::Diagnostic(
                    tonearm_core::diagnostics::Metric::Retry,
                    1,
                ));
                if self.reopen() {
                    self.emit(Event::Diagnostic(
                        tonearm_core::diagnostics::Metric::Reopened,
                        1,
                    ));
                    tracing::warn!(error = %e, "read error, reopened the track where it was");
                    return;
                }
                if matches!(&self.queue[self.index].source,TrackSource::Stream(s) if s.unavailable_offline())
                {
                    self.skip_offline();
                    self.current = None;
                    self.open_current();
                } else {
                    self.emit(Event::Error {
                        index: Some(self.index),
                        message: e.to_string(),
                    });
                    self.advance();
                }
            }
        }
    }

    /// After a read error, opens the current track again and continues from
    /// the same time within the logical track, even for a different download rate.
    fn reopen(&mut self) -> bool {
        let Some(cur) = self.current.as_ref() else {
            return false;
        };
        let spec = self.queue[self.index].clone();
        let elapsed = cur.decoder.position().saturating_sub(cur.start_frame);
        if elapsed < cur.retry_after
            && !matches!(&spec.source,TrackSource::Stream(s) if s.prefer_local())
        {
            return false;
        }
        let old_rate = cur.decoder.info().format.sample_rate;
        let Ok(mut fresh) = open_track(&spec) else {
            return false;
        };
        let rate = fresh.decoder.info().format.sample_rate;
        let new_elapsed = if self.current_live() {
            0
        } else {
            elapsed.saturating_mul(u64::from(rate)) / u64::from(old_rate.max(1))
        };
        if new_elapsed > 0
            && fresh
                .decoder
                .seek(fresh.start_frame.saturating_add(new_elapsed))
                .is_err()
        {
            return false;
        }
        fresh.retry_after = new_elapsed.saturating_add(u64::from(rate) * 3);
        self.current = Some(fresh);
        self.fade = None;
        self.apply_normalization(true);
        self.report();
        true
    }

    /// Moves to the next track without touching the output, so the join is
    /// gapless when the format stays the same. At a stop point the track before
    /// it plays out and the next one waits, paused, at its start.
    fn advance(&mut self) {
        self.fade = None;
        if let Some(next) = self.next_index() {
            if self.stop_applies(next) {
                self.stop_after = None;
                if let Some(k) = self.sink.as_mut() {
                    let _ = k.drain(&self.tap);
                    // The resampler just emitted its tail. Start the next track
                    // with fresh filter history even when its format is identical.
                    k.flush();
                }
                self.set_state(PlaybackState::Paused);
                self.index = next;
                self.open_current();
                self.emit(Event::Stopped(StopReason::StopPoint));
                return;
            }
            self.index = next;
            self.open_current();
        } else {
            self.current = None;
            self.finish_queue();
        }
    }
}

/// Where the track at `index` ends up after moving `from` to `to`.
fn moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && to >= index {
        index - 1
    } else if from > index && to <= index {
        index + 1
    } else {
        index
    }
}

fn open_track(spec: &TrackSpec) -> tonearm_core::Result<Current> {
    let (mut decoder, buffer) = match &spec.source {
        TrackSource::Ambient(mix) => (Input::generated(mix)?, None),
        TrackSource::File(path) => (Input::File(Box::new(Decoder::open_file(path)?)), None),
        TrackSource::Stream(opener) => {
            let reader = opener.open()?;
            let buffer = reader.buffer_monitor();
            (
                Input::File(Box::new(Decoder::open_stream(
                    reader,
                    opener.extension().as_deref(),
                )?)),
                buffer,
            )
        }
    };
    let rate = decoder.info().format.sample_rate;
    let start_frame = ms_to_frames(spec.start_ms, rate);
    if start_frame > 0 {
        decoder.seek(start_frame)?;
    }
    decoder.set_end(spec.end_ms.map(|ms| ms_to_frames(ms, rate)));
    Ok(Current {
        loudness: match &spec.source {
            TrackSource::Stream(opener) => opener.cached_loudness(),
            TrackSource::File(_) | TrackSource::Ambient(_) => None,
        },
        decoder,
        start_frame,
        buffer,
        last_buffered_ms: None,
        retry_after: 0,
    })
}

#[cfg(test)]
mod queue_tests {
    use super::moved_index;

    #[test]
    fn moving_keeps_track_of_the_current_track() {
        // Queue a b C d e, C current at 2.
        assert_eq!(moved_index(2, 2, 4), 4); // C itself moves
        assert_eq!(moved_index(2, 0, 3), 1); // a moves past C
        assert_eq!(moved_index(2, 4, 0), 3); // e moves before C
        assert_eq!(moved_index(2, 3, 4), 2); // d and e swap after C
    }
}

#[cfg(test)]
mod output_tests {
    use super::*;
    use crate::MemoryOutput;
    use crate::testing::{signal, write_wav};

    #[test]
    fn a_handoff_preserves_every_sample_and_the_queued_decoder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("handoff.wav");
        let samples = signal(96_000, 2, 24, 4);
        write_wav(&path, 96_000, 24, 2, &samples);
        let old = MemoryOutput::new();
        let new = MemoryOutput::new();
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(old.clone()), tx, Arc::default());
        engine.handle(Command::Load {
            queue: vec![TrackSpec::file("track", &path)],
            start: 0,
            play: true,
        });
        engine.pump();
        let boundary = old.log().int.len();
        assert!(boundary > 0 && boundary < samples.len());
        // Even if the source disappears there is no second file open or seek.
        std::fs::rename(&path, dir.path().join("moved.wav")).unwrap();
        engine.change_output(Box::new(new.clone()));
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
        assert_eq!(old.log().int, samples[..boundary]);
        assert_eq!(new.log().int, samples[boundary..]);
    }

    #[test]
    fn volume_starts_at_saved_gain_mutes_both_channels_and_returns_to_exact_pcm() {
        let out = MemoryOutput::new();
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
        let format = AudioFormat {
            sample_rate: 48_000,
            bit_depth: 16,
            channels: 2,
            encoding: tonearm_core::signal_path::SampleEncoding::PcmInt,
        };
        engine.handle(Command::SetVolume(50));
        engine.ensure_session(format).unwrap();
        let write = |e: &mut Engine, frames| {
            e.sink
                .as_mut()
                .unwrap()
                .write(&Block::Int([16000, -8000].repeat(frames)), &e.tap)
                .unwrap();
        };
        write(&mut engine, 1);
        assert!((out.log().int[0] - 4000).abs() <= 1);
        assert!((out.log().int[1] + 2000).abs() <= 1);
        let stage = processing_stage(engine.sink.as_ref().unwrap(), None).unwrap();
        assert_eq!(stage.status, StageStatus::Modified);
        assert!(stage.summary.contains("50%") && stage.summary.contains("Dither"));
        engine.state = PlaybackState::Playing;
        engine.handle(Command::SetVolume(0));
        write(&mut engine, 100);
        write(&mut engine, 400);
        let samples = out.log().int;
        assert!(samples[200] > 2000 && samples[200] < 2500);
        assert!(samples[480..].iter().all(|v| *v == 0));
        engine.handle(Command::SetVolume(100));
        write(&mut engine, 550);
        assert_eq!(out.log().int[2 * (501 + 240)..], [16000, -8000].repeat(310));
        assert!(processing_stage(engine.sink.as_ref().unwrap(), None).is_none());
    }

    fn preamp(db: f64) -> SoundSettings {
        SoundSettings {
            eq: Some(tonearm_core::sound::EqPreset {
                preamp_db: db,
                bands: vec![],
                ..tonearm_core::sound::builtin_presets().remove(0)
            }),
            ..Default::default()
        }
    }

    #[test]
    fn manual_transport_cancels_the_overlap_and_reports_the_new_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.wav");
        write_wav(&path, 48_000, 16, 1, &vec![8000; 144_000]);
        for command in [
            Command::Next,
            Command::Seek(500),
            Command::Stop,
            Command::Jump(0),
            Command::SetRepeat(Repeat::One),
        ] {
            let (tx, rx) = mpsc::channel();
            let mut engine = Engine::new(Box::new(MemoryOutput::new()), tx, Arc::default());
            engine.handle(Command::SetCrossfade(Some(1)));
            engine.handle(Command::Load {
                queue: (0..3)
                    .map(|id| TrackSpec::file(id.to_string(), &path))
                    .collect(),
                start: 0,
                play: true,
            });
            // The thread timing of a memory output has no relationship to wall-clock playback.
            let prepared = engine.prepared.as_mut().unwrap();
            prepared.ready = Some(prepared.receiver.recv().unwrap());
            while engine.index == 0 {
                engine.pump();
            }
            engine.pump();
            assert!(engine.fade.is_some());
            assert!(
                rx.try_iter()
                    .any(|e| matches!(e, Event::Position { ms: 0 }))
            );
            engine.handle(command);
            assert!(engine.fade.is_none());
            assert!(rx.try_iter().any(|e| matches!(e, Event::SignalPath(path) if path.stages.iter().all(|s| !s.summary.contains("Crossfade")))));
        }
    }

    #[test]
    fn live_gain_and_bypass_ramp_across_short_blocks_then_resume_exact_pcm() {
        let out = MemoryOutput::new();
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
        let format = AudioFormat {
            sample_rate: 48_000,
            bit_depth: 16,
            channels: 1,
            encoding: tonearm_core::signal_path::SampleEncoding::PcmInt,
        };
        engine.ensure_session(format).unwrap();
        let tap = &engine.tap;
        let sink = engine.sink.as_mut().unwrap();
        let short = Block::Int(vec![16000; 30]);
        sink.chain.update(&preamp(-6.0));
        for _ in 0..8 {
            sink.write(&short, tap).unwrap();
        }
        sink.chain.update(&SoundSettings::default());
        for _ in 0..3 {
            sink.write(&short, tap).unwrap();
        }
        sink.write(&Block::Int(vec![16000; 500]), tap).unwrap();
        let samples = out.log().int;
        assert!((samples[239] - 8019).abs() <= 2);
        assert!(samples.windows(2).all(|s| (s[1] - s[0]).abs() < 40));
        assert!(samples[480..].iter().all(|&s| s == 16000));
        assert!(!sink.chain.active());
    }

    #[test]
    fn mix_keeps_headroom_through_resampling_until_output_eq_and_dither() {
        let out = MemoryOutput::limited(crate::process::Capabilities {
            rates: vec![48_000],
            int_bits: vec![24],
            float: false,
        });
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
        engine.sound = preamp(-6.0);
        engine
            .ensure_session(AudioFormat {
                sample_rate: 96_000,
                bit_depth: 16,
                channels: 2,
                encoding: tonearm_core::signal_path::SampleEncoding::PcmInt,
            })
            .unwrap();
        let sink = engine.sink.as_mut().unwrap();
        // Correlated source signals can legitimately exceed 0 dBFS during an equal-power fade.
        sink.write_mix(&mut vec![1.25; 24_000], &engine.tap)
            .unwrap();
        sink.drain(&engine.tap).unwrap();
        let log = out.log();
        assert_eq!(log.int.len(), 12_000);
        let expected = 1.25 * 10f64.powf(-6.0 / 20.0) * 8_388_608.0;
        assert!((f64::from(log.int[6000]) - expected).abs() < 2.0);
        let stage = processing_stage(sink, Some(FadeMode::Fixed)).unwrap();
        assert!(stage.summary.contains("Crossfade") && stage.summary.contains("Dither to 24-bit"));
        assert!(!stage.summary.contains("Clipped"));
    }

    #[test]
    fn inactive_filters_preserve_pcm_and_dsd_payloads() {
        use tonearm_core::signal_path::SampleEncoding::{Dop, Dsd, PcmFloat, PcmInt};
        for (encoding, bits) in [
            (PcmInt, 16),
            (PcmInt, 24),
            (PcmInt, 32),
            (PcmFloat, 32),
            (Dop, 24),
            (Dsd, 1),
        ] {
            let out = MemoryOutput::new();
            let (tx, _) = mpsc::channel();
            let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
            if matches!(encoding, Dsd | Dop) {
                engine.sound = preamp(-9.0);
                engine.sound.crossfeed = tonearm_core::sound::Crossfeed::Strong;
            }
            engine
                .ensure_session(AudioFormat {
                    sample_rate: 96_000,
                    bit_depth: bits,
                    channels: 2,
                    encoding,
                })
                .unwrap();
            let sink = engine.sink.as_mut().unwrap();
            if matches!(encoding, Dsd | Dop) {
                sink.chain
                    .overlay
                    .set(Some(Box::new(Mix::presets()[0].1.clone())), 100, false);
                sink.chain.overlay.bind(Some(sink.accepted));
            }
            assert!(processing_stage(sink, None).is_none());
            if encoding == PcmFloat {
                let samples = vec![0.124_999_99, -0.500_000_06, 1.01, -0.0];
                sink.write(&Block::Float(samples.clone()), &engine.tap)
                    .unwrap();
                assert_eq!(
                    out.log()
                        .float
                        .iter()
                        .map(|s| s.to_bits())
                        .collect::<Vec<_>>(),
                    samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
                );
            } else {
                let samples = signal(2048, 2, bits.max(8), 13);
                sink.write(&Block::Int(samples.clone()), &engine.tap)
                    .unwrap();
                assert_eq!(out.log().int, samples);
            }
        }
    }

    #[test]
    fn a_subscribed_tap_leaves_the_output_identical() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tap.wav");
        let samples = signal(48_000, 2, 24, 9);
        write_wav(&path, 48_000, 24, 2, &samples);
        let out = MemoryOutput::new();
        let (tx, events) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
        let worker = crate::analysis::Visualizer::start(
            engine.tap.clone(),
            crate::analysis::Kinds {
                meters: true,
                spectrogram: true,
                ..Default::default()
            },
            30,
            |_| true,
        )
        .unwrap();
        engine.handle(Command::Load {
            queue: vec![TrackSpec::file("t", &path)],
            start: 0,
            play: true,
        });
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
        assert_eq!(out.log().int, samples);
        assert!(events.try_iter().any(|event| matches!(event, Event::SignalPath(path) if path.overall() == tonearm_core::signal_path::StageStatus::BitPerfect)));
        drop(worker);
    }

    #[test]
    fn the_tap_contains_the_resampled_output_including_the_converter_tail() {
        let out = MemoryOutput::limited(crate::process::Capabilities {
            rates: vec![48_000],
            int_bits: vec![16],
            float: false,
        });
        let tap = Arc::default();
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::clone(&tap));
        let source = AudioFormat {
            sample_rate: 96_000,
            bit_depth: 24,
            channels: 2,
            encoding: tonearm_core::signal_path::SampleEncoding::PcmInt,
        };
        engine.ensure_session(source).unwrap();
        let sink = engine.sink.as_mut().unwrap();
        let (rate, tapped) = tap.capture_for_test(|| {
            sink.write(&Block::Int(signal(6158, 2, 24, 9)), &tap)
                .unwrap();
            let before = out.log().int.len();
            sink.drain(&tap).unwrap();
            let total = out.log().int.len();
            assert!(before > 0 && before < total);
            total / 2
        });
        assert_eq!(rate, 48_000);
        let expected: Vec<_> = out
            .log()
            .int
            .into_iter()
            .map(|sample| f32::from(i16::try_from(sample).unwrap()) / 32768.0)
            .collect();
        assert_eq!(tapped, expected);
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;
    use crate::MemoryOutput;
    use crate::testing::write_wav;

    fn track(dir: &std::path::Path, id: &str, album: &str, value: i32, frames: usize) -> TrackSpec {
        let path = dir.join(format!("{id}.wav"));
        write_wav(&path, 48_000, 16, 1, &vec![value; frames]);
        TrackSpec {
            album_id: Some(album.into()),
            ..TrackSpec::file(id, &path)
        }
    }

    fn engine(out: &MemoryOutput) -> (Engine, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        (Engine::new(Box::new(out.clone()), tx, Arc::default()), rx)
    }

    fn play_until_still(engine: &mut Engine) {
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
    }

    #[test]
    fn passage_wraps_at_exact_cue_relative_frames_and_clears_on_jump() {
        let dir = tempfile::tempdir().unwrap();
        let data = crate::testing::signal(48000, 1, 16, 13);
        let file = dir.path().join("loop.wav");
        write_wav(&file, 48000, 16, 1, &data);
        let mut cue = TrackSpec::file("a", &file);
        cue.start_ms = 100;
        cue.end_ms = Some(900);
        let out = MemoryOutput::new();
        let (mut player, rx) = engine(&out);
        player.load(vec![cue, track(dir.path(), "b", "two", 100, 4800)], 0, true);
        let set = |a, b| Command::Passage {
            id: "a".into(),
            range: Some((a, b)),
        };
        player.handle(set(200, 201));
        player.handle(set(400, 801));
        assert!(player.passage.is_none());
        player.handle(set(103, 377));
        for _ in 0..100 {
            if out.log().int.len() >= 3 * 274 * 48 {
                break;
            }
            player.pump();
        }
        assert_eq!(out.log().int, data[203 * 48..477 * 48].repeat(3));
        player.handle(Command::Next);
        player.handle(set(0, 100));
        assert!(player.passage.is_none());
        assert!(rx.try_iter().any(|e| e == Event::Passage(None)));
    }

    #[test]
    fn paused_recovery_transfers_history_and_manual_additions_and_rejects_stale_undo() {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut player, events) = engine(&out);
        let queue = (1..=4)
            .map(|i| track(dir.path(), &i.to_string(), "album", 123, 96000))
            .collect::<Vec<_>>();
        let suggestion = track(dir.path(), "5", "other", 321, 48000);
        let (tx, rx) = mpsc::channel();
        player.radio.source = Some(Arc::new(move |_, next| {
            tx.send(next).unwrap();
            Ok(vec![suggestion.clone()])
        }));
        let station = radio::Station::from_track(1, 73).unwrap();
        let continuation = radio::Continuation {
            station: station.clone(),
            continuing: false,
        };
        let restore = |edit| Command::Restore {
            queue: queue.clone(),
            index: 2,
            position_ms: 750,
            play: false,
            shuffle: true,
            repeat: Repeat::Off,
            mirror: false,
            deadline: Instant::now() + Duration::from_secs(3),
            expected: Some(0),
            edit,
            continuation: Some(continuation.clone()),
        };
        player.handle(restore(QueueEdit::Recover));
        player.refill();
        assert_eq!(player.state, PlaybackState::Paused);
        assert!(player.shuffle);
        assert_eq!(player.position_ms(), 750);
        assert_eq!(out.log().int, Vec::<i32>::new());
        assert_eq!(player.radio.continuation(), Some(continuation.clone()));
        assert!(!player.radio.status().unwrap().pending);
        player.handle(Command::Play);
        player.refill();
        let next = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(next.recent, [1, 2]);
        assert_eq!(next.exclude, [3, 4]);
        assert_eq!(next.station, station);
        player.handle(Command::External(Box::new(Command::Remove(0))));
        player.handle(restore(QueueEdit::Undo));
        assert_eq!(player.queue.len(), 3);
        assert_eq!(player.queue[0].id, "2");
        assert!(
            events
                .try_iter()
                .any(|e| matches!(e,Event::Error{message,..} if message.contains("queue changed")))
        );
    }

    #[test]
    fn reopening_a_different_rate_preserves_cue_relative_time_and_limits_failures() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut player, _) = engine(&out);
        let mut spec = track(dir.path(), "1", "x", 500, 144_000);
        spec.start_ms = 500;
        spec.end_ms = Some(2500);
        player.load(vec![spec], 0, false);
        player.handle(Command::Seek(1000));
        let path = dir.path().join("download.wav");
        write_wav(&path, 96_000, 16, 1, &vec![300; 288_000]);
        player.queue[0].source = TrackSource::File(path);
        assert!(player.reopen());
        assert_eq!(player.position_ms(), 1000);
        let current = player.current.as_ref().unwrap();
        assert_eq!(current.start_frame, 48000);
        assert_eq!(current.decoder.end(), Some(240_000));
        assert!(!player.reopen());
    }

    #[test]
    fn radio_refills_behind_manual_additions_and_obeys_sleep_and_stop() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut e, events) = engine(&out);
        let suggestion = track(dir.path(), "3", "y", 3000, 4800);
        e.radio.source = Some(Arc::new(move |_, next| {
            assert_eq!(next.exclude, vec![1, 2]);
            assert_eq!(next.station.discovery, 30);
            Ok(vec![suggestion.clone()])
        }));
        e.handle(Command::AutoRadio(Some(30)));
        e.handle(Command::Load {
            queue: vec![track(dir.path(), "1", "x", 1000, 4800)],
            start: 0,
            play: true,
        });
        e.handle(Command::Insert {
            at: 1,
            tracks: vec![track(dir.path(), "2", "x", 2000, 4800)],
        });
        e.handle(Command::StopAfter(Some(StopPoint::Track)));
        e.refill();
        assert!(!e.radio.status().unwrap().pending);
        play_until_still(&mut e);
        assert_eq!(e.state, PlaybackState::Paused);
        assert_eq!(e.queue.len(), 2);
        e.handle(Command::Jump(0));
        e.handle(Command::StopAfter(None));
        e.refill();
        assert!(e.radio.status().unwrap().pending);
        for _ in 0..500 {
            e.refill();
            if e.queue.len() > 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(
            e.queue.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["1", "2", "3"]
        );
        assert!(
            events
                .try_iter()
                .any(|e| matches!(e,Event::Radio(Some(s)) if s.continuing))
        );
        e.handle(Command::StopRadio);
        e.refill();
        assert_eq!(e.state, PlaybackState::Playing);
        assert_eq!(e.queue.len(), 3);
        assert!(e.radio.status().is_none());
        e.handle(Command::ContinueRadio(50));
        e.handle(Command::ClearUpcoming);
        e.refill();
        assert_eq!(e.queue.len(), 1);
        assert!(e.radio.status().is_none());
    }

    #[test]
    fn radio_drops_late_results_after_stop() {
        let dir = tempfile::tempdir().unwrap();
        let (mut e, _events) = engine(&MemoryOutput::new());
        let start = track(dir.path(), "1", "x", 1000, 4800);
        let suggestion = track(dir.path(), "2", "x", 2000, 4800);
        let (release, wait) = mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        let (done, finished) = mpsc::channel();
        e.radio.source = Some(Arc::new(move |_, _| {
            wait.lock().unwrap().recv().unwrap();
            done.send(()).unwrap();
            Ok(vec![suggestion.clone()])
        }));
        e.handle(Command::Radio {
            station: radio::Station::from_track(1, 80).unwrap(),
            queue: vec![start],
        });
        e.refill();
        assert!(e.radio.status().unwrap().pending);
        e.handle(Command::Stop);
        release.send(()).unwrap();
        finished
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        e.refill();
        assert!(e.radio.status().is_none());
        assert_eq!(e.state, PlaybackState::Stopped);
        assert!(e.queue.len() <= 1);
    }

    fn ambient_track(mix: &Mix) -> TrackSpec {
        TrackSpec {
            id: "room".into(),
            source: TrackSource::Ambient(Box::new(mix.clone())),
            start_ms: 0,
            end_ms: None,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
        }
    }

    /// The stereo a surround block should become, folded like a server stream.
    fn folded(pcm: &[i32], format: tonearm_core::ambient::Format, channels: u16) -> Vec<i32> {
        let from = AudioFormat {
            sample_rate: format.sample_rate,
            bit_depth: format.bit_depth,
            channels,
            encoding: tonearm_core::signal_path::SampleEncoding::PcmInt,
        };
        let to = AudioFormat {
            channels: 2,
            ..from
        };
        let mut converter = Converter::new(from, to).unwrap();
        converter.set_scene(true);
        match converter.process(&Block::Int(pcm.to_vec())) {
            Block::Int(pcm) => pcm,
            Block::Float(_) => panic!("expected integer PCM"),
        }
    }

    /// Each quantizer adds its own dither, so allow its last steps.
    fn ends_close_to(actual: &[i32], expected: &[i32]) -> bool {
        actual.len() >= expected.len()
            && actual[actual.len() - expected.len()..]
                .iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(*b) <= 3)
    }

    /// A scene rendered by the server, as the app's stream opener marks it.
    struct ServerScene(std::path::PathBuf);
    struct SceneFile(std::fs::File);

    impl std::io::Read for SceneFile {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl std::io::Seek for SceneFile {
        fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(pos)
        }
    }

    impl crate::StreamReader for SceneFile {
        fn byte_len(&self) -> Option<u64> {
            self.0.metadata().ok().map(|m| m.len())
        }
    }

    impl crate::StreamOpener for ServerScene {
        fn open(&self) -> tonearm_core::Result<Box<dyn crate::StreamReader>> {
            Ok(Box::new(SceneFile(std::fs::File::open(&self.0).unwrap())))
        }
        fn extension(&self) -> Option<String> {
            Some("wav".into())
        }
        fn describe(&self) -> String {
            "Streamed from server".into()
        }
        fn ambient(&self) -> bool {
            true
        }
    }

    struct StereoOnly {
        out: MemoryOutput,
        probe: bool,
        attempts: usize,
    }

    impl AudioOutput for StereoOnly {
        fn supports_surround(&self, _channels: u16) -> bool {
            self.probe
        }

        fn capabilities(&mut self, channels: u16) -> Option<crate::process::Capabilities> {
            self.out.capabilities(channels)
        }

        fn open(&mut self, request: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
            if request.format.channels == 6 {
                self.attempts += 1;
                assert!(self.probe && self.attempts == 1, "unexpected 5.1 probe");
                return Err(tonearm_core::Error::UnsupportedFormat("Only stereo".into()));
            }
            self.out.open(request)
        }
    }

    #[test]
    fn surround_renders_discrete_pcm_and_falls_back_once_per_output() {
        use tonearm_core::ambient::{BLOCK, Format, Layout, Renderer};
        let out = MemoryOutput::new();
        let (mut player, events) = engine(&out);
        let mut mix = Mix::presets()[0].1.clone();
        mix.settings.scene.layout = Layout::Surround51;
        let mut renderer = Renderer::new(mix.clone(), Format::HIGH).unwrap();
        let mut six = [0; BLOCK * 6];
        player.load(vec![ambient_track(&mix)], 0, true);
        player.pump();
        renderer.render_surround(0, &mut six);
        assert_eq!(out.log().opened[0].channels, 6);
        assert_eq!(out.log().int, six);
        assert!(events.try_iter().any(|e| matches!(e, Event::SignalPath(p)
            if p.stages.iter().any(|s| s.summary.contains("5.1 PCM")))));

        let stereo = MemoryOutput::new();
        player.change_output(Box::new(StereoOnly {
            out: stereo.clone(),
            probe: true,
            attempts: 0,
        }));
        for i in 1..=3 {
            player.pump();
            renderer.render_surround(i * BLOCK as u64, &mut six);
            assert!(ends_close_to(
                &stereo.log().int,
                &folded(&six, Format::HIGH, 6)
            ));
        }
        assert_eq!(stereo.log().opened.len(), 1);
        assert_eq!(stereo.log().opened[0].channels, 2);
        let mut fallback = false;
        for event in events.try_iter() {
            if let Event::SignalPath(path) = event {
                fallback |= path.stages.iter().any(|s| {
                    s.status == StageStatus::Modified && s.summary.contains("5.1 PCM to stereo")
                });
            }
        }
        assert!(fallback);
        player.change_output(Box::new(out.clone()));
        player.pump();
        renderer.render_surround(4 * BLOCK as u64, &mut six);
        assert_eq!(out.log().opened[1].channels, 6);
        assert!(out.log().int.ends_with(&six));
    }

    #[test]
    fn auto_scene_follows_speaker_limits_without_restarting() {
        use tonearm_core::ambient::{BLOCK, Format, Layout, Renderer};
        let out = MemoryOutput::new();
        let (mut player, events) = engine(&out);
        let mut mix = Mix::presets()[0].1.clone();
        mix.settings.scene.layout = Layout::Auto;
        let mut renderer = Renderer::new(mix.clone(), Format::HIGH).unwrap();
        player.load(vec![ambient_track(&mix)], 0, true);
        player.pump();
        let mut eight = [0; BLOCK * 8];
        renderer.render_71(0, &mut eight);
        assert_eq!(out.log().int, eight);
        assert!(events.try_iter().any(|e| matches!(e, Event::SignalPath(p)
            if p.stages.iter().any(|s| s.summary.contains("7.1 PCM")))));
        let mut change = |channels| {
            player.set_sound(SoundSettings {
                channels,
                ..SoundSettings::default()
            });
            player.pump();
        };
        change(Layout::Surround51);
        let mut six = [0; BLOCK * 6];
        renderer.render_surround(BLOCK as u64, &mut six);
        assert!(out.log().int.ends_with(&six));
        change(Layout::Stereo);
        renderer.render_71(2 * BLOCK as u64, &mut eight);
        assert!(ends_close_to(
            &out.log().int,
            &folded(&eight, Format::HIGH, 8)
        ));
        change(Layout::Auto);
        renderer.render_71(3 * BLOCK as u64, &mut eight);
        assert!(out.log().int.ends_with(&eight));
        assert_eq!(
            out.log()
                .opened
                .iter()
                .map(|f| f.channels)
                .collect::<Vec<_>>(),
            [8, 6, 2, 8]
        );
    }

    #[test]
    fn surround_wave_stays_bit_perfect_or_folds_every_channel_into_stereo() {
        for channels in [6, 8] {
            check_speaker_wave(channels);
        }
    }

    fn check_speaker_wave(channels: usize) {
        use std::io::Read;
        use tonearm_core::ambient::{Format, Wave};
        // Same WAVEFORMATEXTENSIBLE header as the server stream,
        // followed by one isolated hit per speaker.
        let mut bytes = vec![0; 68];
        Wave::with_channels(
            Mix::presets()[0].1.clone(),
            Format::STANDARD,
            u8::try_from(channels).unwrap(),
        )
        .unwrap()
        .read_exact(&mut bytes)
        .unwrap();
        let mask: u32 = if channels == 8 { 0x63f } else { 0x3f };
        assert_eq!(bytes[40..44], mask.to_le_bytes());
        let mut samples = vec![0; channels * channels * 1000];
        for i in 0..channels {
            samples[i * channels * 1000 + i] = 30_000_i16;
        }
        let data = u32::try_from(samples.len() * 2).unwrap();
        bytes[4..8].copy_from_slice(&(60 + data).to_le_bytes());
        bytes[64..68].copy_from_slice(&data.to_le_bytes());
        bytes.extend(samples.iter().flat_map(|x| x.to_le_bytes()));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("speakers.wav");
        std::fs::write(&path, bytes).unwrap();

        let native = MemoryOutput::new();
        let (mut player, events) = engine(&native);
        player.load(vec![TrackSpec::file("check", &path)], 0, true);
        play_until_still(&mut player);
        assert_eq!(
            native.log().int,
            samples.into_iter().map(i32::from).collect::<Vec<_>>()
        );
        assert!(events.try_iter().any(|e| matches!(e, Event::SignalPath(p)
            if p.overall() == StageStatus::BitPerfect)));
        let stereo = MemoryOutput::new();
        player.change_output(Box::new(StereoOnly {
            out: stereo.clone(),
            probe: false,
            attempts: 0,
        }));
        player.load(vec![TrackSpec::file("check", &path)], 0, true);
        play_until_still(&mut player);
        let log = stereo.log();
        assert_eq!(log.opened.len(), 1);
        assert_eq!(log.opened[0].channels, 2);
        assert_eq!(log.int.len(), channels * 1000 * 2);
        for (i, chunk) in log.int.as_chunks::<2000>().0.iter().enumerate() {
            let left = matches!(i, 0 | 2 | 3 | 4 | 6);
            let right = matches!(i, 1 | 2 | 3 | 5 | 7);
            assert_eq!(chunk[0] > 4_000, left);
            assert_eq!(chunk[1] > 4_000, right);
            assert!(chunk[2..].iter().all(|v| v.abs() <= 1));
        }
        assert!(events.try_iter().any(|e| matches!(e, Event::SignalPath(p)
            if p.stages.iter().any(|s| s.status == StageStatus::Modified && s.summary.contains(if channels == 6 {"5.1 PCM to stereo"} else {"7.1 PCM to stereo"})))));
    }

    #[test]
    fn offline_scenes_match_the_server_stream_on_a_stereo_output() {
        use std::io::Read;
        use tonearm_core::ambient::{Format, Layout, Quality, Wave};
        const FRAMES: usize = 24_000;
        let mut sounds: Vec<_> = Mix::presets().into_iter().map(|(_, mix)| mix).collect();
        sounds.extend(tonearm_core::ambient::catalogue::starters().map(|(_, mix)| mix));
        sounds.extend(
            tonearm_core::ambient::soundscapes()
                .into_iter()
                .map(|p| p.mix),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.wav");
        for mut mix in sounds {
            mix.minutes = 1;
            mix.settings.scene.layout = Layout::Auto;
            mix.settings.quality = Quality::Standard;
            // The start of what the server sends for this scene.
            let mut bytes = Vec::new();
            Wave::with_channels(mix.clone(), Format::STANDARD, mix.channels())
                .unwrap()
                .take((FRAMES * 2 * 2 * usize::from(mix.channels())) as u64)
                .read_to_end(&mut bytes)
                .unwrap();
            std::fs::write(&path, bytes).unwrap();
            let play = |track: TrackSpec| {
                let out = MemoryOutput::new();
                let (mut player, _events) = engine(&out);
                player.change_output(Box::new(StereoOnly {
                    out: out.clone(),
                    probe: false,
                    attempts: 0,
                }));
                player.load(vec![track], 0, true);
                while out.log().int.len() < FRAMES * 2 {
                    player.pump();
                }
                let mut pcm = out.log().int.clone();
                pcm.truncate(FRAMES * 2);
                pcm
            };
            let server = play(TrackSpec {
                source: TrackSource::Stream(Arc::new(ServerScene(path.clone()))),
                ..TrackSpec::file("server", &path)
            });
            let offline = play(ambient_track(&mix));
            assert!(server.iter().any(|x| x.abs() > 8));
            assert!(ends_close_to(&offline, &server), "{:?}", mix.layers());
        }
    }

    #[test]
    fn scenes_are_as_loud_folded_to_stereo_as_mixed_for_it() {
        use tonearm_core::ambient::{Layout, Quality};
        // Skip the fade-in.
        const SKIP: usize = 2 * 2 * 48_000;
        const COUNT: usize = 2 * 4 * 48_000;
        let level = |mix: &Mix, layout| {
            let mut mix = mix.clone();
            mix.settings.scene.layout = layout;
            mix.settings.quality = Quality::Standard;
            let out = MemoryOutput::new();
            let (mut player, _events) = engine(&out);
            player.change_output(Box::new(StereoOnly {
                out: out.clone(),
                probe: false,
                attempts: 0,
            }));
            player.load(vec![ambient_track(&mix)], 0, true);
            while out.log().int.len() < SKIP + COUNT {
                player.pump();
            }
            let pcm = &out.log().int[SKIP..SKIP + COUNT];
            10. * pcm
                .iter()
                .map(|v| f64::from(*v).powi(2))
                .sum::<f64>()
                .log10()
        };
        for p in tonearm_core::ambient::soundscapes().into_iter().take(5) {
            let difference = level(&p.mix, Layout::Auto) - level(&p.mix, Layout::Stereo);
            assert!(difference.abs() < 3., "{}: {difference:.1} dB", p.name);
        }
    }

    #[test]
    fn restoring_a_surround_scene_renders_the_first_block_for_the_actual_route() {
        use tonearm_core::ambient::{BLOCK, Format, Layout, Renderer};
        let out = MemoryOutput::limited(crate::process::Capabilities {
            rates: vec![44_100],
            int_bits: vec![16],
            float: false,
        });
        let (mut player, _) = engine(&out);
        player.change_output(Box::new(StereoOnly {
            out: out.clone(),
            probe: false,
            attempts: 0,
        }));
        let mut mix = Mix::presets()[0].1.clone();
        mix.settings.scene.layout = Layout::Surround51;
        player
            .restore(
                vec![ambient_track(&mix)],
                0,
                5_120,
                true,
                false,
                Repeat::Off,
                false,
                std::time::Instant::now() + std::time::Duration::from_secs(5),
                QueueEdit::Recover,
                None,
            )
            .unwrap();
        let mut six = [0; BLOCK * 6];
        let format = Format {
            sample_rate: 44_100,
            bit_depth: 16,
        };
        Renderer::new(mix, format)
            .unwrap()
            .render_surround(225_792, &mut six);
        let stereo = folded(&six, format, 6);
        assert_eq!(out.log().int.len(), stereo.len());
        assert!(ends_close_to(&out.log().int, &stereo));
        assert_eq!(out.log().opened[0].channels, 2);
    }

    #[test]
    fn overlay_clock_follows_music_across_tracks_and_pauses_but_skips_scenes() {
        use tonearm_core::ambient::{BLOCK, Format, Renderer};
        let out = MemoryOutput::new();
        let (mut player, events) = engine(&out);
        let mix = Mix::presets()[0].1.clone();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("music.wav");
        // The odd length leaves part of an ambient block for the next track.
        let samples = vec![0x7f_ffff; 3 * BLOCK];
        write_wav(&path, 48_000, 24, 2, &samples);
        player.handle(Command::SetAmbientOverlay {
            mix: Some(Box::new(mix.clone())),
            level: 100,
        });
        player.load(
            vec![
                TrackSpec::file("first", &path),
                TrackSpec::file("second", &path),
            ],
            0,
            true,
        );
        player.pump();
        player.handle(Command::Pause);
        player.handle(Command::Play);
        play_until_still(&mut player);
        assert_eq!(out.log().opened.len(), 1);
        assert!(events.try_iter().any(|e| matches!(e, Event::SignalPath(p)
            if p.stages.iter().any(|s| s.status == StageStatus::Modified && s.summary.contains("Ambient sound: 100%")))));
        let music = out.log().int;
        assert_eq!(music.len(), samples.len() * 2);
        let mut renderer = Renderer::new(
            mix.clone(),
            Format {
                sample_rate: 48_000,
                bit_depth: 32,
            },
        )
        .unwrap();
        for (i, chunk) in music.as_chunks::<{ BLOCK * 2 }>().0.iter().enumerate() {
            let mut pcm = [0; BLOCK * 2];
            renderer.render((i * BLOCK) as u64, &mut pcm);
            for (&actual, ambient) in chunk.iter().zip(pcm) {
                let expected = f64::from(0x7f_ffff).midpoint(f64::from(ambient) / 256.);
                assert!((f64::from(actual) - expected).abs() < 2.);
            }
        }
        player.load(vec![ambient_track(&mix)], 0, true);
        player.pump();
        let mut plain = [0; BLOCK * 2];
        Renderer::new(mix, Format::HIGH)
            .unwrap()
            .render(0, &mut plain);
        assert!(out.log().int.ends_with(&plain));
        player.load(vec![TrackSpec::file("third", &path)], 0, true);
        play_until_still(&mut player);
        assert!(!out.log().int.ends_with(&samples));
    }

    #[test]
    fn ambient_auto_follows_the_route_and_live_edits_keep_the_same_session() {
        use tonearm_core::ambient::{BLOCK, Format, Renderer};
        let limited = MemoryOutput::limited(crate::process::Capabilities {
            rates: vec![44_100],
            int_bits: vec![16],
            float: false,
        });
        let (mut player, _events) = engine(&limited);
        let mix = Mix::presets()[0].1.clone();
        let edited = tonearm_core::ambient::catalogue::starters()
            .find(|(name, _)| *name == "Fireplace")
            .unwrap()
            .1;
        player.load(vec![ambient_track(&mix)], 0, true);
        player.pump();
        let data = |m, n| {
            let mut pcm = [0; BLOCK * 2];
            Renderer::new(
                m,
                Format {
                    sample_rate: 44_100,
                    bit_depth: 16,
                },
            )
            .unwrap()
            .render(n, &mut pcm);
            pcm
        };
        assert_eq!(limited.log().int, data(mix.clone(), 0));
        assert!(player.sink.as_ref().unwrap().converter.is_none());
        let preview = |id: &str, m: Option<Mix>| Command::PreviewAmbient {
            id: id.into(),
            mix: m.map(Box::new),
        };
        player.handle(preview("another song", Some(edited.clone())));
        player.pump();
        assert_eq!(limited.log().int[2 * BLOCK..], data(mix.clone(), 512));
        player.handle(preview("room", Some(edited.clone())));
        for _ in 0..10 {
            player.pump();
        }
        let mixed = limited.log().int.clone();
        let a = data(mix.clone(), 1024);
        let b = data(edited.clone(), 1024);
        assert_eq!(&mixed[4 * BLOCK..4 * BLOCK + 2], &a[..2]);
        assert_ne!(&mixed[4 * BLOCK..6 * BLOCK], &a);
        assert_ne!(&mixed[4 * BLOCK..6 * BLOCK], &b);
        assert_eq!(&mixed[22 * BLOCK..], &data(edited.clone(), 11 * 512));
        player.handle(Command::Seek(5120));
        player.pump();
        assert_eq!(&limited.log().int[24 * BLOCK..], &data(edited, 225_792));
        player.handle(preview("room", None));
        player.handle(Command::Seek(0));
        player.pump();
        assert_eq!(&limited.log().int[26 * BLOCK..], &data(mix, 0));
        assert_eq!(limited.log().opened.len(), 1);
        let position = player.position_ms();
        let out = MemoryOutput::new();
        player.change_output(Box::new(out.clone()));
        player.pump();
        let source = player.current.as_ref().unwrap().decoder.info().format;
        assert_eq!((source.sample_rate, source.bit_depth), (48_000, 24));
        assert!((position + 1..=position + 11).contains(&player.position_ms()));
    }

    #[test]
    fn six_hour_ambient_seeks_to_the_final_second_at_384_khz() {
        use tonearm_core::ambient::Quality;
        let out = MemoryOutput::new();
        let (mut player, _events) = engine(&out);
        let mut mix = Mix::presets()[0].1.clone();
        mix.minutes = 360;
        mix.settings.quality = Quality::Custom;
        mix.settings.sample_rate = 384_000;
        mix.settings.bit_depth = 32;
        player.load(vec![ambient_track(&mix)], 0, true);
        player.handle(Command::Seek(mix.duration_ms() - 1000));
        play_until_still(&mut player);
        assert_eq!(out.log().int.len(), 768_000);
        assert!(
            out.log()
                .int
                .iter()
                .any(|x| x.unsigned_abs() > 0x7f_ffff && x % 256 != 0)
        );
    }

    #[test]
    fn a_room_follower_obeys_the_leader_and_keeps_its_local_fade_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let queue = vec![
            track(dir.path(), "x", "a", 111, 144_000),
            track(dir.path(), "y", "b", 222, 144_000),
        ];
        let restore = || Command::Restore {
            continuation: None,
            expected: None,
            edit: QueueEdit::External,
            queue: queue.clone(),
            index: 0,
            position_ms: 0,
            play: false,
            shuffle: false,
            repeat: Repeat::Off,
            mirror: true,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(5),
        };
        let prepare = |engine: &mut Engine| {
            let p = engine.prepared.as_mut().unwrap();
            p.ready = Some(p.receiver.recv().unwrap());
        };
        for preference in [
            Command::SetSmartCrossfade(1),
            Command::SetCrossfade(Some(1)),
        ] {
            let out = MemoryOutput::new();
            let (mut engine, _) = engine(&out);
            engine.handle(restore());
            engine.handle(preference);
            prepare(&mut engine);
            engine.handle(Command::Play);
            engine.pump();
            assert!(engine.prepared.as_ref().unwrap().lookup.is_none());
            play_until_still(&mut engine);
            assert_eq!(
                out.log().int,
                [vec![111; 144_000], vec![222; 144_000]].concat()
            );
            assert!(!engine.mirror);

            engine.handle(restore());
            engine.handle(Command::LeaveMirror);
            prepare(&mut engine);
            engine.handle(Command::Play);
            play_until_still(&mut engine);
            assert_eq!(out.log().int.len(), 288_000 + 240_000);
            engine.handle(restore());
            engine.load(queue.clone(), 0, true);
            assert!(!engine.mirror);
            prepare(&mut engine);
            play_until_still(&mut engine);
            assert_eq!(out.log().int.len(), 288_000 + 2 * 240_000);
        }
    }

    #[test]
    fn programme_update_replaces_prefetch_without_restarting_current_audio() {
        let dir = tempfile::tempdir().unwrap();
        let now = track(dir.path(), "x", "a", 111, 144_000);
        let before = track(dir.path(), "y", "b", 222, 144_000);
        let after = track(dir.path(), "z", "c", 333, 144_000);
        let out = MemoryOutput::new();
        let (mut engine, _) = engine(&out);
        engine.load(vec![now.clone(), before.clone()], 0, true);
        engine.mirror = true;
        engine.pump();
        let at = engine.position_ms();
        engine.handle(Command::Programme {
            index: 0,
            queue: vec![now.clone(), after],
        });
        assert_eq!(at, engine.position_ms());
        engine.handle(Command::Programme {
            index: 1,
            queue: vec![now, before],
        });
        play_until_still(&mut engine);
        assert_eq!(
            out.log().int,
            [vec![111; 144_000], vec![333; 144_000]].concat()
        );
    }

    #[test]
    fn connect_restore_keeps_order_position_and_exact_audio() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        let queue = vec![
            track(dir.path(), "x", "a", 111, 4800),
            track(dir.path(), "z", "b", 222, 4800),
            track(dir.path(), "y", "b", 333, 4800),
        ];
        engine.handle(Command::Restore {
            continuation: None,
            expected: None,
            edit: QueueEdit::External,
            queue,
            index: 1,
            position_ms: 50,
            play: true,
            shuffle: true,
            repeat: Repeat::Off,
            mirror: false,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(5),
        });
        engine.handle(Command::Fence(12));
        assert!(engine.shuffle);
        assert!(rx.try_iter().any(|e| e == Event::Fence(12)));
        play_until_still(&mut engine);
        assert_eq!(out.log().int, [vec![222; 2400], vec![333; 4800]].concat());
    }
    #[test]
    fn removing_the_last_playing_item_publishes_a_valid_index() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        let t = track(dir.path(), "x", "a", 111, 4800);
        engine.handle(Command::Load {
            queue: vec![t.clone(), t],
            start: 1,
            play: true,
        });
        engine.handle(Command::Remove(1));
        assert!(
            rx.try_iter()
                .any(|e| matches!(e,Event::Queue{ids,index:0} if ids.len()==1))
        );
        assert_eq!(engine.state, PlaybackState::Stopped);
    }

    #[test]
    fn failed_restore_never_skips_to_the_next_track() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        let valid = track(dir.path(), "ok", "a", 123, 4800);
        engine.handle(Command::Load {
            queue: vec![valid.clone()],
            start: 0,
            play: true,
        });
        engine.handle(Command::Restore {
            continuation: None,
            expected: None,
            edit: QueueEdit::External,
            queue: vec![TrackSpec::file("bad", dir.path().join("gone.wav")), valid],
            index: 0,
            position_ms: 0,
            play: true,
            shuffle: true,
            repeat: Repeat::All,
            mirror: true,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(5),
        });
        assert!(rx.try_iter().any(|e| matches!(e, Event::Error { .. })));
        assert_eq!(engine.queue.len(), 1);
        assert_eq!(engine.state, PlaybackState::Playing);
        assert!(!engine.shuffle);
        assert!(!engine.mirror);
        play_until_still(&mut engine);
        assert_eq!(out.log().int, vec![123; 4800]);
    }

    #[test]
    fn stops_at_the_end_of_the_track_and_waits_at_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 4_800),
                track(dir.path(), "b", "x", 2000, 4_800),
            ],
            start: 0,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Track)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(engine.index, 1);
        assert!(out.log().int.iter().all(|&s| s == 1000));
        assert!(
            rx.try_iter()
                .any(|e| e == Event::Stopped(StopReason::StopPoint))
        );
        // Play continues from the start of the next track; the stop point is used up.
        engine.handle(Command::Play);
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Stopped);
        assert_eq!(out.log().int.iter().filter(|&&s| s == 2000).count(), 4_800);
    }

    #[test]
    fn stops_where_the_album_changes() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, _rx) = engine(&out);
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 4_800),
                track(dir.path(), "b", "x", 2000, 4_800),
                track(dir.path(), "c", "y", 3000, 4_800),
            ],
            start: 0,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Album)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(engine.index, 2);
        assert_eq!(out.log().int.len(), 9_600);
        assert!(!out.log().int.contains(&3000));
    }

    #[test]
    fn a_stop_point_skips_the_crossfade() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, _rx) = engine(&out);
        engine.handle(Command::SetCrossfade(Some(1)));
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 144_000),
                track(dir.path(), "b", "y", 2000, 144_000),
            ],
            start: 0,
            play: true,
        });
        // Without the stop point this queue would crossfade: make the next track ready.
        let prepared = engine.prepared.as_mut().unwrap();
        prepared.ready = Some(prepared.receiver.recv().unwrap());
        engine.handle(Command::StopAfter(Some(StopPoint::Track)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(engine.index, 1);
        assert!(out.log().int.iter().all(|&s| s == 1000));
    }

    #[test]
    fn album_ends_before_repeat_wraps_to_its_first_track() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, _rx) = engine(&out);
        engine.handle(Command::SetRepeat(Repeat::All));
        engine.handle(Command::Load {
            queue: vec![
                track(dir.path(), "a", "x", 1000, 4800),
                track(dir.path(), "b", "x", 2000, 4800),
            ],
            start: 1,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Album)));
        for _ in 0..15 {
            if engine.state != PlaybackState::Playing {
                break;
            }
            engine.pump();
        }
        assert_eq!(engine.index, 0);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert_eq!(out.log().int, vec![2000; 4800]);
    }

    #[test]
    fn the_last_track_ends_the_queue_and_the_stop_point() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = engine(&out);
        engine.handle(Command::Load {
            queue: vec![track(dir.path(), "a", "x", 1000, 4_800)],
            start: 0,
            play: true,
        });
        engine.handle(Command::StopAfter(Some(StopPoint::Track)));
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Stopped);
        assert_eq!(engine.stop_after, None);
        assert!(rx.try_iter().any(|e| e == Event::QueueEnded));
    }

    fn fading_engine(out: &MemoryOutput, dir: &std::path::Path) -> (Engine, Receiver<Event>) {
        let path = dir.join("long.wav");
        write_wav(&path, 8_000, 16, 1, &vec![8000; 8_000 * 13]);
        let (mut engine, rx) = engine(out);
        engine.handle(Command::Load {
            queue: vec![TrackSpec::file("t", &path)],
            start: 0,
            play: true,
        });
        engine.pump();
        (engine, rx)
    }

    #[test]
    fn a_sleep_fade_lowers_to_silence_then_pauses_and_resumes_bit_perfect() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = fading_engine(&out, dir.path());
        let before = out.log().int.len();
        engine.handle(Command::SleepFade);
        play_until_still(&mut engine);
        assert_eq!(engine.state, PlaybackState::Paused);
        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.contains(&Event::Stopped(StopReason::SleepFade)));
        let paths: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::SignalPath(p) => Some(p),
                _ => None,
            })
            .collect();
        assert!(
            paths
                .iter()
                .any(|p| p.stages.iter().any(|s| s.summary.contains("Sleep fade")))
        );
        assert!(
            paths
                .last()
                .unwrap()
                .stages
                .iter()
                .all(|s| !s.summary.contains("Sleep fade"))
        );
        let log = out.log().int;
        let faded = &log[before..];
        assert!(faded.len() >= 80_000);
        assert!((faded[0] - 8000).abs() <= 2);
        assert!(faded[40_000] > 4000 && faded[40_000] < 6000);
        assert!(faded[79_999].abs() <= 2);
        assert!(faded.windows(2).all(|w| w[1] <= w[0] + 2));
        // Play resumes at full level, untouched.
        engine.handle(Command::Play);
        engine.pump();
        let resumed = &out.log().int[log.len()..];
        assert!(!resumed.is_empty() && resumed.iter().all(|&s| s == 8000));
    }

    #[test]
    fn transport_cancels_a_sleep_fade() {
        for command in [
            Command::Pause,
            Command::Seek(0),
            Command::Previous,
            Command::Jump(0),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let out = MemoryOutput::new();
            let (mut engine, _rx) = fading_engine(&out, dir.path());
            engine.handle(Command::SleepFade);
            engine.pump();
            assert!(engine.sink.as_ref().unwrap().chain.sleeping());
            engine.handle(command);
            assert!(!engine.sink.as_ref().unwrap().chain.sleeping());
        }
    }

    #[test]
    fn a_sleep_fade_while_paused_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = fading_engine(&out, dir.path());
        engine.handle(Command::Pause);
        engine.handle(Command::SleepFade);
        assert!(!engine.sink.as_ref().unwrap().chain.sleeping());
        assert!(!rx.try_iter().any(|e| matches!(e, Event::Stopped(_))));
    }

    #[test]
    fn changing_the_output_and_sample_rate_keeps_the_fade() {
        let dir = tempfile::tempdir().unwrap();
        let out = MemoryOutput::new();
        let (mut engine, rx) = fading_engine(&out, dir.path());
        engine.handle(Command::Insert {
            at: 1,
            tracks: vec![track(dir.path(), "b", "y", 8000, 480_000)],
        });
        engine.handle(Command::Seek(9000));
        engine.handle(Command::SleepFade);
        engine.pump();
        let other = MemoryOutput::new();
        engine.change_output(Box::new(other.clone()));
        play_until_still(&mut engine);
        assert_eq!(engine.index, 1);
        assert_eq!(engine.state, PlaybackState::Paused);
        assert!(
            rx.try_iter()
                .any(|e| e == Event::Stopped(StopReason::SleepFade))
        );
        assert!((5800..6800).contains(&engine.position_ms()));
        assert!(other.log().int.last().unwrap().abs() <= 2);
    }
}

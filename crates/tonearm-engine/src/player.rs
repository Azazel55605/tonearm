//! The player: a queue played on a dedicated thread.
//!
//! UIs send [`Command`]s and receive [`Event`]s; they never touch samples.
//! Consecutive tracks in the same format are written to the same output
//! session without reopening it, so albums play without gaps. A format change
//! drains the session, opens a new one and reports a new Signal Path.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;

use tonearm_core::signal_path::{AudioFormat, SignalPath};

use crate::decode::{Block, Decoder, StreamOpener};
use crate::output::{AudioOutput, OutputRequest, OutputSession};
use crate::process::{Converter, choose_format};
use crate::report;

/// Where a track's audio comes from.
#[derive(Clone)]
#[non_exhaustive]
pub enum TrackSource {
    /// A file on this device.
    File(PathBuf),
    /// A seekable stream, e.g. a file on a Tonearm server read with Range requests.
    Stream(Arc<dyn StreamOpener>),
}

impl std::fmt::Debug for TrackSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(p) => f.debug_tuple("File").field(p).finish(),
            Self::Stream(s) => f.debug_tuple("Stream").field(&s.describe()).finish(),
        }
    }
}

impl PartialEq for TrackSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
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

/// What the player reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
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
    Control(Command),
    Output(Box<dyn AudioOutput>),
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

    /// Sends a command. Commands after the thread stopped are ignored.
    pub fn send(&self, command: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PlayerMessage::Control(command));
        }
    }

    /// Hands the current decoder and queue over to another output on the audio thread.
    pub fn set_output(&self, output: Box<dyn AudioOutput>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PlayerMessage::Output(output));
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

struct Current {
    decoder: Decoder,
    start_frame: u64,
    buffer: Option<crate::BufferMonitor>,
    last_buffered_ms: Option<u64>,
    /// Set once the track was reopened after a read error, so a second
    /// failure skips it instead of looping.
    reopened: bool,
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
}

impl Sink {
    fn write(&mut self, block: &Block, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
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
        self.session.write(samples)?;
        tap.push(samples, self.accepted);
        Ok(())
    }

    /// Drops buffered audio (seek, skip, stop).
    fn flush(&mut self) {
        if let Some(c) = self.converter.as_mut() {
            c.reset();
        }
        let _ = self.session.flush();
    }

    /// Plays out everything, including the converter's tail.
    fn drain(&mut self, tap: &crate::analysis::Tap) -> tonearm_core::Result<()> {
        if let Some(c) = self.converter.as_mut() {
            let tail = c.flush();
            if !tail.is_empty() {
                self.session.write(tail.samples())?;
                tap.push(tail.samples(), self.accepted);
            }
        }
        self.session.drain()
    }
}

struct Engine {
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
    prepared: Option<(usize, Receiver<tonearm_core::Result<Current>>)>,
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
        if self.state != s {
            self.state = s;
            self.tap.set_playing(s == PlaybackState::Playing);
            if s == PlaybackState::Stopped
                && self
                    .sink
                    .as_ref()
                    .is_some_and(|k| k.session.release_on_stop())
            {
                self.sink.take();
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
                Some(PlayerMessage::Control(c)) => self.handle(c),
                Some(PlayerMessage::Output(output)) => self.change_output(output),
                None => self.pump(),
            }
        }
        // Let what was written finish before the session closes.
        if let Some(mut k) = self.sink.take() {
            let _ = k.drain(&self.tap);
        }
    }

    fn change_output(&mut self, output: Box<dyn AudioOutput>) {
        if let Some(mut old) = self.sink.take()
            && self.state == PlaybackState::Playing
        {
            let _ = old.drain(&self.tap);
        }
        self.tap.clear();
        self.last_position_ms = None;
        self.output = output;
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load { queue, start, play } => {
                self.queue = queue;
                self.prepared = None;
                self.current = None;
                self.unshuffled = None;
                self.flush();
                if self.queue.is_empty() {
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
                    self.emit_queue();
                }
                self.open_current();
                self.set_state(if play {
                    PlaybackState::Playing
                } else {
                    PlaybackState::Paused
                });
            }
            Command::Play => {
                if self.queue.is_empty() {
                    return;
                }
                if self.current.is_none() {
                    self.open_current();
                }
                self.set_state(PlaybackState::Playing);
            }
            Command::Pause => {
                if self.state == PlaybackState::Playing {
                    self.set_state(PlaybackState::Paused);
                }
            }
            Command::Stop => {
                self.current = None;
                self.prepared = None;
                self.flush();
                self.set_state(PlaybackState::Stopped);
            }
            Command::Seek(ms) => self.seek(ms),
            Command::Next => {
                // Next skips the track even when repeating it.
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
                }
            }
            edit @ (Command::Jump(_)
            | Command::Insert { .. }
            | Command::Remove(_)
            | Command::Move { .. }
            | Command::ClearUpcoming
            | Command::SetShuffle(_)
            | Command::SetRepeat(_)) => self.handle_edit(edit),
            Command::Previous => {
                if self.position_ms() > RESTART_AFTER_MS || self.index == 0 {
                    self.seek(0);
                } else {
                    self.flush();
                    self.index -= 1;
                    self.open_current();
                }
            }
        }
    }

    /// Queue edits, shuffle and repeat.
    fn handle_edit(&mut self, command: Command) {
        match command {
            Command::Jump(i) => {
                if i < self.queue.len() {
                    self.flush();
                    self.index = i;
                    self.prepared = None;
                    self.open_current();
                    if self.state != PlaybackState::Playing {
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
                self.emit_modes();
            }
            Command::SetRepeat(r) => {
                self.repeat = r;
                // The next track to prepare may have changed.
                self.prepared = None;
                if self.current.is_some() {
                    self.prepare_next();
                }
                self.emit_modes();
            }
            Command::ClearUpcoming => {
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
            self.queue_changed();
            if self.index < self.queue.len() {
                self.open_current();
            } else {
                self.index = self.queue.len().saturating_sub(1);
                self.finish_queue();
            }
        } else {
            self.queue_changed();
        }
    }

    fn flush(&mut self) {
        self.tap.clear();
        if let Some(k) = self.sink.as_mut() {
            k.flush();
        }
    }

    fn seek(&mut self, ms: u64) {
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
                Some((i, rx)) if i == self.index => rx
                    .recv()
                    .ok()
                    .and_then(Result::ok)
                    .map_or_else(|| open_track(&spec), Ok),
                _ => open_track(&spec),
            };
            // Streams get one more try: a busy server or a dropped connection
            // shouldn't skip the track.
            let opened = match opened {
                Err(tonearm_core::Error::UnavailableOffline) => {
                    Err(tonearm_core::Error::UnavailableOffline)
                }
                Err(_) if matches!(spec.source, TrackSource::Stream(_)) => {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    open_track(&spec)
                }
                other => other,
            };
            match opened {
                Ok(cur) => {
                    self.current = Some(cur);
                    self.last_position_ms = None;
                    self.emit(Event::Track {
                        index: self.index,
                        id: spec.id,
                    });
                    self.report();
                    self.prepare_next();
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

    /// Starts opening the track after the current one.
    fn prepare_next(&mut self) {
        let Some(next) = self.next_index() else {
            return;
        };
        let Some(spec) = self.queue.get(next).cloned() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("tonearm-prepare".into())
            .spawn(move || {
                let _ = tx.send(open_track(&spec));
            });
        if started.is_ok() {
            self.prepared = Some((next, rx));
        }
    }

    fn finish_queue(&mut self) {
        if let Some(k) = self.sink.as_mut() {
            let _ = k.drain(&self.tap);
        }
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
            let processing = k.converter.as_ref().map(|c| c.stage(&k.reason));
            self.emit(Event::SignalPath(report::build(
                &spec.source,
                cur.decoder.info(),
                processing,
                k.session.as_ref(),
            )));
        }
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
        if let Some(mut old) = self.sink.take() {
            let drained = old.drain(&self.tap);
            self.tap.clear();
            drained?;
        }
        let request = |format| OutputRequest {
            format,
            exclusive: true,
        };
        let (session, reason) = match self.output.open(request(format)) {
            Ok(session) => (session, String::new()),
            Err(tonearm_core::Error::UnsupportedFormat(why)) => {
                let target = self
                    .output
                    .capabilities(format.channels)
                    .and_then(|caps| choose_format(format, &caps))
                    .filter(|target| *target != format)
                    .ok_or_else(|| tonearm_core::Error::UnsupportedFormat(why.clone()))?;
                (self.output.open(request(target))?, why)
            }
            Err(error) => return Err(error),
        };
        let accepted = session.accepted_format();
        let converter = (accepted != format)
            .then(|| Converter::new(format, accepted))
            .transpose()?;
        self.sink = Some(Sink {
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
        self.report();
        Ok(())
    }

    /// Decodes and writes one block, or moves to the next track.
    fn pump(&mut self) {
        let Some(cur) = self.current.as_mut() else {
            self.set_state(PlaybackState::Stopped);
            return;
        };
        match cur.decoder.next_block() {
            Ok(Some(block)) => {
                let format = cur.decoder.info().format;
                let result = self
                    .ensure_session(format)
                    .and_then(|()| match self.sink.as_mut() {
                        Some(k) => k.write(&block, &self.tap),
                        None => Ok(()),
                    });
                if let Err(e) = result {
                    self.emit(Event::Error {
                        index: Some(self.index),
                        message: e.to_string(),
                    });
                    if matches!(e, tonearm_core::Error::Device(_)) {
                        // A disconnected device can fail before the platform reports its removal.
                        // Keep the decoder and queue ready for Play on the replacement output.
                        self.sink.take();
                        self.tap.clear();
                        self.set_state(PlaybackState::Paused);
                    } else {
                        self.current = None;
                        self.set_state(PlaybackState::Stopped);
                    }
                    return;
                }
                if self
                    .sink
                    .as_mut()
                    .is_some_and(|k| k.session.take_report_change())
                {
                    self.report();
                }
                let ms = self.position_ms();
                if self
                    .last_position_ms
                    .is_none_or(|last| ms >= last + POSITION_EVERY_MS)
                {
                    self.last_position_ms = Some(ms);
                    self.emit(Event::Position { ms });
                    self.report_output_buffer();
                    self.report_buffer();
                }
            }
            Ok(None) => self.advance(),
            Err(e) => {
                if self.reopen() {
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
    /// the same frame. Once per track.
    fn reopen(&mut self) -> bool {
        let Some(cur) = self.current.as_ref() else {
            return false;
        };
        if cur.reopened {
            return false;
        }
        let at = cur.decoder.position();
        let end = cur.decoder.end();
        let start_frame = cur.start_frame;
        let spec = self.queue[self.index].clone();
        let Ok(mut fresh) = open_track(&spec) else {
            return false;
        };
        if fresh.decoder.seek(at).is_err() {
            return false;
        }
        fresh.decoder.set_end(end);
        fresh.start_frame = start_frame;
        fresh.reopened = true;
        self.current = Some(fresh);
        true
    }

    /// Moves to the next track without touching the output, so the join is
    /// gapless when the format stays the same.
    fn advance(&mut self) {
        if let Some(next) = self.next_index() {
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
        TrackSource::File(path) => (Decoder::open_file(path)?, None),
        TrackSource::Stream(opener) => {
            let reader = opener.open()?;
            let buffer = reader.buffer_monitor();
            (
                Decoder::open_stream(reader, opener.extension().as_deref())?,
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
        decoder,
        start_frame,
        buffer,
        last_buffered_ms: None,
        reopened: false,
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

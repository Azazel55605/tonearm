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

use crate::decode::{Decoder, StreamOpener};
use crate::output::{AudioOutput, OutputRequest, OutputSession};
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
    /// How the current track reaches the output.
    SignalPath(SignalPath),
    /// A track couldn't be played; the player moves on to the next one.
    Error {
        index: Option<usize>,
        message: String,
    },
    /// The last track in the queue finished.
    QueueEnded,
}

/// Handle to the player thread. Dropping it stops playback.
#[derive(Debug)]
pub struct Player {
    tx: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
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
        let thread = std::thread::Builder::new()
            .name("tonearm-player".into())
            .spawn(move || Engine::new(output, events).run(&rx))
            .expect("start the player thread");
        (
            Self {
                tx: Some(tx),
                thread: Some(thread),
            },
            event_rx,
        )
    }

    /// Sends a command. Commands after the thread stopped are ignored.
    pub fn send(&self, command: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(command);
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
}

struct Engine {
    output: Box<dyn AudioOutput>,
    events: Sender<Event>,
    queue: Vec<TrackSpec>,
    index: usize,
    current: Option<Current>,
    session: Option<(AudioFormat, Box<dyn OutputSession>)>,
    state: PlaybackState,
    last_position_ms: Option<u64>,
    /// The next track, being opened in the background so it's ready (with its
    /// stream already buffering) when the current one ends.
    prepared: Option<(usize, Receiver<tonearm_core::Result<Current>>)>,
}

fn ms_to_frames(ms: u64, rate: u32) -> u64 {
    ms * u64::from(rate) / 1000
}

impl Engine {
    fn new(output: Box<dyn AudioOutput>, events: Sender<Event>) -> Self {
        Self {
            output,
            events,
            queue: Vec::new(),
            index: 0,
            current: None,
            session: None,
            state: PlaybackState::Stopped,
            last_position_ms: None,
            prepared: None,
        }
    }

    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    fn set_state(&mut self, s: PlaybackState) {
        if self.state != s {
            self.state = s;
            if let Some((_, session)) = self.session.as_mut() {
                let _ = session.set_paused(s == PlaybackState::Paused);
            }
            self.emit(Event::State(s));
        }
    }

    fn run(mut self, rx: &Receiver<Command>) {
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
                Some(c) => self.handle(c),
                None => self.pump(),
            }
        }
        // Let what was written finish before the session closes.
        if let Some((_, mut s)) = self.session.take() {
            let _ = s.drain();
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load { queue, start, play } => {
                self.queue = queue;
                self.prepared = None;
                self.current = None;
                if let Some((_, s)) = self.session.as_mut() {
                    let _ = s.flush();
                }
                if self.queue.is_empty() {
                    self.set_state(PlaybackState::Stopped);
                    return;
                }
                self.index = start.min(self.queue.len() - 1);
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
                if let Some((_, s)) = self.session.as_mut() {
                    let _ = s.flush();
                }
                self.set_state(PlaybackState::Stopped);
            }
            Command::Seek(ms) => self.seek(ms),
            Command::Next => {
                if self.index + 1 < self.queue.len() {
                    self.flush();
                    self.index += 1;
                    self.open_current();
                }
            }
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

    fn flush(&mut self) {
        if let Some((_, s)) = self.session.as_mut() {
            let _ = s.flush();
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
                self.flush();
                self.last_position_ms = None;
                self.emit(Event::Position { ms });
            }
            Err(e) => self.emit(Event::Error {
                index: Some(self.index),
                message: e.to_string(),
            }),
        }
    }

    fn position_ms(&self) -> u64 {
        self.current.as_ref().map_or(0, |c| {
            let rate = u64::from(c.decoder.info().format.sample_rate);
            c.decoder.position().saturating_sub(c.start_frame) * 1000 / rate.max(1)
        })
    }

    /// Opens the track at `self.index`, skipping tracks that fail to open.
    fn open_current(&mut self) {
        while self.index < self.queue.len() {
            let spec = self.queue[self.index].clone();
            let opened = match self.prepared.take() {
                Some((i, rx)) if i == self.index => rx.recv().unwrap_or_else(|_| open_track(&spec)),
                _ => open_track(&spec),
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
        let next = self.index + 1;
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
        if let Some((_, s)) = self.session.as_mut() {
            let _ = s.drain();
        }
        self.index = self.queue.len().saturating_sub(1);
        self.set_state(PlaybackState::Stopped);
        self.emit(Event::QueueEnded);
    }

    /// Reports the Signal Path for the current track, if the session that
    /// will play it is known.
    fn report(&self) {
        if let (Some(cur), Some((format, session))) = (&self.current, &self.session)
            && *format == cur.decoder.info().format
        {
            let spec = &self.queue[self.index];
            self.emit(Event::SignalPath(report::build(
                &spec.source,
                cur.decoder.info(),
                session.as_ref(),
            )));
        }
    }

    /// Makes sure an output session in `format` is open.
    fn ensure_session(&mut self, format: AudioFormat) -> tonearm_core::Result<()> {
        if self.session.as_ref().is_some_and(|(f, _)| *f == format) {
            return Ok(());
        }
        if let Some((_, mut old)) = self.session.take() {
            old.drain()?;
        }
        let session = self.output.open(OutputRequest {
            format,
            exclusive: true,
        })?;
        if session.accepted_format() != format {
            // Conversion arrives with the processing stage; until then, refuse
            // rather than play something other than what was asked for.
            return Err(tonearm_core::Error::UnsupportedFormat(format!(
                "the output can't play {} Hz / {}-bit without conversion",
                format.sample_rate, format.bit_depth
            )));
        }
        self.session = Some((format, session));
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
                let result =
                    self.ensure_session(format)
                        .and_then(|()| match self.session.as_mut() {
                            Some((_, s)) => s.write(block.samples()),
                            None => Ok(()),
                        });
                if let Err(e) = result {
                    self.emit(Event::Error {
                        index: Some(self.index),
                        message: e.to_string(),
                    });
                    self.current = None;
                    self.set_state(PlaybackState::Stopped);
                    return;
                }
                let ms = self.position_ms();
                if self
                    .last_position_ms
                    .is_none_or(|last| ms >= last + POSITION_EVERY_MS)
                {
                    self.last_position_ms = Some(ms);
                    self.emit(Event::Position { ms });
                }
            }
            Ok(None) => self.advance(),
            Err(e) => {
                self.emit(Event::Error {
                    index: Some(self.index),
                    message: e.to_string(),
                });
                self.advance();
            }
        }
    }

    /// Moves to the next track without touching the output, so the join is
    /// gapless when the format stays the same.
    fn advance(&mut self) {
        if self.index + 1 < self.queue.len() {
            self.index += 1;
            self.open_current();
        } else {
            self.current = None;
            self.finish_queue();
        }
    }
}

fn open_track(spec: &TrackSpec) -> tonearm_core::Result<Current> {
    let mut decoder = match &spec.source {
        TrackSource::File(path) => Decoder::open_file(path)?,
        TrackSource::Stream(opener) => {
            Decoder::open_stream(opener.open()?, opener.extension().as_deref())?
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
    })
}

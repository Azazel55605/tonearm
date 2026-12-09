//! The engine's player, the chosen output device, and events for the UI.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tonearm_core::signal_path::SignalPath;
use tonearm_engine::{
    AudioOutput, Command, Event, NullOutput, PlaybackState, Player, Repeat, TrackSource, TrackSpec,
};

/// The silent output's id. Always available.
pub const SILENT: &str = "silent";

/// An output device the user can choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    /// True when the device is used directly, bypassing the system mixer.
    pub direct: bool,
}

/// Lists outputs: hardware first, then shared system devices, then silent.
pub fn devices() -> Vec<OutputDevice> {
    let mut out = Vec::new();
    #[cfg(target_os = "android")]
    out.extend(crate::android::devices());
    #[cfg(target_os = "linux")]
    let alsa = tonearm_engine::alsa::devices();
    #[cfg(target_os = "linux")]
    out.extend(alsa.iter().filter(|d| d.direct).map(|d| OutputDevice {
        id: d.id.clone(),
        name: d.name.clone(),
        direct: true,
    }));
    // Native PipeWire: shares the device, follows the track's rate when the
    // graph allows it, and reports the rate it really runs at.
    #[cfg(target_os = "linux")]
    if std::env::var_os("PIPEWIRE_RUNTIME_DIR").is_some()
        || std::env::var_os("XDG_RUNTIME_DIR")
            .is_some_and(|d| std::path::Path::new(&d).join("pipewire-0").exists())
    {
        out.push(OutputDevice {
            id: tonearm_engine::pipewire::DEVICE_ID.into(),
            name: "PipeWire (follows each track's sample rate)".into(),
            direct: false,
        });
    }
    #[cfg(target_os = "linux")]
    out.extend(
        alsa.into_iter()
            // Shared ALSA devices people pick: the default and the sound servers.
            .filter(|d| !d.direct && matches!(d.id.as_str(), "default" | "pipewire" | "pulse"))
            .map(|d| OutputDevice {
                id: d.id,
                name: d.name,
                direct: d.direct,
            }),
    );
    // Windows: each endpoint exclusively (bit-perfect), then the shared
    // default through the Windows mixer.
    #[cfg(windows)]
    {
        let endpoints = tonearm_engine::wasapi::devices();
        out.extend(endpoints.iter().map(|d| OutputDevice {
            id: format!("{WASAPI_EXCLUSIVE}{}", d.id),
            name: format!("{} (exclusive)", d.name),
            direct: true,
        }));
        out.push(OutputDevice {
            id: WASAPI_SHARED_DEFAULT.into(),
            name: "System default (Windows mixer)".into(),
            direct: false,
        });
    }
    out.push(OutputDevice {
        id: SILENT.into(),
        name: "Silent output (plays without sound)".into(),
        direct: false,
    });
    out
}

/// The output to use when nothing was chosen: the system default, which
/// shares the device with other apps.
pub fn default_device() -> String {
    #[cfg(target_os = "android")]
    {
        crate::android::SYSTEM.into()
    }
    #[cfg(windows)]
    {
        WASAPI_SHARED_DEFAULT.into()
    }
    #[cfg(not(any(target_os = "android", windows)))]
    if cfg!(target_os = "linux") {
        "default".into()
    } else {
        SILENT.into()
    }
}

/// Windows output ids: an endpoint used exclusively, or the shared default.
#[cfg(windows)]
const WASAPI_EXCLUSIVE: &str = "wasapi:exclusive:";
#[cfg(windows)]
const WASAPI_SHARED_DEFAULT: &str = "wasapi:shared";

fn open_output(id: &str) -> Box<dyn AudioOutput> {
    #[cfg(target_os = "android")]
    if id != SILENT {
        return Box::new(crate::android::AndroidOutput(id.to_owned()));
    }
    #[cfg(target_os = "linux")]
    if id == tonearm_engine::pipewire::DEVICE_ID {
        return Box::new(tonearm_engine::pipewire::PipeWireOutput::new());
    }
    #[cfg(target_os = "linux")]
    if id != SILENT {
        return Box::new(tonearm_engine::alsa::AlsaOutput::new(id));
    }
    #[cfg(windows)]
    if let Some(endpoint) = id.strip_prefix(WASAPI_EXCLUSIVE) {
        return Box::new(tonearm_engine::wasapi::WasapiOutput::new(
            Some(endpoint.to_owned()),
            true,
        ));
    }
    #[cfg(windows)]
    if id == WASAPI_SHARED_DEFAULT {
        return Box::new(tonearm_engine::wasapi::WasapiOutput::new(None, false));
    }
    let _ = id;
    Box::new(NullOutput)
}

/// What the UI sends to start playback: server track ids with CUE offsets.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueTrack {
    pub id: i64,
    pub file_name: String,
    #[serde(default)]
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    /// Full library metadata for Android's media session and `WebView` recreation.
    #[cfg(target_os = "android")]
    #[serde(flatten)]
    pub metadata: serde_json::Map<String, serde_json::Value>,
}

/// A server track with the opener the engine streams it through.
pub type QueueItem = (QueueTrack, Arc<dyn tonearm_engine::StreamOpener>);

/// Player events as the UI receives them on the `player` channel.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerEvent {
    State {
        state: &'static str,
    },
    Track {
        index: usize,
        id: String,
    },
    Position {
        ms: u64,
    },
    Buffered {
        ms: u64,
    },
    SignalPath {
        path: SignalPath,
    },
    Error {
        index: Option<usize>,
        message: String,
    },
    QueueEnded,
    Queue {
        ids: Vec<String>,
        index: usize,
    },
    Modes {
        shuffle: bool,
        repeat: &'static str,
    },
    Output {
        id: String,
    },
}

impl From<Event> for PlayerEvent {
    fn from(e: Event) -> Self {
        match e {
            Event::State(s) => Self::State {
                state: match s {
                    PlaybackState::Stopped => "stopped",
                    PlaybackState::Playing => "playing",
                    PlaybackState::Paused => "paused",
                },
            },
            Event::Track { index, id } => Self::Track { index, id },
            Event::Position { ms } => Self::Position { ms },
            Event::Buffered { ms } => Self::Buffered { ms },
            Event::SignalPath(path) => Self::SignalPath { path },
            Event::Error { index, message } => Self::Error { index, message },
            Event::QueueEnded => Self::QueueEnded,
            Event::Queue { ids, index } => Self::Queue { ids, index },
            Event::Modes { shuffle, repeat } => Self::Modes {
                shuffle,
                repeat: match repeat {
                    Repeat::Off => "off",
                    Repeat::All => "all",
                    Repeat::One => "one",
                },
            },
        }
    }
}

/// Owns the player. Changing the output replaces it.
pub struct Playback {
    player: Player,
    output: String,
    /// The last queue loaded, so switching outputs can carry on with it.
    queue: Vec<TrackSpec>,
    status: Arc<Mutex<Status>>,
    /// The queue order the engine last reported (after edits or shuffling).
    order: Arc<Mutex<Option<Vec<String>>>>,
}

/// Where playback is, as the engine last reported it.
#[derive(Debug, Clone, Copy, Default)]
struct Status {
    index: usize,
    position_ms: u64,
    playing: bool,
    ended: bool,
}

/// What to pick up on a new output.
#[derive(Debug, Clone)]
pub struct Resume {
    queue: Vec<TrackSpec>,
    status: Status,
}

impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playback")
            .field("output", &self.output)
            .finish_non_exhaustive()
    }
}

impl Playback {
    /// Starts a player on `output`; `forward` receives every event.
    pub fn start(output: &str, forward: impl Fn(PlayerEvent) + Send + 'static) -> Self {
        let (player, events) = Player::spawn(open_output(output));
        let status = Arc::new(Mutex::new(Status::default()));
        let order = Arc::new(Mutex::new(None));
        spawn_forwarder(events, Arc::clone(&status), Arc::clone(&order), forward);
        Self {
            player,
            output: output.to_owned(),
            queue: Vec::new(),
            status,
            order,
        }
    }

    /// The queue in the order the engine plays it: after shuffling or edits,
    /// that's the order of its last queue event.
    fn ordered_queue(&self) -> Vec<TrackSpec> {
        let order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(ids) = order.as_ref() else {
            return self.queue.clone();
        };
        let mut pool: Vec<Option<TrackSpec>> = self.queue.iter().cloned().map(Some).collect();
        ids.iter()
            .filter_map(|id| {
                pool.iter_mut()
                    .find(|t| t.as_ref().is_some_and(|t| &t.id == id))
                    .and_then(Option::take)
            })
            .collect()
    }

    /// Makes the local copy follow the engine's order before an edit by position.
    fn sync_order(&mut self) {
        self.queue = self.ordered_queue();
        *self.order.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Sets shuffle and repeat.
    pub fn modes(&self, shuffle: Option<bool>, repeat: Option<Repeat>) {
        if let Some(on) = shuffle {
            self.player.send(Command::SetShuffle(on));
        }
        if let Some(r) = repeat {
            self.player.send(Command::SetRepeat(r));
        }
    }

    /// The queue and position to carry over to another output.
    pub fn resume_point(&self) -> Option<Resume> {
        let status = *self.status.lock().unwrap_or_else(PoisonError::into_inner);
        (!self.queue.is_empty() && !status.ended).then(|| Resume {
            queue: self.ordered_queue(),
            status,
        })
    }

    /// Loads `r` and continues where it was: playing if it was, at the same
    /// position.
    pub fn resume(&mut self, r: Resume) {
        let start = r.status.index.min(r.queue.len().saturating_sub(1));
        self.queue.clone_from(&r.queue);
        self.player.send(Command::Load {
            queue: r.queue,
            start,
            play: r.status.playing,
        });
        if r.status.position_ms > 0 {
            self.player.send(Command::Seek(r.status.position_ms));
        }
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    pub fn send(&self, c: Command) {
        self.player.send(c);
    }

    /// Puts server tracks into the queue before `at`.
    pub fn insert(&mut self, at: usize, items: Vec<QueueItem>) {
        self.sync_order();
        let specs = to_specs(items);
        let at = at.min(self.queue.len());
        self.queue.splice(at..at, specs.clone());
        self.player.send(Command::Insert { at, tracks: specs });
    }

    pub fn remove(&mut self, index: usize) {
        self.sync_order();
        if index < self.queue.len() {
            self.queue.remove(index);
        }
        self.player.send(Command::Remove(index));
    }

    pub fn move_track(&mut self, from: usize, to: usize) {
        self.sync_order();
        if from < self.queue.len() && to < self.queue.len() {
            let t = self.queue.remove(from);
            self.queue.insert(to, t);
        }
        self.player.send(Command::Move { from, to });
    }

    pub fn clear_upcoming(&mut self) {
        self.sync_order();
        let index = self
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .index;
        self.queue.truncate(index + 1);
        self.player.send(Command::ClearUpcoming);
    }

    /// Replaces the queue with server tracks, playing from `start` (or ready
    /// to, paused) at `position_ms` into that track.
    pub fn load(&mut self, queue: Vec<QueueItem>, start: usize, play: bool, position_ms: u64) {
        let specs = to_specs(queue);
        self.queue.clone_from(&specs);
        *self.order.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.player.send(Command::Load {
            queue: specs,
            start,
            play,
        });
        if position_ms > 0 {
            self.player.send(Command::Seek(position_ms));
        }
    }
}

fn to_specs(items: Vec<QueueItem>) -> Vec<TrackSpec> {
    items
        .into_iter()
        .map(|(t, opener)| TrackSpec {
            id: t.id.to_string(),
            source: TrackSource::Stream(opener),
            start_ms: t.start_ms,
            end_ms: t.end_ms,
        })
        .collect()
}

fn spawn_forwarder(
    events: Receiver<Event>,
    status: Arc<Mutex<Status>>,
    order: Arc<Mutex<Option<Vec<String>>>>,
    forward: impl Fn(PlayerEvent) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("tonearm-events".into())
        .spawn(move || {
            // Ends when the player (and so its sender) is dropped.
            for e in events {
                {
                    let mut s = status.lock().unwrap_or_else(PoisonError::into_inner);
                    match &e {
                        Event::Track { index, .. } => {
                            s.index = *index;
                            s.position_ms = 0;
                            s.ended = false;
                        }
                        Event::Position { ms } => s.position_ms = *ms,
                        Event::State(st) => s.playing = *st == PlaybackState::Playing,
                        Event::QueueEnded => s.ended = true,
                        Event::Queue { ids, index } => {
                            s.index = *index;
                            *order.lock().unwrap_or_else(PoisonError::into_inner) =
                                Some(ids.clone());
                        }
                        _ => {}
                    }
                }
                forward(e.into());
            }
        })
        .expect("start the event thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FileOpener(std::path::PathBuf);

    struct FileStream(std::fs::File, u64);

    impl std::io::Read for FileStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl std::io::Seek for FileStream {
        fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(pos)
        }
    }

    impl tonearm_engine::StreamReader for FileStream {
        fn byte_len(&self) -> Option<u64> {
            Some(self.1)
        }
    }

    impl tonearm_engine::StreamOpener for FileOpener {
        fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
            let f = std::fs::File::open(&self.0)
                .map_err(|e| tonearm_core::Error::Decode(e.to_string()))?;
            let len = f.metadata().map_or(0, |m| m.len());
            Ok(Box::new(FileStream(f, len)))
        }
        fn extension(&self) -> Option<String> {
            Some("flac".into())
        }
        fn describe(&self) -> String {
            "Local test file".into()
        }
    }

    /// Switching outputs carries on with the same track near the same place.
    #[test]
    fn switching_outputs_resumes_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let mut queue = Vec::new();
        for (i, name) in [(0u32, "a.flac"), (1, "b.flac")] {
            let path = dir.path().join(name);
            let samples = tonearm_engine::testing::signal(44_100 * 3, 2, 16, i);
            tonearm_engine::testing::write_flac(&path, 44_100, 16, 2, &samples);
            let opener: Arc<dyn tonearm_engine::StreamOpener> = Arc::new(FileOpener(path));
            queue.push((
                QueueTrack {
                    id: i64::from(i) + 1,
                    file_name: name.into(),
                    start_ms: 0,
                    end_ms: None,
                    #[cfg(target_os = "android")]
                    metadata: serde_json::Map::new(),
                },
                opener,
            ));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let mut first = Playback::start(SILENT, move |e| {
            let _ = tx.send(e);
        });
        first.load(queue, 1, true, 0);
        // Wait until the second track has played a little.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if let Ok(PlayerEvent::Position { ms }) =
                rx.recv_timeout(std::time::Duration::from_secs(2))
                && ms >= 500
            {
                break;
            }
        }
        let resume = first.resume_point().expect("something to resume");
        drop(first);

        let (tx2, rx2) = std::sync::mpsc::channel();
        let mut second = Playback::start(SILENT, move |e| {
            let _ = tx2.send(e);
        });
        second.resume(resume);
        let mut track = None;
        let mut position = None;
        let mut playing = false;
        while let Ok(e) = rx2.recv_timeout(std::time::Duration::from_secs(5)) {
            match e {
                PlayerEvent::Track { index, .. } => track = Some(index),
                PlayerEvent::State { state } => playing |= state == "playing",
                PlayerEvent::Position { ms } if ms > 0 => {
                    position = Some(ms);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(track, Some(1), "the same track");
        assert!(playing, "still playing");
        assert!(position.is_some_and(|ms| ms >= 400), "{position:?}");
    }

    #[test]
    fn silent_output_is_always_offered() {
        assert!(devices().iter().any(|d| d.id == SILENT));
    }

    #[test]
    fn events_serialise_with_a_type_tag() {
        let json = serde_json::to_value(PlayerEvent::from(Event::Position { ms: 1500 })).unwrap();
        assert_eq!(json, serde_json::json!({"type": "position", "ms": 1500}));
        let json = serde_json::to_value(PlayerEvent::from(Event::QueueEnded)).unwrap();
        assert_eq!(json, serde_json::json!({"type": "queueEnded"}));
    }
}

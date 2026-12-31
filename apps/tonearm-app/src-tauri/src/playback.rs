//! The engine's player, the chosen output device, and events for the UI.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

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
        for (node, name) in tonearm_engine::pipewire::sinks().unwrap_or_default() {
            out.push(OutputDevice {
                id: format!("pw:node:{node}"),
                name,
                direct: false,
            });
        }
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
        out.extend(endpoints.iter().map(|d| OutputDevice {
            id: format!("wasapi:shared:{}", d.id),
            name: format!("{} (shared)", d.name),
            direct: false,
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

pub(crate) fn open_output(id: &str) -> Box<dyn AudioOutput> {
    #[cfg(target_os = "android")]
    if id != SILENT {
        return Box::new(crate::android::AndroidOutput(id.to_owned(), None));
    }
    #[cfg(target_os = "linux")]
    if let Some(node) = id.strip_prefix("pw:node:") {
        return Box::new(tonearm_engine::pipewire::PipeWireOutput::to_target(node));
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
    if let Some(endpoint) = id.strip_prefix("wasapi:shared:") {
        return Box::new(tonearm_engine::wasapi::WasapiOutput::new(
            Some(endpoint.into()),
            false,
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
    #[serde(default)]
    pub album_id: Option<i64>,
    #[serde(default)]
    pub loudness: tonearm_core::loudness::Loudness,
    #[serde(default)]
    pub replay_gain: tonearm_core::loudness::ReplayGain,
    pub file_name: String,
    #[serde(default)]
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    /// Full library metadata for Android's media session and `WebView` recreation.
    #[cfg(target_os = "android")]
    #[serde(flatten)]
    pub metadata: serde_json::Map<String, serde_json::Value>,
}

/// Queue metadata and its native playback source.
pub type QueueItem = (QueueTrack, TrackSource);

/// Player events as the UI receives them on the `player` channel.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerEvent {
    #[serde(skip)]
    Passage(Option<Passage>),
    #[serde(skip)]
    Edited {
        kind: tonearm_engine::QueueEdit,
        revision: u64,
    },
    #[serde(skip)]
    Continuation(Option<tonearm_core::radio::Continuation>),
    #[serde(skip)]
    Diagnostic {
        metric: tonearm_core::diagnostics::Metric,
        value: u64,
    },
    Radio {
        radio: Option<tonearm_core::radio::Status>,
    },
    #[serde(skip)]
    Fence(u64),
    #[serde(skip)]
    TrackEnded,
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
    OutputBuffer {
        queued: Option<u64>,
        capacity: Option<u64>,
        underruns: u64,
    },
    SignalPath {
        path: SignalPath,
    },
    Error {
        index: Option<usize>,
        message: String,
    },
    SkippedOffline {
        count: usize,
    },
    QueueEnded,
    /// The player paused by itself for the sleep timer: `stopPoint` or `sleepFade`.
    Stopped {
        reason: &'static str,
    },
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
            Event::Passage(range) => Self::Passage(range.map(|(id, a, b)| Passage { id, a, b })),
            Event::Edited { kind, revision } => Self::Edited { kind, revision },
            Event::Continuation(c) => Self::Continuation(c),
            Event::Diagnostic(m, v) => Self::Diagnostic {
                metric: m,
                value: v,
            },
            Event::Fence(id) => Self::Fence(id),
            Event::TrackEnded => Self::TrackEnded,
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
            Event::OutputBuffer(b) => Self::OutputBuffer {
                queued: b.queued_ms,
                capacity: b.capacity_ms,
                underruns: b.underruns,
            },
            Event::SignalPath(path) => Self::SignalPath { path },
            Event::Error { index, message } => Self::Error { index, message },
            Event::SkippedOffline(count) => Self::SkippedOffline { count },
            Event::Radio(radio) => Self::Radio { radio },
            Event::QueueEnded => Self::QueueEnded,
            Event::Stopped(reason) => Self::Stopped {
                reason: match reason {
                    tonearm_engine::StopReason::StopPoint => "stopPoint",
                    tonearm_engine::StopReason::SleepFade => "sleepFade",
                },
            },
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

#[derive(Clone, Debug, Serialize)]
pub struct Passage {
    pub id: String,
    pub a: u64,
    pub b: u64,
}

struct Broadcast {
    id: String,
    ticket: u64,
    cancel: Arc<tokio::sync::Notify>,
}

/// The engine owns the decoder, queue and output session on its player thread.
pub struct Playback {
    pub passage: Arc<std::sync::Mutex<Option<Passage>>>,
    radio_generation: std::sync::atomic::AtomicU64,
    broadcast: Option<Broadcast>,
    player: Player,
    pub(crate) overlay: crate::ambient::Overlay,
    output: String,
    sound: tonearm_core::sound::SoundStore,
    #[cfg(target_os = "android")]
    sound_keys: Vec<String>,
    #[cfg(target_os = "android")]
    resume: std::sync::Mutex<crate::reconnect::Resume>,
    #[cfg(target_os = "android")]
    resume_profiles: std::collections::BTreeSet<String>,
}

impl Playback {
    pub fn tap(&self) -> Arc<tonearm_engine::analysis::Tap> {
        self.player.tap()
    }

    pub fn start(output: &str, forward: impl Fn(PlayerEvent) + Send + 'static) -> Self {
        let (player, events) = Player::spawn(open_output(output));
        let passage = Arc::new(std::sync::Mutex::new(None));
        let latest = passage.clone();
        spawn_forwarder(events, move |event| {
            if let PlayerEvent::Passage(value) = &event {
                latest
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone_from(value);
            }
            forward(event);
        });
        Self {
            passage,
            radio_generation: std::sync::atomic::AtomicU64::default(),
            broadcast: None,
            player,
            overlay: crate::ambient::Overlay::default(),
            output: output.to_owned(),
            sound: tonearm_core::sound::SoundStore::default(),
            #[cfg(target_os = "android")]
            sound_keys: crate::android::sound_keys(output),
            #[cfg(target_os = "android")]
            resume: std::sync::Mutex::default(),
            #[cfg(target_os = "android")]
            resume_profiles: std::collections::BTreeSet::default(),
        }
    }

    #[cfg(any(test, not(any(target_os = "linux", windows))))]
    pub fn set_output(&mut self, id: &str) {
        id.clone_into(&mut self.output);
        #[cfg(target_os = "android")]
        {
            self.sound_keys = crate::android::sound_keys(id);
        }
        self.player
            .set_output_with_sound(open_output(id), self.sound.resolve(self.sound_id()));
    }

    #[cfg(any(target_os = "linux", windows))]
    pub fn set_desktop_output(&mut self, id: &str, limit: u32) {
        let output = open_output(id);
        let output = if limit == 0 {
            output
        } else {
            Box::new(crate::desktop_audio::RateLimit { output, limit })
        };
        self.player
            .set_output_with_sound(output, self.sound.resolve(id));
        id.clone_into(&mut self.output);
    }

    #[cfg(target_os = "android")]
    pub fn sound_keys(&self) -> &[String] {
        &self.sound_keys
    }

    /// Prefer the identified unit, falling back to its model before a USB or Bluetooth grant.
    pub fn sound_id(&self) -> &str {
        #[cfg(target_os = "android")]
        if let Some(key) = self
            .sound_keys
            .iter()
            .find(|k| self.sound.outputs.contains_key(*k))
            .or(self.sound_keys.first())
        {
            return key;
        }
        &self.output
    }

    #[cfg(target_os = "android")]
    pub fn refresh_sound_keys(&mut self) {
        let keys = crate::android::sound_keys(&self.output);
        if self.sound_keys != keys {
            self.sound_keys = keys;
            self.send(Command::SetSound(self.sound.resolve(self.sound_id())));
        }
    }

    pub fn sound(&self) -> &tonearm_core::sound::SoundStore {
        &self.sound
    }

    pub fn set_sound(&mut self, store: tonearm_core::sound::SoundStore) {
        let before = self.sound.resolve(self.sound_id());
        let previous = self.sound.crossfade;
        if store.normalization != self.sound.normalization {
            self.send(Command::SetNormalization(store.normalization));
        }
        self.sound = store;
        let settings = self.sound.resolve(self.sound_id());
        if before != settings {
            self.send(Command::SetSound(settings));
        }
        let length = self.sound.crossfade.seconds_if_enabled();
        if previous != self.sound.crossfade {
            self.send(match length {
                Some(seconds) if self.sound.crossfade.smart => Command::SetSmartCrossfade(seconds),
                _ => Command::SetCrossfade(length),
            });
        }
    }

    /// Sets shuffle and repeat.
    pub fn modes(&self, shuffle: Option<bool>, repeat: Option<Repeat>) {
        if let Some(on) = shuffle {
            self.send(Command::SetShuffle(on));
        }
        if let Some(r) = repeat {
            self.send(Command::SetRepeat(r));
        }
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    pub fn radio_source(&self, source: tonearm_core::radio::Source<TrackSpec>) {
        self.player.set_radio_source(source);
    }

    pub fn broadcast(&self) -> Option<&str> {
        self.broadcast
            .as_ref()
            .filter(|b| self.current_ticket(b.ticket))
            .map(|b| b.id.as_str())
    }

    /// Called only under the playback lock, after checking the fetch ticket.
    pub fn tune(
        &mut self,
        ticket: u64,
        id: String,
        cancel: Arc<tokio::sync::Notify>,
        command: Command,
    ) {
        #[cfg(target_os = "android")]
        self.command_intent(&command);
        self.broadcast = Some(Broadcast { id, ticket, cancel });
        self.player.send(command);
    }

    pub fn radio_ticket(&self) -> u64 {
        if let Some(b) = &self.broadcast
            && self.current_ticket(b.ticket)
        {
            b.cancel.notify_one();
            self.player.send(Command::LeaveMirror);
        }
        self.radio_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .wrapping_add(1)
    }

    pub fn current_ticket(&self, ticket: u64) -> bool {
        self.radio_generation
            .load(std::sync::atomic::Ordering::Relaxed)
            == ticket
    }

    pub fn send(&self, c: Command) {
        #[cfg(target_os = "android")]
        self.command_intent(&c);
        if matches!(
            c,
            Command::Load { .. }
                | Command::Restore { .. }
                | Command::Stop
                | Command::StopRadio
                | Command::Pause
                | Command::SleepFade
                | Command::StopAfter(Some(_))
                | Command::Seek(_)
                | Command::SetShuffle(_)
                | Command::SetRepeat(_)
                | Command::AdoptRadio(_)
                | Command::ContinueRadio(_)
                | Command::Radio { .. }
                | Command::ClearUpcoming
                | Command::Insert { .. }
                | Command::Jump(_)
                | Command::Next
                | Command::Previous
                | Command::Remove(_)
                | Command::Move { .. }
        ) {
            self.radio_ticket();
        }
        self.player.send(c);
    }

    /// Puts server tracks into the queue before `at`.
    pub fn insert(&self, at: usize, items: Vec<QueueItem>) {
        self.send(Command::Insert {
            at,
            tracks: to_specs(items),
        });
    }

    /// Replaces the queue with server tracks, playing from `start` (or ready
    /// to, paused) at `position_ms` into that track.
    pub fn load(&self, queue: Vec<QueueItem>, start: usize, play: bool, position_ms: u64) {
        let specs = to_specs(queue);
        self.send(Command::Load {
            queue: specs,
            start,
            play,
        });
        if position_ms > 0 {
            self.player.send(Command::Seek(position_ms));
        }
    }
}

#[cfg(target_os = "android")]
impl Playback {
    fn resume(&self) -> std::sync::MutexGuard<'_, crate::reconnect::Resume> {
        self.resume
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn load_resume(&mut self, dir: &std::path::Path) {
        self.resume_profiles = std::fs::read(dir.join("headphone-resume.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
    }
    pub fn resume_enabled(&self, key: &str) -> bool {
        self.resume_profiles.contains(key)
    }
    pub fn set_resume(
        &mut self,
        dir: &std::path::Path,
        key: &str,
        enabled: bool,
    ) -> Result<(), String> {
        let mut keys = self.resume_profiles.clone();
        if enabled {
            keys.insert(key.into());
        } else {
            keys.remove(key);
            self.cancel_resume();
        }
        crate::save_json(&dir.join("headphone-resume.json"), &keys)?;
        self.resume_profiles = keys;
        Ok(())
    }
    fn command_intent(&self, c: &Command) {
        match c {
            Command::External(c) => self.command_intent(c),
            Command::Play | Command::Radio { .. } => self.resume().intent(true),
            Command::Load { play, .. } | Command::Restore { play, .. } => {
                self.resume().intent(*play);
            }
            Command::Stop | Command::Pause | Command::SleepFade => self.resume().intent(false),
            Command::Jump(_)
            | Command::Previous
            | Command::Next
            | Command::Seek(_)
            | Command::Remove(_) => self.cancel_resume(),
            _ => (),
        }
    }
    pub fn cancel_resume(&self) {
        let mut r = self.resume();
        if r.ticket().is_some() {
            r.intent(false);
        }
    }
    pub fn disconnect_pause(&self, playing: bool) {
        let key = crate::reconnect::identity(&self.sound_keys).filter(|k| self.resume_enabled(k));
        self.resume()
            .disconnected(key, playing, std::time::Instant::now());
        self.radio_ticket();
        self.player.send(Command::Pause);
    }
    pub fn resume_ticket(&self) -> Option<u64> {
        self.resume().ticket()
    }
    pub fn may_resume(&self, ticket: u64, profile: &str) -> bool {
        crate::reconnect::identity(&self.sound_keys) == Some(profile)
            && self
                .resume()
                .matches(ticket, profile, std::time::Instant::now())
    }
    pub fn resume_headphones(&self, profile: String) {
        // Recreate the sink even if a codec change reused the port number.
        let out = crate::android::AndroidOutput(self.output.clone(), Some(profile));
        self.player
            .set_output_with_sound(Box::new(out), self.sound.resolve(self.sound_id()));
        self.send(Command::Play);
    }
}

pub(super) fn to_specs(items: Vec<QueueItem>) -> Vec<TrackSpec> {
    items
        .into_iter()
        .map(|(t, source)| TrackSpec {
            id: t.id.to_string(),
            source,
            start_ms: t.start_ms,
            album_id: t.album_id.map(|id| id.to_string()),
            loudness: t.loudness,
            replay_gain: t.replay_gain,
            end_ms: t.end_ms,
        })
        .collect()
}

fn spawn_forwarder(events: Receiver<Event>, forward: impl Fn(PlayerEvent) + Send + 'static) {
    std::thread::Builder::new()
        .name("tonearm-events".into())
        .spawn(move || {
            // Ends when the player (and so its sender) is dropped.
            for e in events {
                forward(e.into());
            }
        })
        .expect("start the event thread");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_paused_or_edited_station_cannot_reclaim_the_player() {
        let mut p = Playback::start(SILENT, |_| {});
        let cancel = Arc::new(tokio::sync::Notify::new());
        for command in [
            Command::Pause,
            Command::Seek(999),
            Command::Stop,
            Command::Next,
            Command::SetShuffle(true),
        ] {
            let ticket = p.radio_ticket();
            p.tune(ticket, "station".into(), cancel.clone(), Command::Fence(0));
            p.send(Command::SetVolume(40));
            p.send(Command::StopAfter(None));
            assert_eq!(p.broadcast(), Some("station"));
            p.send(command);
            assert!(!p.current_ticket(ticket));
            assert_eq!(p.broadcast(), None);
        }
    }

    #[test]
    fn sleep_stops_serialise_with_a_reason() {
        let json = serde_json::to_value(PlayerEvent::from(Event::Stopped(
            tonearm_engine::StopReason::StopPoint,
        )))
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "stopped", "reason": "stopPoint"})
        );
    }

    #[test]
    fn queue_tracks_carry_their_album() {
        let t: QueueTrack = serde_json::from_value(serde_json::json!(
            {"id": 5, "fileName": "a.flac", "endMs": null, "albumId": 9}
        ))
        .unwrap();
        assert_eq!(t.album_id, Some(9));
        let old: QueueTrack = serde_json::from_value(
            serde_json::json!({"id": 5, "fileName": "a.flac", "endMs": null}),
        )
        .unwrap();
        assert_eq!(old.album_id, None);
    }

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
                    album_id: None,
                    loudness: tonearm_core::loudness::Loudness::default(),
                    replay_gain: tonearm_core::loudness::ReplayGain::default(),
                    end_ms: None,
                    #[cfg(target_os = "android")]
                    metadata: serde_json::Map::new(),
                },
                TrackSource::Stream(opener),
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
        first.set_output(SILENT);
        let mut path_changed = false;
        while let Ok(event) = rx.recv_timeout(std::time::Duration::from_secs(5)) {
            match event {
                PlayerEvent::Track { .. } | PlayerEvent::State { .. } => {
                    panic!("transport restarted during handoff")
                }
                PlayerEvent::SignalPath { .. } => path_changed = true,
                PlayerEvent::Position { ms } if path_changed && ms > 500 => return,
                _ => {}
            }
        }
        panic!("no playback position on the new output");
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

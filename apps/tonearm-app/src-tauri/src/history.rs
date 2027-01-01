//! Listening history on this device: counts what the engine and direct casting play,
//! keeps server plays until the server takes them, and honours Pause history.
pub(crate) mod device_listens;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tauri::Manager;
use tokio::sync::Notify;

use serde::{Deserialize, Serialize};
use tonearm_listening::NewPlay;
use tonearm_listening::count::{Counter, Entry, Finished, Observation, entry_key};

use crate::{AppState, playback::PlayerEvent, server::Server};

const PENDING_LIMIT: usize = 5_000;
/// A track whose length the UI never sent counts after 4 minutes; left within 30 s, it's a skip.
const UNKNOWN_LENGTH: u64 = u64::MAX;
const TEXT_LIMIT: usize = 20_000;

/// What the UI tells us about queued tracks, so plays have text and lengths offline.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remembered {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Settings {
    paused: bool,
}

#[derive(Debug, Default)]
struct EngineState {
    key: u64,
    track: Option<i64>,
    playing: bool,
    position_ms: u64,
    counter: Counter,
}

#[derive(Default)]
struct Recorder {
    paused: bool,
    account: Option<String>,
    texts: HashMap<i64, Remembered>,
    engine: EngineState,
    cast: Counter,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    account: String,
    #[serde(flatten)]
    play: NewPlay,
}

pub struct History {
    dir: PathBuf,
    recorder: Mutex<Recorder>,
    pending: Mutex<Vec<Pending>>,
    device: device_listens::Outbox,
    wake: Notify,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

impl Recorder {
    fn engine_event(&mut self, e: &PlayerEvent, at_ms: i64) -> Vec<NewPlay> {
        let s = &mut self.engine;
        match e {
            PlayerEvent::Track { id, .. } => {
                s.key = s.key.wrapping_add(1);
                s.track = id.parse().ok();
                s.position_ms = 0;
            }
            PlayerEvent::State { state } => {
                s.playing = *state == "playing";
                if *state == "stopped" {
                    s.track = None;
                }
            }
            PlayerEvent::Position { ms } => s.position_ms = *ms,
            PlayerEvent::QueueEnded => {
                s.track = None;
                s.playing = false;
            }
            _ => return Vec::new(),
        }
        // Keep the current position when paused, but do not accumulate any plays or skips.
        if self.paused {
            return Vec::new();
        }
        let entry = s.track.map(|track_id| Entry {
            key: s.key,
            track_id,
            duration_ms: self
                .texts
                .get(&track_id)
                .map_or(UNKNOWN_LENGTH, |t| t.duration_ms),
        });
        let finished = s.counter.observe(Observation {
            entry,
            playing: s.playing,
            position_ms: s.position_ms,
            at_ms,
        });
        self.plays(finished)
    }

    fn cast_snapshot(
        &mut self,
        media: Option<&tonearm_cast::Playback>,
        at_ms: i64,
    ) -> Vec<NewPlay> {
        if self.paused {
            return Vec::new();
        }
        let entry = media.map(|m| Entry {
            key: entry_key((&m.session_id, m.load)),
            track_id: m.track_id,
            duration_ms: self
                .texts
                .get(&m.track_id)
                .map_or(m.duration_ms, |t| t.duration_ms),
        });
        let finished = self.cast.observe(Observation {
            entry,
            playing: media.is_some_and(|m| m.playing),
            position_ms: media.map_or(0, |m| m.position_ms),
            at_ms,
        });
        self.plays(finished)
    }

    fn plays(&self, finished: Vec<Finished>) -> Vec<NewPlay> {
        finished
            .into_iter()
            .map(|f| {
                let mut play = NewPlay::from(f);
                if let Some(t) = self.texts.get(&f.track_id) {
                    play.title = Some(t.title.clone());
                    play.artist = Some(t.artist.clone());
                    play.album = Some(t.album.clone());
                }
                play
            })
            .collect()
    }
}

impl History {
    pub fn load(dir: &Path) -> Self {
        let settings: Settings = read(&dir.join("history.json"));
        Self {
            dir: dir.to_owned(),
            recorder: Mutex::new(Recorder {
                paused: settings.paused,
                ..Recorder::default()
            }),
            pending: Mutex::new(read(&dir.join("pending-plays.json"))),
            device: device_listens::Outbox::load(dir),
            wake: Notify::new(),
        }
    }

    #[cfg(desktop)]
    pub(crate) fn presence(&self) -> Option<(Remembered, u64)> {
        let r = lock(&self.recorder);
        let id = r.engine.track?;
        if r.paused
            || !r.engine.playing
            || tonearm_core::ambient::is_local(id)
            || tonearm_core::is_provider_id(id)
        {
            return None;
        }
        let track = r.texts.get(&id)?;
        if track.title.trim().is_empty() || track.artist.trim().is_empty() {
            return None;
        }
        let now = u64::try_from(tonearm_listening::now_ms()).ok()?;
        Some((
            track.clone(),
            now.saturating_sub(r.engine.position_ms) / 1000,
        ))
    }

    pub fn paused(&self) -> bool {
        lock(&self.recorder).paused
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), String> {
        let mut r = lock(&self.recorder);
        if r.paused != paused {
            crate::save_json(&self.dir.join("history.json"), &Settings { paused })?;
            r.paused = paused;
            r.engine.counter = Counter::default();
            r.cast = Counter::default();
        }
        Ok(())
    }

    pub fn remember(&self, tracks: Vec<Remembered>) {
        let mut r = lock(&self.recorder);
        if r.texts.len().saturating_add(tracks.len()) > TEXT_LIMIT {
            r.texts.clear();
        }
        r.texts
            .extend(tracks.into_iter().take(TEXT_LIMIT).map(|t| (t.id, t)));
    }

    pub fn connected(&self, server: &Server) {
        let mut r = lock(&self.recorder);
        let account = server.history_connection().map(|(key, _)| key);
        if r.account != account {
            // Different accounts may have tracks with exactly the same numeric ids.
            r.texts.retain(|id, _| *id < 0);
            if r.engine.track.is_some_and(|id| id > 0) {
                r.engine = EngineState::default();
            }
            r.cast = Counter::default();
            r.engine.counter = Counter::default();
            r.account = account;
        }
        self.wake.notify_one();
    }

    fn record(
        &self,
        library: &std::sync::Arc<crate::device::Library>,
        observe: impl FnOnce(&mut Recorder) -> Vec<NewPlay>,
    ) {
        let (account, plays) = {
            let mut r = lock(&self.recorder);
            let mut plays = observe(&mut r);
            // Generated soundscapes have no local catalog entry.
            plays.retain(|p| !tonearm_core::ambient::is_local(p.track_id));
            if plays.is_empty() {
                return;
            }
            (r.account.clone(), plays)
        };
        let (device, server): (Vec<_>, Vec<_>) = plays.into_iter().partition(|p| p.track_id < 0);
        if !device.is_empty() {
            if let Some(account) = account.as_deref()
                && self.device.queue(account, &device)
            {
                self.wake.notify_one();
            }
            let library = library.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = library.record_plays(device).await {
                    eprintln!("Couldn't record device plays: {e}");
                }
            });
        }
        if let Some(account) = account
            && !server.is_empty()
        {
            self.queue_server(&account, server);
        }
    }

    fn save_pending(&self, pending: &[Pending]) {
        if let Err(e) = crate::save_json(&self.dir.join("pending-plays.json"), &pending) {
            eprintln!("Couldn't save pending plays: {e}");
        }
    }

    fn queue_server(&self, account: &str, plays: Vec<NewPlay>) {
        let mut pending = lock(&self.pending);
        pending.extend(plays.into_iter().map(|play| Pending {
            account: account.to_owned(),
            play,
        }));
        let over = pending.len().saturating_sub(PENDING_LIMIT);
        pending.drain(..over);
        self.save_pending(&pending);
        self.wake.notify_one();
    }

    // Only the upload worker calls this. The network never holds the queue lock.
    fn send_pending(
        &self,
        account: &str,
        send: impl FnOnce(&[NewPlay]) -> Option<HashSet<String>>,
    ) -> bool {
        // After a local clock correction, avoid sending a known future row
        // every 30 seconds. Keep checking locally until its timestamp is due.
        let now = tonearm_listening::now_ms();
        let mut waiting = false;
        let batch: Vec<_> = lock(&self.pending)
            .iter()
            .filter(|p| p.account == account)
            .filter_map(|p| {
                if p.play.starts_in_future(now) {
                    waiting = true;
                    None
                } else {
                    Some(p.play.clone())
                }
            })
            .collect();
        if batch.is_empty() {
            return !waiting;
        }
        let Some(deferred) = send(&batch) else {
            return false;
        };
        // New plays can evict old ones at the cap while this request is in flight.
        let ids: HashSet<_> = batch
            .iter()
            .map(|p| &p.id)
            .filter(|id| !deferred.contains(*id))
            .collect();
        let mut pending = lock(&self.pending);
        pending.retain(|p| p.account != account || !ids.contains(&p.play.id));
        self.save_pending(&pending);
        !waiting && deferred.is_empty()
    }

    fn flush(&self, server: &Server) -> bool {
        let Some((account, client)) = server.history_connection() else {
            return true;
        };
        let sent = self.send_pending(&account, |batch| {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Receipt {
                #[serde(default)]
                deferred_ids: HashSet<String>,
            }
            let body = serde_json::json!({ "plays": batch });
            let reply = client.send_json("POST", "plays", Some(&body)).ok()?;
            Some(serde_json::from_value::<Receipt>(reply).ok()?.deferred_ids)
        });
        let shared = self.device.flush(&account, |body| {
            client.send_json("POST", "integrations", Some(&body)).ok()
        });
        sent && shared
    }
}

pub(super) fn engine_event(s: &AppState, event: &PlayerEvent) {
    if s.connect.mirroring() {
        if matches!(event, PlayerEvent::Queue { .. }) {
            lock(&s.history.recorder).engine = EngineState::default();
        }
        return;
    }
    s.history.record(&s.device, |r| {
        r.engine_event(event, tonearm_listening::now_ms())
    });
}

/// Direct sessions run on this device. Shared sessions are counted on the server.
pub(super) async fn record_direct(app: tauri::AppHandle) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let s = app.state::<AppState>();
        let current = s.direct.playback().await;
        s.history.record(&s.device, |r| {
            r.cast_snapshot(current.as_ref(), tonearm_listening::now_ms())
        });
    }
}

/// One sender handles startup, login, new plays and reconnects without another login.
pub(super) async fn upload(s: AppState) {
    let mut retry = false;
    loop {
        let wake = s.history.wake.notified();
        if retry {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(30), wake).await;
        } else {
            wake.await;
        }
        let s = s.clone();
        retry = !tauri::async_runtime::spawn_blocking(move || s.history.flush(&s.server))
            .await
            .unwrap_or(false);
    }
}

#[tauri::command]
pub(super) fn history_get(state: tauri::State<'_, AppState>) -> serde_json::Value {
    serde_json::json!({ "paused": state.history.paused() })
}

#[tauri::command]
pub(super) fn history_set_paused(
    state: tauri::State<'_, AppState>,
    paused: bool,
) -> Result<(), String> {
    state.history.set_paused(paused)
}

#[tauri::command]
pub(super) fn history_remember(state: tauri::State<'_, AppState>, tracks: Vec<Remembered>) {
    state.history.remember(tracks);
}
#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, duration_ms: u64) -> Remembered {
        Remembered {
            id,
            title: format!("Song {id}"),
            artist: "Artist".into(),
            album: "Album".into(),
            duration_ms,
        }
    }

    fn play_through(h: &History, id: i64, until_ms: u64) -> Vec<NewPlay> {
        let mut r = lock(&h.recorder);
        let mut out = r.engine_event(
            &PlayerEvent::Track {
                index: 0,
                id: id.to_string(),
            },
            1_000_000,
        );
        out.extend(r.engine_event(&PlayerEvent::State { state: "playing" }, 1_000_000));
        let mut ms = 0;
        while ms <= until_ms {
            out.extend(r.engine_event(
                &PlayerEvent::Position { ms },
                1_000_000 + i64::try_from(ms).unwrap(),
            ));
            ms += 1_000;
        }
        out
    }

    #[cfg(desktop)]
    #[test]
    fn presence_is_hidden_for_paused_history_or_provider_audio() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        let provider = 1_i64 << 50;
        h.remember(vec![song(-1, 60000), song(provider, 60000)]);
        play_through(&h, -1, 1000);
        assert!(h.presence().is_some());
        h.set_paused(true).unwrap();
        assert!(h.presence().is_none());
        h.set_paused(false).unwrap();
        play_through(&h, provider, 1000);
        assert!(h.presence().is_none());
    }

    #[test]
    fn engine_events_become_plays_with_their_text() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        h.remember(vec![song(-3, 60_000)]);
        let plays = play_through(&h, -3, 30_000);
        assert_eq!(plays.len(), 1);
        assert!(plays[0].counted);
        assert_eq!(plays[0].track_id, -3);
        assert_eq!(plays[0].title.as_deref(), Some("Song -3"));
        assert_ne!(plays[0].id, "");
    }

    #[test]
    fn paused_history_records_nothing_and_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        h.set_paused(true).unwrap();
        h.remember(vec![song(4, 60_000)]);
        assert_eq!(play_through(&h, 4, 40_000), []);
        assert!(History::load(dir.path()).paused());
    }

    #[test]
    fn unknown_lengths_count_after_four_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        assert_eq!(play_through(&h, 9, 239_000), []);
        let h = History::load(dir.path());
        assert_eq!(play_through(&h, 9, 240_000).len(), 1);
    }

    #[test]
    fn direct_cast_stops_repeats_and_respects_pause_history() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        h.remember(vec![song(-4, 60_000)]);
        let snapshot = |load, position_ms| tonearm_cast::Playback {
            user: None,
            session_id: "local".into(),
            load,
            track_id: -4,
            duration_ms: 60_000,
            playing: true,
            position_ms,
        };
        let observe =
            |load, pos, time| lock(&h.recorder).cast_snapshot(Some(&snapshot(load, pos)), time);
        assert_eq!(observe(1, 0, 0), []);
        assert_eq!(observe(1, 20_000, 20_000), []);
        h.set_paused(true).unwrap();
        assert_eq!(observe(1, 35_000, 35_000), []);
        h.set_paused(false).unwrap();
        assert_eq!(observe(1, 40_000, 40_000), []);
        assert_eq!(observe(2, 0, 60_000).len(), 1);
        let counted = observe(2, 30_000, 90_000);
        assert_eq!(counted.len(), 1);
        assert!(counted[0].counted);
        assert_eq!(counted[0].title.as_deref(), Some("Song -4"));
        assert_eq!(observe(3, 0, 120_000), []);
        assert_eq!(observe(3, 5000, 125_000), []);
        let skipped = lock(&h.recorder).cast_snapshot(None, 126_000);
        assert_eq!(skipped.len(), 1);
        assert!(!skipped[0].counted);
    }

    #[test]
    fn only_deferred_plays_remain_on_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        let plays = [("future", 3_600_000), ("valid", 1)].map(|(id, started_at)| NewPlay {
            id: id.into(),
            track_id: 4,
            started_at,
            played_ms: 1000,
            counted: true,
            title: None,
            artist: None,
            album: None,
        });
        h.queue_server("A", plays.into());
        assert!(!h.send_pending("A", |_| Some(HashSet::from(["future".into()]))));
        let h = History::load(dir.path());
        assert!(h.send_pending("A", |batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].id, "future");
            Some(HashSet::new())
        }));
        assert!(h.send_pending("A", |_| panic!("unexpected duplicate")));
    }

    #[test]
    fn corrected_phone_clock_keeps_future_rows_local_without_blocking_older_servers() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        let next_hour = tonearm_listening::now_ms() + 3_600_000;
        let plays = [("future", next_hour), ("ready", 1)].map(|(id, started_at)| NewPlay {
            id: id.into(),
            track_id: 4,
            started_at,
            played_ms: 1000,
            counted: true,
            title: None,
            artist: None,
            album: None,
        });
        h.queue_server("A", plays.into());
        assert!(!h.send_pending("A", |batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].id, "ready");
            Some(HashSet::new())
        }));
        let reopened = History::load(dir.path());
        assert!(!reopened.send_pending("A", |_| panic!("sent a known future play")));
        assert_eq!(lock(&reopened.pending)[0].play.id, "future");
    }

    #[test]
    fn pending_server_plays_are_capped_kept_and_sent_once() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        let play = |n: usize| NewPlay {
            id: format!("p{n}"),
            track_id: 1,
            started_at: 1,
            played_ms: 1,
            counted: true,
            title: None,
            artist: None,
            album: None,
        };
        h.queue_server("A", (0..PENDING_LIMIT + 2).map(play).collect());
        let h = History::load(dir.path());
        assert!(!h.send_pending("A", |_| None));
        assert!(h.send_pending("B", |_| panic!("sent another user's history")));
        assert!(h.send_pending("A", |batch| {
            assert_eq!(batch.len(), PENDING_LIMIT);
            assert_eq!(batch[0].id, "p2");
            h.queue_server("A", vec![play(99_999)]);
            h.queue_server("B", vec![play(99_998)]);
            Some(HashSet::new())
        }));
        let h = History::load(dir.path());
        for (account, remaining) in [("A", "p99999"), ("B", "p99998")] {
            assert!(h.send_pending(account, |batch| {
                assert_eq!(batch.len(), 1);
                assert_eq!(batch[0].id, remaining);
                Some(HashSet::new())
            }));
        }
        assert!(History::load(dir.path()).send_pending("A", |_| panic!("already sent")));
    }
}

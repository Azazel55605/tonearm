//! Native playback state outlives a backgrounded or recreated `WebView`. Both the
//! Android media session and the server's Now streaming page follow engine events.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use jni::{jni_sig, jni_str};
use serde_json::{Value, json};
use tauri::{Emitter, Manager};
use tonearm_core::signal_path::SignalPath;
use tonearm_engine::Command;

use crate::AppState;
use crate::playback::{PlayerEvent, QueueTrack};

struct Session {
    tv: crate::tv::feed::Feed,
    connection_epoch: u64,
    cast_art: Option<i64>,
    cast_track_id: Option<i64>,
    radio: Option<tonearm_core::radio::Status>,
    shuffle: bool,
    repeat: &'static str,
    active: bool,
    last_track_id: Option<i64>,
    output: String,
    tracks: HashMap<String, Value>,
    ids: Vec<String>,
    index: usize,
    state: &'static str,
    position: u64,
    buffered: Option<u64>,
    path: SignalPath,
    error: Option<String>,
    skipped_offline: usize,
}

impl Session {
    fn tv_snapshot(&mut self) {
        let next = self
            .ids
            .get(self.index.saturating_add(1))
            .and_then(|id| self.tracks.get(id));
        let view = json!({
            "type":"snapshot", "state":self.state, "current":self.current(), "next":next,
            "index":self.index, "total":self.ids.len(), "revision":self.tv.revision,
            "positionMs":self.position, "bufferedMs":self.buffered, "output":self.output,
            "radio":self.radio,"shuffle":self.shuffle, "repeat":self.repeat, "error":self.error,
            "skippedOffline":self.skipped_offline, "signal":crate::widget_signal::tv_line(&self.path, self.current()),
        });
        if self.tv.send(view) {
            self.skipped_offline = 0;
        }
    }

    fn update_tv(&mut self, event: &PlayerEvent) {
        if self.tv.changed(event, Instant::now(), self.buffered) {
            self.tv_snapshot();
        }
    }

    fn current(&self) -> Option<&Value> {
        self.tracks.get(self.ids.get(self.index)?)
    }

    fn track_event(&self, track: &Value) -> Value {
        json!({
            "type": "track", "id": track["id"], "shuffle": self.shuffle, "repeat": self.repeat, "live": track["provider"]["live"],
            "title": track["title"], "artist": track["artist"]["name"], "album": track["album"]["name"],
            "durationMs": track["durationMs"], "artworkId": track["artworkId"],
            "connectionEpoch": self.connection_epoch, "signal": crate::widget_signal::line(&self.path),
        })
    }

    fn reported_id(&self) -> Option<i64> {
        if self.state == "stopped" {
            return None;
        }
        self.ids.get(self.index)?.parse().ok().filter(|id| *id > 0)
    }

    fn report(&self) -> Option<Value> {
        let track_id = self.reported_id()?;
        Some(json!({
            "trackId": track_id, "positionMs": self.position, "state": self.state,
            "output": self.output, "signalPath": (!self.path.stages.is_empty()).then(|| self.path.overall()),
        }))
    }
}

static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(|| {
    Mutex::new(Session {
        tv: crate::tv::feed::Feed::default(),
        connection_epoch: 0,
        cast_art: None,
        cast_track_id: None,
        radio: None,
        shuffle: false,
        repeat: "off",
        active: false,
        last_track_id: None,
        output: String::new(),
        tracks: HashMap::new(),
        ids: Vec::new(),
        index: 0,
        state: "stopped",
        position: 0,
        buffered: None,
        path: SignalPath::default(),
        error: None,
        skipped_offline: 0,
    })
});
static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static REPORT: OnceLock<SyncSender<()>> = OnceLock::new();

fn session() -> MutexGuard<'static, Session> {
    SESSION.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn tv_watch(channel: tauri::ipc::Channel<Value>) -> u64 {
    let mut s = session();
    let id = s.tv.watch(channel);
    s.tv_snapshot();
    id
}

pub fn tv_unwatch(id: u64) {
    session().tv.stop(id);
}

pub fn tv_reload() {
    session().tv.reload();
}

pub fn tv_compact() -> bool {
    session().tv.compact
}

pub fn tv_seeking() {
    session().tv.seeking();
}

pub fn tv_queue(offset: usize, limit: usize) -> Value {
    let s = session();
    crate::tv::feed::queue_page(&s.ids, &s.tracks, s.tv.revision, s.index, offset, limit)
}

/// Only project the visible part of the queue into the car's media session.
/// The queue revision disambiguates stale positions and repeated tracks.
pub(super) fn car_queue() -> Value {
    let s = session();
    let first = s.index.saturating_sub(6);
    let id = |index: usize| (s.tv.revision << 32) | index as u64;
    let items = s.ids.iter().enumerate().skip(first).take(32).filter_map(|(i, key)| {
        let t = s.tracks.get(key)?;
        Some(json!({"key":id(i), "title":t["title"], "artist":t["artist"]["name"], "art":t["artworkId"]}))
    }).collect::<Vec<_>>();
    json!({"active":id(s.index), "items":items})
}

pub fn queue_position() -> (usize, usize) {
    let s = session();
    (s.index, s.ids.len())
}

pub(super) fn app() -> Option<tauri::AppHandle> {
    APP.get().cloned()
}

pub fn initialize(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

pub(super) fn start_reporting() {
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = REPORT.set(tx);
    std::thread::spawn(move || {
        loop {
            // A device file needs no periodic reports, even with its screen off.
            let active = {
                let s = session();
                s.active && s.reported_id().is_some()
            };
            if active {
                if rx.recv_timeout(Duration::from_secs(5)) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
            } else if rx.recv().is_err() {
                return;
            }
            let (report, connection_epoch, track_id) = {
                let s = session();
                (s.report(), s.connection_epoch, s.reported_id())
            };
            let Some(state) = super::state() else {
                continue;
            };
            let Ok(Some(cmd)) = state.server.report(report) else {
                continue;
            };
            let current = {
                let s = session();
                s.connection_epoch == connection_epoch && s.reported_id() == track_id
            };
            if current && !state.cast_system.active() && matches!(cmd.as_str(), "pause" | "stop") {
                control(&cmd, 0);
            }
        }
    });
}

pub fn output(id: &str) {
    let name = super::devices()
        .into_iter()
        .find(|d| d.id == id)
        .map_or_else(|| id.into(), |d| d.name);
    let mut s = session();
    s.output = name;
    s.error = None;
    s.path = SignalPath::default();
    s.update_tv(&PlayerEvent::Output { id: id.into() });
}

pub fn remember<'a>(tracks: impl Iterator<Item = &'a QueueTrack>, replace: bool) {
    let mut s = session();
    if replace {
        s.tracks.clear();
        s.ids.clear();
    }
    for t in tracks {
        let id = t.id.to_string();
        if replace {
            s.ids.push(id.clone());
        }
        s.tracks.insert(id, json!(t));
    }
}

pub fn reset() {
    super::auto::invalidate();
    if let Some(s) = super::state() {
        super::auto::forget(s);
    }
    let mut s = session();
    s.state = "stopped";
    s.connection_epoch += 1;
    s.active = false;
    s.last_track_id = None;
    s.cast_track_id = None;
    s.cast_art = None;
    s.tracks.clear();
    s.radio = None;
    s.ids.clear();
    s.index = 0;
    s.position = 0;
    s.buffered = None;
    s.path = SignalPath::default();
    s.error = None;
    s.skipped_offline = 0;
    s.update_tv(&PlayerEvent::Queue {
        ids: vec![],
        index: 0,
    });
    drop(s);
    publish(&json!({"type":"state","state":"stopped"}));
}

pub fn snapshot() -> Option<Value> {
    let mut s = session();
    // The WebView collects this once, even if the outage emptied the queue
    // while Android had suspended the UI.
    let skipped = std::mem::take(&mut s.skipped_offline);
    if s.ids.is_empty() && skipped == 0 {
        return None;
    }
    Some(json!({
        "queue": s.ids.iter().filter_map(|id| s.tracks.get(id)).collect::<Vec<_>>(),
        "index": s.index, "state": s.state, "positionMs": s.position, "bufferedMs": s.buffered, "signalPath": s.path, "error": s.error,
        "skippedOffline": skipped,"radio":s.radio, "shuffle":s.shuffle, "repeat":s.repeat,
    }))
}

pub(super) fn playback_diagnostics() -> Value {
    let s = session();
    let source = s
        .path
        .stages
        .iter()
        .find(|stage| stage.kind == tonearm_core::signal_path::StageKind::Source);
    json!({
        "state": s.state, "source": source.map(|stage| &stage.summary),
        "networkAheadMs": s.buffered.map(|end| end.saturating_sub(s.position)),
        "error": s.error,
    })
}

pub(super) fn current() -> Option<(Value, u64)> {
    let s = session();
    Some((s.current()?.clone(), s.position))
}

pub fn has_queue() -> bool {
    !session().ids.is_empty()
}

/// Called from the media service's artwork worker, including with the screen off.
pub fn artwork(epoch: i64, id: i64) -> Option<Vec<u8>> {
    let active = || {
        let s = session();
        u64::try_from(epoch).ok() == Some(s.connection_epoch)
            && (s.cast_art == Some(id)
                || s.current().and_then(|t| t["artworkId"].as_i64()) == Some(id))
    };
    if !active() {
        return None;
    }
    let state = super::state()?;
    let (bytes, _) = state.artwork(id, Some(384)).ok()?;
    active().then_some(bytes)
}

/// The track the lock screen shows: the receiver's while casting, otherwise this player's.
fn current_track_id() -> Option<i64> {
    let casting = super::state().is_some_and(|s| s.cast_system.active());
    let s = session();
    if casting {
        s.cast_track_id
    } else {
        s.current().and_then(|t| t["id"].as_i64())
    }
}

/// Sends the current track's heart to the media session.
pub fn refresh_heart() {
    let heart = current_track_id().and_then(|id| super::state().map(|s| s.favourites.heart(id)));
    publish(&json!({"type": "favourite", "heart": heart}));
}

/// Shared casting normally leaves the CPU free to sleep. A timer needs to monitor
/// transitions and send Pause even when the screen is off.
pub fn sleep_timer(active: bool) {
    publish(&json!({"type": "sleep", "active": active}));
}

pub fn control(command: &str, ms: i64) {
    let Some(state) = super::state() else {
        return;
    };
    if command == "disconnect" {
        if !state.cast_system.active() {
            let p = state.playback();
            p.disconnect_pause(session().state == "playing");
            super::refresh_outputs();
        }
        return;
    }
    if let Some((action, session_id)) = command.split_once(':') {
        use tonearm_cast::Command as Remote;
        let request = match action {
            "volume" if (0..=100).contains(&ms) => Remote::Volume {
                level: u8::try_from(ms).unwrap_or_default(),
            },
            "quieter" => Remote::AdjustVolume { delta: -2 },
            "louder" => Remote::AdjustVolume { delta: 2 },
            "mute" => Remote::Mute { muted: ms != 0 },
            _ => return,
        };
        state.cast_system.volume(session_id, request);
        return;
    }
    if matches!(
        command,
        "play" | "pause" | "previous" | "next" | "stop" | "seek" | "jump"
    ) {
        super::auto::invalidate();
    }
    let command = match command {
        "play" => Command::Play,
        "pause" => Command::Pause,
        "stop" => Command::Stop,
        "next" => Command::Next,
        "previous" => Command::Previous,
        "jump" if !state.cast_system.active() => {
            let Ok(key) = u64::try_from(ms) else { return };
            let Ok(index) = usize::try_from(key & u64::from(u32::MAX)) else {
                return;
            };
            let s = session();
            if key >> 32 != s.tv.revision || index >= s.ids.len() {
                return;
            }
            Command::Jump(index)
        }
        "seek" => Command::Seek(u64::try_from(ms).unwrap_or_default()),
        "shuffle" if !state.cast_system.active() => Command::SetShuffle(!session().shuffle),
        "repeat" if !state.cast_system.active() => Command::SetRepeat(match session().repeat {
            "off" => tonearm_engine::Repeat::All,
            "all" => tonearm_engine::Repeat::One,
            _ => tonearm_engine::Repeat::Off,
        }),
        "favourite" => {
            if let Some(id) = current_track_id() {
                tauri::async_runtime::spawn(async move {
                    let _ = crate::favourites::toggle(state, app(), id).await;
                    refresh_heart();
                });
            }
            return;
        }
        _ => return,
    };
    if !state.cast_system.dispatch(state, &command) {
        state.playback().send(command);
    }
}

/// Leaving a receiver can reveal a paused queue. Play resumes its existing decoder,
/// so no new Track event would otherwise restore the widget, tile or media actions.
pub fn restore_local_media() {
    let (track, state, ms) = {
        let s = session();
        let Some(t) = s.current().filter(|_| s.state != "stopped") else {
            return;
        };
        (s.track_event(t), s.state, s.position)
    };
    publish(&track);
    publish(&json!({"type": "state", "state": state}));
    publish(&json!({"type": "position", "ms": ms}));
    refresh_heart();
}

pub fn cast_track(t: &Value) {
    let epoch = {
        let mut s = session();
        s.cast_art = t["artworkId"].as_i64();
        s.cast_track_id = t["id"].as_i64();
        s.connection_epoch
    };
    publish(
        &json!({"type":"track","title":t["title"],"artist":t["artist"]["name"],"album":t["album"]["name"],"durationMs":t["durationMs"],"artworkId":t["artworkId"],"connectionEpoch":epoch,"signal":crate::widget_signal::line(&SignalPath::default())}),
    );
    refresh_heart();
}

pub fn cast_volume(output: Option<(&str, u8, Option<bool>)>) {
    let data =
        output.map(|(id, level, muted)| json!({"sessionId":id, "level":level, "muted":muted}));
    publish(&json!({"type":"castVolume", "output":data}));
}

pub fn cast_state(state: Option<&'static str>, position: u64, mode: Option<&str>) {
    if let Some(state) = state {
        if mode.is_none() {
            let mut s = session();
            s.cast_art = None;
            s.cast_track_id = None;
        }
        publish(&json!({"type":"state","state":state,"castMode":mode}));
    }
    publish(&json!({"type":"position","ms":position}));
}

fn publish(event: &Value) {
    let _ = super::with_bridge(|env, bridge| {
        let json = env.new_string(event.to_string())?;
        env.call_method(
            bridge,
            jni_str!("mediaEvent"),
            jni_sig!((JString) -> void),
            &[(&json).into()],
        )?
        .v()
    });
}

pub fn device_lost(s: &AppState) {
    let p = s.playback();
    // An exclusive USB device can vanish before the inventory callback.
    if !s.cast_system.active() && super::resume_profile(p.output()).is_none() {
        p.disconnect_pause(session().state == "playing");
        super::refresh_outputs();
    }
}

pub fn outputs_changed() {
    if let Some(app) = APP.get()
        && let Some(state) = app.try_state::<AppState>()
    {
        // Called on the Android inventory worker after publishing its immutable snapshot.
        let mut player = state.playback();
        if !state.cast_system.active()
            && let Ok(id) = super::automatic_output(player.output())
            && id != player.output()
            && super::select_output(&id, false).is_ok()
        {
            if id == super::SYSTEM || player.output().starts_with("usb-host:") {
                player.disconnect_pause(session().state == "playing");
            }
            crate::switch_output(app, &mut player, &id);
        } else {
            player.refresh_sound_keys();
        }
        if let Some(ticket) = player.resume_ticket()
            && player.output() != super::SYSTEM
        {
            let id = player.output().to_owned();
            let key = crate::reconnect::identity(player.sound_keys());
            if key.is_some_and(|k| player.may_resume(ticket, k)) {
                tauri::async_runtime::spawn(resume_after_route(state.inner().clone(), ticket, id));
            } else {
                player.cancel_resume();
            }
        }
        drop(player);
        state.scenes.inventory();
        let _ = app.emit("android-outputs", ());
    }
}

async fn resume_after_route(state: AppState, ticket: u64, id: String) {
    for _ in 0..5 {
        tokio::time::sleep(std::time::Duration::from_millis(750)).await;
        if state.cast_system.active()
            || state.sendspin.enabled()
            || state.playback().resume_ticket() != Some(ticket)
        {
            return;
        }
        if session().state != "paused" {
            continue;
        }
        let Some(profile) = super::resume_profile(&id) else {
            continue;
        };
        if !state.playback().may_resume(ticket, &profile) || super::prepare().is_err() {
            return;
        }
        let p = state.playback();
        if p.output() == id
            && p.may_resume(ticket, &profile)
            && session().state == "paused"
            && !state.cast_system.active()
            && !state.sendspin.enabled()
        {
            p.resume_headphones(profile);
            state
                .server
                .trace()
                .record(tonearm_core::diagnostics::Metric::Reconnected, 0);
        }
        return;
    }
}

/// Returns true when the TV feed replaces the ordinary `WebView` event stream.
pub fn event(event: &PlayerEvent) -> bool {
    let mut s = session();
    // A remote load stages metadata first. Queue is the confirmation that
    // the engine opened the new tracks, including on an idle player.
    if s.ids.is_empty()
        && s.last_track_id.is_none()
        && !matches!(
            event,
            PlayerEvent::Radio { .. } | PlayerEvent::Modes { .. } | PlayerEvent::Queue { .. }
        )
    {
        return s.tv.compact;
    }
    let previous = s.position;
    let notification = update_session(&mut s, event);
    s.update_tv(event);
    let compact = s.tv.compact;
    drop(s);
    super::auto::checkpoint(event, previous);
    if let Some(n) = notification
        && !super::state().is_some_and(|s| s.cast_system.active())
    {
        publish(&n);
        if matches!(event, PlayerEvent::Track { .. }) {
            refresh_heart();
        }
    }
    if (matches!(
        event,
        PlayerEvent::Track { .. }
            | PlayerEvent::State { .. }
            | PlayerEvent::SignalPath { .. }
            | PlayerEvent::QueueEnded
    ) || matches!(event, PlayerEvent::Queue { ids, .. } if ids.is_empty()))
        && let Some(tx) = REPORT.get()
    {
        let _ = tx.try_send(());
    }
    compact
}

fn update_session(s: &mut Session, event: &PlayerEvent) -> Option<Value> {
    match event {
        PlayerEvent::Track { index, id } => {
            s.last_track_id = id.parse().ok();
            s.index = *index;
            s.position = 0;
            s.path = SignalPath::default();
            s.buffered = None;
            s.error = None;
            s.tracks.get(id).map(|track| s.track_event(track))
        }
        PlayerEvent::State { state } => {
            s.state = state;
            match *state {
                "playing" => s.active = true,
                "stopped" => {
                    s.active = false;
                    s.position = 0;
                    s.buffered = None;
                }
                _ => {}
            }
            Some(json!(event))
        }
        PlayerEvent::Position { ms } => {
            s.position = *ms;
            Some(json!(event))
        }
        PlayerEvent::Buffered { ms } => {
            s.buffered = Some(*ms);
            None
        }
        PlayerEvent::SignalPath { path } => {
            s.path.clone_from(path);
            s.error = None;
            Some(json!({"type":"signal","signal":crate::widget_signal::line(path)}))
        }
        PlayerEvent::Radio { radio } => {
            s.radio.clone_from(radio);
            None
        }
        PlayerEvent::Queue { ids, index } => {
            if s.radio.is_some() {
                let keep = ids.iter().collect::<std::collections::HashSet<_>>();
                let previous = std::mem::take(&mut s.ids);
                for id in previous {
                    if !keep.contains(&id) {
                        s.tracks.remove(&id);
                    }
                }
            }
            s.ids.clone_from(ids);
            s.index = *index;
            Some(json!({"type":"queue"}))
        }
        PlayerEvent::QueueEnded => {
            s.position = 0;
            s.buffered = None;
            s.state = "stopped";
            s.active = false;
            Some(json!({"type":"state","state":"stopped"}))
        }
        PlayerEvent::Error { message, .. } => {
            s.error = Some(message.clone());
            None
        }
        PlayerEvent::SkippedOffline { count } => {
            s.skipped_offline += count;
            None
        }
        PlayerEvent::Edited { .. }
        | PlayerEvent::Passage(_)
        | PlayerEvent::Continuation(_)
        | PlayerEvent::Diagnostic { .. }
        | PlayerEvent::Fence(_)
        | PlayerEvent::TrackEnded
        | PlayerEvent::Stopped { .. }
        | PlayerEvent::OutputBuffer { .. }
        | PlayerEvent::Output { .. } => None,
        PlayerEvent::Modes { shuffle, repeat } => {
            s.shuffle = *shuffle;
            s.repeat = repeat;
            Some(json!({"type": "modes", "shuffle": shuffle, "repeat": repeat}))
        }
    }
}

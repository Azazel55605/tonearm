//! Native Connect runs while the webview sleeps. The server routes commands,
//! the local engine remains the only source of playback events and history.
pub(crate) mod broadcasts;
mod clock;
mod local;
pub(crate) mod sessions;
use crate::{AppState, playback::PlayerEvent, server::Server};

pub(crate) use local::{prepare_rows, queue_rows};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{Notify, watch};
use tonearm_cast::{
    Command, Control, Repeat, Snapshot, State,
    connect::{
        Ack, Action, Poll, Queue, Report, Request, Schedule, has_remote_volume, is_sendspin,
        valid_tracks,
    },
};
use tonearm_client::Client;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EndAction {
    #[default]
    Stop,
    Restart,
    ShuffleLibrary,
    Radio,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    enabled: bool,
    shared: bool,
    name: String,
    end_action: EndAction,
    #[serde(default = "tonearm_core::radio::balanced")]
    discovery: u8,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    account: Option<String>,
    settings: Settings,
}

fn settings(file: &Path, account: Option<&str>) -> Settings {
    let saved: Option<Stored> = std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(old) = saved.filter(|s| s.account.as_deref() == account) {
        return old.settings;
    }
    Settings {
        enabled: false,
        shared: false,
        name: crate::server::device_name(),
        end_action: EndAction::Stop,
        discovery: tonearm_core::radio::balanced(),
    }
}

#[derive(Default)]
struct Mirror {
    active: bool,
    // Apply only to the engine queue confirmed before this command's fence.
    pending: Option<(u64, Vec<i64>)>,
}

impl Mirror {
    fn queue(&mut self, ids: &[i64]) {
        // A playing restore emits Queue, State and then Fence. Keep the
        // confirmation through State so it isn't mistaken for a local restart.
        self.active = self
            .pending
            .as_ref()
            .is_some_and(|(_, expected)| expected == ids);
        if !self.active {
            self.pending = None;
        }
    }

    fn fence(&mut self, id: u64) {
        if self.pending.as_ref().is_some_and(|(fence, _)| *fence == id) {
            self.pending = None;
        }
    }
}

struct Live {
    snapshot: Snapshot,
    mirror: Mirror,
    position_at: Instant,
    output_depth_ms: u64,
    path: Option<Value>,
    account: Option<String>,
    settings: Settings,
    natural: bool,
    resume_dirty: bool,
    played: bool,
    failures: u64,
    last_error: String,
}
impl Live {
    fn new(file: &Path, server: &Server, session_id: String) -> Self {
        let account = server.history_connection().map(|(key, _)| key);
        Self {
            settings: settings(file, account.as_deref()),
            account,
            mirror: Mirror::default(),
            position_at: Instant::now(),
            output_depth_ms: 0,
            snapshot: Snapshot {
                radio_handoff: true,
                session_id,
                track_ends: Some(0),
                ..Snapshot::default()
            },
            path: None,
            natural: false,
            resume_dirty: false,
            played: false,
            failures: 0,
            last_error: String::new(),
        }
    }

    fn eligible(&self) -> bool {
        self.settings.enabled
            && self.account.is_some()
            && (self.snapshot.queue.is_empty() || valid_tracks(&self.snapshot.queue))
    }

    fn audible_position(&self) -> u64 {
        if self.snapshot.state != State::Playing {
            return self.snapshot.position_ms;
        }
        // Project only one reporting interval. A stalled stream must not run
        // ahead indefinitely just because the audio thread is waiting on data.
        let age = u64::try_from(self.position_at.elapsed().as_millis())
            .unwrap_or_default()
            .min(250);
        self.snapshot
            .position_ms
            .saturating_add(age)
            .saturating_sub(self.output_depth_ms)
    }

    fn event(&mut self, event: &PlayerEvent) -> bool {
        let s = &mut self.snapshot;
        match event {
            PlayerEvent::State { state } => {
                let old = s.state;
                s.state = match *state {
                    "playing" => State::Playing,
                    "paused" => State::Paused,
                    _ => State::Stopped,
                };
                self.played |= s.state == State::Playing;
                if s.state == State::Playing {
                    self.position_at = Instant::now();
                    if old == State::Stopped && self.mirror.pending.is_none() {
                        self.mirror.active = false;
                    }
                }
                self.resume_dirty |= s.state == State::Playing || old == State::Playing;
            }
            PlayerEvent::Queue { ids, index } => {
                s.queue = ids.iter().map(|id| id.parse().unwrap_or(0)).collect();
                self.mirror.queue(&s.queue);
                s.index = *index;
                self.natural = false;
                if ids.is_empty() {
                    s.position_ms = 0;
                    self.path = None;
                }
            }
            PlayerEvent::Track { index, .. } => {
                s.index = *index;
                self.output_depth_ms = 0;
                self.position_at = Instant::now();
                s.position_ms = 0;
                s.error = None;
                self.path = None;
                self.natural = false;
            }
            PlayerEvent::Position { ms } => {
                s.position_ms = *ms;
                self.position_at = Instant::now();
                self.resume_dirty |=
                    s.state == State::Playing || (self.played && s.state == State::Paused);
                return false;
            }
            PlayerEvent::OutputBuffer { queued, .. } => {
                self.output_depth_ms = queued.unwrap_or_default();
                return false;
            }
            PlayerEvent::Modes { shuffle, repeat } => {
                s.shuffle = *shuffle;
                s.repeat = match *repeat {
                    "one" => Repeat::One,
                    "all" => Repeat::All,
                    _ => Repeat::Off,
                };
            }
            PlayerEvent::SignalPath { path } => {
                self.path = Some(json!(path));
                s.error = None;
                return false;
            }
            PlayerEvent::Error { message, .. } => {
                self.natural = false;
                self.failures += 1;
                self.last_error.clone_from(message);
                s.error = Some(message.clone());
            }
            PlayerEvent::TrackEnded => {
                self.natural = true;
                return false;
            }
            PlayerEvent::Continuation(c) => {
                if s.continuation != *c {
                    s.continuation.clone_from(c);
                    s.revision += 1;
                    self.resume_dirty = true;
                }
                return false;
            }
            PlayerEvent::Radio { radio } => {
                s.radio.clone_from(radio);
                return false;
            }
            PlayerEvent::QueueEnded => {
                s.position_ms = 0;
                self.resume_dirty = false;
                self.played = false;
                s.revision += 1;
                if self.natural {
                    s.track_ends = Some(s.track_ends.unwrap_or(0) + 1);
                }
                return std::mem::take(&mut self.natural) && !self.mirror.active;
            }
            _ => return false,
        }
        self.resume_dirty |=
            self.played && matches!(event, PlayerEvent::Queue { .. } | PlayerEvent::Modes { .. });
        s.revision += 1;
        false
    }
}

pub struct Connect {
    file: PathBuf,
    sessions: sessions::Sessions,
    live: Mutex<Live>,
    applied: watch::Sender<u64>,
    serial: tokio::sync::Mutex<()>,
    wake: Notify,
    progress: Notify,
    next_fence: std::sync::atomic::AtomicU64,
}
impl Connect {
    pub fn new(dir: &Path, server: &Server) -> Self {
        let file = dir.join("connect.json");
        let live = Live::new(&file, server, server.trace().id().to_owned());
        Self {
            file,
            live: Mutex::new(live),
            sessions: sessions::Sessions::new(dir),
            applied: watch::channel(0).0,
            serial: tokio::sync::Mutex::new(()),
            wake: Notify::new(),
            progress: Notify::new(),
            next_fence: std::sync::atomic::AtomicU64::new(1),
        }
    }
    fn lock(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn radio_status(&self) -> Option<tonearm_core::radio::Status> {
        self.lock().snapshot.radio.clone()
    }
    pub fn radio_default(&self) -> tonearm_engine::Command {
        let live = self.lock();
        tonearm_engine::Command::AutoRadio(
            (live.settings.end_action == EndAction::Radio)
                .then_some(live.settings.discovery.min(100)),
        )
    }
    pub fn radio_eligible(&self) -> bool {
        let live = self.lock();
        !live.mirror.active
            && live.snapshot.state != State::Stopped
            && (live.snapshot.radio.is_some()
                || live
                    .snapshot
                    .queue
                    .last()
                    .and_then(|id| tonearm_core::radio::Station::from_track(*id, 50))
                    .is_some())
    }
    pub(super) fn passthrough(&self) -> bool {
        self.lock()
            .path
            .as_ref()
            .and_then(|p| p["stages"].as_array())
            .is_some_and(|stages| {
                stages
                    .iter()
                    .any(|st| matches!(st["output"]["encoding"].as_str(), Some("dsd" | "dop")))
            })
    }
    pub(super) fn snapshot(&self) -> Snapshot {
        let live = self.lock();
        Snapshot {
            position_ms: live.audible_position(),
            ..live.snapshot.clone()
        }
    }
    pub fn mirroring(&self) -> bool {
        self.lock().mirror.active
    }
    pub fn reset(&self, server: &Server) {
        let mut live = self.lock();
        self.sessions.reset();
        *live = Live::new(&self.file, server, server.reset_trace());
        self.wake.notify_one();
    }
}

pub fn engine_event(app: Option<&AppHandle>, s: &AppState, e: &PlayerEvent) {
    if let PlayerEvent::Fence(id) = e {
        s.connect.lock().mirror.fence(*id);
        s.connect.applied.send_replace(*id);
        return;
    }
    let (end, action, revision, left_mirror) = {
        let mut live = s.connect.lock();
        if matches!(e, PlayerEvent::Track { .. }) && live.natural {
            live.snapshot.track_ends = Some(live.snapshot.track_ends.unwrap_or(0) + 1);
        }
        s.connect.sessions.observe(&live, e);
        let playing_radio = live.snapshot.radio.is_some();
        let was_mirror = live.mirror.active;
        let ended = live.event(e) && !playing_radio;
        if live.mirror.active {
            live.resume_dirty = false;
        }
        if live.resume_dirty {
            s.connect.progress.notify_one();
        }
        (
            ended,
            live.settings.end_action,
            live.snapshot.revision,
            was_mirror && !live.mirror.active,
        )
    };
    if matches!(
        e,
        PlayerEvent::Queue { .. }
            | PlayerEvent::Modes { .. }
            | PlayerEvent::State { .. }
            | PlayerEvent::Track { .. }
            | PlayerEvent::Continuation(_)
    ) && let Some(app) = app
    {
        let _ = app.emit("sessions-changed", ());
    }
    if left_mirror {
        // A local edit takes control of a follower queue. Do not clear the
        // guard if a new room transfer has already entered the player queue.
        let playback = s.playback();
        let live = s.connect.lock();
        if !live.mirror.active && live.mirror.pending.is_none() && playback.broadcast().is_none() {
            playback.send(tonearm_engine::Command::LeaveMirror);
        }
    }
    if end
        && s.playback().broadcast().is_none()
        && matches!(action, EndAction::Restart | EndAction::ShuffleLibrary)
        && s.sleep.get().mode == crate::sleep::Mode::Off
        && !s.cast_system.active()
        && let Some(app) = app.cloned()
    {
        tauri::async_runtime::spawn(async move {
            if let Err(message) = local::after_queue(&app, action, revision).await {
                let _ = app.emit(
                    "player",
                    PlayerEvent::Error {
                        index: None,
                        message,
                    },
                );
            }
        });
    }
}

#[tauri::command]
pub fn connect_settings(state: tauri::State<'_, AppState>) -> Settings {
    state.connect.lock().settings.clone()
}

#[tauri::command]
pub async fn connect_configure(app: AppHandle, mut settings: Settings) -> Result<Settings, String> {
    crate::blocking(app, move |s| {
        if settings.discovery > 100 {
            return Err("Choose a discovery level from 0 to 100.".into());
        }
        settings.name = settings.name.trim().into();
        if settings.name.is_empty() || settings.name.chars().count() > 64 {
            return Err("Use a player name of 1–64 characters.".into());
        }
        if !settings.enabled {
            settings.shared = false;
        }
        let account = s.connect.lock().account.clone();
        if settings.enabled && account.is_none() {
            return Err("Connect to a server first.".into());
        }
        crate::save_json(
            &s.connect.file,
            &Stored {
                account,
                settings: settings.clone(),
            },
        )?;
        let old = s.connect.lock().settings.clone();
        s.connect.lock().settings = settings.clone();
        if !settings.enabled {
            s.connect.lock().mirror = Mirror::default();
            s.playback().send(tonearm_engine::Command::LeaveMirror);
        }
        if (old.end_action, old.discovery) != (settings.end_action, settings.discovery)
            && !s.connect.mirroring()
        {
            s.playback().send(s.connect.radio_default());
        }
        s.connect.wake.notify_one();
        Ok(settings)
    })
    .await
}

pub async fn remote(
    client: Client,
    id: String,
    request: Option<Request>,
) -> Result<Snapshot, String> {
    if !(id.len() == 43 || is_sendspin(&id))
        || !id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || v == b'_' || v == b'-')
    {
        return Err("Invalid player.".into());
    }
    tokio::task::spawn_blocking(move || {
        let path = format!("connect/players/{id}");
        let result = if let Some(r) = request {
            client.post_json(&path, &json!(r))
        } else {
            client.get_json(&path)
        }
        .map_err(|e| e.to_string())?;
        serde_json::from_value(result).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn connect_action(
    app: AppHandle,
    id: String,
    request: Request,
) -> Result<Snapshot, String> {
    if !request.valid_for(&id) {
        return Err("Only server tracks can play on another player.".into());
    }
    let state = app.state::<AppState>();
    let mut request = request;
    if has_remote_volume(&id)
        && let Action::Transport { control } = &mut request.action
    {
        state.cast_system.limit(
            |f| matches!(f,crate::casting_system::Focus::Connect{id:target,..} if *target==id),
            &mut control.command,
        )?;
        control.pause_history = state.history.paused();
    }
    remote(state.server.client()?, id, Some(request)).await
}

#[tauri::command]
pub async fn connect_schedule(app: AppHandle, schedule: Schedule) -> Result<Value, String> {
    if !valid_tracks(&schedule.ids) {
        return Err("Choose music from the server.".into());
    }
    crate::blocking(app, move |s| {
        s.server
            .client()?
            .post_json("connect/schedules", &json!(schedule))
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub async fn connect_remove(app: AppHandle, schedule: Option<u64>) -> Result<(), String> {
    let path = schedule.map_or_else(
        || "connect/resume".into(),
        |id| format!("connect/schedules/{id}"),
    );
    crate::blocking(app, move |s| {
        s.server
            .client()?
            .send_json("DELETE", &path, None)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await
}

async fn send_to(
    app: &AppHandle,
    client: &Client,
    id: Option<String>,
    request: Request,
) -> Result<Snapshot, String> {
    if let Some(id) = id {
        return remote(client.clone(), id, Some(request)).await;
    }
    local::execute(app, client, request, None, false).await?;
    Ok(app.state::<AppState>().connect.lock().snapshot.clone())
}
fn pause(s: &Snapshot) -> Request {
    Request::transport(Control {
        session_id: Some(s.session_id.clone()),
        revision: Some(s.revision),
        command: Command::Pause,
        pause_history: false,
    })
}

/// The source continues playing throughout destination preparation. Never send
/// a pause to a replacement queue. If the pause fails, roll back the new player.
#[tauri::command]
pub async fn connect_move(
    app: AppHandle,
    source: Option<String>,
    destination: Option<String>,
) -> Result<Snapshot, String> {
    if source == destination {
        return Err("Choose a different player.".into());
    }
    let s = app.state::<AppState>();
    let client = s.server.client()?;
    let from = if let Some(id) = source.as_ref() {
        remote(
            client.clone(),
            id.clone(),
            Some(Request {
                revision: None,
                session_id: None,
                action: Action::Observe,
            }),
        )
        .await?
    } else {
        let live = s.connect.lock();
        let mut current = live.snapshot.clone();
        current.position_ms = live.audible_position();
        current
    };
    let mut queue = Queue::from_snapshot(&from);
    // Transfer concrete tracks first. The destination cannot refill until the
    // old player acknowledges the pause and the destination is still unchanged.
    let continuation = queue.continuation.take();
    if !queue.valid() {
        return Err("Choose a queue of server tracks first.".into());
    }
    let to = if let Some(id) = destination.as_ref() {
        remote(client.clone(), id.clone(), None).await?
    } else {
        s.connect.lock().snapshot.clone()
    };
    let continuation =
        continuation.filter(|c| c.server_valid() && to.radio_handoff && from.radio_handoff);
    let play = from.state == State::Playing;
    let transfer = Request {
        session_id: Some(to.session_id),
        revision: Some(to.revision),
        action: Action::Transfer {
            queue,
            play,
            output: None,
        },
    };
    let started = send_to(&app, &client, destination.clone(), transfer).await?;
    let paused = if play {
        match send_to(&app, &client, source.clone(), pause(&from)).await {
            Ok(view) => view,
            Err(e) => {
                let _ = send_to(&app, &client, destination, pause(&started)).await;
                return Err(format!("Couldn't pause the original player. {e}"));
            }
        }
    } else {
        from
    };
    let Some(continuation) = continuation else {
        return Ok(started);
    };
    let release = Request::transport(Control {
        session_id: Some(paused.session_id),
        revision: Some(paused.revision),
        command: Command::StopRadio,
        pause_history: false,
    });
    send_to(&app, &client, source, release)
        .await
        .map_err(|e| format!("Moved the queue but the original station changed. {e}"))?;
    send_to(
        &app,
        &client,
        destination,
        Request {
            session_id: Some(started.session_id),
            revision: Some(started.revision),
            action: Action::AdoptRadio { continuation },
        },
    )
    .await
    .map_err(|e| format!("Moved the queue but couldn't continue the station. {e}"))
}

#[tauri::command]
pub async fn connect_resume(app: AppHandle, queue: Queue) -> Result<(), String> {
    let s = app.state::<AppState>();
    local::execute(
        &app,
        &s.server.client()?,
        Request {
            session_id: None,
            revision: None,
            action: Action::Transfer {
                queue,
                play: true,
                output: None,
            },
        },
        None,
        false,
    )
    .await
}

async fn withdraw(client: Client) {
    let _ = tokio::task::spawn_blocking(move || client.send_json("DELETE", "connect/report", None))
        .await;
}

async fn poll(
    app: &AppHandle,
    client: &Client,
    previous: &mut Option<Snapshot>,
    ack: Option<Ack>,
    outputs: &mut local::OutputCache,
) -> Result<Poll, String> {
    let snapshot = outputs
        .status(app, ack.is_some() || previous.is_none())
        .await?;
    let mut full = ack.is_some() || previous.is_none();
    if let Some(old) = previous.as_mut() {
        old.position_ms = snapshot.position_ms;
        full |= *old != snapshot;
    }
    let s = app.state::<AppState>();
    if client.token() != s.server.client()?.token() {
        return Err("The account changed.".into());
    }
    let cfg = s.connect.lock().settings.clone();
    let report = Report {
        name: cfg.name,
        shared: cfg.shared,
        position_ms: snapshot.position_ms,
        snapshot: full.then(|| snapshot.clone()),
        ack,
    };
    *previous = Some(snapshot);
    let client = client.clone();
    tokio::task::spawn_blocking(move || {
        let v = client
            .post_json("connect/report", &json!(report))
            .map_err(|e| e.to_string())?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn serve(app: AppHandle) {
    let s = app.state::<AppState>();
    let mut last: Option<Client> = None;
    let mut previous = None;
    let mut outputs = local::OutputCache::default();
    let mut ack = None;
    loop {
        let client = s.server.client().ok().filter(|_| {
            s.connect.lock().eligible() && !s.cast_system.active() && !s.sendspin.enabled()
        });
        if last
            .as_ref()
            .is_some_and(|c| client.as_ref().and_then(Client::token) != c.token())
        {
            if let Some(old) = last.take() {
                withdraw(old).await;
            }
            previous = None;
            ack = None;
        }
        let Some(client) = client else {
            if !s.connect.lock().settings.enabled {
                s.connect.wake.notified().await;
                continue;
            }
            let _ = tokio::time::timeout(Duration::from_secs(2), s.connect.wake.notified()).await;
            continue;
        };
        last = Some(client.clone());
        if let Ok(response) = poll(&app, &client, &mut previous, ack.take(), &mut outputs).await {
            if response.refresh {
                previous = None;
            }
            if let Some(job) = response.job {
                let error = if job.guest && !s.connect.lock().settings.shared {
                    Some("Sharing has been disabled.".to_string())
                } else {
                    local::execute(
                        &app,
                        &client,
                        job.request,
                        Some(Instant::now() + Duration::from_secs(11)),
                        job.mirror,
                    )
                    .await
                    .err()
                };
                ack = Some(Ack { id: job.id, error });
            }
        } else {
            previous = None;
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    }
}

/// A short listen is resumable before it qualifies for history. An idle
/// player restored on startup must never overwrite another player's progress.
pub async fn save_resume(app: AppHandle) {
    let s = app.state::<AppState>();
    let mut sent: Option<(String, Queue)> = None;
    loop {
        s.connect.progress.notified().await;
        tokio::time::sleep(Duration::from_millis(650)).await;
        let Some((account, client)) = s.server.history_connection() else {
            continue;
        };
        let paused = s.history.paused() || s.cast_system.active();
        let queue = {
            let mut l = s.connect.lock();
            if paused || l.mirror.active {
                l.resume_dirty = false;
                continue;
            }
            if !l.resume_dirty || l.account.as_ref() != Some(&account) {
                continue;
            }
            let q = Queue::from_snapshot(&l.snapshot);
            if !q.valid() {
                l.resume_dirty = false;
                continue;
            }
            if l.snapshot.state == State::Playing
                && sent.as_ref().is_some_and(|(key, last)| {
                    key == &account
                        && q.ids == last.ids
                        && q.index == last.index
                        && q.position_ms.abs_diff(last.position_ms) < 4000
                        && q.continuation == last.continuation
                        && q.repeat == last.repeat
                        && q.shuffle == last.shuffle
                })
            {
                continue;
            }
            l.resume_dirty = false;
            q
        };
        let body = json!(&queue);
        let ok =
            tokio::task::spawn_blocking(move || client.post_json("connect/resume", &body)).await;
        if matches!(ok, Ok(Ok(_))) {
            sent = Some((account, queue));
        } else {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

#[cfg(test)]
mod room_tests {
    use super::*;
    #[test]
    fn only_a_confirmed_follower_queue_suppresses_history_and_end_actions() {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::load(dir.path());
        let mut live = Live::new(dir.path(), &server, "player".into());
        let queue = PlayerEvent::Queue {
            ids: vec!["7".into()],
            index: 0,
        };
        live.mirror.pending = Some((10, vec![7]));
        live.mirror.fence(10);
        live.event(&queue);
        assert!(!live.mirror.active);
        live.mirror.pending = Some((11, vec![7]));
        live.event(&queue);
        live.event(&PlayerEvent::State { state: "playing" });
        live.mirror.fence(11);
        assert!(live.mirror.active);
        live.event(&PlayerEvent::State { state: "paused" });
        live.event(&PlayerEvent::State { state: "playing" });
        live.event(&PlayerEvent::Position { ms: 3600 });
        live.event(&PlayerEvent::OutputBuffer {
            queued: Some(1100),
            capacity: None,
            underruns: 0,
        });
        assert!((2500..=2750).contains(&live.audible_position()));
        live.event(&PlayerEvent::TrackEnded);
        assert!(!live.event(&PlayerEvent::QueueEnded));
        live.event(&queue);
        assert!(!live.mirror.active);
        live.event(&PlayerEvent::TrackEnded);
        assert!(live.event(&PlayerEvent::QueueEnded));
    }
}

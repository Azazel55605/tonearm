//! Keeps the selected receiver's system media controls alive when the webview sleeps.
use crate::{AppState, blocking};
use serde::Deserialize;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{Emitter, Manager, State};
#[cfg(target_os = "android")]
use tonearm_cast::connect::has_remote_volume;
use tonearm_cast::{Control, Host, Snapshot, connect::is_sendspin};
use tonearm_client::Client;

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Focus {
    Connect {
        id: String,
        device: tonearm_cast::connect::Choice,
    },
    Shared {
        id: i64,
        device: tonearm_cast::Device,
    },
    Direct {
        device: tonearm_cast::Device,
    },
}
#[derive(Clone)]
pub(super) enum Remote {
    Connect(Client, String),
    Shared(Client, i64),
    Direct(Host),
}
impl Remote {
    pub(super) async fn request(&self, command: Option<Control>) -> Result<Snapshot, String> {
        match self {
            Self::Connect(client, id) => {
                crate::connect::remote(
                    client.clone(),
                    id.clone(),
                    command.map(tonearm_cast::connect::Request::transport),
                )
                .await
            }
            Self::Direct(host) => {
                if let Some(c) = command {
                    host.control(c).await
                } else {
                    Ok(host.snapshot())
                }
            }
            Self::Shared(client, id) => {
                let path = format!("cast/devices/{id}/session");
                let client = client.clone();
                tokio::task::spawn_blocking(move || {
                    let reply = if let Some(c) = command {
                        client
                            .post_json(&path, &serde_json::to_value(c).map_err(|e| e.to_string())?)
                    } else {
                        client.get_json(&path)
                    }
                    .map_err(|e| e.to_string())?;
                    serde_json::from_value(reply).map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())?
            }
        }
    }
}

fn control(command: tonearm_cast::Command) -> Control {
    Control {
        pause_history: false,
        session_id: None,
        revision: None,
        command,
    }
}

/// Boundary actions are conditional on the observed queue. Another controller may
/// take over between our Pause and Seek, or during a network retry.
pub(super) fn guarded(command: tonearm_cast::Command, snapshot: &Snapshot) -> Control {
    Control {
        session_id: Some(snapshot.session_id.clone()),
        revision: Some(snapshot.revision),
        ..control(command)
    }
}

async fn pause_for_sleep<F: Future<Output = Result<Snapshot, String>>>(
    request: impl Fn(Control) -> F,
    active: impl Fn() -> bool,
    boundary: Option<&Snapshot>,
    retry: Duration,
) -> Result<Option<Snapshot>, &'static str> {
    use tonearm_cast::Command;
    for attempt in 0..2 {
        if attempt == 1 {
            tokio::time::sleep(retry).await;
        }
        if !active() {
            return Ok(None);
        }
        let pause =
            boundary.map_or_else(|| control(Command::Pause), |s| guarded(Command::Pause, s));
        if let Ok(paused) = request(pause).await {
            if boundary.is_none() || !active() {
                return Ok(Some(paused));
            }
            return request(guarded(Command::Seek { position_ms: 0 }, &paused))
                .await
                .map(Some)
                .map_err(|_| "The sleep timer paused the receiver but couldn't rewind it.");
        }
    }
    Err("The sleep timer couldn't pause the receiver.")
}

fn cap(
    command: &mut tonearm_cast::Command,
    ceiling: u8,
    current: Option<u8>,
) -> Result<(), String> {
    use tonearm_cast::Command;
    let requested = match *command {
        Command::Volume { level } => level,
        Command::AdjustVolume { delta } => current
            .ok_or("Check the receiver volume again.")?
            .saturating_add_signed(delta),
        _ => return Ok(()),
    };
    *command = Command::Volume {
        level: requested.min(ceiling),
    };
    Ok(())
}

struct Watch {
    ceiling: Option<u8>,
    focus: Focus,
    remote: Remote,
    latest: Arc<Mutex<Result<Snapshot, String>>>,
    task: tokio::task::JoinHandle<()>,
    #[cfg(target_os = "android")]
    volume: tokio::sync::mpsc::Sender<Control>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Default)]
pub(super) struct System(Mutex<Option<Watch>>);
impl System {
    pub fn focus(&self) -> Option<Focus> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|w| w.focus.clone())
    }
    pub fn ceiling(&self, focus: &Focus, level: Option<u8>) -> Result<(), String> {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let watch = guard
            .as_mut()
            .filter(|w| &w.focus == focus)
            .ok_or("The receiver changed.")?;
        watch.ceiling = level;
        Ok(())
    }
    pub fn limit(
        &self,
        applies: impl FnOnce(&Focus) -> bool,
        command: &mut tonearm_cast::Command,
    ) -> Result<(), String> {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(w) = guard.as_ref()
            && let Some(max) = w.ceiling
            && applies(&w.focus)
        {
            let latest = w.latest.lock().unwrap_or_else(PoisonError::into_inner);
            cap(command, max, latest.as_ref().ok().and_then(|s| s.volume))?;
        }
        Ok(())
    }

    /// Controlling the receiver group from the receiving app itself is
    /// allowed. Switching to a different target releases this output.
    pub fn compatible_with(&self, group: Option<&str>) -> bool {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().is_none_or(|watch| {
            matches!(&watch.focus, Focus::Connect { id, .. }
                if is_sendspin(id) && group.is_none_or(|g| g == id))
        })
    }

    /// Pause the selected receiver on minute expiry. Dropping its watch cancels retries.
    pub fn pause_receiver(&self, app: tauri::AppHandle) -> bool {
        let Some((remote, watch)) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|w| (w.remote.clone(), Arc::downgrade(&w.latest)))
        else {
            return false;
        };
        tauri::async_runtime::spawn(async move {
            if let Err(message) = pause_for_sleep(
                |c| remote.request(Some(c)),
                || watch.upgrade().is_some(),
                None,
                Duration::from_secs(5),
            )
            .await
            {
                let _ = app.emit("sleep-error", message);
            }
        });
        true
    }

    pub fn clear(&self) {
        let previous = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if previous.is_some() {
            drop(previous);
            #[cfg(target_os = "android")]
            crate::android::cast_volume(None);
            publish_state(Some("stopped"), 0, None);
        }
    }

    /// Called from a media-session or activity callback. Do not do network I/O
    /// on Android's main looper. A previous session's keys cannot follow a handoff.
    #[cfg(target_os = "android")]
    pub fn volume(&self, session_id: &str, command: tonearm_cast::Command) {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(watch) = guard.as_ref() else { return };
        let latest = watch.latest.lock().unwrap_or_else(PoisonError::into_inner);
        if let Ok(s) = &*latest
            && s.session_id == session_id
            && s.volume.is_some()
            && s.state != tonearm_cast::State::Stopped
            && !matches!(&watch.remote, Remote::Connect(_,id) if !has_remote_volume(id))
        {
            let mut command = command;
            if let Some(max) = watch.ceiling
                && cap(&mut command, max, s.volume).is_err()
            {
                return;
            }
            let _ = watch.volume.try_send(Control {
                session_id: Some(session_id.to_owned()),
                ..control(command)
            });
        }
    }

    pub fn active(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    pub fn dispatch(&self, app: &AppState, engine: &tonearm_engine::Command) -> bool {
        use tonearm_cast::Command;
        use tonearm_engine::Command as Local;
        let selected = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|w| w.remote.clone());
        let Some(remote) = selected.or_else(|| {
            let group = app.sendspin.group()?;
            Some(Remote::Connect(app.server.client().ok()?, group))
        }) else {
            return false;
        };
        let command = match engine {
            Local::Play => Command::Play,
            Local::Pause => Command::Pause,
            Local::Stop => Command::Stop,
            Local::Next => Command::Next,
            Local::Previous => Command::Previous,
            Local::Seek(ms) => Command::Seek { position_ms: *ms },
            _ => return false,
        };
        tauri::async_runtime::spawn(async move {
            let _ = remote.request(Some(control(command))).await;
        });
        true
    }
}

pub(super) fn publish_state(state: Option<&'static str>, position: u64, mode: Option<&str>) {
    #[cfg(target_os = "linux")]
    {
        if let Some(state) = state {
            crate::mpris::event(&crate::playback::PlayerEvent::State { state });
        }
        crate::mpris::event(&crate::playback::PlayerEvent::Position { ms: position });
    }
    #[cfg(target_os = "android")]
    crate::android::cast_state(state, position, mode);
    let _ = (state, position, mode);
}

/// A natural end may start the very same track again. For servers predating the
/// counter, fall back to watching the track and queue position.
#[derive(Default)]
struct Cursor {
    session: String,
    id: Option<i64>,
    index: usize,
    ends: Option<u64>,
    album: Option<i64>,
    published: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Boundary {
    None,
    Queue,
    Track,
    Restart,
}

impl Cursor {
    fn boundary(&self, s: &Snapshot) -> Boundary {
        let current = s.queue.get(s.index).copied();
        if self.session != s.session_id || self.id.is_none() {
            return Boundary::None;
        }
        let natural = match (self.ends, s.track_ends) {
            (Some(from), Some(to)) => from != to,
            _ => self.id != current || self.index != s.index,
        };
        if !natural {
            Boundary::None
        } else if s.state == tonearm_cast::State::Stopped || current.is_none() {
            Boundary::Queue
        } else if s.index <= self.index {
            Boundary::Restart
        } else {
            Boundary::Track
        }
    }

    async fn observe(&mut self, app: &tauri::AppHandle, remote: &Remote, s: &mut Snapshot) {
        let boundary = self.boundary(s);
        let current = s.queue.get(s.index).copied();
        let old_album = self.album;
        if self.id != current || self.session != s.session_id {
            self.album = None;
            self.published = false;
        }
        self.id = current;
        self.index = s.index;
        self.ends = s.track_ends;
        self.session.clone_from(&s.session_id);
        // A stopped media service discards its track, even when Play later restarts
        // the same queue entry. Publish fresh metadata on resume.
        if s.state == tonearm_cast::State::Stopped {
            self.published = false;
            if boundary == Boundary::Queue {
                crate::sleep::receiver_ended(app);
            }
            return;
        }
        let mut track = None;
        if boundary == Boundary::Queue {
            crate::sleep::receiver_ended(app);
        } else if matches!(boundary, Boundary::Track | Boundary::Restart) {
            // Track timers need no metadata round trip. Album timers use the same
            // lookup as the lock screen, treating an unknown album as one track.
            if boundary == Boundary::Track
                && app.state::<AppState>().sleep.get().mode == crate::sleep::Mode::Album
            {
                track = self.metadata(app).await;
            }
            let from = if boundary == Boundary::Restart {
                None
            } else {
                old_album
            };
            if crate::sleep::receiver_track(app, from, self.album) {
                match pause_for_sleep(
                    |c| remote.request(Some(c)),
                    || true,
                    Some(s),
                    Duration::from_secs(5),
                )
                .await
                {
                    Ok(Some(updated)) => *s = updated,
                    Ok(None) => {}
                    Err(message) => {
                        let _ = app.emit("sleep-error", message);
                    }
                }
            }
        }
        if !self.published {
            if track.is_none() {
                track = self.metadata(app).await;
            }
            if let Some(track) = track {
                self.published = true;
                publish_track(app, track).await;
            }
        }
    }

    async fn metadata(&mut self, app: &tauri::AppHandle) -> Option<serde_json::Value> {
        let id = self.id?;
        let track = blocking(app.clone(), move |s| s.track_metadata(id))
            .await
            .ok()?;
        self.album = track["album"]["id"].as_i64();
        Some(track)
    }
}

#[cfg_attr(not(target_os = "linux"), allow(clippy::unused_async))] // Linux awaits the MPRIS artwork worker.
async fn publish_track(app: &tauri::AppHandle, track: serde_json::Value) {
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    #[cfg(not(any(target_os = "android", target_os = "linux")))]
    let _ = &track;
    #[cfg(target_os = "android")]
    crate::android::cast_track(&track);
    #[cfg(target_os = "linux")]
    {
        let handle = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            crate::mpris::metadata(
                &handle,
                track["title"].as_str().unwrap_or_default().into(),
                track["artist"]["name"].as_str().unwrap_or_default().into(),
                track["album"]["name"].as_str().unwrap_or_default().into(),
                track["durationMs"].as_u64().unwrap_or_default(),
                track["artworkId"].as_i64(),
            );
        })
        .await;
    }
}

async fn monitor(
    app: tauri::AppHandle,
    remote: Remote,
    latest: Arc<Mutex<Result<Snapshot, String>>>,
    mode: &'static str,
    #[cfg(target_os = "android")] mut volume: tokio::sync::mpsc::Receiver<Control>,
) {
    let mut previous = None;
    #[cfg(target_os = "android")]
    let mut previous_volume = None;
    let mut cursor = Cursor::default();
    let mut next = Some(
        latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone(),
    );
    loop {
        let mut result = if let Some(first) = next.take() {
            first
        } else {
            remote.request(None).await
        };
        if let Ok(s) = &mut result {
            cursor.observe(&app, &remote, s).await;
            if previous != Some((s.state, s.position_ms)) {
                let state = match s.state {
                    tonearm_cast::State::Playing => "playing",
                    tonearm_cast::State::Paused => "paused",
                    tonearm_cast::State::Stopped => "stopped",
                };
                publish_state(
                    (previous.map(|(state, _)| state) != Some(s.state)).then_some(state),
                    s.position_ms,
                    Some(mode),
                );
                previous = Some((s.state, s.position_ms));
            }
        } else if previous.take().is_some() {
            cursor.published = false;
            publish_state(Some("stopped"), 0, None);
        }
        #[cfg(target_os = "android")]
        let volume_changed = {
            let output = result
                .as_ref()
                .ok()
                .filter(|s| mode != "connect" && s.state != tonearm_cast::State::Stopped)
                .and_then(|s| Some((s.session_id.as_str(), s.volume?, s.muted)));
            let current = output.map(|(id, level, muted)| (id.to_owned(), level, muted));
            let changed = previous_volume != current;
            if changed {
                crate::android::cast_volume(output);
                previous_volume = current;
            }
            changed
        };
        {
            let mut cached = latest.lock().unwrap_or_else(PoisonError::into_inner);
            if *cached != result {
                *cached = result;
                #[cfg(target_os = "android")]
                if volume_changed {
                    drop(cached);
                    let _ = app.emit("cast-updated", ());
                }
                #[cfg(any(target_os = "linux", windows))]
                {
                    drop(cached);
                    // The hidden main page supplies both the tray and the mini player.
                    let _ = app.emit_to("main", "cast-updated", ());
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        tokio::time::sleep(Duration::from_secs(1)).await;
        #[cfg(target_os = "android")]
        if let Ok(request) = tokio::time::timeout(Duration::from_secs(1), volume.recv()).await {
            let Some(request) = request else { break };
            match remote.request(Some(request)).await {
                Ok(snapshot) => next = Some(Ok(snapshot)),
                Err(message) => {
                    // A volume failure must not stop or detach the playing queue.
                    let _ = app.emit("volume-error", message);
                }
            }
        }
    }
}

pub(super) async fn remote_for(
    s: &AppState,
    focus: &Focus,
) -> Result<(Remote, &'static str), String> {
    Ok(match focus {
        Focus::Connect { id, .. } => (
            Remote::Connect(s.server.client()?, id.clone()),
            if is_sendspin(id) {
                "sendspin"
            } else {
                "connect"
            },
        ),
        Focus::Shared { id, .. } => (Remote::Shared(s.server.client()?, *id), "shared"),
        Focus::Direct { device } => (Remote::Direct(s.direct.host(&device.id).await?), "direct"),
    })
}

#[tauri::command]
pub(super) async fn cast_focus(
    app: tauri::AppHandle,
    focus: Option<Focus>,
    snapshot: Option<Snapshot>,
) -> Result<(), String> {
    let s = app.state::<AppState>();
    let Some(focus) = focus else {
        s.cast_system.clear();
        crate::sleep::sync_stop_point(&s);
        #[cfg(target_os = "android")]
        {
            crate::android::restore_local_media();
            crate::android::refresh_outputs();
        }
        return Ok(());
    };
    #[cfg(target_os = "android")]
    s.playback().cancel_resume();
    let (remote, mode) = remote_for(&s, &focus).await?;
    let initial = if let Some(s) = snapshot {
        s
    } else {
        remote.request(None).await?
    };
    let latest = Arc::new(Mutex::new(Ok(initial)));
    s.cast_system.clear();
    #[cfg(target_os = "android")]
    let (volume, keys) = tokio::sync::mpsc::channel(8);
    let task = tokio::spawn(monitor(
        app.clone(),
        remote.clone(),
        latest.clone(),
        mode,
        #[cfg(target_os = "android")]
        keys,
    ));
    *s.cast_system
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Watch {
        ceiling: s.scenes.receiver_ceiling(&focus),
        focus,
        remote,
        latest,
        task,
        #[cfg(target_os = "android")]
        volume,
    });
    crate::sleep::sync_stop_point(&s);
    s.visualizer.stop(None);
    Ok(())
}

#[tauri::command]
pub(super) fn cast_current(s: State<'_, AppState>) -> Option<Focus> {
    s.cast_system
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|w| w.focus.clone())
}

#[tauri::command]
pub(super) fn cast_observe(s: State<'_, AppState>, focus: Focus) -> Result<Snapshot, String> {
    let guard = s
        .cast_system
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let watch = guard
        .as_ref()
        .filter(|w| w.focus == focus)
        .ok_or("Select this receiver again.")?;
    watch
        .latest
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_cast::{Command, State};

    #[test]
    fn natural_end_is_distinct_from_repeat_seek_and_manual_stop() {
        let cursor = Cursor {
            id: Some(5),
            ends: Some(3),
            ..Cursor::default()
        };
        let mut next = Snapshot {
            queue: vec![5, 5],
            track_ends: Some(3),
            ..Snapshot::default()
        };
        assert_eq!(cursor.boundary(&next), Boundary::None);
        next.state = State::Playing;
        next.position_ms = 0;
        assert_eq!(cursor.boundary(&next), Boundary::None);
        next.track_ends = Some(4);
        assert_eq!(cursor.boundary(&next), Boundary::Restart);
        next.index = 1;
        assert_eq!(cursor.boundary(&next), Boundary::Track);
        next.state = State::Stopped;
        assert_eq!(cursor.boundary(&next), Boundary::Queue);
        next.track_ends = None;
        next.state = State::Playing;
        assert_eq!(cursor.boundary(&next), Boundary::Track);
    }

    #[tokio::test]
    async fn boundary_seeks_only_after_a_successful_pause_and_uses_its_revision() {
        let start = Snapshot {
            revision: 4,
            session_id: "one".into(),
            ..Snapshot::default()
        };
        let calls = Mutex::new(Vec::new());
        let reply = pause_for_sleep(
            |c: Control| {
                assert_eq!(c.session_id.as_deref(), Some("one"));
                let mut calls = calls.lock().unwrap();
                calls.push(c.command);
                let revision = c.revision.unwrap();
                assert_eq!(revision, 3 + calls.len() as u64);
                std::future::ready(Ok(Snapshot {
                    revision: revision + 1,
                    ..start.clone()
                }))
            },
            || true,
            Some(&start),
            Duration::ZERO,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(reply.revision, 6);
        assert!(matches!(
            calls.into_inner().unwrap().as_slice(),
            [Command::Pause, Command::Seek { position_ms: 0 }]
        ));
    }

    #[tokio::test]
    async fn minutes_retry_once_and_never_rewind_or_follow_a_different_receiver() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let fail = |c: Control| {
            assert!(matches!(c.command, Command::Pause));
            calls.set(calls.get() + 1);
            std::future::ready(Err("offline".to_owned()))
        };
        assert!(
            pause_for_sleep(&fail, || true, None, Duration::ZERO)
                .await
                .is_err()
        );
        assert_eq!(calls.get(), 2);
        calls.set(0);
        assert_eq!(
            pause_for_sleep(&fail, || calls.get() == 0, None, Duration::ZERO).await,
            Ok(None)
        );
        assert_eq!(calls.get(), 1);
    }
}

#[cfg(test)]
mod scene_caps {
    use tonearm_cast::Command;
    #[test]
    fn relative_keys_and_absolute_levels_obey_the_same_ceiling() {
        for mut cmd in [
            Command::Volume { level: 85 },
            Command::AdjustVolume { delta: 5 },
        ] {
            super::cap(&mut cmd, 42, Some(41)).unwrap();
            assert!(matches!(cmd, Command::Volume { level: 42 }));
        }
        let mut relative = Command::AdjustVolume { delta: -2 };
        assert!(super::cap(&mut relative, 40, None).is_err());
    }
}

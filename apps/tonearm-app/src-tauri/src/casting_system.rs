//! Keeps the selected receiver's system media controls alive when the webview sleeps.
use crate::{AppState, blocking};
use serde::Deserialize;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{Manager, State};
use tonearm_cast::{Control, Host, Snapshot};
use tonearm_client::Client;

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Focus {
    Shared {
        id: i64,
        device: tonearm_cast::Device,
    },
    Direct {
        device: tonearm_cast::Device,
    },
}
#[derive(Clone)]
enum Remote {
    Shared(Client, i64),
    Direct(Host),
}
impl Remote {
    async fn request(&self, command: Option<Control>) -> Result<Snapshot, String> {
        match self {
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

struct Watch {
    focus: Focus,
    #[cfg(any(target_os = "android", target_os = "linux"))]
    remote: Remote,
    latest: Arc<Mutex<Result<Snapshot, String>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Default)]
pub(super) struct System(Mutex<Option<Watch>>);
impl System {
    pub fn clear(&self) {
        let previous = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if previous.is_some() {
            drop(previous);
            publish_state(Some("stopped"), 0, None);
        }
    }

    pub fn active(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    pub fn dispatch(&self, engine: &tonearm_engine::Command) -> bool {
        use tonearm_cast::Command;
        use tonearm_engine::Command as Local;
        let Some(remote) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|w| w.remote.clone())
        else {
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
            let _ = remote
                .request(Some(Control {
                    pause_history: false,
                    session_id: None,
                    revision: None,
                    command,
                }))
                .await;
        });
        true
    }
}

fn publish_state(state: Option<&'static str>, position: u64, mode: Option<&str>) {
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

async fn monitor(
    app: tauri::AppHandle,
    remote: Remote,
    latest: Arc<Mutex<Result<Snapshot, String>>>,
    mode: &'static str,
) {
    #[cfg(not(target_os = "linux"))]
    let _ = &app;
    let mut previous = None;
    let mut track_id = None;
    loop {
        let result = remote.request(None).await;
        if let Ok(s) = &result {
            let current = s.queue.get(s.index).copied();
            if track_id != current
                && let Some(id) = current
            {
                let handle = app.clone();
                if let Ok(track) = blocking(handle, move |s| s.track_metadata(id)).await {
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
                    track_id = current;
                }
            }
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
            publish_state(Some("stopped"), 0, None);
        }
        {
            let mut cached = latest.lock().unwrap_or_else(PoisonError::into_inner);
            if *cached != result {
                *cached = result;
                #[cfg(any(target_os = "linux", windows))]
                {
                    use tauri::Emitter;
                    drop(cached);
                    // The hidden main page supplies both the tray and the mini player.
                    let _ = app.emit_to("main", "cast-updated", ());
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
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
        #[cfg(target_os = "android")]
        crate::android::refresh_outputs();
        return Ok(());
    };
    let (remote, mode) = match &focus {
        Focus::Shared { id, .. } => (Remote::Shared(s.server.client()?, *id), "shared"),
        Focus::Direct { device } => (Remote::Direct(s.direct.host(&device.id).await?), "direct"),
    };
    let initial = if let Some(s) = snapshot {
        s
    } else {
        remote.request(None).await?
    };
    let latest = Arc::new(Mutex::new(Ok(initial)));
    s.cast_system.clear();
    let task = tokio::spawn(monitor(app.clone(), remote.clone(), latest.clone(), mode));
    *s.cast_system
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Watch {
        focus,
        #[cfg(any(target_os = "android", target_os = "linux"))]
        remote,
        latest,
        task,
    });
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

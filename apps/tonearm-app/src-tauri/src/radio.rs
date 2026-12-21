//! Station selections are resolved by the device carrying playback. No UI
//! timer is required, including for Android background and direct casting.
use crate::{AppState, device, downloads::Downloads, playback};
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tonearm_client::{Client, ClientError};
use tonearm_core::radio::{Library, Next, Seed, Source, Station, Status};
use tonearm_engine::Command;

fn downloaded(downloads: &Downloads, next: &Next) -> Result<Vec<Value>, String> {
    use std::collections::{HashMap, HashSet};
    let playlist = if let Seed::Playlist { id } = &next.station.seed {
        downloads
            .saved_tracks(Some(&format!("playlist:{id}")))?
            .into_iter()
            .map(|t| t.id)
            .collect::<HashSet<_>>()
    } else {
        HashSet::new()
    };
    let mut tracks = HashMap::new();
    let mut songs = Vec::new();
    for track in downloads.saved_tracks(None)? {
        let id = track.id;
        if tonearm_core::is_provider_id(id) {
            continue;
        }
        let m = &track.metadata;
        let artist = m
            .get("artist")
            .and_then(|v| v["id"].as_i64())
            .unwrap_or_default();
        let album = m
            .get("album")
            .and_then(|v| v["id"].as_i64())
            .unwrap_or_default();
        let album_artist_id = m
            .get("albumArtist")
            .and_then(|v| v["id"].as_i64())
            .unwrap_or(artist);
        let seed = match &next.station.seed {
            Seed::Track { id: target } => *target == id,
            Seed::Album { id } => *id == album,
            Seed::Artist { id } => *id == artist || *id == album_artist_id,
            Seed::Playlist { .. } => playlist.contains(&id),
            Seed::Folder { root_id, path } => m.get("folder").is_some_and(|dir| {
                dir["rootId"] == *root_id
                    && dir["path"].as_str().is_some_and(|d| {
                        path.is_empty()
                            || d == path
                            || d.strip_prefix(path).is_some_and(|p| p.starts_with('/'))
                    })
            }),
        };
        let text = |key: &str| m.get(key).and_then(Value::as_str).map(str::to_owned);
        songs.push((
            tonearm_listening::radio::Song {
                id,
                artist_id: artist,
                album_artist_id,
                album_id: album,
                year: m.get("year").and_then(Value::as_i64),
                genre: text("genre"),
                composer: text("composer"),
            },
            seed,
        ));
        tracks.insert(id, track);
    }
    let ids = tonearm_listening::radio::offline(next, songs);
    Ok(ids
        .into_iter()
        .filter_map(|id| tracks.remove(&id))
        .map(|t| serde_json::json!(t))
        .collect())
}

fn rows(
    device: Option<&device::Library>,
    client: Option<&Client>,
    downloads: Option<&Downloads>,
    next: &Next,
) -> Result<Vec<Value>, String> {
    if !next.valid() {
        return Err("Invalid radio station.".into());
    }
    let body = serde_json::json!(next);
    let response = match next.station.library {
        Library::Device => {
            let library = device.ok_or("Device library unavailable.")?;
            tauri::async_runtime::block_on(library.listening_request(
                "POST",
                "radio/next",
                Some(body),
            ))
            .map_err(|e| e.to_string())?
        }
        Library::Server => {
            let offline = || downloaded(downloads.ok_or("Connect to a server first.")?, next);
            let Some(client) = client.filter(|c| !c.offline()) else {
                return offline();
            };
            match client.post_json("radio/next", &body) {
                Ok(data) => data,
                Err(ClientError::Network(e)) => {
                    return offline()
                        .ok()
                        .filter(|v| !v.is_empty())
                        .ok_or_else(|| ClientError::Network(e).to_string());
                }
                Err(error) => return Err(error.to_string()),
            }
        }
    };
    serde_json::from_value(
        response
            .get("tracks")
            .cloned()
            .ok_or("Missing radio selection.")?,
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn local_rows(state: &AppState, next: &Next) -> Result<Vec<Value>, String> {
    rows(
        Some(&state.device),
        state.server.client().ok().as_ref(),
        state.server.downloads().ok().as_deref(),
        next,
    )
}

pub(crate) fn direct(
    state: std::sync::Weak<crate::AppData>,
    device: Option<Arc<device::Library>>,
    client: Option<Client>,
    downloads: Option<Arc<Downloads>>,
) -> Source<i64> {
    Arc::new(move |_, next| {
        let rows = rows(
            device.as_deref(),
            client.as_ref(),
            downloads.as_deref(),
            &next,
        )?;
        let (items, remembered) = crate::connect::queue_rows(&rows)?;
        if let Some(s) = state.upgrade() {
            if next.station.library == Library::Server
                && s.server.client()?.token()
                    != client.as_ref().ok_or("Connect to a server first.")?.token()
            {
                return Err("The account changed.".into());
            }
            s.history.remember(remembered);
        }
        Ok(items.into_iter().map(|t| t.id).collect())
    })
}

pub(crate) fn install(
    state: &AppState,
    ui: impl Fn() -> Option<AppHandle> + Send + Sync + 'static,
) {
    let weak = Arc::downgrade(&state.0);
    let player = state.playback();
    player.radio_source(Arc::new(move |_, next| {
        let state = AppState(weak.upgrade().ok_or("Playback ended.")?);
        if state.connect.mirroring() {
            return Ok(Vec::new());
        }
        let rows = local_rows(&state, &next)?;
        let items = crate::connect::prepare_rows(&state, ui().as_ref(), &rows, false)?;
        Ok(playback::to_specs(items))
    }));
    player.send(state.connect.radio_default());
}

#[tauri::command]
pub(crate) fn radio_get(state: tauri::State<'_, AppState>) -> Option<Status> {
    state.connect.radio_status()
}

#[tauri::command]
pub(crate) async fn radio_start(app: AppHandle, station: Station) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.cast_system.active() {
        return Err("Use the selected receiver's radio controls.".into());
    }
    let ticket = state.playback().radio_ticket();
    let handle = app.clone();
    crate::blocking(app, move |s| {
        let rows = local_rows(s, &Next::start(station.clone()))?;
        if rows.is_empty() {
            return Err("No playable tracks for this station.".into());
        }
        if !s.playback().current_ticket(ticket) || s.cast_system.active() {
            return Err("Playback changed.".into());
        }
        #[cfg(target_os = "android")]
        crate::android::cancel_car();
        let items = crate::connect::prepare_rows(s, Some(&handle), &rows, true)?;
        let player = s.playback();
        if !player.current_ticket(ticket) || s.cast_system.active() {
            return Err("Playback changed.".into());
        }
        player.send(Command::Radio {
            station,
            queue: playback::to_specs(items),
        });
        Ok(())
    })
    .await
}

#[tauri::command]
pub(crate) fn radio_continue(
    state: tauri::State<'_, AppState>,
    discovery: u8,
) -> Result<(), String> {
    if discovery > 100 || state.cast_system.active() || !state.connect.radio_eligible() {
        return Err("Choose a library queue and a discovery level from 0 to 100.".into());
    }
    state.playback().send(Command::ContinueRadio(discovery));
    Ok(())
}

#[tauri::command]
pub(crate) fn radio_stop(state: tauri::State<'_, AppState>) {
    state.playback().send(Command::StopRadio);
}

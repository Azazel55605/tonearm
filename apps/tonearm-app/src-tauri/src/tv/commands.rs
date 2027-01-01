//! Android TV IPC. All network, catalog and queue preparation work runs off
//! the `WebView` thread. The existing player still owns transport and output.
use super::Collection;
use crate::{AppState, android, blocking};
use serde::Deserialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State, ipc::Channel};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Scope {
    Server,
    Device,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Play,
    Next,
    End,
}

#[tauri::command]
pub(crate) fn tv_watch(app: AppHandle, channel: Channel<Value>) -> Result<u64, String> {
    if !android::television() {
        return Err("TV playback is only available on a television.".into());
    }
    let id = android::tv_watch(channel);
    tauri::async_runtime::spawn(crate::connect::sessions::sessions_recover(app));
    Ok(id)
}

#[tauri::command]
pub(crate) fn tv_unwatch(id: u64) {
    android::tv_unwatch(id);
}

#[tauri::command]
pub(crate) fn tv_queue(offset: usize, limit: usize) -> Value {
    android::tv_queue(offset, limit)
}

#[tauri::command]
pub(crate) async fn tv_open(
    app: AppHandle,
    scope: Scope,
    collection: Collection,
    offset: usize,
    limit: usize,
) -> Result<Value, String> {
    let handle = app.state::<AppState>().tv.clear();
    let install = move |s: &AppState, rows| {
        let rows = s.tv.install(handle, rows)?;
        Ok(rows.page(handle, offset, limit))
    };
    if let Collection::Downloads { account } = collection {
        return blocking(app, move |s| {
            let store = s.server.downloads()?;
            install(s, super::Rows::downloads(&store, &account)?)
        })
        .await;
    }
    let path = collection.path()?;
    let body = match scope {
        Scope::Server => crate::api_get(app.clone(), path).await?,
        Scope::Device => crate::device::local_get(app.clone(), path).await?,
    };
    blocking(app, move |s| install(s, collection.decode(body)?)).await
}

#[tauri::command]
pub(crate) fn tv_page(
    state: State<'_, AppState>,
    handle: u64,
    offset: usize,
    limit: usize,
) -> Result<Value, String> {
    Ok(state.tv.get(handle)?.page(handle, offset, limit))
}

#[tauri::command]
pub(crate) fn tv_close(state: State<'_, AppState>, handle: u64) {
    state.tv.close(handle);
}

#[tauri::command]
pub(crate) async fn tv_play(
    app: AppHandle,
    handle: u64,
    action: Action,
    index: usize,
    folder: Option<bool>,
) -> Result<(), String> {
    blocking(app, move |s| {
        if s.cast_system.active() {
            return Err("Select this TV as the output first.".into());
        }
        let rows = s.tv.get(handle)?;
        let folder_tracks;
        let tracks = if folder == Some(true) {
            folder_tracks = rows.folder_tracks(|path| {
                s.tv.get(handle)?;
                s.server.get(path)
            })?;
            &folder_tracks
        } else {
            &rows.tracks
        };
        if index >= tracks.len() {
            return Err("Choose a playable track.".into());
        }
        let (queue, history) = crate::connect::queue_rows(tracks)?;
        let items = crate::openers(s, queue)?;
        s.tv.get(handle)?;
        let (current, total) = android::queue_position();
        let play = matches!(action, Action::Play) || total == 0;
        if play {
            android::prepare()?;
        }
        let player = s.playback();
        s.tv.get(handle)?;
        android::remember(items.iter().map(|(track, _)| track), play);
        s.history.remember(history);
        if play {
            player.load(items, index, true, 0);
        } else {
            let at = if matches!(action, Action::Next) {
                current.saturating_add(1)
            } else {
                total
            };
            player.insert(at, items);
        }
        Ok(())
    })
    .await
}

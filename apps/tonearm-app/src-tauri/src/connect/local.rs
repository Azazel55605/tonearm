//! Validate and run commands at the player. No network request or device
//! enumeration holds the playback mutex.
use super::EndAction;
use crate::{
    AppState, blocking,
    history::Remembered,
    playback::{self, QueueTrack},
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tonearm_cast::{
    Command as Transport, Repeat, Snapshot, State,
    connect::{Action, Choice, Details, MAX_QUEUE, Queue, Request, Sound},
};
use tonearm_client::Client;
use tonearm_core::sound::{OutputSound, builtin_presets};
use tonearm_engine::Command;

fn details(app: &AppHandle) -> Details {
    let s = app.state::<AppState>();
    let list = crate::output_devices(s.clone());
    let playback = s.playback();
    let store = playback.sound();
    let active = store
        .outputs
        .get(playback.sound_id())
        .cloned()
        .unwrap_or_default();
    Details {
        timed_play: true,
        scenes: true,
        output: list.selected,
        outputs: list
            .devices
            .into_iter()
            .filter(|d| d.id != playback::SILENT)
            .map(|d| Choice {
                id: d.id,
                name: d.name,
            })
            .collect(),
        sound: Sound {
            preset: active.preset,
            bypass: active.bypass,
            crossfeed: active.crossfeed.label().to_lowercase(),
        },
        presets: builtin_presets()
            .iter()
            .chain(&store.presets)
            .map(|p| Choice {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect(),
        signal_path: None,
    }
}

/// Android output enumeration can cross JNI and query USB and Bluetooth.
/// Refresh on a command or output change, and periodically for hotplug.
#[derive(Default)]
pub(super) struct OutputCache(Option<(Instant, Details)>);
impl OutputCache {
    pub(super) async fn status(
        &mut self,
        app: &AppHandle,
        force: bool,
    ) -> Result<Snapshot, String> {
        let mut d = if !force
            && let Some((at, d)) = &self.0
            && at.elapsed() < Duration::from_secs(6)
            && app.state::<AppState>().playback().output() == d.output
        {
            d.clone()
        } else {
            let handle = app.clone();
            let d = tokio::task::spawn_blocking(move || details(&handle))
                .await
                .map_err(|e| e.to_string())?;
            self.0 = Some((Instant::now(), d.clone()));
            d
        };
        let s = app.state::<AppState>();
        let live = s.connect.lock();
        if !live.eligible() {
            return Err("Player is private.".into());
        }
        d.signal_path.clone_from(&live.path);
        let mut snapshot = live.snapshot.clone();
        snapshot.position_ms = live.audible_position();
        snapshot.connect = Some(Box::new(d));
        Ok(snapshot)
    }
}

async fn select(app: &AppHandle, id: String) -> Result<(), String> {
    let handle = app.clone();
    let d = tokio::task::spawn_blocking(move || details(&handle))
        .await
        .map_err(|e| e.to_string())?;
    if !d.outputs.iter().any(|o| o.id == id) {
        return Err("The selected output is unavailable.".into());
    }
    if d.output != id {
        crate::output_select(app.clone(), id.clone()).await?;
        if app.state::<AppState>().playback().output() != id {
            return Err("The chosen output is unavailable.".into());
        }
    }
    Ok(())
}

async fn set_sound(app: &AppHandle, output: String, sound: Sound) -> Result<(), String> {
    blocking(app.clone(), move |s| {
        let mut p = s.playback();
        if p.output() != output {
            return Err("The output changed. Try again.".into());
        }
        let mut store = p.sound().clone();
        if sound
            .preset
            .as_ref()
            .is_some_and(|id| store.preset(id).is_none())
        {
            return Err("That EQ preset is no longer available.".into());
        }
        let choice: OutputSound =
            serde_json::from_value(json!(sound)).map_err(|e| e.to_string())?;
        store.outputs.insert(p.sound_id().into(), choice);
        crate::save_json(
            &s.config_dir.join("sound.json"),
            &s.scenes.sound_defaults(&store)?,
        )?;
        p.set_sound(store);
        Ok(())
    })
    .await?;
    let _ = app.emit("sound-changed", ());
    Ok(())
}

fn tracks(client: &Client, ids: &[i64]) -> Result<Vec<Value>, String> {
    let mut by_id = HashMap::new();
    for chunk in ids.chunks(160) {
        let joined = chunk
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let rows = client
            .get_json(&format!("cast/queue/tracks?ids={joined}"))
            .map_err(|e| e.to_string())?;
        for t in rows.as_array().ok_or("Invalid track list.")? {
            if let Some(id) = t["id"].as_i64() {
                by_id.insert(id, t.clone());
            }
        }
    }
    ids.iter()
        .map(|id| {
            by_id
                .get(id)
                .cloned()
                .ok_or_else(|| "A track is no longer available.".into())
        })
        .collect()
}

/// Decode the full metadata for Connect and native TV loads without publishing
/// anything until the requesting view has been checked again.
pub(crate) fn queue_rows(rows: &[Value]) -> Result<(Vec<QueueTrack>, Vec<Remembered>), String> {
    let mut queue = Vec::with_capacity(rows.len());
    let mut history = Vec::with_capacity(rows.len());
    for row in rows {
        let mut t: QueueTrack = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
        t.album_id = row["album"]["id"].as_i64();
        history.push(Remembered {
            id: t.id,
            title: row["title"].as_str().unwrap_or_default().into(),
            artist: row["artist"]["name"].as_str().unwrap_or_default().into(),
            album: row["album"]["name"].as_str().unwrap_or_default().into(),
            duration_ms: row["durationMs"].as_u64().unwrap_or_default(),
        });
        queue.push(t);
    }
    Ok((queue, history))
}

fn prepare(
    app: &AppHandle,
    rows: &[Value],
    play: bool,
) -> Result<Vec<playback::QueueItem>, String> {
    prepare_rows(&app.state::<AppState>(), Some(app), rows, play)
}

pub(crate) fn prepare_rows(
    state: &AppState,
    app: Option<&AppHandle>,
    rows: &[Value],
    play: bool,
) -> Result<Vec<playback::QueueItem>, String> {
    let (queue, history) = queue_rows(rows)?;
    let items = crate::openers(state, queue)?;
    #[cfg(target_os = "android")]
    {
        if play {
            crate::android::prepare()?;
        }
        // Wait for the engine Queue event before replacing the current IDs.
        crate::android::remember(items.iter().map(|(track, _)| track), false);
    }
    #[cfg(not(target_os = "android"))]
    let _ = play;
    state.history.remember(history);
    #[cfg(target_os = "android")]
    if crate::android::tv_compact() {
        return Ok(items);
    }
    if let Some(app) = app {
        app.emit("player", json!({"type":"remember","tracks":rows}))
            .map_err(|e| e.to_string())?;
    }
    Ok(items)
}
fn repeat(mode: Repeat) -> tonearm_engine::Repeat {
    match mode {
        Repeat::All => tonearm_engine::Repeat::All,
        Repeat::One => tonearm_engine::Repeat::One,
        Repeat::Off => tonearm_engine::Repeat::Off,
    }
}

fn transport(c: Transport, s: &Snapshot) -> Result<Command, String> {
    use Transport as C;
    let valid = |i: usize| i < s.queue.len();
    Ok(match c {
        C::Move { from, to } if valid(from) && valid(to) => Command::Move { from, to },
        C::Jump { index } if valid(index) => Command::Jump(index),
        C::Remove { index } if valid(index) => Command::Remove(index),
        C::ContinueRadio { discovery } if discovery <= 100 && !s.queue.is_empty() => {
            Command::ContinueRadio(discovery)
        }
        C::StopRadio => Command::StopRadio,
        C::ClearUpcoming => Command::ClearUpcoming,
        C::Next => Command::Next,
        C::Previous => Command::Previous,
        C::Play => Command::Play,
        C::Pause => Command::Pause,
        C::Stop => Command::Stop,
        C::Seek { position_ms } => Command::Seek(position_ms),
        C::Repeat { mode } => Command::SetRepeat(repeat(mode)),
        C::Shuffle { enabled } => Command::SetShuffle(enabled),
        _ => return Err("The queue changed. Try again.".into()),
    })
}

pub(super) fn check(
    s: &AppState,
    client: &Client,
    req: &Request,
    remote: bool,
) -> Result<Snapshot, String> {
    if s.server.client()?.token() != client.token() {
        return Err("The account changed.".into());
    }
    let active = s.cast_system.active();
    let live = s.connect.lock();
    if remote && (active || !live.eligible()) {
        return Err("This player isn't available.".into());
    }
    if !req.matches(&live.snapshot) {
        return Err("Playback changed. Try again.".into());
    }
    Ok(live.snapshot.clone())
}

pub(super) fn restore(
    items: Vec<playback::QueueItem>,
    queue: Queue,
    play: bool,
    mirror: bool,
    deadline: Instant,
    edit: tonearm_engine::QueueEdit,
    expected: Option<u64>,
) -> Command {
    Command::Restore {
        continuation: queue.continuation,
        edit,
        expected,
        queue: playback::to_specs(items),
        index: queue.index,
        position_ms: queue.position_ms,
        play,
        shuffle: queue.shuffle,
        repeat: repeat(queue.repeat),
        mirror,
        deadline,
    }
}

async fn media(
    app: &AppHandle,
    client: &Client,
    r: &Request,
    limit: Option<Instant>,
    mirror: bool,
) -> Result<Command, String> {
    let s = app.state::<AppState>();
    let before = check(&s, client, r, limit.is_some())?;
    let (ids, play, output) = match &r.action {
        Action::Transfer {
            queue,
            play,
            output,
        } => (&queue.ids, *play, output.clone()),
        Action::Transport { control } => match &control.command {
            Transport::Radio { station } => {
                let next = tonearm_core::radio::Next::start(station.clone());
                let rows = blocking(app.clone(), move |state| {
                    crate::radio::local_rows(state, &next)
                })
                .await?;
                check(&s, client, r, limit.is_some())?;
                if rows.is_empty() {
                    return Err("No playable tracks for this station.".into());
                }
                return Ok(Command::Radio {
                    station: station.clone(),
                    queue: playback::to_specs(prepare(app, &rows, true)?),
                });
            }
            Transport::Load { ids, .. } => (ids, true, None),
            Transport::Insert { ids, .. } if ids.len() + before.queue.len() <= MAX_QUEUE => {
                (ids, false, None)
            }
            Transport::Play => {
                #[cfg(target_os = "android")]
                if crate::android::has_queue() {
                    crate::android::prepare()?;
                }
                return Ok(Command::Play);
            }
            c => return transport(c.clone(), &before),
        },
        _ => return Err("Invalid playback request.".into()),
    };
    let ids = ids.clone();
    let c = client.clone();
    let rows = tokio::task::spawn_blocking(move || tracks(&c, &ids))
        .await
        .map_err(|e| e.to_string())??;
    check(&s, client, r, limit.is_some())?;
    if limit.is_some_and(|d| Instant::now() >= d) {
        return Err("Playback request timed out.".into());
    }
    if let Some(id) = output {
        select(app, id).await?;
    }
    if play && s.playback().output() == playback::SILENT {
        return Err("Choose an audio output on the destination first.".into());
    }
    let items = prepare(app, &rows, play)?;
    match &r.action {
        Action::Transfer { queue, .. } => Ok(restore(
            items,
            queue.clone(),
            play,
            mirror,
            limit.unwrap_or_else(|| Instant::now() + Duration::from_secs(12)),
            tonearm_engine::QueueEdit::External,
            None,
        )),
        Action::Transport { control } => match control.command {
            Transport::Load { index, .. } => Ok(Command::Load {
                queue: playback::to_specs(items),
                start: index,
                play: true,
            }),
            Transport::Insert { next, .. } => Ok(Command::Insert {
                at: if next {
                    before.index + 1
                } else {
                    before.queue.len()
                },
                tracks: playback::to_specs(items),
            }),
            _ => Err("Invalid queue.".into()),
        },
        _ => Err("Invalid queue.".into()),
    }
}

async fn prepare_command(
    app: &AppHandle,
    client: &Client,
    r: &Request,
    limit: Option<Instant>,
    mirror: bool,
) -> Result<Option<Command>, String> {
    let s = app.state::<AppState>();
    Ok(match &r.action {
        Action::Observe => None,
        Action::Scene { definition } => {
            if mirror || s.connect.mirroring() {
                return Err("Leave the listening room first.".into());
            }
            crate::scenes::connected(app, definition).await?;
            None
        }
        Action::AdoptRadio { continuation } => {
            if mirror || s.connect.mirroring() {
                return Err("A room follower cannot start a station.".into());
            }
            Some(Command::AdoptRadio(continuation.clone()))
        }
        Action::Align { at_ms, position_ms } => {
            Some(super::clock::align(&s, client, r, limit.is_some(), *at_ms, *position_ms).await?)
        }
        Action::Output { id } => {
            select(app, id.clone()).await?;
            None
        }
        Action::Sound { output, sound } => {
            set_sound(app, output.clone(), sound.clone()).await?;
            None
        }
        _ => Some(media(app, client, r, limit, mirror).await?),
    })
}

pub(super) async fn execute(
    app: &AppHandle,
    client: &Client,
    r: Request,
    limit: Option<Instant>,
    mirror: bool,
) -> Result<(), String> {
    if !r.valid() {
        return Err("Choose tracks from the server library.".into());
    }
    let s = app.state::<AppState>();
    let _serial = s.connect.serial.lock().await;
    check(&s, client, &r, limit.is_some())?;
    let before = s.connect.lock().failures;
    let command = prepare_command(app, client, &r, limit, mirror).await?;
    let mut receiver = s.connect.applied.subscribe();
    let id = s
        .connect
        .next_fence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(c) = command {
        check(&s, client, &r, limit.is_some())?;
        if limit.is_some_and(|d| Instant::now() >= d) {
            return Err("Playback request timed out.".into());
        }
        let player = s.playback();
        if let Action::Transfer {
            output: Some(output),
            ..
        } = &r.action
            && player.output() != output
        {
            return Err("The alarm output changed.".into());
        }
        if mirror {
            let mut live = s.connect.lock();
            let expected = match &r.action {
                Action::Transfer { queue, .. } => Some(queue.ids.clone()),
                Action::Transport { control } => match &control.command {
                    Transport::Insert { ids, next: true } => {
                        let mut queue = live.snapshot.queue.clone();
                        let at = queue.len().min(live.snapshot.index + 1);
                        queue.splice(at..at, ids.iter().copied());
                        Some(queue)
                    }
                    Transport::ClearUpcoming => Some(
                        live.snapshot
                            .queue
                            .iter()
                            .take(live.snapshot.index + 1)
                            .copied()
                            .collect(),
                    ),
                    _ => None,
                },
                _ => None,
            };
            live.mirror.pending = expected.map(|ids| (id, ids));
        }
        if limit.is_some() {
            player.radio_ticket();
            player.send(Command::External(Box::new(c)));
        } else {
            player.send(c);
        }
        player.send(Command::Fence(id));
    } else {
        s.playback().send(Command::Fence(id));
    }
    tokio::time::timeout(Duration::from_secs(12), receiver.wait_for(|v| *v == id))
        .await
        .map_err(|_| "The audio output timed out.")?
        .map_err(|_| "Player stopped.")?;
    let live = s.connect.lock();
    if live.failures != before {
        return Err(live.last_error.clone());
    }
    if matches!(
        r.action,
        Action::Transfer { play: true, .. } | Action::Align { .. }
    ) && live.snapshot.state != State::Playing
    {
        return Err("The destination couldn't start playback.".into());
    }
    Ok(())
}

/// Only called on a natural final boundary. Queue edits or a new timer while
/// a random selection is being fetched cancel that selection.
pub(super) async fn after_queue(
    app: &AppHandle,
    action: EndAction,
    revision: u64,
) -> Result<(), String> {
    let s = app.state::<AppState>();
    let command = match action {
        EndAction::Stop | EndAction::Radio => return Ok(()),
        EndAction::Restart => Command::Jump(0),
        EndAction::ShuffleLibrary => {
            let rows = blocking(app.clone(), |s| s.server.get("tracks/random?limit=100")).await?;
            let rows = rows
                .as_array()
                .filter(|r| !r.is_empty())
                .ok_or("No server music available.")?;
            Command::Load {
                queue: playback::to_specs(prepare(app, rows, true)?),
                start: 0,
                play: true,
            }
        }
    };
    if s.connect.lock().snapshot.revision == revision
        && s.sleep.get().mode == crate::sleep::Mode::Off
        && !s.cast_system.active()
    {
        s.playback().send(command);
    }
    Ok(())
}

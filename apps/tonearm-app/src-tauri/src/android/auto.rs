//! Android Auto JNI. Kotlin runs queries on background workers. Only the
//! final queue commit is serialized with a newer transport request.
use super::{ensure_state, media, state};
use crate::{
    AppState,
    car::{self, Bookmark, Catalog, Selection, Voice},
    playback::PlayerEvent,
};
use jni::{
    EnvUnowned,
    errors::{Result as JniResult, ThrowRuntimeExAndDefault},
    jni_mangle,
    objects::{JObject, JString},
};
use serde_json::{Value, json};
use std::sync::{Mutex, PoisonError};
use tauri::Emitter;

const BOOKMARK: &str = "auto-resume.json";
static REQUEST: Mutex<i64> = Mutex::new(0);

pub(crate) fn invalidate() -> i64 {
    let mut next = REQUEST.lock().unwrap_or_else(PoisonError::into_inner);
    *next = next.wrapping_add(1);
    *next
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn car_ticket<'a>(mut unowned: EnvUnowned<'a>, _bridge: JObject<'a>) -> i64 {
    unowned
        .with_env(|_| -> JniResult<i64> { Ok(invalidate()) })
        .resolve::<ThrowRuntimeExAndDefault>()
}

pub(super) fn forget(s: &AppState) {
    let _ = std::fs::remove_file(s.config_dir.join(BOOKMARK));
}

/// Store a single track, not a second copy of the phone's entire queue.
/// This runs on the event forwarder, outside the real-time output thread.
pub(super) fn checkpoint(event: &PlayerEvent, previous: u64) {
    let Some(s) = state() else {
        return;
    };
    match event {
        PlayerEvent::Position { ms } if ms / 15_000 != previous / 15_000 => {}
        PlayerEvent::Track { .. } | PlayerEvent::State { state: "paused" } => {}
        PlayerEvent::QueueEnded | PlayerEvent::Queue { .. }
            if !media::has_queue() || matches!(event, PlayerEvent::QueueEnded) =>
        {
            forget(s);
            return;
        }
        _ => return,
    }
    if let Some((track, position)) = media::current() {
        let bookmark = Bookmark {
            account: car::profile(&s.server),
            track,
            position,
        };
        let _ = crate::save_json(&s.config_dir.join(BOOKMARK), &bookmark);
    }
}

fn saved(s: &AppState, catalog: &Catalog<'_>) -> Option<Bookmark> {
    let bytes = std::fs::read(s.config_dir.join(BOOKMARK)).ok()?;
    let item: Bookmark = serde_json::from_slice(&bytes).ok()?;
    (item.account == catalog.account && item.track["id"].as_i64().is_some()).then_some(item)
}

fn load(
    s: &AppState,
    catalog: &Catalog<'_>,
    ticket: i64,
    selected: Selection,
) -> Result<(), String> {
    let (queue, history) = crate::connect::queue_rows(&selected.tracks)?;
    let items = crate::openers(s, queue)?;
    let player = s.playback();
    let request = REQUEST.lock().unwrap_or_else(PoisonError::into_inner);
    if *request != ticket || !catalog.current() || s.cast_system.active() {
        return Err("Selection changed.".into());
    }
    if let Some(app) = media::app() {
        let _ = app.emit(
            "player",
            json!({"type":"remember","tracks":selected.tracks}),
        );
    }
    media::remember(items.iter().map(|(track, _)| track), false);
    s.history.remember(history);
    player.load(items, selected.index, true, selected.position);
    Ok(())
}

fn play(
    s: &AppState,
    catalog: &Catalog<'_>,
    ticket: i64,
    op: &str,
    data: &str,
) -> Result<(), String> {
    if s.cast_system.active() {
        return Err("Select this phone as the output in Tonearm.".into());
    }
    let voice: Voice = if op == "voice" {
        serde_json::from_str(data).map_err(|_| "Try another search.")?
    } else {
        Voice::default()
    };
    let selection = if op == "play" && data != "resume" {
        catalog
            .select(data)
            .map_err(|_| "This track is unavailable. Reopen the list or try Offline.")?
    } else if !voice.empty() {
        catalog
            .search(&voice)
            .map_err(|_| "No matching music found.")?
    } else if media::has_queue() {
        let player = s.playback();
        if *REQUEST.lock().unwrap_or_else(PoisonError::into_inner) == ticket {
            player.send(tonearm_engine::Command::Play);
        }
        return Ok(());
    } else if let Some(b) = saved(s, catalog) {
        let position = if b.track["provider"]["live"] == true {
            0
        } else {
            b.position
        };
        Selection {
            tracks: vec![b.track],
            index: 0,
            position,
        }
    } else {
        catalog
            .search(&voice)
            .map_err(|_| "Choose music or set up Tonearm on your phone.")?
    };
    load(s, catalog, ticket, selection)
}

fn request(dir: &str, op: &str, data: &str, ticket: i64) -> Result<Value, String> {
    let s = ensure_state(std::path::Path::new(dir))
        .map_err(|_| "Open Tonearm on your phone to finish setup.")?;
    let catalog = Catalog::new(&s.server, &s.device);
    match op {
        "browse" => {
            let resume = if matches!(data, "recent" | "home") {
                media::current()
                    .map(|(t, _)| t)
                    .or_else(|| saved(s, &catalog).map(|b| b.track))
            } else {
                None
            };
            let items = catalog
                .browse(data, resume.as_ref())
                .map_err(|_| "Music unavailable. Try Offline.")?;
            if !catalog.current() {
                return Err("The account changed.".into());
            }
            Ok(json!({"items":items, "account":catalog.account}))
        }
        "play" | "voice" => {
            play(s, &catalog, ticket, op, data)?;
            Ok(json!({}))
        }
        "queue" => {
            let mut queue = media::car_queue();
            queue["account"] = catalog.account.into();
            Ok(queue)
        }
        "hearts" => {
            // With a cold service there is no WebView to supply favourite IDs.
            if media::app().is_none() {
                let report = catalog.hearts();
                if media::app().is_none() && catalog.current() {
                    s.favourites.replace(report);
                    media::refresh_heart();
                }
            }
            Ok(json!({}))
        }
        _ => Err("Invalid media request.".into()),
    }
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn car_request<'a>(
    mut unowned: EnvUnowned<'a>,
    _bridge: JObject<'a>,
    dir: JString<'a>,
    op: JString<'a>,
    data: JString<'a>,
    ticket: i64,
) -> jni::sys::jstring {
    unowned
        .with_env(|env| -> JniResult<_> {
            let reply = request(
                &dir.try_to_string(env)?,
                &op.try_to_string(env)?,
                &data.try_to_string(env)?,
                ticket,
            )
            .unwrap_or_else(|message| json!({"error":message}));
            Ok(env.new_string(reply.to_string())?.into_raw())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn car_artwork<'a>(
    mut unowned: EnvUnowned<'a>,
    _bridge: JObject<'a>,
    account: JString<'a>,
    id: i64,
) -> jni::sys::jbyteArray {
    unowned
        .with_env(|env| -> JniResult<_> {
            let account = account.try_to_string(env)?;
            let bytes = state()
                .filter(|s| car::profile(&s.server) == account)
                .and_then(|s| {
                    let (bytes, _) = s.artwork(id, Some(160)).ok()?;
                    (car::profile(&s.server) == account).then_some(bytes)
                });
            match bytes {
                Some(data) => Ok(env.byte_array_from_slice(&data)?.into_raw()),
                None => Ok(std::ptr::null_mut()),
            }
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

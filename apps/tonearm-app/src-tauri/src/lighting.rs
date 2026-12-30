//! Native lighting follows this engine and its own direct cast only. Shared
//! receivers are observed by the server even when every controller disconnects.
use crate::{AppState, blocking, playback::PlayerEvent};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tonearm_core::ambient::Mix;
use tonearm_engine::analysis::{Kinds, Visualizer};
use tonearm_lights::{
    Found, Frames, Hub, Levels, Light, Status,
    meter::{Follow, Meter},
};

#[derive(Default, Clone, Copy)]
struct Cursor {
    playing: bool,
    passthrough: bool,
    track: Option<i64>,
    load: u64,
    position: u64,
}

pub(super) struct Lighting {
    pub hub: Hub,
    cursor: Mutex<Cursor>,
    changed: Arc<tokio::sync::Notify>,
}

impl Lighting {
    pub fn new(dir: &Path) -> Self {
        Self {
            hub: Hub::new(dir),
            cursor: Mutex::default(),
            changed: Arc::default(),
        }
    }

    pub fn edit(&self, change: impl FnOnce(&mut [Light])) {
        self.hub.adjust_session(change);
        self.changed.notify_one();
    }
    pub fn event(&self, event: &PlayerEvent) {
        let mut cursor = self.cursor.lock().unwrap_or_else(PoisonError::into_inner);
        match event {
            PlayerEvent::Track { id, .. } => {
                cursor.track = id.parse().ok();
                cursor.load = cursor.load.wrapping_add(1);
                cursor.position = 0;
            }
            PlayerEvent::State { state } => {
                cursor.playing = *state == "playing";
                if *state == "stopped" {
                    cursor.track = None;
                }
            }
            PlayerEvent::Position { ms } => cursor.position = *ms,
            PlayerEvent::SignalPath { path } => {
                use tonearm_core::signal_path::SampleEncoding;
                cursor.passthrough =
                    path.stages
                        .iter()
                        .rev()
                        .find_map(|s| s.output)
                        .is_some_and(|f| {
                            matches!(f.encoding, SampleEncoding::Dsd | SampleEncoding::Dop)
                        });
            }
            PlayerEvent::Stopped { .. } | PlayerEvent::QueueEnded => cursor.playing = false,
            _ => {}
        }
    }
}

#[tauri::command]
pub(super) fn lighting_get(state: tauri::State<'_, AppState>) -> Status {
    state.lighting.hub.status()
}

fn valid_target(target: &str) -> bool {
    matches!(target, "local" | "direct")
        || matches!(target.split_once(':'), Some(("output" | "direct", id)) if !id.trim().is_empty())
}

#[tauri::command]
pub(super) async fn lighting_save(
    app: tauri::AppHandle,
    lights: Vec<Light>,
) -> Result<Status, String> {
    blocking(app, move |s| {
        if !lights.iter().all(|l| valid_target(&l.target)) {
            return Err("Choose an output or direct receiver.".into());
        }
        let status = s
            .lighting
            .hub
            .save_with(lights, |saved| s.scenes.light_defaults(saved))?;
        s.lighting.changed.notify_one();
        Ok(status)
    })
    .await
}

#[tauri::command]
pub(super) async fn lighting_discover(app: tauri::AppHandle) -> Result<Vec<Found>, String> {
    blocking(app, |s| {
        #[cfg(target_os = "android")]
        let _multicast = crate::android::Multicast::acquire()?;
        s.lighting.hub.discover()
    })
    .await
}

/// Ambient sound made on this device or streamed from the server.
fn ambient_mix(s: &AppState, id: i64, meta: &serde_json::Value) -> Option<Mix> {
    if tonearm_core::ambient::is_local(id) {
        return Some(s.device.ambient_preset(id).ok()?.mix);
    }
    let mix = meta.pointer("/provider/ambient").filter(|m| !m.is_null())?;
    serde_json::from_value(mix.clone()).ok()
}

fn artwork(s: &AppState, meta: &serde_json::Value) -> Option<String> {
    let (bytes, _) = s.artwork(meta["artworkId"].as_i64()?, Some(160)).ok()?;
    Some(
        tonearm_library::artwork::inspect(&bytes)
            .ok()?
            .palette?
            .vibrant,
    )
}

fn direct_meter(s: &AppState, id: i64, meta: &serde_json::Value) -> Option<Meter> {
    if let Some(mix) = ambient_mix(s, id, meta) {
        return Meter::ambient(mix);
    }
    let file = meta["fileName"].as_str()?;
    let ext = Path::new(file).extension().and_then(|v| v.to_str());
    if meta["provider"]["live"] == true || ext.is_some_and(|s| s.eq_ignore_ascii_case("radio")) {
        return None;
    }
    let start = meta["startMs"].as_u64().unwrap_or(0);
    if id < 0 {
        let opener = s.device.track(id, file);
        Meter::stream(opener.open().ok()?, opener.extension().as_deref(), start)
    } else {
        Meter::stream(s.server.meter_input(id)?, ext, start)
    }
}

// This runs on the lighting loader thread, never the player or UI thread.
fn open(s: &AppState, id: i64, meter: bool) -> (Option<String>, Option<Meter>) {
    let meta = s
        .server
        .downloads()
        .ok()
        .and_then(|store| store.metadata(id))
        .and_then(|track| serde_json::to_value(track).ok())
        .or_else(|| {
            if id < 0 {
                s.track_metadata(id).ok()
            } else {
                s.server
                    .client()
                    .ok()?
                    .get_json(&format!("tracks/{id}"))
                    .ok()
            }
        })
        .unwrap_or_default();
    // Ambient covers are drawn by the UI, so there is no file to read.
    let color = match ambient_mix(s, id, &meta) {
        Some(mix) => tonearm_core::ambient::look::color(&mix),
        None => artwork(s, &meta),
    };
    (
        color,
        if meter {
            direct_meter(s, id, &meta)
        } else {
            None
        },
    )
}

/// Read each grid once on the lighting loader. No decode, playback retries
/// or change to the server's offline state.
fn beats(s: &AppState, id: i64) -> Option<tonearm_core::smart_fade::Analysis> {
    if tonearm_core::is_provider_id(id) {
        return None;
    }
    let path = format!("tracks/{id}/analysis");
    let mut value = if id < 0 {
        s.device.get(&path).ok()?
    } else if let Some(cached) = s.server.downloads().ok()?.analysis(id) {
        cached
    } else {
        let client = s.server.client().ok()?;
        if client.offline() {
            return None;
        }
        client.get_json(&path).ok()?
    };
    serde_json::from_value(value.get_mut("smartFade")?.take()).ok()
}

type Targets = BTreeMap<String, bool>;

/// One subscription feeds all lamps following the current output, independent
/// of UI visibility or any other visualizer subscriptions.
#[derive(Default)]
struct Local {
    color: Follow,
    subscription: Option<Visualizer>,
    levels: Arc<Mutex<Option<Levels>>>,
}

impl Local {
    fn observe(&mut self, s: &AppState, targets: &Targets, frames: &mut Frames) {
        let cursor = *s
            .lighting
            .cursor
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(id) = cursor.track.filter(|_| cursor.playing) else {
            *self = Self::default();
            return;
        };
        let output = format!("output:{}", s.playback().output());
        let keys = ["local", output.as_str()];
        if !keys.iter().any(|k| targets.contains_key(*k)) {
            *self = Self::default();
            return;
        }
        if !cursor.passthrough && keys.iter().any(|k| targets.get(*k) == Some(&true)) {
            if self.subscription.is_none() {
                let latest = self.levels.clone();
                let kinds = Kinds {
                    glow: true,
                    beats: true,
                    ..Kinds::default()
                };
                self.subscription = Visualizer::start(s.playback().tap(), kinds, 16, move |f| {
                    *latest.lock().unwrap_or_else(PoisonError::into_inner) = f.glow;
                    true
                })
                .ok();
            }
        } else {
            self.subscription = None;
        }
        let state = s.clone();
        let reactive = self.subscription.is_some();
        let levels = self
            .subscription
            .as_ref()
            .and_then(|_| *self.levels.lock().unwrap_or_else(PoisonError::into_inner));
        let frame = self.color.frame(
            id,
            cursor.load,
            reactive,
            cursor.position,
            levels,
            move || {
                let (color, meter) = open(&state, id, false);
                (color, meter, reactive.then(|| beats(&state, id)).flatten())
            },
        );
        for key in keys {
            if targets.contains_key(key) {
                frames.insert(key.to_owned(), frame.clone());
            }
        }
    }
}

async fn direct(s: &AppState, targets: &Targets, follow: &mut Follow, frames: &mut Frames) {
    if targets.keys().any(|t| t.starts_with("direct"))
        && let Some((device, track)) = s.direct.lighting().await
        && track.playing
    {
        let target = format!("direct:{device}");
        let keys = ["direct", target.as_str()];
        if keys.iter().any(|k| targets.contains_key(*k)) {
            let reactive = keys.iter().any(|k| targets.get(*k) == Some(&true));
            let state = s.clone();
            let frame = follow.frame(
                track.track_id,
                track.load,
                reactive,
                track.position_ms,
                None,
                move || {
                    let (color, meter) = open(&state, track.track_id, reactive);
                    let grid = meter.as_ref().and_then(|_| beats(&state, track.track_id));
                    (color, meter, grid)
                },
            );
            for key in keys {
                if targets.contains_key(key) {
                    frames.insert(key.to_owned(), frame.clone());
                }
            }
            return;
        }
    }
    *follow = Follow::default();
}

pub(super) fn start(s: &AppState) {
    let state = Arc::downgrade(&s.0);
    let changed = s.lighting.changed.clone();
    tauri::async_runtime::spawn(async move {
        let mut local = Local::default();
        let mut cast = Follow::default();
        while let Some(s) = state.upgrade().map(AppState) {
            let targets = s.lighting.hub.targets();
            let mut frames = Frames::new();
            local.observe(&s, &targets, &mut frames);
            direct(&s, &targets, &mut cast, &mut frames).await;
            let wait = if frames.is_empty() { 400 } else { 80 };
            s.lighting.hub.publish(frames);
            drop(s);
            if targets.is_empty() {
                changed.notified().await;
            } else {
                let _ = tokio::time::timeout(Duration::from_millis(wait), changed.notified()).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_own_outputs_and_direct_receivers_are_app_targets() {
        for target in ["local", "output:usb:1", "direct", "direct:cast:tv"] {
            assert!(valid_target(target));
        }
        for target in ["receiver:1", "direct:", "connect:laptop", "output: "] {
            assert!(!valid_target(target));
        }
    }

    #[test]
    fn timer_and_end_of_queue_release_the_light() {
        let dir = tempfile::tempdir().unwrap();
        let light = Lighting::new(dir.path());
        light.event(&PlayerEvent::Track {
            id: "-7".into(),
            index: 0,
        });
        light.event(&PlayerEvent::State { state: "playing" });
        light.event(&PlayerEvent::Position { ms: 3021 });
        let current = || *light.cursor.lock().unwrap();
        assert_eq!(current().track, Some(-7));
        assert_eq!(current().position, 3021);
        assert!(current().playing);
        light.event(&PlayerEvent::Stopped {
            reason: "stopPoint",
        });
        assert!(!current().playing);
        light.event(&PlayerEvent::State { state: "playing" });
        light.event(&PlayerEvent::QueueEnded);
        assert!(!current().playing);
    }
}

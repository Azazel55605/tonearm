//! Tonearm app shell.
//!
//! Hosts the shared web UI. The Rust side owns the server connection (and its
//! token), the audio engine and the output device; the UI calls commands and
//! listens to `player` events. Artwork is served to the webview through the
//! `art:` URL scheme so image requests carry the session without exposing it.
//! Android uses scoped unsafe code for the engine-owned JNI buffer and the single
//! ownership transfer of a detached storage-provider file descriptor.

// Tauri commands receive `State`, `AppHandle` and arguments by value.
#![allow(clippy::needless_pass_by_value)]

mod ambient;
#[cfg(target_os = "android")]
mod android;
#[cfg(any(test, target_os = "android"))]
mod android_pcm;
#[cfg(any(test, target_os = "android"))]
mod car;
mod casting;
mod casting_system;
mod connect;
#[cfg(any(target_os = "linux", windows))]
mod desktop;
#[cfg(any(target_os = "linux", windows))]
mod desktop_audio;
mod device;
mod diagnostics;
#[cfg(desktop)]
mod discord;
mod downloads;
mod favourites;
mod history;
mod lighting;
mod links;
#[cfg(target_os = "linux")]
mod mpris;
mod music_cards;
mod personal;
mod playback;
mod radio;
#[cfg(any(test, target_os = "android"))]
mod reconnect;
mod scenes;
mod sendspin;
mod server;
mod sleep;
mod sound;
mod stream_cache;
#[cfg(any(test, target_os = "android"))]
mod tv;
mod updates;
mod visualizer;
mod volume;
mod weather;
mod weather_live;
#[cfg(any(test, target_os = "android"))]
mod widget_signal;

use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, SignalPath, Stage, StageKind, StageStatus,
};
use tonearm_engine::{AudioOutput, MemoryOutput, OutputRequest, Samples};

/// Facts about the running build, shown on the Diagnostics screen.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    os: &'static str,
    arch: &'static str,
    family: &'static str,
    mobile: bool,
    television: bool,
    debug: bool,
}

#[tauri::command]
fn app_info(app: tauri::AppHandle) -> AppInfo {
    // The shared Cargo package has one version. Tauri merges the version
    // for the active platform into the bundled package information.
    build_info(app.package_info().version.to_string())
}

fn build_info(version: String) -> AppInfo {
    AppInfo {
        version,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        family: std::env::consts::FAMILY,
        mobile: cfg!(mobile),
        television: television(),
        debug: cfg!(debug_assertions),
    }
}

fn television() -> bool {
    #[cfg(target_os = "android")]
    return android::television();
    #[cfg(not(target_os = "android"))]
    false
}

fn main_document(
    mut main: tauri::utils::config::WindowConfig,
    tv: bool,
) -> tauri::utils::config::WindowConfig {
    if tv {
        main.url = tauri::WebviewUrl::App("tv.html".into());
    }
    main
}

/// Builds a Signal Path in Rust by pushing a test signal through the
/// engine's in-memory output, so the UI can render a report that really
/// came from the engine crates.
#[tauri::command]
fn engine_self_test() -> Result<SignalPath, String> {
    let format = AudioFormat {
        sample_rate: 96_000,
        bit_depth: 24,
        channels: 2,
        encoding: SampleEncoding::PcmInt,
    };
    let mut output = MemoryOutput::new();
    let mut session = output
        .open(OutputRequest {
            format,
            exclusive: true,
        })
        .map_err(|e| e.to_string())?;
    let input: Vec<i32> = (0..4096).map(|i| (i * 7919) % (1 << 23)).collect();
    session
        .write(Samples::Int(&input))
        .map_err(|e| e.to_string())?;
    let identical = output.log().int == input;

    let mut source = Stage::new(
        StageKind::Source,
        StageStatus::BitPerfect,
        "Generated test signal",
    );
    source.output = Some(format);
    let mut output = session.signal_path_stage();
    if !identical {
        output.status = StageStatus::Problem;
        output
            .notes
            .push("Samples changed on the way through the engine.".into());
    }
    Ok(SignalPath {
        stages: vec![source, output],
    })
}

/// The car service can start the engine before the activity. Tauri adopts
/// that same process-wide state when the phone UI is opened.
#[derive(Clone)]
struct AppState(Arc<AppData>);

impl std::ops::Deref for AppState {
    type Target = AppData;
    fn deref(&self) -> &AppData {
        &self.0
    }
}

struct AppData {
    #[cfg(target_os = "android")]
    tv: tv::Browser,
    #[cfg(target_os = "android")]
    tv_art: tv::art::Thumbnails,
    #[cfg(any(target_os = "linux", windows))]
    desktop: Mutex<desktop_audio::DesktopAudio>,
    device: Arc<device::Library>,
    direct: casting::Direct,
    cast_system: casting_system::System,
    connect: connect::Connect,
    sendspin: sendspin::Receiver,
    diagnostics: diagnostics::State,
    visualizer: visualizer::State,
    favourites: favourites::Favourites,
    history: history::History,
    #[cfg(desktop)]
    discord: discord::Presence,
    alerts: personal::Alerts,
    lighting: lighting::Lighting,
    sleep: Arc<sleep::Sleep>,
    server: server::Server,
    playback: Mutex<playback::Playback>,
    volume: volume::AppVolume,
    scenes: scenes::Scenes,
    config_dir: std::path::PathBuf,
    sound_notice: Mutex<Option<String>>,
    ambient: Mutex<()>,
    weather: weather::Weather,
}

/// Atomically replaces a JSON file using a private temporary file in the same directory.
fn save_json(path: &std::path::Path, value: &impl Serialize) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing storage directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    {
        // Large folder manifests otherwise issue a syscall per JSON token.
        let mut writer = std::io::BufWriter::new(&mut tmp);
        serde_json::to_writer(&mut writer, value).map_err(|e| e.to_string())?;
        std::io::Write::flush(&mut writer).map_err(|e| e.to_string())?;
    }
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

impl AppState {
    fn track_metadata(&self, id: i64) -> Result<serde_json::Value, String> {
        let path = format!("tracks/{id}");
        if id < 0 {
            self.device.get(&path).map_err(|e| e.to_string())
        } else {
            self.server.get(&path)
        }
    }

    fn artwork(&self, id: i64, size: Option<u32>) -> Result<(Vec<u8>, Option<String>), String> {
        let fetch = || {
            if id < 0 {
                self.device.artwork(id, size)
            } else {
                self.server.artwork(id, size)
            }
        };
        #[cfg(target_os = "android")]
        // The car provider also requests small, account-scoped thumbnails.
        if (television() || size == Some(160))
            && let Some(size @ 1..=384) = size
        {
            return self.tv_art.load(id, size, fetch);
        }
        fetch()
    }

    fn playback(&self) -> std::sync::MutexGuard<'_, playback::Playback> {
        self.playback.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[tauri::command]
fn server_status(state: tauri::State<'_, AppState>) -> Option<server::ServerInfo> {
    state.server.info()
}

/// Runs blocking network work off the async runtime's threads.
async fn blocking<T: Send + 'static>(
    app: tauri::AppHandle,
    f: impl FnOnce(&AppState) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn server_connect(
    app: tauri::AppHandle,
    url: String,
    username: String,
    password: String,
    check_certificate: bool,
) -> Result<server::ServerInfo, String> {
    let state = app.state::<AppState>();
    let _guard = scenes::leaving(&app, &state).await;
    let result = blocking(app.clone(), move |s| {
        let info = s
            .server
            .connect(&url, &username, &password, check_certificate)?;
        s.weather.clear();
        s.sendspin.disable()?;
        #[cfg(target_os = "android")]
        {
            s.tv.clear();
            s.tv_art.clear();
        }
        s.connect.reset(&s.server);
        s.diagnostics.reset();
        s.playback().send(tonearm_engine::Command::LeaveMirror);
        s.playback().send(tonearm_engine::Command::StopRadio);
        s.playback().send(s.connect.radio_default());
        s.history.connected(&s.server);
        Ok(info)
    })
    .await;
    scenes::edited(&app);
    result
}

#[tauri::command]
async fn server_disconnect(app: tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guard = scenes::leaving(&app, &state).await;
    app.state::<AppState>().cast_system.clear();
    sleep::sync_stop_point(&app.state::<AppState>());
    app.state::<AppState>().direct.clear().await;
    let result = blocking(app.clone(), |s| {
        #[cfg(target_os = "android")]
        {
            s.tv.clear();
            s.tv_art.clear();
            s.playback().load(Vec::new(), 0, false, 0);
            android::reset();
        }
        s.playback().send(tonearm_engine::Command::Stop);
        let _ = s.server.report(None);
        s.sendspin.disable()?;
        s.weather.clear();
        s.server.disconnect();
        #[cfg(target_os = "android")]
        {
            // A second invalidation covers requests started during logout.
            s.tv.clear();
            s.tv_art.clear();
        }
        s.connect.reset(&s.server);
        s.diagnostics.reset();
        s.playback().send(tonearm_engine::Command::LeaveMirror);
        s.playback().send(tonearm_engine::Command::StopRadio);
        s.playback().send(s.connect.radio_default());
        s.history.connected(&s.server);
        Ok(())
    })
    .await;
    scenes::edited(&app);
    result
}

#[tauri::command]
async fn album_material(
    app: tauri::AppHandle,
    album_id: i64,
    id: String,
) -> Result<tauri::ipc::Response, String> {
    if album_id == 0 || !tonearm_library::materials::valid_key(&id) {
        return Err("Invalid album material.".into());
    }
    blocking(app, move |s| {
        if album_id < 0 {
            s.device.material(album_id, &id).map_err(|e| e.to_string())
        } else {
            s.server.material(album_id, &id)
        }
    })
    .await
    .map(tauri::ipc::Response::new)
}

#[tauri::command]
async fn downloads_state(
    app: tauri::AppHandle,
    account: String,
) -> Result<serde_json::Value, String> {
    blocking(app, move |s| s.server.downloads()?.snapshot(&account)).await
}
#[tauri::command]
async fn downloads_action(
    app: tauri::AppHandle,
    account: String,
    action: downloads::Action,
) -> Result<(), String> {
    blocking(app, move |s| s.server.downloads()?.apply(&account, action)).await
}
#[tauri::command]
async fn downloads_preview_dynamic(
    app: tauri::AppHandle,
    account: String,
    policy: Option<downloads::Policy>,
) -> Result<serde_json::Value, String> {
    blocking(app, move |s| {
        s.server
            .downloads()?
            .preview_dynamic(&account, policy.as_ref())
    })
    .await
}
#[tauri::command]
async fn downloads_sync(app: tauri::AppHandle, account: String, force: bool) -> Result<(), String> {
    blocking(app, move |s| s.server.downloads()?.sync(&account, force)).await
}
#[tauri::command]
async fn downloads_library(
    app: tauri::AppHandle,
    account: String,
) -> Result<Vec<downloads::Track>, String> {
    blocking(app, move |s| s.server.downloads()?.library(&account)).await
}
#[tauri::command]
async fn downloads_tracks(
    app: tauri::AppHandle,
    account: String,
    key: String,
) -> Result<Vec<downloads::Track>, String> {
    blocking(app, move |s| s.server.downloads()?.tracks(&account, &key)).await
}

/// Reads the server API (`albums`, `albums/12`, `search?q=…`, …).
#[tauri::command]
async fn api_get(app: tauri::AppHandle, path: String) -> Result<serde_json::Value, String> {
    blocking(app, move |s| s.server.get(&path)).await
}

#[tauri::command]
async fn api_send(
    app: tauri::AppHandle,
    method: String,
    path: String,
    mut body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    blocking(app, move |s| {
        if path == "rooms"
            && method == "POST"
            && let Some(serde_json::Value::Object(create)) = &mut body
        {
            create.insert("pauseHistory".into(), s.history.paused().into());
        }
        s.server.send(&method, &path, body.as_ref())
    })
    .await
}

/// Reports playback to the server (best effort; failures are only logged).
#[tauri::command]
async fn report_playback(
    app: tauri::AppHandle,
    report: Option<serde_json::Value>,
) -> Result<Option<String>, String> {
    blocking(app, move |s| s.server.report(report)).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Outputs {
    #[cfg(target_os = "android")]
    sound_keys: Vec<String>,
    #[cfg(any(target_os = "linux", windows))]
    #[serde(rename = "maxRate")]
    max_rate: u32,
    devices: Vec<playback::OutputDevice>,
    selected: String,
}

#[tauri::command]
fn output_devices(state: tauri::State<'_, AppState>) -> Outputs {
    #[cfg(any(target_os = "linux", windows))]
    let desktop = state.desktop.lock().unwrap_or_else(PoisonError::into_inner);
    let player = state.playback();
    let selected = player.output().to_owned();
    #[cfg(target_os = "android")]
    let sound_keys = player.sound_keys().to_vec();
    drop(player);
    Outputs {
        #[cfg(target_os = "android")]
        sound_keys,
        #[cfg(any(target_os = "linux", windows))]
        devices: desktop.list.clone(),
        #[cfg(any(target_os = "linux", windows))]
        max_rate: desktop.limit(&selected),
        #[cfg(not(any(target_os = "linux", windows)))]
        devices: playback::devices(),
        selected,
    }
}

/// Switches the local output and restores the current queue and transport state.
#[tauri::command]
async fn output_select(app: tauri::AppHandle, id: String) -> Result<(), String> {
    blocking(app.clone(), move |state| {
        #[cfg(target_os = "android")]
        if id.starts_with("usb-host:") {
            android::authorize_usb(&id)?;
        }
        #[cfg(any(target_os = "linux", windows))]
        let mut desktop = state.desktop.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(any(target_os = "linux", windows))]
        desktop.configure(&id, None)?;
        let mut player = state.playback();
        #[cfg(target_os = "android")]
        {
            android::select_output(&id, true)?;
            player.cancel_resume();
        }
        if player.output() != id {
            #[cfg(any(target_os = "linux", windows))]
            desktop_audio::switch(&app, &mut player, &desktop, &id);
            #[cfg(not(any(target_os = "linux", windows)))]
            switch_output(&app, &mut player, &id);
        }
        let _ = std::fs::write(state.config_dir.join("output.txt"), &id);
        #[cfg(target_os = "android")]
        android::refresh_outputs();
        Ok(())
    })
    .await
}

#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
async fn desktop_output_limit(app: tauri::AppHandle, id: String, rate: u32) -> Result<(), String> {
    blocking(app.clone(), move |s| {
        let mut desk = s.desktop.lock().unwrap_or_else(PoisonError::into_inner);
        desk.configure(&id, Some(rate))?;
        let mut p = s.playback();
        if p.output() == id {
            desktop_audio::switch(&app, &mut p, &desk, &id);
        }
        let _ = app.emit("desktop-outputs", ());
        Ok(())
    })
    .await
}

#[cfg(not(any(target_os = "linux", windows)))]
fn switch_output(app: &tauri::AppHandle, player: &mut playback::Playback, id: &str) {
    #[cfg(target_os = "android")]
    android::output(id);
    app.state::<AppState>()
        .server
        .trace()
        .record(tonearm_core::diagnostics::Metric::Route, 0);
    let _ = app.emit("player", playback::PlayerEvent::Output { id: id.into() });
    player.set_output(id);
}

#[tauri::command]
fn player_load(
    state: tauri::State<'_, AppState>,
    queue: Vec<playback::QueueTrack>,
    start: usize,
    play: Option<bool>,
    position_ms: Option<u64>,
) -> Result<(), String> {
    let items = openers(&state, queue)?;
    if play.unwrap_or(true) {
        state.sendspin.disable()?;
    }
    #[cfg(target_os = "android")]
    {
        android::cancel_car();
        if play.unwrap_or(true) && !items.is_empty() {
            android::prepare()?;
        }
        android::remember(items.iter().map(|(track, _)| track), true);
    }
    state
        .playback()
        .load(items, start, play.unwrap_or(true), position_ms.unwrap_or(0));
    Ok(())
}

fn openers(
    state: &AppState,
    queue: Vec<playback::QueueTrack>,
) -> Result<Vec<playback::QueueItem>, String> {
    use tonearm_engine::TrackSource;
    let mut items = Vec::with_capacity(queue.len());
    for t in queue {
        let source = if tonearm_core::ambient::is_local(t.id) {
            let preset = state
                .device
                .ambient_preset(t.id)
                .map_err(|e| e.to_string())?;
            TrackSource::Ambient(Box::new(preset.mix))
        } else if t.id < 0 {
            TrackSource::Stream(state.device.track(t.id, &t.file_name))
        } else {
            TrackSource::Stream(Arc::new(state.server.track(t.id, &t.file_name)?))
        };
        items.push((t, source));
    }
    Ok(items)
}

/// Puts tracks into the queue before position `at` ("play next" or "add to queue").
#[tauri::command]
fn player_insert(
    state: tauri::State<'_, AppState>,
    queue: Vec<playback::QueueTrack>,
    at: usize,
) -> Result<(), String> {
    let items = openers(&state, queue)?;
    #[cfg(target_os = "android")]
    android::remember(items.iter().map(|(track, _)| track), false);
    state.playback().insert(at, items);
    Ok(())
}

/// Edits the queue: `remove` (index), `move` (from, to), `jump` (index) or
/// `clearUpcoming`.
#[tauri::command]
fn player_queue(
    state: tauri::State<'_, AppState>,
    action: String,
    index: Option<usize>,
    to: Option<usize>,
) -> Result<(), String> {
    let p = state.playback();
    match (action.as_str(), index, to) {
        ("remove", Some(i), _) => p.send(tonearm_engine::Command::Remove(i)),
        ("move", Some(from), Some(to)) => p.send(tonearm_engine::Command::Move { from, to }),
        ("jump", Some(i), _) => p.send(tonearm_engine::Command::Jump(i)),
        ("clearUpcoming", _, _) => p.send(tonearm_engine::Command::ClearUpcoming),
        _ => return Err(format!("unknown queue action {action:?}")),
    }
    Ok(())
}

/// `play`, `pause`, `next`, `previous` or `stop`.
#[tauri::command]
fn player_command(state: tauri::State<'_, AppState>, command: String) -> Result<(), String> {
    use tonearm_engine::Command;
    if command == "play" {
        state.sendspin.disable()?;
    }
    let c = match command.as_str() {
        "play" => Command::Play,
        "pause" => Command::Pause,
        "next" => Command::Next,
        "previous" => Command::Previous,
        "stop" => Command::Stop,
        other => return Err(format!("unknown player command {other:?}")),
    };
    #[cfg(target_os = "android")]
    android::cancel_car();
    #[cfg(target_os = "android")]
    if c == Command::Play && android::has_queue() {
        android::prepare()?;
    }
    state.playback().send(c);
    Ok(())
}

/// Shuffle on or off, and repeat `off`, `all` or `one`.
#[tauri::command]
fn player_modes(
    state: tauri::State<'_, AppState>,
    shuffle: Option<bool>,
    repeat: Option<String>,
) -> Result<(), String> {
    let repeat = match repeat.as_deref() {
        None => None,
        Some("off") => Some(tonearm_engine::Repeat::Off),
        Some("all") => Some(tonearm_engine::Repeat::All),
        Some("one") => Some(tonearm_engine::Repeat::One),
        Some(other) => return Err(format!("unknown repeat mode {other:?}")),
    };
    state.playback().modes(shuffle, repeat);
    Ok(())
}

#[tauri::command]
fn player_seek(state: tauri::State<'_, AppState>, ms: u64) {
    #[cfg(target_os = "android")]
    android::tv_seeking();
    state.playback().send(tonearm_engine::Command::Seek(ms));
}

#[tauri::command]
fn passage_get(state: tauri::State<'_, AppState>) -> Option<playback::Passage> {
    state
        .playback()
        .passage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

#[tauri::command]
fn passage_set(
    state: tauri::State<'_, AppState>,
    track: i64,
    range: Option<(u64, u64)>,
) -> Result<(), String> {
    if range.is_some_and(|(a, b)| b.saturating_sub(a) < 100) {
        return Err("Choose a passage of at least 100 ms.".into());
    }
    state.playback().send(tonearm_engine::Command::Passage {
        id: track.to_string(),
        range,
    });
    Ok(())
}

fn start_playback(
    ui: impl Fn() -> Option<tauri::AppHandle> + Send + 'static,
    output: &str,
) -> playback::Playback {
    #[cfg(target_os = "android")]
    android::output(output);
    playback::Playback::start(output, move |e| {
        let handle = ui();
        if let playback::PlayerEvent::Passage(value) = &e {
            if let Some(app) = handle {
                let _ = app.emit("passage", value);
            }
            return;
        }
        #[cfg(target_os = "android")]
        let state = android::state();
        #[cfg(not(target_os = "android"))]
        let managed = handle.as_ref().and_then(Manager::try_state::<AppState>);
        #[cfg(not(target_os = "android"))]
        let state = managed.as_deref();
        if let Some(s) = state {
            if matches!(e, playback::PlayerEvent::State { state: "playing" })
                && s.sendspin.enabled()
            {
                let _ = s.sendspin.disable();
            }
            #[cfg(target_os = "android")]
            if matches!(
                e,
                playback::PlayerEvent::Diagnostic {
                    metric: tonearm_core::diagnostics::Metric::Disconnected,
                    ..
                }
            ) {
                android::device_lost(s);
            }
            s.diagnostics.observe(&s.server.trace(), &e);
            connect::engine_event(handle.as_ref(), s, &e);
            if matches!(
                e,
                playback::PlayerEvent::Fence(_)
                    | playback::PlayerEvent::TrackEnded
                    | playback::PlayerEvent::Diagnostic { .. }
                    | playback::PlayerEvent::Continuation(_)
                    | playback::PlayerEvent::Edited { .. }
            ) {
                return;
            }
            history::engine_event(s, &e);
            s.lighting.event(&e);
            s.weather.live.event(&e);
            if let Some(app) = &handle {
                sleep::engine_event(app, s, &e);
            }
        }
        #[cfg(target_os = "android")]
        if android::event(&e) {
            return;
        }
        #[cfg(target_os = "linux")]
        if !state.is_some_and(|s| s.cast_system.active()) {
            mpris::event(&e);
        }
        if let Some(app) = handle {
            let _ = app.emit("player", e);
        }
    })
}

/// Track details for the desktop's media controls (MPRIS on Linux; Android
/// keeps its own media session).
#[tauri::command]
async fn media_metadata(
    app: tauri::AppHandle,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    artwork_id: Option<i64>,
) -> Result<(), String> {
    #[cfg(any(target_os = "linux", windows))]
    desktop::metadata(&app, &title, &artist);
    #[cfg(target_os = "linux")]
    tauri::async_runtime::spawn_blocking(move || {
        mpris::metadata(&app, title, artist, album, duration_ms, artwork_id);
    })
    .await
    .map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let _ = (app, title, artist, album, duration_ms, artwork_id);
    Ok(())
}

#[cfg(target_os = "android")]
#[tauri::command]
fn android_player_snapshot() -> Option<serde_json::Value> {
    android::snapshot()
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn headphone_resume_get(
    app: tauri::AppHandle,
    id: String,
) -> Result<serde_json::Value, String> {
    blocking(app,move|s|{
        let keys=android::sound_keys(&id);
        let key=reconnect::identity(&keys);
        Ok(serde_json::json!({"available":key.is_some(),"enabled":key.is_some_and(|k|s.playback().resume_enabled(k))}))
    }).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn headphone_resume_set(
    app: tauri::AppHandle,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    blocking(app, move |s| {
        let keys = android::sound_keys(&id);
        let key = reconnect::identity(&keys)
            .ok_or("Connect a uniquely identified Bluetooth or USB device first.")?;
        s.playback().set_resume(&s.config_dir, key, enabled)
    })
    .await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_audio_settings(
    app: tauri::AppHandle,
    id: String,
) -> Result<serde_json::Value, String> {
    blocking(app, move |_| android::settings(&id)).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_configure_audio(
    app: tauri::AppHandle,
    id: String,
    mode: String,
    max_rate: i32,
) -> Result<serde_json::Value, String> {
    blocking(app.clone(), move |state| {
        let mut player = state.playback();
        if android::configure(&id, &mode, max_rate)?
            && player.output() == id
            && !state.cast_system.active()
        {
            switch_output(&app, &mut player, &id);
        }
        android::settings(&id)
    })
    .await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_bluetooth_settings(
    app: tauri::AppHandle,
    id: String,
) -> Result<serde_json::Value, String> {
    blocking(app, move |_| android::bluetooth_settings(&id)).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_bluetooth_configure(
    app: tauri::AppHandle,
    id: String,
    policy: String,
) -> Result<serde_json::Value, String> {
    blocking(app.clone(), move |state| {
        android::configure_bluetooth(&id, &policy)?;
        let mut player = state.playback();
        if player.output() == id && !state.cast_system.active() {
            switch_output(&app, &mut player, &id);
        }
        android::bluetooth_settings(&id)
    })
    .await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_audio_diagnostics(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    blocking(app, |state| {
        android::diagnostics(state.cast_system.active())
    })
    .await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_tile(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    blocking(app, |_| android::tile_state()).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_appearance(light: bool, immersive: bool) -> Result<(), String> {
    android::appearance(light, immersive)
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_add_tile(app: tauri::AppHandle) -> Result<(), String> {
    blocking(app, |_| android::add_tile()).await
}

#[cfg(target_os = "android")]
#[tauri::command]
fn android_copy_audio_report(report: String) -> Result<(), String> {
    android::copy_audio_report(&report)
}

/// Parses `art:` URLs: `art://localhost/<id>/<size>` (or `http://art.localhost/…`
/// on Windows and Android), with the path possibly percent-encoded.
fn parse_art_path(path: &str) -> Option<(i64, Option<u32>)> {
    let decoded = path.replace("%2F", "/").replace("%2f", "/");
    let mut parts = decoded.trim_start_matches('/').split('/');
    let id = parts.next()?.parse().ok()?;
    let size = parts.next().and_then(|s| s.parse().ok());
    Some((id, size))
}

fn art_response(
    app: &tauri::AppHandle,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let builder = tauri::http::Response::builder();
    let Some((id, size)) = parse_art_path(request.uri().path()) else {
        return builder.status(400).body(Vec::new()).expect("response");
    };
    match app.state::<AppState>().artwork(id, size) {
        Ok((bytes, mime)) => builder
            .header("Content-Type", mime.unwrap_or_else(|| "image/jpeg".into()))
            .header(
                "Cache-Control",
                if id < 0 {
                    "private, max-age=31536000, immutable"
                } else if television() {
                    // TV server thumbnails live in the account-scoped Rust
                    // cache. The same numeric id can change across sign-ins.
                    "private, no-store"
                } else {
                    "max-age=86400"
                },
            )
            // The palette is read from a canvas, which needs a CORS-enabled image;
            // without this every cover falls back to the default colours.
            .header("Access-Control-Allow-Origin", "*")
            .body(bytes)
            .expect("response"),
        Err(_) => builder.status(404).body(Vec::new()).expect("response"),
    }
}

/// Asks `WebKitGTK` to composite on the GPU at all times: the glass blur,
/// ambient light and transitions are far smoother than with software or
/// on-demand compositing.
#[cfg(target_os = "linux")]
fn tune_webview(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| {
        use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};
        let view = webview.inner();
        view.connect_context_menu(|_, _, _, _| true);
        view.connect_zoom_level_notify(|view| {
            if (view.zoom_level() - 1.0).abs() > f64::EPSILON {
                view.set_zoom_level(1.0);
            }
        });
        if let Some(settings) = view.settings() {
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
        }
    });
}

#[cfg(windows)]
fn tune_webview(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| {
        // SAFETY: Tauri supplies a live WebView2 controller on its owning UI thread.
        #[allow(unsafe_code)]
        unsafe {
            if let Ok(settings) = webview
                .controller()
                .CoreWebView2()
                .and_then(|view| view.Settings())
            {
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
            }
        }
    });
}

#[cfg(not(any(target_os = "linux", windows)))]
fn tune_webview(_window: &tauri::WebviewWindow) {}

fn main_window(
    app: &tauri::AppHandle,
) -> Result<tauri::WebviewWindowBuilder<'_, tauri::Wry, tauri::AppHandle>, Box<dyn std::error::Error>>
{
    // Tauri auto-creates windows before setup. On Android the webview can
    // call server_status while the device library is still opening. Keep
    // create=false in tauri.conf.json and start the UI only after manage.
    let main = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .ok_or("Missing main window configuration")?;
    let main = main_document(main.clone(), television());
    Ok(tauri::WebviewWindowBuilder::from_config(app, &main)?)
}

#[cfg(target_os = "android")]
fn android_lifecycle(app: &tauri::AppHandle, event: tauri::RunEvent) {
    match event {
        tauri::RunEvent::Exit => {
            let s = app.state::<AppState>();
            connect::sessions::flush(&s);
            s.lighting.hub.shutdown();
        }
        // The last Activity is not the lifetime of the media service. Let
        // Android reclaim the process when it's no longer in use.
        tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } => {
            let state = app.state::<AppState>();
            state.visualizer.close(&label);
            android::tv_reload();
            state.tv.clear();
        }
        // Reattach just the UI to the new Activity. Running setup again
        // would duplicate the player, network workers and device callbacks.
        tauri::RunEvent::ActivityRequested { activity_id, .. } => {
            if let Err(error) =
                main_window(app).and_then(|builder| Ok(builder.activity_id(activity_id).build()?))
            {
                eprintln!("Could not reattach the Tonearm window: {error}");
            }
        }
        _ => {}
    }
}

fn build_state(
    config_dir: std::path::PathBuf,
    data_dir: &std::path::Path,
    ui: impl Fn() -> Option<tauri::AppHandle> + Send + Sync + Clone + 'static,
) -> std::io::Result<AppState> {
    std::fs::create_dir_all(&config_dir)?;
    let output = std::fs::read_to_string(config_dir.join("output.txt"))
        .ok()
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(playback::default_device);
    #[cfg(target_os = "android")]
    let output = {
        if output.trim() == playback::SILENT {
            playback::SILENT.into()
        } else {
            playback::default_device()
        }
    };
    let (sound_store, sound_notice) = sound::load(&config_dir);
    let mut playback = start_playback(ui.clone(), output.trim());
    #[cfg(target_os = "android")]
    playback.load_resume(&config_dir);
    let measure_device = sound_store.normalization.enabled();
    playback.set_sound(sound_store);
    let volume = volume::AppVolume::start(&config_dir, &playback);
    #[cfg(any(target_os = "linux", windows))]
    let (desktop, playback) = {
        let desktop = desktop_audio::DesktopAudio::load(&config_dir, output.trim());
        if desktop.limit(output.trim()) != 0 {
            playback.set_desktop_output(output.trim(), desktop.limit(output.trim()));
        }
        (Mutex::new(desktop), playback)
    };
    let notify = ui.clone();
    let server = server::Server::with_downloads(
        &config_dir,
        data_dir.join("downloads"),
        Arc::new(move |account, progress| {
            let Some(handle) = notify() else { return };
            if let Some(p) = progress {
                let _ = handle.emit(
                    "download-progress",
                    serde_json::json!({"account":account,"partial":p}),
                );
            } else {
                let _ = handle.emit("downloads-changed", account);
            }
        }),
    );
    let radio_ui = ui.clone();
    let device = device::Library::open(&data_dir.join("device-music"), move || {
        if let Some(handle) = ui() {
            let _ = handle.emit("local-library-changed", ());
        }
    })
    .map_err(std::io::Error::other)?;
    device.set_measurement(measure_device);
    device.resume_measurement();
    let history = history::History::load(&config_dir);
    history.connected(&server);
    let state = AppState(Arc::new(AppData {
        #[cfg(target_os = "android")]
        tv: tv::Browser::default(),
        #[cfg(target_os = "android")]
        tv_art: tv::art::Thumbnails::default(),
        sendspin: sendspin::Receiver::load(&config_dir),
        connect: connect::Connect::new(&config_dir, &server),
        history,
        #[cfg(desktop)]
        discord: discord::Presence::load(&config_dir),
        sleep: Arc::default(),
        favourites: favourites::Favourites::default(),
        device,
        #[cfg(any(target_os = "linux", windows))]
        desktop,
        direct: casting::Direct::default(),
        cast_system: casting_system::System::default(),
        diagnostics: diagnostics::State::default(),
        visualizer: visualizer::State::default(),
        lighting: lighting::Lighting::new(&config_dir),
        alerts: personal::Alerts::load(&config_dir),
        server,
        playback: Mutex::new(playback),
        volume,
        scenes: scenes::Scenes::default(),
        sound_notice: Mutex::new(sound_notice),
        ambient: Mutex::new(()),
        weather: weather::Weather::default(),
        config_dir,
    }));
    radio::install(&state, radio_ui);
    tauri::async_runtime::spawn(connect::sessions::persist(state.clone()));
    lighting::start(&state);
    tauri::async_runtime::spawn(history::upload(state.clone()));
    #[cfg(desktop)]
    tauri::async_runtime::spawn(discord::run(state.clone()));
    tauri::async_runtime::spawn(personal::poll(state.clone()));
    Ok(state)
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    mpris::start(app.handle());
    #[cfg(not(target_os = "android"))]
    let state = {
        let handle = app.handle().clone();
        build_state(
            app.path().app_config_dir()?,
            &app.path().app_local_data_dir()?,
            move || Some(handle.clone()),
        )?
    };
    #[cfg(target_os = "android")]
    let state = android::ensure_state(&app.path().app_config_dir()?)?.clone();
    app.manage(state);
    #[cfg(target_os = "android")]
    android::initialize(app.handle());

    tune_webview(&main_window(app.handle())?.build()?);

    tauri::async_runtime::spawn(sendspin::serve(app.handle().clone()));
    tauri::async_runtime::spawn(connect::serve(app.handle().clone()));
    tauri::async_runtime::spawn(connect::save_resume(app.handle().clone()));
    tauri::async_runtime::spawn(history::record_direct(app.handle().clone()));
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    app.state::<AppState>()
        .device
        .rescan_saved()
        .map_err(std::io::Error::other)?;
    #[cfg(target_os = "android")]
    {
        let previous =
            std::fs::read_to_string(app.state::<AppState>().config_dir.join("output.txt"))
                .unwrap_or_default();
        android::start_routing(previous.trim());
    }
    #[cfg(any(target_os = "linux", windows))]
    {
        desktop_audio::watch(app.handle().clone());
        desktop::init(app.handle())?;
    }
    scenes::start(app.handle());
    Ok(())
}

fn runtime() -> (tauri::Context<tauri::Wry>, tauri::Builder<tauri::Wry>) {
    let context = tauri::generate_context!();
    let builder = tauri::Builder::default();
    // With DMA-BUF explicitly disabled, WebKitGTK can abort the web process
    // while capturing a sidebar view transition. Use the existing plain
    // navigation fallback in that configuration.
    #[cfg(target_os = "linux")]
    let builder = if std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").as_deref() == Ok("1") {
        builder.append_invoke_initialization_script(
            ";Reflect.deleteProperty(Document.prototype, 'startViewTransition');",
        )
    } else {
        builder
    };
    #[cfg(any(target_os = "linux", windows))]
    let (context, builder) = {
        let mut context = context;
        if desktop::requested_mini()
            && let Some(main) = context
                .config_mut()
                .app
                .windows
                .iter_mut()
                .find(|w| w.label == "main")
        {
            main.visible = false;
        }
        let builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, args, _| {
                desktop::activate(app, &args);
            }))
            .on_window_event(desktop::on_window_event);
        (context, builder)
    };
    let builder = builder
        // Pages open links through `open_link`, which checks where they lead.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(setup)
        .on_page_load(|webview, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
                && let Some(s) = webview.try_state::<AppState>()
            {
                s.visualizer.close(webview.label());
                #[cfg(target_os = "android")]
                if webview.label() == "main" {
                    android::tv_reload();
                    s.tv.clear();
                }
            }
        })
        .register_asynchronous_uri_scheme_protocol("art", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            // Wait asynchronously for a TV thumbnail slot. Scrolling rapidly
            // should not fill the blocking pool with artwork requests.
            #[cfg(target_os = "android")]
            if television() {
                static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
                tauri::async_runtime::spawn(async move {
                    let permit = SLOTS.acquire().await;
                    tauri::async_runtime::spawn_blocking(move || {
                        let _permit = permit;
                        responder.respond(art_response(&app, &request));
                    });
                });
                return;
            }
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(art_response(&app, &request));
            });
        });
    (context, builder)
}

/// Entry point shared by the desktop binary and the mobile libraries.
///
/// # Panics
/// Panics if the Tauri runtime fails to start, which is unrecoverable.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[allow(clippy::too_many_lines)] // Keep the command registration list in one Tauri handler.
pub fn run() {
    let (context, builder) = runtime();
    let app = builder
        .invoke_handler(tauri::generate_handler![
            app_info,
            links::open_link,
            updates::updates_get,
            updates::updates_set,
            updates::server_version,
            #[cfg(target_os = "android")]
            tv::commands::tv_watch,
            #[cfg(target_os = "android")]
            tv::commands::tv_unwatch,
            #[cfg(target_os = "android")]
            tv::commands::tv_queue,
            #[cfg(target_os = "android")]
            tv::commands::tv_open,
            #[cfg(target_os = "android")]
            tv::commands::tv_page,
            #[cfg(target_os = "android")]
            tv::commands::tv_close,
            #[cfg(target_os = "android")]
            tv::commands::tv_play,
            visualizer::visualizer_subscribe,
            visualizer::visualizer_stop,
            lighting::lighting_get,
            lighting::lighting_save,
            lighting::lighting_discover,
            favourites::media_favourites,
            #[cfg(desktop)]
            discord::discord_get,
            #[cfg(desktop)]
            discord::discord_set,
            history::history_get,
            history::history_set_paused,
            history::history_remember,
            history::device_listens::device_listens_get,
            history::device_listens::device_listens_set,
            sleep::sleep_get,
            sleep::sleep_set,
            weather::weather_consent,
            weather::weather_places,
            weather::weather_mix,
            weather_live::weather_live_get,
            weather_live::weather_live_listen,
            weather_live::weather_live_refresh,
            weather_live::weather_live_start,
            weather_live::weather_live_stop,
            ambient::ambient_get,
            ambient::ambient_inspect,
            ambient::ambient_preview,
            ambient::ambient_overlay_get,
            ambient::ambient_overlay_set,
            ambient::ambient_save,
            ambient::ambient_delete,
            ambient::ambient_track,
            scenes::scenes_get,
            scenes::scenes_save,
            scenes::scenes_configure,
            scenes::scenes_sync,
            scenes::scenes_outputs,
            scenes::scenes_preview,
            scenes::scenes_run,
            scenes::scenes_restore,
            sound::sound_get,
            sound::sound_set,
            sound::sound_export,
            #[cfg(desktop)]
            volume::volume_get,
            #[cfg(desktop)]
            volume::volume_set,
            #[cfg(any(target_os = "linux", windows))]
            desktop::desktop_prefs,
            #[cfg(any(target_os = "linux", windows))]
            desktop::mini_show,
            #[cfg(any(target_os = "linux", windows))]
            desktop::mini_hide,
            #[cfg(any(target_os = "linux", windows))]
            desktop::mini_visible,
            #[cfg(any(target_os = "linux", windows))]
            desktop::mini_pin,
            #[cfg(any(target_os = "linux", windows))]
            desktop::mini_resize,
            #[cfg(any(target_os = "linux", windows))]
            desktop::main_show,
            #[cfg(any(target_os = "linux", windows))]
            desktop::visualizer_show,
            engine_self_test,
            connect::broadcasts::broadcast_get,
            connect::broadcasts::broadcast_join,
            connect::broadcasts::broadcast_leave,
            radio::radio_get,
            radio::radio_start,
            radio::radio_continue,
            radio::radio_stop,
            sendspin::sendspin_get,
            sendspin::sendspin_configure,
            connect::sessions::sessions_get,
            connect::sessions::sessions_save,
            connect::sessions::sessions_delete,
            connect::sessions::sessions_open,
            connect::sessions::sessions_edit,
            connect::sessions::sessions_recover,
            connect::connect_settings,
            connect::connect_configure,
            connect::connect_action,
            connect::connect_move,
            connect::connect_resume,
            connect::connect_schedule,
            connect::connect_remove,
            #[cfg(target_os = "android")]
            android_player_snapshot,
            #[cfg(target_os = "android")]
            android_audio_settings,
            #[cfg(target_os = "android")]
            android_configure_audio,
            #[cfg(target_os = "android")]
            headphone_resume_get,
            #[cfg(target_os = "android")]
            headphone_resume_set,
            #[cfg(target_os = "android")]
            android_audio_diagnostics,
            #[cfg(target_os = "android")]
            android_bluetooth_settings,
            #[cfg(target_os = "android")]
            android_bluetooth_configure,
            #[cfg(target_os = "android")]
            android_copy_audio_report,
            #[cfg(target_os = "android")]
            android_tile,
            #[cfg(target_os = "android")]
            android_add_tile,
            #[cfg(target_os = "android")]
            android_appearance,
            device::local_state,
            device::local_action,
            device::local_get,
            device::local_send,
            downloads_state,
            album_material,
            downloads_action,
            downloads_preview_dynamic,
            downloads_tracks,
            downloads_library,
            downloads_sync,
            server_status,
            server_connect,
            server_disconnect,
            api_get,
            api_send,
            music_cards::music_card_export,
            #[cfg(target_os = "android")]
            music_cards::android_music_card,
            casting::cast_discover,
            casting_system::cast_focus,
            casting_system::cast_observe,
            casting_system::cast_current,
            casting::cast_probe,
            casting::cast_save_receiver,
            casting::cast_check,
            casting::cast_check_saved,
            casting::cast_room,
            casting::cast_direct_room,
            casting::cast_attach,
            casting::cast_direct,
            casting::cast_shared,
            casting::cast_leave,
            report_playback,
            #[cfg(any(target_os = "linux", windows))]
            desktop_output_limit,
            output_devices,
            output_select,
            diagnostics::diagnostics_get,
            diagnostics::diagnostics_mark,
            diagnostics::diagnostics_preview,
            diagnostics::diagnostics_export,
            player_load,
            player_insert,
            player_queue,
            player_command,
            player_seek,
            personal::library_alerts,
            personal::playlist_export,
            #[cfg(target_os = "android")]
            personal::playlist_open,
            passage_get,
            passage_set,
            player_modes,
            media_metadata
        ])
        .build(context)
        .expect("failed to start the Tonearm app");
    #[cfg(target_os = "android")]
    app.run(android_lifecycle);
    #[cfg(not(target_os = "android"))]
    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            connect::sessions::flush(&app.state::<AppState>());
            app.state::<AppState>().lighting.hub.shutdown();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_webview_cannot_start_before_setup() {
        let (context, _) = runtime();
        let main = context
            .config()
            .app
            .windows
            .iter()
            .find(|window| window.label == "main")
            .expect("main window configuration");
        assert!(
            !main.create,
            "automatic window creation lets server_status race AppState registration"
        );
        let tv = main_document(main.clone(), true);
        assert_eq!(tv.label, "main");
        assert!(!tv.create);
        assert_eq!(tv.url, tauri::WebviewUrl::App("tv.html".into()));
        assert_eq!(main_document(main.clone(), false).url, main.url);
    }

    #[test]
    fn engine_self_test_reports_bit_perfect_path() {
        let path = engine_self_test().expect("self-test runs");
        assert!(path.is_well_ordered());
        assert_eq!(path.overall(), StageStatus::BitPerfect);
    }

    #[test]
    fn parses_art_paths() {
        assert_eq!(parse_art_path("/12/256"), Some((12, Some(256))));
        assert_eq!(parse_art_path("/12%2F256"), Some((12, Some(256))));
        assert_eq!(parse_art_path("/7"), Some((7, None)));
        assert_eq!(parse_art_path("/x"), None);
    }

    #[test]
    fn app_info_serialises_camel_case() {
        let json = serde_json::to_value(build_info("2.3.4".into())).expect("serialises");
        assert!(json.get("mobile").is_some());
        assert_eq!(json["television"], false);
        assert_eq!(json["version"], "2.3.4");
    }
}

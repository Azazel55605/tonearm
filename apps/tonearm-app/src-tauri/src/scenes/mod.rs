//! Listening scenes run natively while the webview sleeps. The server stores
//! definitions only. Each installation owns its mappings and activation grants.
mod patch;
mod play;
mod route;
mod store;
mod triggers;
use crate::{AppState, blocking};
use play::Active;
use serde_json::{Value, json};
use std::sync::{Mutex, PoisonError};
use store::{Library, Setup, account, read, update};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tonearm_core::scenes::{Scene, Target};

#[derive(Default)]
pub(super) struct Scenes {
    disk: Mutex<()>,
    active: AsyncMutex<Option<Active>>,
    sync: AsyncMutex<()>,
    wake: Notify,
    refresh: Notify,
    inventory_ready: std::sync::atomic::AtomicBool,
    error: Mutex<Option<(String, String)>>,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Reason {
    Manual,
    Connect,
    Schedule,
    Connection,
    #[cfg(target_os = "android")]
    Shortcut,
}

fn changed(app: &AppHandle) {
    app.state::<AppState>().scenes.refresh.notify_one();
    let _ = app.emit("scenes-changed", ());
}

pub(super) fn edited(app: &AppHandle) {
    changed(app);
    app.state::<AppState>().scenes.wake.notify_one();
}

impl Scenes {
    // Writers already hold the playback or light settings. Never wait here
    // for a scene that might itself need that lock.
    pub(super) fn sound_defaults(
        &self,
        store: &tonearm_core::sound::SoundStore,
    ) -> Result<tonearm_core::sound::SoundStore, String> {
        let active = self
            .active
            .try_lock()
            .map_err(|_| "A scene is changing. Try saving again.")?;
        Ok(match active.as_ref() {
            Some(scene) => scene.effects.defaults(store.clone()),
            None => store.clone(),
        })
    }

    pub(super) fn light_defaults(
        &self,
        lights: &mut [tonearm_lights::Light],
    ) -> Result<(), String> {
        let active = self
            .active
            .try_lock()
            .map_err(|_| "A scene is changing. Try saving again.")?;
        if let Some(scene) = active.as_ref() {
            scene.effects.light_defaults(lights);
        }
        Ok(())
    }

    pub(super) fn receiver_ceiling(&self, focus: &crate::casting_system::Focus) -> Option<u8> {
        // Native scene selection holds this lock and applies its own ceiling.
        self.active
            .try_lock()
            .ok()?
            .as_ref()?
            .receiver_ceiling(focus)
    }

    pub(super) fn inventory(&self) {
        self.inventory_ready
            .store(true, std::sync::atomic::Ordering::Release);
        self.refresh();
    }

    pub(super) fn refresh(&self) {
        self.refresh.notify_one();
    }
}

pub(super) async fn leaving<'a>(app: &AppHandle, s: &'a AppState) -> impl Drop + 'a {
    let mut slot = s.scenes.active.lock().await;
    if let Some(active) = slot.take() {
        active.undo(app).await;
        changed(app);
    }
    slot
}

#[tauri::command]
pub(super) async fn scenes_outputs(app: AppHandle) -> Result<Vec<route::Port>, String> {
    blocking(app, |s| Ok(route::ports(s))).await
}

#[tauri::command]
pub(super) async fn scenes_get(app: AppHandle) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let owner = account(&state);
    let active = state
        .scenes
        .active
        .lock()
        .await
        .as_ref()
        .filter(|a| a.owner == owner)
        .map(|a| json!({"id":a.id,"ceiling":a.ceiling}));
    blocking(app, move |s| {
        let lib = read(s, &owner)?;
        let error = s
            .scenes
            .error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|(who, _)| who == &owner)
            .map(|(_, e)| e);
        let bindings: std::collections::BTreeMap<_, _> = lib
            .bindings
            .into_iter()
            .map(|(id, b)| (id, b.setup))
            .collect();
        Ok(json!({
            "scope": owner,
            "version": lib.version,
            "revision": lib.catalog.revision,
            "scenes": lib.catalog.scenes,
            "bindings": bindings,
            "pending": lib.pending,
            "conflict": lib.conflict,
            "syncError": error,
            "lastRun": lib.last_run,
            "active": active,
            "gain": s.volume.get(),
            "shortcuts": cfg!(target_os="android")
        }))
    })
    .await
}

/// Atomically replace the ordered list. Passing an empty list is an explicit delete-all.
#[tauri::command]
pub(super) async fn scenes_save(
    app: AppHandle,
    scope: String,
    version: u64,
    scenes: Vec<Scene>,
) -> Result<Value, String> {
    blocking(app.clone(), move |s| {
        update(s, &scope, |lib| {
            lib.edit(version, scenes, scope != "device")
        })
    })
    .await?;
    edited(&app);
    scenes_get(app).await
}

#[tauri::command]
pub(super) async fn scenes_configure(
    app: AppHandle,
    scope: String,
    version: u64,
    id: String,
    setup: Setup,
) -> Result<Value, String> {
    blocking(app.clone(), move |s| {
        update(s, &scope, |lib| {
            lib.check(version)?;
            if let Some(store::Endpoint::Output { key }) = &setup.endpoint
                && setup.needs_output_check(lib.bindings.get(&id).map(|b| &b.setup))
            {
                let ports = route::ports(s);
                let port = route::resolve(&ports, key)?;
                if setup.on_connect.is_some() && !port.trigger {
                    return Err("Choose a uniquely identifiable physical device.".into());
                }
            }
            lib.configure(&id, version, setup)
        })
    })
    .await?;
    changed(&app);
    scenes_get(app).await
}

async fn sync(app: &AppHandle, owner: &str) -> Result<(), String> {
    let s = app.state::<AppState>();
    let _serial = s.scenes.sync.lock().await;
    let who = owner.to_owned();
    let result = blocking(app.clone(), move |s| store::sync(s, &who)).await;
    let next = result.as_ref().err().map(|e| (owner.to_owned(), e.clone()));
    let mut error = s
        .scenes
        .error
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let notify = *error != next || result == Ok(true);
    *error = next;
    drop(error);
    if notify {
        changed(app);
    }
    result.map(|_| ())
}

#[tauri::command]
pub(super) async fn scenes_sync(
    app: AppHandle,
    scope: String,
    version: u64,
    use_server: Option<bool>,
) -> Result<Value, String> {
    if let Some(choice) = use_server {
        let owner = scope.clone();
        blocking(app.clone(), move |s| {
            update(s, &owner, |lib| lib.resolve(version, choice))
        })
        .await?;
        changed(&app);
    }
    sync(&app, &scope).await?;
    scenes_get(app).await
}

#[tauri::command]
pub(super) async fn scenes_preview(
    app: AppHandle,
    scene: Scene,
    setup: Option<Setup>,
) -> Result<play::Preview, String> {
    let id = scene.id.clone();
    let setup_error = setup.as_ref().and_then(|b| b.validate(&scene).err());
    let endpoint = match setup {
        Some(b) => b.endpoint,
        None => {
            blocking(app.clone(), move |s| {
                Ok(read(s, &account(s))?
                    .bindings
                    .remove(&id)
                    .and_then(|b| b.setup.endpoint))
            })
            .await?
        }
    };
    let (mut preview, _) = play::check(&app, &scene, endpoint).await;
    if let Some(message) = setup_error {
        preview.issue("setup", &message);
        preview.ready = false;
    }
    Ok(preview)
}

async fn verify(app: &AppHandle, owner: &str, version: u64) -> Result<(), String> {
    let who = owner.to_owned();
    blocking(app.clone(), move |s| read(s, &who)?.check(version)).await
}

async fn activate(
    app: &AppHandle,
    owner: &str,
    id: &str,
    version: u64,
    reason: Reason,
) -> Result<Vec<String>, String> {
    let state = app.state::<AppState>();
    let mut active = state.scenes.active.lock().await;
    let who = owner.to_owned();
    let lib = blocking(app.clone(), move |s| read(s, &who)).await?;
    lib.check(version)?;
    let scene = lib.find(id)?;
    let automatic = matches!(reason, Reason::Schedule | Reason::Connection);
    if automatic && lib.conflict.is_some() {
        return Err("Resolve the scene changes before automatic playback.".into());
    }
    if automatic && play::busy(&state).await? {
        return Err("Skipped the scene because playback is active.".into());
    }
    let endpoint = lib.bindings.get(id).and_then(|b| b.setup.endpoint.clone());
    let (preview, plan) = play::check(app, scene, endpoint.clone()).await;
    if reason == Reason::Connect && plan.as_ref().is_some_and(|p| p.focus.is_some()) {
        return Err("A connected scene cannot redirect playback to a different player.".into());
    }
    if !preview.ready {
        return Err(preview.error());
    }
    if automatic && preview.playing {
        return Err("Skipped the scene because playback is active.".into());
    }
    if reason == Reason::Connection {
        let key = lib
            .bindings
            .get(id)
            .and_then(|b| b.setup.on_connect.as_ref())
            .ok_or("Device trigger was removed.")?;
        let list = route::ports(&state);
        if route::resolve(&list, key)?.id != route::selected(&state) {
            return Err("Another output was chosen.".into());
        }
    }
    verify(app, owner, version).await?;
    let mut route_back = None;
    let mut warnings = Vec::new();
    let plan = if let Some(mut previous) = active.take() {
        // "Current" means the destination the listener previewed, even if a
        // previous scene was the one that selected that destination.
        if let Some(next) = plan.as_ref() {
            route_back = previous.keep_route(&state, next);
        }
        warnings.extend(previous.undo(app).await);
        changed(app);
        let (preview, next) = play::check(app, scene, endpoint).await;
        if !preview.ready {
            return Err(preview.error());
        }
        next
    } else {
        plan
    };
    let plan = plan.ok_or("Check the scene destination.")?;
    let mut next = Active::run(app, owner, scene, plan, automatic, version).await?;
    if let Some(inherited) = route_back {
        next.inherit(inherited);
    }
    *active = Some(next);
    Ok(warnings)
}

async fn run(
    app: &AppHandle,
    owner: &str,
    id: &str,
    version: u64,
    reason: Reason,
) -> Result<Value, String> {
    let result = activate(app, owner, id, version, reason).await;
    let report = json!({"id":id,"reason":reason,"atMs":tonearm_listening::now_ms(),
        "error":result.as_ref().err(),"warnings":result.as_ref().ok().cloned().unwrap_or_default()});
    let who = owner.to_owned();
    let saved = report.clone();
    let logged = blocking(app.clone(), move |s| {
        update(s, &who, |lib| {
            lib.last_run = Some(saved);
            Ok(())
        })
    })
    .await;
    changed(app);
    if let Err(message) = &result {
        let _ = app.emit("scene-error", message);
    }
    result?;
    logged?;
    Ok(report)
}

#[tauri::command]
pub(super) async fn scenes_run(
    app: AppHandle,
    scope: String,
    version: u64,
    id: String,
) -> Result<Value, String> {
    run(&app, &scope, &id, version, Reason::Manual).await
}

#[tauri::command]
pub(super) async fn scenes_restore(
    app: AppHandle,
    scope: String,
    id: String,
) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let mut active = state.scenes.active.lock().await;
    if scope != account(&state)
        || active
            .as_ref()
            .is_none_or(|a| a.owner != scope || a.id != id)
    {
        return Err("This scene is no longer active.".into());
    }
    let warnings = active.take().ok_or("No scene is active.")?.undo(&app).await;
    changed(&app);
    Ok(json!({"warnings":warnings}))
}

pub fn start(app: &AppHandle) {
    let sync_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let s = sync_app.state::<AppState>();
            let _ = sync(&sync_app, &account(&s)).await;
            tokio::select! {
                ()=s.scenes.wake.notified()=>{},
                ()=tokio::time::sleep(std::time::Duration::from_secs(90))=>{}
            }
        }
    });
    tauri::async_runtime::spawn(triggers::watch(app.clone()));
}
/// Never run a definition supplied over the network. The server and this
/// installation must agree on the same local scene, including its settings.
pub(super) async fn connected(app: &AppHandle, definition: &str) -> Result<(), String> {
    let s = app.state::<AppState>();
    let sc: Scene = serde_json::from_str(definition).map_err(|_| "Invalid scene.")?;
    if !matches!(sc.target, Target::Current | Target::Local) || s.cast_system.focus().is_some() {
        return Err("Choose a local scene and leave casting first.".into());
    }
    let owner = account(&s);
    let who = owner.clone();
    let lib = blocking(app.clone(), move |s| read(s, &who)).await?;
    if lib.conflict.is_some() || lib.pending || lib.find(&sc.id)? != &sc {
        return Err("Sync the scene on this player first.".into());
    }
    run(app, &owner, &sc.id, lib.version, Reason::Connect)
        .await
        .map(|_| ())
}

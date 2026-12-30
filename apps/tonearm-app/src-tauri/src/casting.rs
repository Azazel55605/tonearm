//! A direct session runs on this app's LAN. The receiver pulls from a bounded
//! HTTP relay on the interface facing it. Server credentials stay in Client.
use std::fmt::Write as _;
use std::io::Read;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Router, routing::get};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::Value;
use tauri::{Manager, State as App};
use tokio::sync::{Mutex, Semaphore, mpsc};
use tonearm_cast::upnp::{AudioOutput, Policy, RoomAction, UpnpInfo};
use tonearm_cast::{
    CastMetadata, Command, Control, Device, Grants, Host, Media, Protocol, Snapshot,
};
use tonearm_cast::{GainContext, blend};
use tonearm_client::Client;
use tonearm_core::loudness::{AppliedGain, Normalization};
use tonearm_core::sound::Crossfade;
use tower_http::cors::CorsLayer;

use crate::{AppState, blocking};
mod local_media;

#[cfg(test)]
#[path = "casting_tests.rs"]
mod tests;

#[derive(Default)]
pub(super) struct Direct(Mutex<Option<Instance>>);
type MixSettings = Arc<std::sync::Mutex<(Normalization, Crossfade)>>;
struct Instance {
    channel_limit: Arc<AtomicU8>,
    sound: MixSettings,
    device: Device,
    host: Host,
    relay: tokio::task::JoinHandle<()>,
}
impl Drop for Instance {
    fn drop(&mut self) {
        self.relay.abort();
    }
}

#[derive(Clone)]
struct Relay {
    chromecast: bool,
    downloads: Option<Arc<crate::downloads::Downloads>>,
    client: Option<Client>,
    grants: Arc<Grants>,
    readers: Arc<Semaphore>,
    displays: Arc<Semaphore>,
    local: Option<Arc<local_media::Source>>,
}

impl Relay {
    fn mix_source(
        self,
        base: String,
        info: UpnpInfo,
        limit: Arc<AtomicU8>,
        sound: MixSettings,
    ) -> tonearm_cast::MixSource {
        Arc::new(move |ids, index, shuffled, device| {
            let (levels, fade) = *sound
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !fade.enabled {
                return Ok(None);
            }
            let policy = direct_policy(&info, &limit);
            let Some(rate) = blend::rate(&policy) else {
                return Ok(None);
            };
            let req = blend::Request::from_queue(ids, index, shuffled, fade, levels, rate);
            let Some((parts, delivery)) = self.program(req) else {
                return Ok(None);
            };
            blend::bind(&self.grants, device, &base, policy, parts, delivery).map(Some)
        })
    }

    fn program(
        &self,
        mut req: blend::Request,
    ) -> Option<(Vec<tonearm_cast::MixPart>, blend::Delivery)> {
        let first = *req.ids.first()?;
        // Never send device IDs to the server. An entirely saved run stays
        // playable without a connection, including in explicit offline mode.
        if (first < 0
            || self
                .downloads
                .as_ref()
                .is_some_and(|d| d.file(first).is_some()))
            && let Some(local) = &self.local
            && let Some(program) = local.mix(&req, self.downloads.as_ref())
        {
            return Some((program.parts().to_owned(), blend::Delivery::Local(program)));
        }
        let library = |id: &i64| *id > 0 && !tonearm_core::is_provider_id(*id);
        if let Some(i) = req.ids.iter().position(|id| !library(id)) {
            req.ids.truncate(i);
            req.next = None;
        }
        if req.ids.len() < 2 {
            return None;
        }
        req.previous = req.previous.filter(library);
        req.next = req.next.filter(library);
        let value = self
            .client
            .as_ref()?
            .post_json("cast/mixes", &serde_json::to_value(req).ok()?)
            .ok()?;
        let plan: blend::Prepared = serde_json::from_value(value).ok()?;
        if plan.key.len() != 32
            || !plan
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        Some((plan.parts, blend::Delivery::Remote(plan.key)))
    }

    fn router(self) -> Router {
        Router::new()
            .route("/cast/media/{key}", get(audio))
            .route("/cast/media/{key}/cover", get(cover))
            .layer(CorsLayer::permissive())
            .with_state(self)
    }

    fn cover(&self, id: i64) -> Option<Vec<u8>> {
        if id < 0 {
            return self.local.as_ref()?.cover(id);
        }
        self.downloads
            .as_ref()
            .and_then(|d| d.cover(id))
            .or_else(|| {
                self.client
                    .as_ref()?
                    .get_bytes(&format!("artwork/{id}?size=1024"))
                    .ok()
                    .map(|(bytes, _)| bytes)
            })
    }
}

async fn cover(State(relay): State<Relay>, Path(key): Path<String>) -> Response {
    let Some(id) = relay.grants.cover(&key) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Display requests must never consume the last audio reader slot.
    let Ok(permit) = relay.displays.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let response = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let bytes = relay.cover(id)?;
        Some(([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response())
    })
    .await;
    match response {
        Ok(Some(res)) => ([(header::CACHE_CONTROL, "private, no-store")], res).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn downloaded_audio(
    file: std::path::PathBuf,
    mime: &str,
    method: Method,
    headers: HeaderMap,
    permit: tokio::sync::OwnedSemaphorePermit,
) -> Response {
    use tower::ServiceExt;
    let mut req = axum::http::Request::new(Body::empty());
    *req.method_mut() = method;
    *req.headers_mut() = headers;
    let Ok(res) = tower_http::services::ServeFile::new(file)
        .oneshot(req)
        .await;
    let mut res = res.map(|body| {
        Body::from_stream(Body::new(body).into_data_stream().map(move |chunk| {
            let _keep_reader_slot = &permit;
            chunk
        }))
    });
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        mime.parse()
            .unwrap_or_else(|_| axum::http::HeaderValue::from_static("application/octet-stream")),
    );
    res.headers_mut().insert(
        "transfermode.dlna.org",
        axum::http::HeaderValue::from_static("Streaming"),
    );
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, no-store"),
    );
    res
}

async fn audio(
    State(relay): State<Relay>,
    Path(key): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let Some((id, policy)) = relay.grants.relay_profile(&key) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(permit) = relay.readers.try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if method == Method::GET {
        relay.grants.fetched(&key, tonearm_cast::Fetch::Audio);
    }
    let mix = match relay.grants.program(&key) {
        Some(blend::Delivery::Local(program)) => {
            return blend::serve(program, &method, &headers, &policy.mime_for("audio/wav"));
        }
        Some(blend::Delivery::Remote(key)) => Some(key),
        None => None,
    };
    if id < 0 || relay.local.as_ref().is_some_and(|s| s.contains(&key)) {
        return match relay.local {
            Some(source) => local_media::serve(source, &key, method, headers, permit),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    let gain = relay.grants.audio(&key).and_then(|a| a.normalization);
    if mix.is_none()
        && gain.is_none()
        && let Some((file, media)) = relay
            .downloads
            .as_ref()
            .and_then(|d| d.cast_media(id, relay.chromecast, &policy))
    {
        return downloaded_audio(file, &media.mime, method, headers, permit).await;
    }
    let range = headers
        .get(header::RANGE)
        .and_then(|h| h.to_str().ok())
        .map(str::to_owned);
    let head = method == Method::HEAD;
    let Some(client) = relay.client else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let profile = if let Some(token) = &mix {
        format!("mix={token}")
    } else {
        let mut profile = audio_profile(relay.chromecast, &policy);
        append_gain(&mut profile, gain);
        profile
    };
    relay_upstream(
        client,
        id,
        range,
        profile,
        head,
        permit,
        mix.map(|_| policy.mime_for("audio/wav")),
    )
    .await
}

async fn relay_upstream(
    client: Client,
    id: i64,
    range: Option<String>,
    profile: String,
    head: bool,
    permit: tokio::sync::OwnedSemaphorePermit,
    mixed_mime: Option<String>,
) -> Response {
    let upstream = tokio::task::spawn_blocking(move || {
        client.cast_audio(id, head, &profile, range.as_deref())
    })
    .await;
    let Ok(Ok(response)) = upstream else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let status = response.status();
    if !(status.is_success() || status == StatusCode::RANGE_NOT_SATISFIABLE) {
        return status.into_response();
    }
    let mut res = Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, "private, no-store");
    for key in [
        "content-type",
        "content-length",
        "content-range",
        "accept-ranges",
        "transfermode.dlna.org",
        "contentfeatures.dlna.org",
    ] {
        if key == "content-type" && mixed_mime.is_some() && status.is_success() {
            continue;
        }
        if let Some(value) = response.headers().get(key) {
            res = res.header(key, value);
        }
    }
    if let Some(mime) = mixed_mime
        && status.is_success()
    {
        res = res.header(header::CONTENT_TYPE, mime);
    }
    let body = if head {
        Body::empty()
    } else {
        let (tx, rx) = mpsc::channel(4);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut reader = response.into_body().into_reader();
            let mut buf = vec![0; 64 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx
                            .blocking_send(Ok(Bytes::copy_from_slice(&buf[..n])))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        break;
                    }
                }
            }
        });
        Body::from_stream(stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|p| (p, rx))
        }))
    };
    res.body(body)
        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Description {
    #[serde(default)]
    pub live: bool,
    pub audio: Option<AudioOutput>,
    pub title: String,
    pub mime: String,
    pub duration_ms: u64,
    #[serde(flatten)]
    pub metadata: CastMetadata,
}

pub(super) fn audio_format(f: &Value) -> AudioOutput {
    AudioOutput {
        normalization: None,
        codec: f["codec"].as_str().unwrap_or_default().into(),
        sample_rate: f["sampleRate"].as_u64().and_then(|v| u32::try_from(v).ok()),
        bit_depth: f["bitDepth"].as_u64().and_then(|v| u8::try_from(v).ok()),
        channels: f["channels"].as_u64().and_then(|v| u8::try_from(v).ok()),
        converted: false,
    }
}

pub(super) fn metadata(track: &serde_json::Map<String, Value>) -> CastMetadata {
    let name = |field: &str| {
        track
            .get(field)
            .and_then(|v| v["name"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    CastMetadata {
        artist: name("artist"),
        album: name("album"),
        artwork_id: track.get("artworkId").and_then(Value::as_i64),
    }
}

fn audio_profile(chromecast: bool, policy: &Policy) -> String {
    format!("chromecast={chromecast}&{}", policy.query())
}

// The initial description resolves the level. All subsequent requests use
// that exact value, even if a measurement completes or a slider changes.
fn append_gain(query: &mut String, gain: Option<AppliedGain>) {
    if let Some(gain) = gain {
        let v = serde_json::json!(gain);
        let _ = write!(
            query,
            "&mode={}&source={}&gainMilliDb={}&limited={}",
            v["mode"].as_str().unwrap_or_default(),
            v["source"].as_str().unwrap_or_default(),
            gain.gain_milli_db,
            gain.peak_limited
        );
    }
}

fn lookup_profile(
    chromecast: bool,
    policy: &Policy,
    settings: Normalization,
    context: GainContext,
) -> String {
    let mut q = audio_profile(chromecast, policy);
    match context {
        GainContext::Retry(gain) => append_gain(&mut q, gain),
        GainContext::Queue([prev, next]) if settings.enabled() => {
            let v = serde_json::json!(settings);
            let _ = write!(
                q,
                "&mode={}&source={}&target={}&protect={}",
                v["mode"].as_str().unwrap_or_default(),
                v["source"].as_str().unwrap_or_default(),
                settings.target_lufs,
                settings.peak_protection
            );
            for (name, id) in [("previous", prev), ("next", next)] {
                if let Some(id) = id.filter(|n| *n > 0) {
                    let _ = write!(q, "&{name}={id}");
                }
            }
        }
        GainContext::Queue(_) => {}
    }
    q
}

async fn inspect(device: &Device) -> Result<(std::net::IpAddr, UpnpInfo), String> {
    let target = device.clone();
    tokio::task::spawn_blocking(move || {
        let info = if target.protocol == Protocol::Upnp {
            target.upnp_info()?
        } else {
            UpnpInfo::default()
        };
        if info
            .sonos
            .as_ref()
            .is_some_and(|room| room.coordinator != room.id)
        {
            return Err("Choose the Sonos group coordinator to play to this group.".to_owned());
        }
        target.local_ip().map(|ip| (ip, info))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn direct_policy(info: &UpnpInfo, limit: &AtomicU8) -> Policy {
    let n = limit.load(Ordering::Relaxed);
    info.policy(tonearm_cast::upnp::Limits {
        max_channels: (n != 0).then_some(n),
        ..Default::default()
    })
}

impl Instance {
    fn apply_sound(&self, store: &tonearm_core::sound::SoundStore) {
        *self
            .sound
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            (store.normalization, store.crossfade);
        let layout = store
            .resolve(&format!("direct:{}", self.device.id))
            .channels;
        self.channel_limit.store(
            if layout == tonearm_core::sound::SpeakerLayout::Auto {
                0
            } else {
                layout.limit()
            },
            Ordering::Relaxed,
        );
    }

    async fn new(
        state: std::sync::Weak<crate::AppData>,
        device: Device,
        client: Option<Client>,
        downloads: Option<Arc<crate::downloads::Downloads>>,
        device_library: Option<Arc<crate::device::Library>>,
    ) -> Result<Self, String> {
        let (ip, info) = inspect(&device).await?;
        let (listener, base) = relay_listener(ip).await?;
        let grants = Arc::new(Grants::default());
        let selector = crate::radio::direct(
            state.clone(),
            device_library.clone(),
            client.clone(),
            downloads.clone(),
        );
        let local = device_library.map(|lib| Arc::new(local_media::Source::new(lib)));
        let relay = Relay {
            chromecast: device.protocol == Protocol::Chromecast,
            local: local.clone(),
            downloads: downloads.clone(),
            grants: grants.clone(),
            client: client.clone(),
            readers: Arc::new(Semaphore::new(8)),
            displays: Arc::new(Semaphore::new(4)),
        };
        let channel_limit = Arc::new(AtomicU8::default());
        let next_limit = channel_limit.clone();
        let sound = MixSettings::default();
        let next_levels = sound.clone();
        let mixer = relay.clone().mix_source(
            base.clone(),
            info.clone(),
            channel_limit.clone(),
            sound.clone(),
        );
        let router = relay.router();
        let host = Host::monitored(
            device.clone(),
            Arc::new(move |id, receiver, retry, context| {
                let (settings, _) = *next_levels
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let preload = info.next_uri && retry.is_none();
                let policy = retry.unwrap_or_else(|| direct_policy(&info, &next_limit));
                let chromecast = receiver.protocol == Protocol::Chromecast;
                let mut device_asset = None;
                let downloaded = downloads
                    .as_ref()
                    .and_then(|d| d.cast_media(id, chromecast, &policy));
                let saved = (settings.enabled() || matches!(context, GainContext::Retry(Some(_))))
                    && id > 0
                    && local.is_some()
                    && downloads.as_ref().is_some_and(|d| d.file(id).is_some());
                let item = if id < 0 || saved {
                    let source = local.as_ref().ok_or("Device library is unavailable.")?;
                    let (desc, asset) = source.prepare(
                        id,
                        chromecast,
                        &policy,
                        settings,
                        context,
                        downloads.as_deref(),
                    )?;
                    device_asset = Some((source, asset));
                    desc
                } else if let Some((_, media)) = downloaded {
                    media
                } else {
                    let profile = lookup_profile(chromecast, &policy, settings, context);
                    let json = client
                        .as_ref()
                        .ok_or("Connect to a server to play this track.")?
                        .get_json(&format!("cast/tracks/{id}?{profile}"))
                        .map_err(|e| e.to_string())?;
                    serde_json::from_value(json).map_err(|e| e.to_string())?
                };
                let grant = grants.for_device(id, receiver, &item.mime, item.metadata, None)?;
                grant.attach(item.audio, policy, None, preload && !item.live);
                if let Some((source, asset)) = device_asset {
                    source.attach(&grant, asset);
                }
                Ok(Media {
                    live: item.live,
                    title: item.title,
                    mime: item.mime,
                    duration_ms: item.duration_ms,
                    url: grant.url(&base),
                    grant,
                })
            }),
            Some(selector),
            Some(mixer),
            state.upgrade().map(|s| s.server.trace()),
        )?;
        let relay = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(Self {
            channel_limit,
            sound,
            device,
            host,
            relay,
        })
    }
}

impl Direct {
    pub fn apply_sound(&self, store: &tonearm_core::sound::SoundStore) {
        if let Some(instance) = self.0.blocking_lock().as_ref() {
            instance.apply_sound(store);
        }
    }

    pub(super) async fn playback(&self) -> Option<tonearm_cast::Playback> {
        self.0.lock().await.as_ref()?.host.playback()
    }

    pub(super) async fn lighting(&self) -> Option<(String, tonearm_cast::Playback)> {
        let session = self.0.lock().await;
        let active = session.as_ref()?;
        Some((active.device.id.clone(), active.host.audible_playback()?))
    }

    pub async fn host(&self, id: &str) -> Result<Host, String> {
        self.0
            .lock()
            .await
            .as_ref()
            .filter(|i| i.device.id == id)
            .map(|i| i.host.clone())
            .ok_or_else(|| "Select this receiver again.".into())
    }
    pub async fn clear(&self) {
        let mut active = self.0.lock().await;
        if let Some(previous) = active.take() {
            let _ = previous
                .host
                .control(Control {
                    pause_history: false,
                    session_id: None,
                    revision: None,
                    command: Command::Stop,
                })
                .await;
        }
    }
}

#[tauri::command]
pub(super) async fn cast_discover() -> Result<Vec<Device>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "android")]
        let _multicast = crate::android::Multicast::acquire()?;
        tonearm_cast::discover()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) async fn cast_probe(protocol: Protocol, address: String) -> Result<Device, String> {
    tauri::async_runtime::spawn_blocking(move || Device::probe(protocol, &address))
        .await
        .map_err(|e| e.to_string())?
}

/// Registers an app-discovered address through the server's admin-only receiver endpoint.
#[tauri::command]
pub(super) async fn cast_save_receiver(
    app: tauri::AppHandle,
    protocol: Protocol,
    address: String,
) -> Result<serde_json::Value, String> {
    blocking(app, move |s| {
        s.server
            .client()?
            .post_json(
                "cast/devices",
                &serde_json::json!({ "protocol": protocol, "address": address }),
            )
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub(super) async fn cast_room(
    app: tauri::AppHandle,
    id: i64,
    action: RoomAction,
) -> Result<Value, String> {
    blocking(app, move |s| {
        s.server
            .client()?
            .post_json(
                &format!("cast/devices/{id}/room"),
                &serde_json::json!(action),
            )
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub(super) async fn cast_direct_room(
    device: Device,
    action: RoomAction,
) -> Result<UpnpInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        device.room_action(&action)?;
        device.upnp_info()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Checks a receiver this app found itself (server receivers are checked by the server).
#[tauri::command]
pub(super) async fn cast_check(
    device: Device,
) -> Result<(tonearm_cast::Availability, Option<UpnpInfo>), String> {
    tauri::async_runtime::spawn_blocking(move || device.inspect())
        .await
        .map_err(|e| e.to_string())
}

/// Asks the server to check one of its saved receivers now.
#[tauri::command]
pub(super) async fn cast_check_saved(
    app: tauri::AppHandle,
    id: i64,
) -> Result<serde_json::Value, String> {
    blocking(app, move |s| {
        s.server
            .client()?
            .post_json(&format!("cast/devices/{id}/check"), &serde_json::json!({}))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub(super) async fn cast_attach(app: tauri::AppHandle, device: Device) -> Result<Snapshot, String> {
    let s = app.state::<AppState>();
    let mut active = s.direct.0.lock().await;
    if let Some(instance) = active.as_ref()
        && instance.device.id == device.id
    {
        return Ok(instance.host.snapshot());
    }
    let new = Instance::new(
        Arc::downgrade(&s.0),
        device,
        s.server.client().ok(),
        s.server.downloads().ok(),
        Some(s.device.clone()),
    )
    .await?;
    if let Some(previous) = active.as_ref() {
        previous
            .host
            .control(Control {
                pause_history: false,
                session_id: None,
                revision: None,
                command: Command::Stop,
            })
            .await?;
    }
    new.apply_sound(s.playback().sound());
    let snapshot = new.host.snapshot();
    *active = Some(new);
    Ok(snapshot)
}

#[tauri::command]
pub(super) async fn cast_leave(s: App<'_, AppState>) -> Result<(), String> {
    s.direct.clear().await;
    Ok(())
}

#[tauri::command]
pub(super) async fn cast_direct(
    s: App<'_, AppState>,
    id: String,
    control: Option<Control>,
) -> Result<Snapshot, String> {
    let active = s.direct.0.lock().await;
    let host = &active
        .as_ref()
        .filter(|i| i.device.id == id)
        .ok_or("Select this direct receiver again.")?
        .host;
    if let Some(mut c) = control {
        s.cast_system.limit(
            |f| matches!(f,crate::casting_system::Focus::Direct{device} if device.id==id),
            &mut c.command,
        )?;
        host.control(c).await
    } else {
        Ok(host.snapshot())
    }
}

#[tauri::command]
pub(super) async fn cast_shared(
    app: tauri::AppHandle,
    id: i64,
    control: Control,
) -> Result<Snapshot, String> {
    if control.command.has_device_tracks() {
        return Err("Choose a receiver on this network.".into());
    }
    let mut control = control;
    app.state::<AppState>().cast_system.limit(
        |f| matches!(f,crate::casting_system::Focus::Shared{id:target,..} if *target==id),
        &mut control.command,
    )?;
    control.pause_history = app.state::<AppState>().history.paused();
    blocking(app, move |s| {
        let json = s
            .server
            .client()?
            .post_json(
                &format!("cast/devices/{id}/session"),
                &serde_json::to_value(control).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        serde_json::from_value(json).map_err(|e| e.to_string())
    })
    .await
}

async fn relay_listener(ip: std::net::IpAddr) -> Result<(tokio::net::TcpListener, String), String> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::new(ip, 0))
        .await
        .map_err(|e| e.to_string())?;
    let base = format!(
        "http://{}",
        listener.local_addr().map_err(|e| e.to_string())?
    );
    Ok((listener, base))
}

//! Saved receivers and their server-owned playback sessions.
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Path, State};
use axum::{Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as DbJson;
use tokio::sync::RwLock;
use tonearm_cast::blend;
use tonearm_cast::{Availability, Control, Device, Grants, Host, Media, Protocol, Snapshot};
use tonearm_core::{loudness::Normalization, sound::Crossfade};
use tonearm_listening::count::{Counter, Entry, Observation, entry_key};
use tonearm_listening::{NewPlay, Scope as ListeningScope};
use utoipa::ToSchema;

use super::cast_media::MediaCache;
use super::cast_video::{self, Display};
use super::providers::library as remote;
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use tonearm_cast::{
    VideoMode,
    upnp::{AudioOutput, Policy, RoomAction, UpnpInfo},
};

#[derive(Debug, Default)]
pub struct Casting {
    pub(crate) diagnostics: tonearm_core::diagnostics::Journal,
    pub grants: Arc<Grants>,
    pub cache: Arc<MediaCache>,
    pub(super) mixes: super::mixes::Cache,
    hosts: Mutex<HashMap<i64, (String, Host)>>,
    last_scan: Mutex<Option<(Instant, Vec<Device>)>>,
    registry: RwLock<()>,
    scanning: tokio::sync::Mutex<()>,
    checks: Arc<Mutex<HashMap<i64, Checked>>>,
}

/// How long a receiver check stays fresh before the list starts a new one.
const CHECK_EVERY: Duration = Duration::from_secs(15);

/// The last check of a saved receiver.
#[derive(Debug, Clone, Default)]
struct Checked {
    found: Option<Availability>,
    at: Option<Instant>,
    at_ms: Option<i64>,
    last_seen: Option<i64>,
    running: bool,
    requested: Option<Instant>,
    info: Option<UpnpInfo>,
}

/// What listeners see for a receiver: a Tonearm session on it, or what the last check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ReceiverStatus {
    Playing,
    Available,
    Busy,
    Offline,
    /// Not checked yet.
    Unknown,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

impl Casting {
    async fn probe(&self, id: i64, device: &Device) -> ApiResult<Option<UpnpInfo>> {
        let d = device.clone();
        let started = Instant::now();
        let (found, info) = tokio::task::spawn_blocking(move || d.inspect())
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Self::record(&self.checks, id, started, found, info.clone());
        Ok(info)
    }

    fn info(&self, id: i64) -> Option<UpnpInfo> {
        self.checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .filter(|c| c.at.is_some_and(|t| t.elapsed() < CHECK_EVERY))?
            .info
            .clone()
    }

    pub(super) fn audible(&self) -> HashMap<i64, tonearm_cast::Playback> {
        self.hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(|(&id, (_, host))| Some((id, host.audible_playback()?)))
            .collect()
    }

    // Grouped Sonos members share a queue on their coordinator. Reuse the
    // receiver checks while the controller UI is closed. Only inspect saved,
    // assigned rooms, and only while a server session is playing.
    pub(super) async fn lighting_rooms(
        &self,
        db: &sqlx::SqlitePool,
        ids: &[i64],
    ) -> ApiResult<HashMap<String, i64>> {
        let rows: Vec<(i64, String, String, DbJson<Display>)> = sqlx::query_as(
            "SELECT id,receiver_id,device,display FROM cast_devices WHERE receiver_id LIKE 'upnp:uuid:RINCON%'")
            .fetch_all(db).await?;
        let mut rooms = HashMap::new();
        let mut devices = Vec::new();
        for (id, uid, data, display) in rows {
            if ids.contains(&id) {
                devices.push((id, decode(&data, None)?, display.0));
            }
            rooms.insert(uid, id);
        }
        self.refresh(&devices);
        Ok(rooms)
    }

    pub(super) fn lighting_host(&self, id: i64, rooms: &HashMap<String, i64>) -> i64 {
        let checks = self.checks.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(room) = checks
            .get(&id)
            .and_then(|c| c.info.as_ref()?.sonos.as_ref())
        else {
            return id;
        };
        let uid = format!("upnp:uuid:{}", room.coordinator);
        rooms
            .get(&uid)
            .or_else(|| rooms.get(&format!("{uid}_MR")))
            .copied()
            .unwrap_or(id)
    }

    pub(super) fn snapshot(&self, id: i64) -> Option<Snapshot> {
        self.hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .map(|(_, h)| h.snapshot())
    }

    fn active(&self, id: i64) -> bool {
        self.snapshot(id)
            .is_some_and(|s| s.state != tonearm_cast::State::Stopped)
    }

    fn entry(&self, id: i64, device: Device, display: Display) -> Saved {
        let snapshot = self.snapshot(id);
        let active = snapshot
            .as_ref()
            .is_some_and(|s| s.state != tonearm_cast::State::Stopped);
        let checked = self
            .checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let status = if active {
            ReceiverStatus::Playing
        } else {
            match checked.found {
                Some(Availability::Available) => ReceiverStatus::Available,
                Some(Availability::Busy) => ReceiverStatus::Busy,
                Some(Availability::Offline) => ReceiverStatus::Offline,
                None => ReceiverStatus::Unknown,
            }
        };
        Saved {
            id,
            device,
            display,
            info: checked.info,
            playback_note: snapshot.as_ref().and_then(|s| s.playback_note.clone()),
            active_video: snapshot.as_ref().and_then(|s| s.video_output),
            active_audio: snapshot
                .filter(|snap| snap.video_mode.is_none())
                .and_then(|snap| snap.audio_output),
            active,
            status,
            checked_at: checked.at_ms,
            last_seen: checked.last_seen,
        }
    }

    /// Marks a check as started; false if one is already running for this receiver.
    fn begin(checks: &Mutex<HashMap<i64, Checked>>, id: i64) -> bool {
        let mut checks = checks.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = checks.entry(id).or_default();
        if entry.running {
            return false;
        }
        entry.running = true;
        true
    }

    fn record(
        checks: &Mutex<HashMap<i64, Checked>>,
        id: i64,
        started: Instant,
        found: Availability,
        info: Option<UpnpInfo>,
    ) {
        let mut checks = checks.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = checks.entry(id).or_default();
        if entry.requested.is_some_and(|at| at > started) {
            return;
        }
        entry.requested = Some(started);
        let now = now_ms();
        if info.is_some() {
            entry.info = info;
        }
        entry.found = Some(found);
        entry.at = Some(Instant::now());
        entry.at_ms = Some(now);
        entry.running = false;
        if found != Availability::Offline {
            entry.last_seen = Some(now);
        }
    }

    /// Starts background checks for receivers that were never checked or whose
    /// result is older than [`CHECK_EVERY`]. Active UPnP rooms also report group changes.
    fn refresh(&self, devices: &[(i64, Device, Display)]) {
        for (id, device, _) in devices {
            if self.active(*id) && device.protocol != Protocol::Upnp {
                continue;
            }
            let stale = self
                .checks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(id)
                .and_then(|c| c.at)
                .is_none_or(|at| at.elapsed() >= CHECK_EVERY);
            if !stale || !Self::begin(&self.checks, *id) {
                continue;
            }
            let checks = self.checks.clone();
            let (id, device) = (*id, device.clone());
            let started = Instant::now();
            tokio::task::spawn_blocking(move || {
                let (found, info) = device.inspect();
                Self::record(&checks, id, started, found, info);
            });
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub id: i64,
    pub device: Device,
    pub display: Display,
    /// The actual stream, which can differ from the saved next-track preference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_video: Option<tonearm_cast::VideoOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<UpnpInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_audio: Option<AudioOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playback_note: Option<String>,
    pub active: bool,
    pub status: ReceiverStatus,
    /// When the receiver was last checked (Unix ms); null until the first check finishes.
    pub checked_at: Option<i64>,
    /// When the receiver last answered a check (Unix ms).
    pub last_seen: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct Add {
    protocol: Protocol,
    address: String,
    name: Option<String>,
}

fn decode(data: &str, label: Option<String>) -> ApiResult<Device> {
    let mut device: Device =
        serde_json::from_str(data).map_err(|e| ApiError::Internal(e.to_string()))?;
    if let Some(label) = label {
        device.name = label;
    }
    Ok(device)
}

async fn saved(s: &AppState, id: i64) -> ApiResult<(Device, Display)> {
    let (data, label, display): (String, Option<String>, DbJson<Display>) =
        sqlx::query_as("SELECT device,label,display FROM cast_devices WHERE id=?")
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::NotFound("cast device"))?;
    Ok((decode(&data, label)?, display.0))
}

fn host(s: &AppState, id: i64, device: &Device) -> ApiResult<Host> {
    let mut hosts = s
        .casting
        .hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some((address, host)) = hosts.get(&id)
        && (address == &device.address || host.snapshot().state != tonearm_cast::State::Stopped)
    {
        return Ok(host.clone());
    }
    let db = s.db.clone();
    let runtime = tokio::runtime::Handle::current();
    let select: tonearm_core::radio::Source<i64> = Arc::new(move |owner, next| {
        let user = owner.ok_or("Sign in to start radio.")?;
        runtime
            .block_on(tonearm_listening::radio::ids(
                &db,
                tonearm_listening::Scope::Server(user),
                &next,
            ))
            .map_err(|_| "No radio tracks available from this source.".to_owned())
    });
    let host = Host::monitored(
        device.clone(),
        media_source(s, id),
        Some(select),
        Some(mix_source(s, id)),
        Some(s.casting.diagnostics.trace(format!("rx-{id}"))),
    )
    .map_err(ApiError::Internal)?;
    hosts.insert(id, (device.address.clone(), host.clone()));
    Ok(host)
}

fn receiver_policy(
    checks: &Mutex<HashMap<i64, Checked>>,
    target: i64,
    receiver: &Device,
    retry: Option<Policy>,
    settings: &mut Display,
) -> Result<(Policy, bool), String> {
    let mut policy = Policy::default();
    let mut preload = false;
    if receiver.protocol == Protocol::Upnp {
        let info = checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&target)
            .and_then(|c| c.info.clone())
            .or_else(|| receiver.upnp_info().ok())
            .unwrap_or_default();
        if info
            .sonos
            .as_ref()
            .is_some_and(|room| room.id != room.coordinator)
        {
            return Err("This room is grouped. Select the Sonos group coordinator.".into());
        }
        let options = settings.upnp.get_or_insert_default();
        preload = info.next_uri && options.preload && retry.is_none();
        policy = retry.unwrap_or_else(|| info.policy(options.audio));
        options.delivery = options.delivery.or_else(|| info.delivery());
        if info.is_sonos() || options.delivery.is_none() {
            settings.mode = VideoMode::AudioOnly;
        }
    } else {
        settings.upnp = None;
    }
    Ok((policy, preload))
}

async fn receiver_settings(
    db: &sqlx::SqlitePool,
    target: i64,
) -> Result<(Display, Normalization, Crossfade), String> {
    let (DbJson(display), DbJson(levels), DbJson(fades)) =
        sqlx::query_as::<_, (DbJson<Display>, DbJson<Normalization>, DbJson<Crossfade>)>(
            "SELECT display,normalization,crossfade FROM cast_devices WHERE id=?",
        )
        .bind(target)
        .fetch_one(db)
        .await
        .map_err(|e| e.to_string())?;
    Ok((display, levels, fades))
}

fn mix_source(s: &AppState, target: i64) -> tonearm_cast::MixSource {
    let db = s.db.clone();
    let grants = s.casting.grants.clone();
    let config = s.settings.config.server.clone();
    let checks = s.casting.checks.clone();
    let runtime = tokio::runtime::Handle::current();
    Arc::new(move |ids, index, shuffled, receiver| {
        let (mut display, levels, fade) = runtime.block_on(receiver_settings(&db, target))?;
        if !fade.enabled {
            return Ok(None);
        }
        let (policy, _) = receiver_policy(&checks, target, receiver, None, &mut display)?;
        if !receiver.audio_only && display.mode != VideoMode::AudioOnly {
            return Ok(None);
        }
        let Some(rate) = blend::rate(&policy) else {
            return Ok(None);
        };
        let req = blend::Request::from_queue(ids, index, shuffled, fade, levels, rate);
        let Some(program) = runtime
            .block_on(super::mixes::build(&db, &req))
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        let base = match &config.cast_base_url {
            Some(base) => base.clone(),
            None => format!(
                "http://{}",
                SocketAddr::new(receiver.local_ip()?, config.port)
            ),
        };
        blend::bind(
            &grants,
            receiver,
            &base,
            policy,
            program.parts().to_owned(),
            blend::Delivery::Local(program),
        )
        .map(Some)
    })
}

fn media_source(s: &AppState, target: i64) -> tonearm_cast::MediaSource {
    let journal = s.casting.diagnostics.trace(format!("rx-{target}"));
    let db = s.db.clone();
    let grants = s.casting.grants.clone();
    let cache = s.casting.cache.clone();
    let config = s.settings.config.server.clone();
    let runtime = tokio::runtime::Handle::current();
    let checks = s.casting.checks.clone();
    let sources = remote::Context::from(s);
    let analysis = s.analysis.clone();
    let segment_timeout = s.cast_segment_timeout;
    Arc::new(move |id, receiver, retry, context| {
        let base = match &config.cast_base_url {
            Some(base) => base.clone(),
            None => format!(
                "http://{}",
                SocketAddr::new(receiver.local_ip()?, config.port)
            ),
        };
        let (mut settings, levels, _) = runtime.block_on(receiver_settings(&db, target))?;
        let (policy, mut preload) =
            receiver_policy(&checks, target, receiver, retry, &mut settings)?;
        let gain = runtime
            .block_on(super::cast_media::gain(&db, id, levels, context))
            .map_err(|e| e.to_string())?;
        let ready = runtime
            .block_on(cache.prepare(
                &sources,
                None,
                id,
                receiver.protocol == Protocol::Chromecast,
                &policy,
                gain,
            ))
            .map_err(|e| e.to_string())?;
        let track = match &ready {
            super::cast_media::Ready::File(prepared) => &prepared.description,
            super::cast_media::Ready::Live(track) => {
                settings.mode = VideoMode::AudioOnly;
                preload = false;
                track
            }
        };
        let video = if !receiver.audio_only
            && settings.mode != VideoMode::AudioOnly
            && let super::cast_media::Ready::File(prepared) = &ready
        {
            runtime.block_on(cast_video::prepare(
                journal.clone(),
                &sources,
                &analysis,
                target,
                id,
                prepared,
                settings,
                segment_timeout,
            ))
        } else {
            None
        };

        let output = video.as_ref().map(|stream| stream.output());
        let grant = grants.for_device(id, receiver, &track.mime, track.metadata.clone(), video)?;
        if !receiver.audio_only && settings.mode != VideoMode::AudioOnly {
            if output.is_none() {
                grant.note_startup("The server could not prepare video for this track. Check FFmpeg and the server logs.");
            } else if settings.quality == cast_video::Quality::UltraHd60
                && output.is_some_and(|o| o.height < 2160)
            {
                grant.note_startup("The server could not encode 4K60. It prepared 1080p60 before contacting the receiver.");
            }
        }
        let item = Media {
            live: track.live,
            title: track.title.clone(),
            mime: track.mime.clone(),
            duration_ms: track.duration_ms,
            url: if receiver.protocol == Protocol::Chromecast {
                format!("{}?chromecast=true", grant.url(&base))
            } else {
                grant.url(&base)
            },
            grant,
        };
        item.grant.attach(
            Some(track.audio.clone()),
            policy,
            match ready {
                super::cast_media::Ready::File(file) if file.ambient.is_none() => {
                    Some(Arc::new(file))
                }
                super::cast_media::Ready::File(_) | super::cast_media::Ready::Live(_) => None,
            },
            preload,
        );
        Ok(item)
    })
}

/// Saved server outputs visible to all listeners with streaming access.
#[utoipa::path(get,path="/cast/devices",tag="casting",responses((status=200,body=Vec<Saved>)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn devices(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<Saved>>> {
    p.require(Scope::Stream)?;
    let rows: Vec<(i64, String, Option<String>, DbJson<Display>)> =
        sqlx::query_as("SELECT id,device,label,display FROM cast_devices ORDER BY id")
            .fetch_all(&s.db)
            .await?;
    let devices = rows
        .into_iter()
        .map(|(id, data, label, display)| Ok((id, decode(&data, label)?, display.0)))
        .collect::<ApiResult<Vec<_>>>()?;
    s.casting.refresh(&devices);
    let list = devices
        .into_iter()
        .map(|(id, device, display)| s.casting.entry(id, device, display))
        .collect();
    Ok(Json(list))
}

/// Scan the server's interfaces for UPnP and Google Cast devices.
#[utoipa::path(post,path="/cast/discover",tag="casting",responses((status=200,body=Vec<Device>)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn discover(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<Device>>> {
    p.require(Scope::Admin)?;
    let _scan = s.casting.scanning.lock().await;
    if let Some((time, devices)) = &*s
        .casting
        .last_scan
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        && time.elapsed() < Duration::from_secs(3)
    {
        return Ok(Json(devices.clone()));
    }
    let found = tokio::task::spawn_blocking(tonearm_cast::discover)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map_err(ApiError::BadRequest)?;
    let _registry = s.casting.registry.write().await;
    for device in &found {
        let data = serde_json::to_string(device).map_err(|e| ApiError::Internal(e.to_string()))?;
        sqlx::query("UPDATE OR IGNORE cast_devices SET receiver_id=?,address=?,device=? WHERE receiver_id=? OR address=?")
            .bind(&device.id).bind(&device.address).bind(data).bind(&device.id).bind(&device.address).execute(&s.db).await?;
    }
    *s.casting
        .last_scan
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), found.clone()));
    Ok(Json(found))
}

/// Register a discovered receiver or probe a manually entered address.
#[utoipa::path(post,path="/cast/devices",tag="casting",request_body=Add,responses((status=200,body=Saved)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn add(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Add>,
) -> ApiResult<Json<Saved>> {
    p.require(Scope::Admin)?;
    let label = body
        .name
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if body.address.len() > 2048 || label.as_ref().is_some_and(|s| s.len() > 128) {
        return Err(ApiError::BadRequest(
            "The receiver address or name is too long.".into(),
        ));
    }
    let cached = s
        .casting
        .last_scan
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|(time, _)| time.elapsed() < Duration::from_secs(300))
        .and_then(|(_, ds)| {
            ds.iter()
                .find(|d| d.protocol == body.protocol && d.address == body.address)
                .cloned()
        });
    let device = if let Some(d) = cached {
        d
    } else {
        tokio::task::spawn_blocking(move || Device::probe(body.protocol, &body.address))
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .map_err(ApiError::BadRequest)?
    };
    let _registry = s.casting.registry.write().await;
    let data = serde_json::to_string(&device).map_err(|e| ApiError::Internal(e.to_string()))?;
    let id:i64=sqlx::query_scalar(
        "INSERT INTO cast_devices(receiver_id,address,device,label) VALUES(?,?,?,?)
         ON CONFLICT(receiver_id) DO UPDATE SET address=excluded.address,device=excluded.device,
             label=COALESCE(excluded.label,label)
         ON CONFLICT(address) DO UPDATE SET device=excluded.device,label=COALESCE(excluded.label,label)
         RETURNING id")
        .bind(&device.id).bind(&device.address).bind(&data).bind(&label).fetch_one(&s.db).await?;
    let (device, display) = saved(&s, id).await?;
    s.casting
        .checks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id);
    if device.protocol == Protocol::Upnp {
        s.casting.refresh(&[(id, device.clone(), display)]);
    }
    Ok(Json(s.casting.entry(id, device, display)))
}

/// Check a saved receiver now and return it with the result.
#[utoipa::path(post,path="/cast/devices/{id}/check",tag="casting",params(("id"=i64,Path)),responses((status=200,body=Saved)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn check(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Saved>> {
    p.require(Scope::Stream)?;
    let (device, display) = saved(&s, id).await?;
    if !s.casting.active(id) || device.protocol == Protocol::Upnp {
        s.casting.probe(id, &device).await?;
    }
    Ok(Json(s.casting.entry(id, device, display)))
}

/// Set how a saved receiver presents the next track without interrupting playback.
#[utoipa::path(put,path="/cast/devices/{id}/display",tag="casting",params(("id"=i64,Path)),request_body=Display,responses((status=200,body=Saved)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn display(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(display): Json<Display>,
) -> ApiResult<Json<Saved>> {
    p.require(Scope::Admin)?;
    let (device, _) = saved(&s, id).await?;
    if device.protocol == Protocol::Upnp {
        let options = display.upnp.unwrap_or_default();
        if !options.audio.valid() {
            return Err(ApiError::BadRequest(
                "Invalid receiver audio limits.".into(),
            ));
        }
        if display.mode != VideoMode::AudioOnly {
            let info = s.casting.probe(id, &device).await?.ok_or_else(|| {
                ApiError::BadRequest("Check the receiver connection first.".into())
            })?;
            if info.is_sonos() || (info.delivery().is_none() && options.delivery.is_none()) {
                return Err(ApiError::BadRequest(
                    "This receiver did not advertise compatible video.".into(),
                ));
            }
        }
    } else if device.audio_only || display.upnp.is_some() {
        return Err(ApiError::BadRequest(
            "Choose a Chromecast with a screen.".into(),
        ));
    }
    let _registry = s.casting.registry.write().await;
    if saved(&s, id).await?.0.id != device.id {
        return Err(ApiError::Conflict(
            "The receiver changed. Check it again.".into(),
        ));
    }
    sqlx::query("UPDATE cast_devices SET display=? WHERE id=?")
        .bind(DbJson(display))
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(Json(s.casting.entry(id, device, display)))
}

/// Normalization belongs to this receiver, independently of display settings.
#[utoipa::path(get,path="/cast/devices/{id}/normalization",tag="casting",params(("id"=i64,Path)),
    responses((status=200,body=Normalization)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn normalization(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Normalization>> {
    p.require(Scope::Stream)?;
    let value: DbJson<Normalization> =
        sqlx::query_scalar("SELECT normalization FROM cast_devices WHERE id=?")
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::NotFound("receiver"))?;
    Ok(Json(value.0))
}

/// Existing grants, including a preloaded next track, retain their exact bytes.
#[utoipa::path(put,path="/cast/devices/{id}/normalization",tag="casting",params(("id"=i64,Path)),request_body=Normalization,
    responses((status=200,body=Normalization)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn set_normalization(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(value): Json<Normalization>,
) -> ApiResult<Json<Normalization>> {
    p.require(Scope::Admin)?;
    if value != value.clamped() {
        return Err(ApiError::BadRequest(
            "Choose a loudness target from -23 to -10 LUFS.".into(),
        ));
    }
    let updated = sqlx::query("UPDATE cast_devices SET normalization=? WHERE id=?")
        .bind(DbJson(value))
        .bind(id)
        .execute(&s.db)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound("receiver"));
    }
    Ok(Json(value))
}

/// Forget an idle target.
#[utoipa::path(delete,path="/cast/devices/{id}",tag="casting",params(("id"=i64,Path)),responses((status=204),(status=409)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn remove(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    let _registry = s.casting.registry.write().await;
    if s.casting.active(id) {
        return Err(ApiError::Conflict(
            "Stop playback on this receiver before removing it.".into(),
        ));
    }
    if sqlx::query("DELETE FROM cast_devices WHERE id=?")
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::NotFound("cast device"));
    }
    s.casting
        .hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id);
    s.casting
        .checks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct QueueTracks {
    ids: String,
}

/// Hydrate a remote queue in small batches without exposing server file paths.
#[utoipa::path(get,path="/cast/queue/tracks",tag="casting",params(QueueTracks),responses((status=200,body=Vec<super::dto::Track>)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn tracks(
    State(s): State<AppState>,
    p: Principal,
    axum::extract::Query(q): axum::extract::Query<QueueTracks>,
) -> ApiResult<Json<Vec<super::dto::Track>>> {
    p.require(Scope::Stream)?;
    let ids = q
        .ids
        .split(',')
        .map(str::parse::<i64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ApiError::BadRequest("Invalid track IDs.".into()))?;
    if ids.len() > 200 {
        return Err(ApiError::BadRequest(
            "Request up to 200 tracks at a time.".into(),
        ));
    }
    let mut query =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT * FROM track_details WHERE id IN (");
    let mut params = query.separated(",");
    for &id in &ids {
        params.push_bind(id);
    }
    query.push(")");
    let rows = query
        .build_query_as::<super::library::TrackRow>()
        .fetch_all(&s.db)
        .await?;
    let mut tracks: Vec<_> = rows
        .into_iter()
        .map(|r| super::library::track_dto(r, false))
        .collect();
    if ids.iter().copied().any(tonearm_core::is_provider_id) {
        tracks.extend(remote::tracks(&mut *s.db.acquire().await?, p.user_id, &ids).await?);
    }
    Ok(Json(tracks))
}

// Use one queue and one history recorder for a Sonos group. Never connect to
// a URL supplied in ZoneGroupState. Only registered rooms are controllable.
async fn playback_device(s: &AppState, id: i64) -> ApiResult<(i64, Device)> {
    let (device, _) = saved(s, id).await?;
    if device.protocol == Protocol::Upnp {
        let info = if let Some(info) = s.casting.info(id) {
            Some(info)
        } else {
            s.casting.probe(id, &device).await?
        };
        if let Some(room) = info.and_then(|i| i.sonos)
            && room.coordinator != room.id
        {
            let coordinator = registered_room(s, &room.coordinator).await?;
            return Ok((coordinator, saved(s, coordinator).await?.0));
        }
    }
    Ok((id, device))
}

async fn registered_room(s: &AppState, uid: &str) -> ApiResult<i64> {
    sqlx::query_scalar("SELECT id FROM cast_devices WHERE receiver_id=? OR receiver_id=?")
        .bind(format!("upnp:uuid:{uid}_MR"))
        .bind(format!("upnp:uuid:{uid}"))
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(|| {
            ApiError::Conflict("Save the Sonos group coordinator in Cast receivers first.".into())
        })
}

/// Adjust an individual renderer or change a saved Sonos room's grouping.
#[utoipa::path(post,path="/cast/devices/{id}/room",tag="casting",params(("id"=i64,Path)),request_body=RoomAction,responses((status=200,body=Saved)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn room(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(action): Json<RoomAction>,
) -> ApiResult<Json<Saved>> {
    p.require(Scope::Stream)?;
    let changes_group = matches!(action, RoomAction::Join { .. } | RoomAction::Leave);
    // Volume and mute commands must never stall playback on unrelated outputs.
    let registry = if changes_group {
        Some(s.casting.registry.write().await)
    } else {
        None
    };
    let (device, display) = saved(&s, id).await?;
    if let RoomAction::Join { coordinator } = &action {
        registered_room(&s, coordinator).await?;
        if s.casting.active(id) {
            return Err(ApiError::Conflict(
                "Stop playback in this room before grouping it.".into(),
            ));
        }
    }
    let probe = device.clone();
    tokio::task::spawn_blocking(move || probe.room_action(&action))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map_err(ApiError::BadRequest)?;
    if changes_group {
        let mut checks = s
            .casting
            .checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for entry in checks
            .values_mut()
            .filter(|c| c.info.as_ref().is_some_and(|i| i.sonos.is_some()))
        {
            entry.at = None;
            // Keep room names and level controls while peers refresh. Re-probe
            // this room before routing its next playback command.
            entry.requested = Some(Instant::now());
            entry.running = false;
        }
    }
    drop(registry);
    s.casting.probe(id, &device).await?;
    Ok(Json(s.casting.entry(id, device, display)))
}

/// Join this receiver's current session without changing playback.
#[utoipa::path(get,path="/cast/devices/{id}/session",tag="casting",params(("id"=i64,Path)),responses((status=200,body=Snapshot)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn session(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Snapshot>> {
    p.require(Scope::Stream)?;
    let _registry = s.casting.registry.read().await;
    let (id, device) = playback_device(&s, id).await?;
    Ok(Json(host(&s, id, &device)?.snapshot()))
}

/// Rooms use the same registry and group coordinator as ordinary cast controls.
/// Return the canonical id so a Sonos group cannot follow itself.
pub(super) async fn room_host(s: &AppState, id: i64) -> ApiResult<(i64, String, Host)> {
    let _registry = s.casting.registry.read().await;
    let (id, device) = playback_device(s, id).await?;
    let host = host(s, id, &device)?;
    Ok((id, device.name, host))
}

/// Apply one ordered command to the shared session.
#[utoipa::path(post,path="/cast/devices/{id}/session",tag="casting",params(("id"=i64,Path)),request_body=Control,responses((status=200,body=Snapshot),(status=409)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn control(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(c): Json<Control>,
) -> ApiResult<Json<Snapshot>> {
    p.require(Scope::Stream)?;
    if c.command.selects_radio() {
        p.require(Scope::Read)?;
    }
    // Only the owner can introduce provider IDs. Other controllers can
    // operate an existing shared queue without gaining catalogue access.
    if let tonearm_cast::Command::Load { ids, .. } | tonearm_cast::Command::Insert { ids, .. } =
        &c.command
    {
        let remote: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| tonearm_core::is_provider_id(*id))
            .collect();
        if !remote.is_empty() {
            let missing: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM json_each(?) j WHERE NOT EXISTS(
                SELECT 1 FROM provider_tracks t WHERE t.id=j.value AND t.user_id=?))",
            )
            .bind(DbJson(&remote))
            .bind(p.user_id)
            .fetch_one(&s.db)
            .await?;
            if missing {
                return Err(ApiError::NotFound("track"));
            }
        }
    }
    if c.command.has_device_tracks() {
        return Err(ApiError::BadRequest(
            "Choose a receiver on this network.".into(),
        ));
    }
    let _registry = s.casting.registry.read().await;
    let (id, device) = playback_device(&s, id).await?;
    host(&s, id, &device)?
        .control_for(c, Some(p.user_id))
        .await
        .map(Json)
        .map_err(ApiError::Conflict)
}

/// Only the authenticated queue loader owns history. A new owner (or a queue
/// with history paused) ends the previous owner's observation, including skips.
#[derive(Default)]
pub(super) struct Listeners(HashMap<(i64, i64), Counter>);

impl Listeners {
    pub(super) fn observe(
        &mut self,
        receivers: impl IntoIterator<Item = (i64, tonearm_cast::Playback)>,
        now: i64,
    ) -> Vec<(i64, NewPlay)> {
        let mut active = HashMap::new();
        let mut plays = Vec::new();
        for (id, s) in receivers {
            let Some(user) = s.user else { continue };
            let mut counter = self.0.remove(&(id, user)).unwrap_or_default();
            let observation = Observation {
                entry: Some(Entry {
                    key: entry_key((&s.session_id, s.load)),
                    track_id: s.track_id,
                    duration_ms: s.duration_ms,
                }),
                playing: s.playing,
                position_ms: s.position_ms,
                at_ms: now,
            };
            plays.extend(
                counter
                    .observe(observation)
                    .into_iter()
                    .map(|p| (user, p.into())),
            );
            active.insert((id, user), counter);
        }
        for ((_, user), mut counter) in self.0.drain() {
            let stopped = Observation {
                entry: None,
                playing: false,
                position_ms: 0,
                at_ms: now,
            };
            plays.extend(
                counter
                    .observe(stopped)
                    .into_iter()
                    .map(|p| (user, p.into())),
            );
        }
        self.0 = active;
        plays
    }
}

/// The receiver worker publishes duration and owner with the current media, so
/// polling requires neither a database lookup nor a copy of the queue.
pub(crate) async fn record_plays(db: sqlx::SqlitePool, casting: std::sync::Weak<Casting>) {
    let mut listeners = Listeners::default();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let plays = {
            let Some(casting) = casting.upgrade() else {
                return;
            };
            let hosts = casting.hosts.lock().unwrap_or_else(PoisonError::into_inner);
            listeners.observe(
                hosts
                    .iter()
                    .filter_map(|(&id, (_, host))| Some((id, host.playback()?))),
                now_ms(),
            )
        };
        for (user, play) in plays {
            if let Err(e) = tonearm_listening::record_plays(
                &db,
                ListeningScope::Server(user),
                vec![play],
                now_ms(),
            )
            .await
            {
                tracing::warn!("couldn't record receiver play: {e}");
            }
        }
    }
}

/// External controls must not wake an offline receiver or follow it to a
/// different coordinator. Reuse the normal bounded receiver check cache.
pub(super) async fn automation_ready(s: &AppState, id: i64) -> ApiResult<()> {
    let (device, display) = saved(s, id).await?;
    if !s.casting.active(id) {
        let fresh = s
            .casting
            .checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .and_then(|c| c.at)
            .is_some_and(|t| t.elapsed() < CHECK_EVERY);
        if !fresh {
            s.casting.probe(id, &device).await?;
        }
        if !matches!(
            s.casting.entry(id, device, display).status,
            ReceiverStatus::Available | ReceiverStatus::Playing
        ) {
            return Err(ApiError::Conflict(
                "This receiver is busy or offline.".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod listening_tests {
    use super::*;

    #[test]
    fn lights_in_a_grouped_sonos_room_follow_the_registered_coordinator() {
        let casting = Casting::default();
        let room = tonearm_cast::upnp::Room {
            id: "RINCON_REAR".into(),
            name: "Rear".into(),
            coordinator: "RINCON_FRONT".into(),
            members: vec![],
            group_volume: None,
            group_muted: None,
        };
        let checked = Checked {
            info: Some(UpnpInfo {
                sonos: Some(room),
                ..Default::default()
            }),
            ..Default::default()
        };
        casting.checks.lock().unwrap().insert(7, checked);
        let rooms = HashMap::from([("upnp:uuid:RINCON_FRONT_MR".to_owned(), 9)]);
        assert_eq!(casting.lighting_host(7, &rooms), 9);
        assert_eq!(casting.lighting_host(4, &rooms), 4);
        assert_eq!(casting.lighting_host(7, &HashMap::new()), 7);
    }

    #[test]
    fn receiver_counts_only_for_its_loader_and_ends_the_old_queue() {
        let mut listeners = Listeners::default();
        let media = |user, load, position_ms| {
            [(
                42,
                tonearm_cast::Playback {
                    user,
                    session_id: "s1".into(),
                    load,
                    track_id: 10,
                    duration_ms: 60_000,
                    playing: true,
                    position_ms,
                },
            )]
        };
        assert_eq!(listeners.observe(media(Some(1), 1, 0), 0), []);
        assert_eq!(listeners.observe(media(Some(1), 1, 5000), 5000), []);
        let skipped = listeners.observe(media(None, 2, 0), 6000);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, 1);
        assert!(!skipped[0].1.counted);
        assert_eq!(listeners.observe(media(None, 2, 30_000), 36_000), []);
        assert_eq!(listeners.observe(media(Some(2), 3, 0), 37_000), []);
        let counted = listeners.observe(media(Some(2), 3, 30_000), 67_000);
        assert_eq!(counted.len(), 1);
        assert_eq!(counted[0].0, 2);
        assert!(counted[0].1.counted);
        assert_eq!(listeners.observe([], 70_000), []);
    }
}

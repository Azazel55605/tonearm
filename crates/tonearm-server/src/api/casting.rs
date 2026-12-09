//! Saved receivers and their server-owned playback sessions.
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::{Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tonearm_cast::{Control, Device, Grants, Host, Media, Protocol, Snapshot};
use utoipa::ToSchema;

use super::cast_media::MediaCache;
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

#[derive(Debug, Default)]
pub struct Casting {
    pub grants: Arc<Grants>,
    pub cache: Arc<MediaCache>,
    hosts: Mutex<HashMap<i64, (String, Host)>>,
    last_scan: Mutex<Option<(Instant, Vec<Device>)>>,
    registry: RwLock<()>,
    scanning: tokio::sync::Mutex<()>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub id: i64,
    pub device: Device,
    pub active: bool,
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

async fn saved(s: &AppState, id: i64) -> ApiResult<Device> {
    let (data, label): (String, Option<String>) =
        sqlx::query_as("SELECT device,label FROM cast_devices WHERE id=?")
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::NotFound("cast device"))?;
    decode(&data, label)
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
    let grants = s.casting.grants.clone();
    let cache = s.casting.cache.clone();
    let config = s.settings.config.server.clone();
    let runtime = tokio::runtime::Handle::current();
    let source = Arc::new(move |id, receiver: &Device| {
        let base = match &config.cast_base_url {
            Some(base) => base.clone(),
            None => format!(
                "http://{}",
                SocketAddr::new(receiver.local_ip()?, config.port)
            ),
        };
        let track = runtime
            .block_on(cache.prepare(&db, id, receiver.protocol == Protocol::Chromecast))
            .map_err(|e| e.to_string())?
            .description;
        let grant = grants.issue(id)?;
        Ok(Media {
            title: track.title,
            mime: track.mime,
            duration_ms: track.duration_ms,
            url: if receiver.protocol == Protocol::Chromecast {
                format!("{}?chromecast=true", grant.url(&base))
            } else {
                grant.url(&base)
            },
            grant,
        })
    });
    let host = Host::new(device.clone(), source).map_err(ApiError::Internal)?;
    hosts.insert(id, (device.address.clone(), host.clone()));
    Ok(host)
}

/// Saved server outputs visible to all listeners with streaming access.
#[utoipa::path(get,path="/cast/devices",tag="casting",responses((status=200,body=Vec<Saved>)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn devices(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<Saved>>> {
    p.require(Scope::Stream)?;
    let rows: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id,device,label FROM cast_devices ORDER BY id")
            .fetch_all(&s.db)
            .await?;
    let hosts = s
        .casting
        .hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let list = rows
        .into_iter()
        .map(|(id, data, label)| {
            Ok(Saved {
                id,
                device: decode(&data, label)?,
                active: hosts
                    .get(&id)
                    .is_some_and(|(_, h)| h.snapshot().state != tonearm_cast::State::Stopped),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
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
    let device = saved(&s, id).await?;
    let active = s
        .casting
        .hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
        .is_some_and(|(_, h)| h.snapshot().state != tonearm_cast::State::Stopped);
    Ok(Json(Saved { id, device, active }))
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
    if s.casting
        .hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
        .is_some_and(|(_, h)| h.snapshot().state != tonearm_cast::State::Stopped)
    {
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
    for id in ids {
        params.push_bind(id);
    }
    query.push(")");
    let rows = query
        .build_query_as::<super::library::TrackRow>()
        .fetch_all(&s.db)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| super::library::track_dto(r, false))
            .collect(),
    ))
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
    let device = saved(&s, id).await?;
    Ok(Json(host(&s, id, &device)?.snapshot()))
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
    let _registry = s.casting.registry.read().await;
    let device = saved(&s, id).await?;
    host(&s, id, &device)?
        .control(c)
        .await
        .map(Json)
        .map_err(ApiError::Conflict)
}

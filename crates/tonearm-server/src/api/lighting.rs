//! Admin-owned lighting follows the receiver itself, independent of which
//! controller owns its queue or whether a UI is still connected.
use super::{cast_media::MediaCache, providers::library};
use crate::{
    AppState, ArtworkStore,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{Json, extract::State};
use sqlx::SqlitePool;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};
use tonearm_lights::{
    Found, Frames, Light, Status,
    meter::{Follow, Meter},
};

fn receiver(target: &str) -> Option<i64> {
    target
        .strip_prefix("receiver:")?
        .parse()
        .ok()
        .filter(|n: &i64| *n > 0)
}

#[utoipa::path(get,path="/lighting",tag="lighting",responses((status=200,body=Status)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn status(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Status>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.lighting.status()))
}

#[utoipa::path(put,path="/lighting",tag="lighting",request_body=Vec<Light>,responses((status=200,body=Status)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn save(
    State(s): State<AppState>,
    p: Principal,
    Json(lights): Json<Vec<Light>>,
) -> ApiResult<Json<Status>> {
    p.require(Scope::Admin)?;
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM cast_devices")
        .fetch_all(&s.db)
        .await?;
    // Removing a saved receiver must not prevent the admin from fixing
    // several orphaned assignments one at a time.
    let previous = s.lighting.status().lights;
    if lights.iter().any(|l| {
        !receiver(&l.target).is_some_and(|id| ids.contains(&id))
            && !previous.iter().any(|old| {
                old == l
                    || (old.address == l.address
                        && old.target == l.target
                        && l.mode == tonearm_lights::Mode::Off)
            })
    }) {
        return Err(ApiError::BadRequest(
            "Choose a saved receiver for each light.".into(),
        ));
    }
    tokio::task::spawn_blocking(move || s.lighting.save(lights))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map(Json)
        .map_err(ApiError::BadRequest)
}

#[utoipa::path(post,path="/lighting/discover",tag="lighting",responses((status=200,body=Vec<Found>)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn discover(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<Found>>> {
    p.require(Scope::Admin)?;
    tokio::task::spawn_blocking(move || s.lighting.discover())
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map(Json)
        .map_err(ApiError::Conflict)
}

#[derive(Clone)]
struct Sources {
    db: SqlitePool,
    artwork: ArtworkStore,
    cache: std::sync::Weak<MediaCache>,
    runtime: tokio::runtime::Handle,
}

impl Sources {
    async fn provider(&self, id: i64, reactive: bool) -> Option<(Option<String>, Option<Meter>)> {
        let user = library::queue_owner(&self.db, id).await.ok()?;
        let track = library::track(&self.db, user, id).await.ok()?;
        let mix = track
            .provider
            .as_ref()
            .and_then(|r| r.ambient.as_deref().copied());
        let color = async {
            if let Some(mix) = &mix {
                return tonearm_core::ambient::look::color(mix);
            }
            let hash: String = sqlx::query_scalar(
                "SELECT hash FROM provider_artwork WHERE user_id=? AND id=? AND hash IS NOT NULL",
            )
            .bind(user)
            .bind(track.artwork_id?)
            .fetch_one(&self.db)
            .await
            .ok()?;
            let art = self.artwork.read(&hash, Some(160)).await.ok()?;
            Some(
                tonearm_library::artwork::inspect(&art)
                    .ok()?
                    .palette?
                    .vibrant,
            )
        }
        .await;
        let meter = if !reactive {
            None
        } else if let Some(mix) = mix {
            Meter::ambient(mix)
        } else if let Some(staged) = self.cache.upgrade()?.staged(id).await {
            Meter::file(staged.temp.path(), 0)
        } else {
            None
        };
        Some((color, meter))
    }

    fn beats(&self, id: i64) -> Option<tonearm_core::smart_fade::Analysis> {
        if tonearm_core::is_provider_id(id) {
            return None;
        }
        let grid:Option<String>=self.runtime.block_on(sqlx::query_scalar(
            "SELECT json_extract(result,'$.smartFade') FROM track_analysis WHERE track_id=?"
        ).bind(id).fetch_one(&self.db)).ok()?;
        serde_json::from_str(&grid?).ok()
    }

    fn open(&self, id: i64, reactive: bool) -> (Option<String>, Option<Meter>) {
        if tonearm_core::is_provider_id(id) {
            return self
                .runtime
                .block_on(self.provider(id, reactive))
                .unwrap_or_default();
        }
        let row: Option<(String, i64, Option<String>)> = self
            .runtime
            .block_on(
                sqlx::query_as(
                    "SELECT f.path,t.start_ms,coalesce(a.palette_vibrant,a.palette_dominant)
             FROM tracks t JOIN files f ON f.id=t.file_id JOIN albums al ON al.id=t.album_id
             LEFT JOIN artwork a ON a.id=al.artwork_id WHERE t.id=?",
                )
                .bind(id)
                .fetch_optional(&self.db),
            )
            .ok()
            .flatten();
        let Some((path, start, color)) = row else {
            return (None, None);
        };
        let meter = if reactive {
            Meter::file(path.as_ref(), start.try_into().unwrap_or_default())
        } else {
            None
        };
        (color, meter)
    }
}

pub(crate) fn start(s: &AppState) {
    let sources = Sources {
        db: s.db.clone(),
        artwork: s.artwork.clone(),
        cache: Arc::downgrade(&s.casting.cache),
        runtime: tokio::runtime::Handle::current(),
    };
    let hub = Arc::downgrade(&s.lighting);
    let casting = Arc::downgrade(&s.casting);
    tokio::spawn(async move {
        let mut clocks = BTreeMap::<i64, Follow>::new();
        let mut rooms = HashMap::new();
        let mut refresh = Instant::now();
        loop {
            let idle = {
                let (Some(hub), Some(casting)) = (hub.upgrade(), casting.upgrade()) else {
                    return;
                };
                let mut frames = Frames::new();
                let targets = hub.targets();
                let playing = if targets.is_empty() {
                    HashMap::new()
                } else {
                    casting.audible()
                };
                if !playing.is_empty() && Instant::now() >= refresh {
                    let ids = targets
                        .keys()
                        .filter_map(|t| receiver(t))
                        .collect::<Vec<_>>();
                    if let Ok(Ok(found)) = tokio::time::timeout(
                        Duration::from_millis(200),
                        casting.lighting_rooms(&sources.db, &ids),
                    )
                    .await
                    {
                        rooms = found;
                    }
                    refresh = Instant::now() + Duration::from_secs(15);
                }
                // Multiple named rooms can share a single queue and decoder.
                let mut groups = BTreeMap::<i64, (bool, Vec<String>)>::new();
                for (target, reactive) in targets {
                    let Some(id) = receiver(&target) else {
                        continue;
                    };
                    let host = casting.lighting_host(id, &rooms);
                    if playing.contains_key(&host) {
                        let group = groups.entry(host).or_default();
                        group.0 |= reactive;
                        group.1.push(target);
                    }
                }
                clocks.retain(|key, _| groups.contains_key(key));
                for (host, (reactive, devices)) in groups {
                    let track = &playing[&host];
                    let id = track.track_id;
                    let input = sources.clone();
                    let frame = clocks.entry(host).or_default().frame(
                        track.track_id,
                        track.load,
                        reactive,
                        track.position_ms,
                        None,
                        move || {
                            let (color, meter) = input.open(id, reactive);
                            let grid = meter.as_ref().and_then(|_| input.beats(id));
                            (color, meter, grid)
                        },
                    );
                    for target in devices {
                        frames.insert(target, frame.clone());
                    }
                }
                hub.publish(frames);
                clocks.is_empty()
            };
            tokio::time::sleep(Duration::from_millis(if idle { 500 } else { 80 })).await;
        }
    });
}

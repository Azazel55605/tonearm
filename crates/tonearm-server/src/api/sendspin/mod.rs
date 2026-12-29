//! An authenticated Connect target per clocked group. The browser and the
//! Sendspin transport share a single decoder, timeline and bounded PCM cache.
mod api;
mod audio;
mod protocol;
pub(crate) use api::media;
pub use api::*;
pub(crate) use protocol::{browser, discover, incoming};

use crate::{
    artwork_store::ArtworkStore,
    error::{ApiError, ApiResult},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use syncspin_core::noise::Identity;
use tonearm_cast::{Snapshot, State, connect::Request};
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, SignalPath, Stage, StageKind, StageStatus,
};
use utoipa::ToSchema;

const REJOIN: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, sqlx::FromRow, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct Member {
    id: String,
    #[serde(skip)]
    owner: i64,
    name: String,
    kind: String,
    group_id: String,
    group_name: String,
    volume: i64,
    muted: bool,
    delay_ms: i64,
}

#[derive(Debug)]
struct Live {
    serial: u64,
    member: Member,
    ticket: String,
    fallback: bool,
}

#[derive(Default, Debug)]
struct Network {
    players: HashMap<String, Live>,
    groups: HashMap<String, audio::Group>,
    pending: HashMap<String, (String, Instant)>,
    codes: HashMap<String, (i64, Instant)>,
    enrolments: HashMap<String, (i64, String, Instant)>,
    attempts: Vec<Instant>,
    serial: u64,
}

pub(super) struct Target {
    pub id: String,
    pub name: String,
    pub state: State,
    pub current: Option<i64>,
}

pub(crate) struct Service {
    db: SqlitePool,
    art: ArtworkStore,
    identity: Identity,
    epoch: Instant,
    network: Mutex<Network>,
    // Serialise membership writes with socket registration and revocation.
    edit: tokio::sync::Mutex<()>,
    connections: Arc<tokio::sync::Semaphore>,
}
impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sendspin").finish_non_exhaustive()
    }
}
fn random<const N: usize>() -> ApiResult<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(bytes)
}
fn key() -> ApiResult<String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}
fn digest(value: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes()))
}

impl Service {
    pub(crate) async fn start(db: SqlitePool, art: ArtworkStore) -> anyhow::Result<Arc<Self>> {
        sqlx::query("INSERT OR IGNORE INTO sendspin_identity VALUES (1,?)")
            .bind(Identity::generate().secret_base64())
            .execute(&db)
            .await?;
        let secret: String = sqlx::query_scalar("SELECT secret FROM sendspin_identity")
            .fetch_one(&db)
            .await?;
        let service = Arc::new(Self {
            db,
            art,
            identity: Identity::from_secret_base64(&secret)?,
            epoch: Instant::now(),
            network: Mutex::default(),
            edit: tokio::sync::Mutex::default(),
            connections: Arc::new(tokio::sync::Semaphore::new(128)),
        });
        let weak = Arc::downgrade(&service);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                let Some(service) = weak.upgrade() else { break };
                service.sweep().await;
            }
        });
        Ok(service)
    }

    fn lock(&self) -> MutexGuard<'_, Network> {
        self.network.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn now(&self) -> i64 {
        i64::try_from(self.epoch.elapsed().as_micros()).unwrap_or(i64::MAX)
    }

    async fn sweep(&self) {
        let _edit = self.edit.lock().await;
        // A deleted account also revokes all its live sockets.
        if !self.lock().players.is_empty()
            && let Ok(ids) = sqlx::query_scalar::<_, String>("SELECT id FROM sendspin_players")
                .fetch_all(&self.db)
                .await
        {
            self.lock().players.retain(|id, _| ids.contains(id));
        }
        let mut net = self.lock();
        net.pending
            .retain(|_, (_, seen)| seen.elapsed() < Duration::from_secs(15));
        net.enrolments
            .retain(|_, (_, _, end)| *end > Instant::now());
        net.codes.retain(|_, (_, end)| *end > Instant::now());
        let Network {
            players, groups, ..
        } = &mut *net;
        groups.retain(|id, g| {
            if players.values().any(|p| p.member.group_id == *id) {
                g.last_seen = Instant::now();
            }
            g.last_seen.elapsed() < REJOIN
        });
    }

    async fn register(
        &self,
        credential: &str,
        kind: &str,
        fallback: bool,
        discovered: bool,
    ) -> ApiResult<(String, u64)> {
        let _edit = self.edit.lock().await;
        let m: Member =
            sqlx::query_as("SELECT * FROM sendspin_players WHERE credential=? AND kind=?")
                .bind(credential)
                .bind(kind)
                .fetch_optional(&self.db)
                .await?
                .ok_or(ApiError::Unauthorized)?;
        let ticket = key()?;
        let mut net = self.lock();
        // A player may both connect to our advertisement and publish its own.
        // A background dial must never evict a healthy connection.
        if discovered && net.players.contains_key(&m.id) {
            return Err(ApiError::Conflict("Player is already connected.".into()));
        }
        net.pending.remove(credential);
        net.attach(&m)?;
        net.serial = net.serial.wrapping_add(1);
        let serial = net.serial;
        let id = m.id.clone();
        net.players.insert(
            id.clone(),
            Live {
                member: m,
                serial,
                ticket,
                fallback,
            },
        );
        Ok((id, serial))
    }
    pub(super) fn list(&self, user: i64) -> Vec<Target> {
        let net = self.lock();
        net.groups
            .iter()
            .filter(|(id, _)| net.visible(user, id))
            .map(|(id, g)| Target {
                id: id.clone(),
                name: g.name.clone(),
                state: g.state.state,
                current: g.state.queue.get(g.state.index).copied(),
            })
            .collect()
    }
    pub(super) fn observe(&self, user: i64, id: &str) -> ApiResult<(String, Snapshot)> {
        let net = self.lock();
        let g = net
            .groups
            .get(id)
            .filter(|_| net.visible(user, id))
            .ok_or(ApiError::NotFound("available Sendspin group"))?;
        Ok((g.name.clone(), net.snapshot(id, g, self.now())))
    }
    pub(super) fn control(
        self: &Arc<Self>,
        user: i64,
        id: &str,
        request: Request,
    ) -> ApiResult<Snapshot> {
        let mut net = self.lock();
        if !net.visible(user, id) {
            return Err(ApiError::NotFound("available Sendspin group"));
        }
        net.groups
            .get_mut(id)
            .ok_or(ApiError::NotFound("group"))?
            .apply(self, id, request)?;
        Ok(net.snapshot(id, &net.groups[id], self.now()))
    }
}

impl Network {
    fn snapshot(&self, id: &str, group: &audio::Group, now: i64) -> Snapshot {
        let mut view = group.snapshot(now);
        let mut members = self.players.values().filter(|p| p.member.group_id == id);
        let basic = members.clone().any(|p| p.fallback);
        let timed = members.any(|p| !p.fallback);
        let stage = if timed {
            let mut stage = Stage::new(
                StageKind::Transport,
                StageStatus::Modified,
                "Sendspin · 48 kHz · 16-bit stereo",
            );
            stage.output = Some(AudioFormat {
                sample_rate: 48_000,
                channels: 2,
                bit_depth: 16,
                encoding: SampleEncoding::PcmInt,
            });
            stage
                .notes
                .push("The server prepares synchronized PCM for the group.".into());
            if basic {
                stage
                    .notes
                    .push("Some browsers use basic playback with approximate timing.".into());
            }
            stage
        } else {
            Stage::new(
                StageKind::Transport,
                StageStatus::Unknown,
                "Basic browser playback · approximate timing",
            )
        };
        if let Some(details) = view.connect.as_mut() {
            details.signal_path = serde_json::to_value(SignalPath {
                stages: vec![stage],
            })
            .ok();
            details.timed_play = timed && !basic;
        }
        view
    }

    fn visible(&self, user: i64, id: &str) -> bool {
        self.players
            .values()
            .any(|p| p.member.owner == user && p.member.group_id == id)
    }
    fn attach(&mut self, member: &Member) -> ApiResult<()> {
        let group = match self.groups.entry(member.group_id.clone()) {
            std::collections::hash_map::Entry::Vacant(e) => e.insert(audio::Group::new()?),
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
        };
        group.name.clone_from(&member.group_name);
        group.last_seen = Instant::now();
        Ok(())
    }
}

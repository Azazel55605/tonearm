//! Tonearm Connect. Players make outbound authenticated requests only. A
//! command has one delivery and one reply, and never survives a lost player.
pub mod schedules;
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
pub use schedules::run_schedules;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, oneshot};
use tonearm_cast::{
    Snapshot,
    connect::{Action, Choice, Job, Poll, Queue, Report, Request, is_sendspin},
};
use tonearm_listening::now_ms;
use utoipa::ToSchema;

const TTL: Duration = Duration::from_secs(12);
const TIMEOUT: Duration = Duration::from_secs(15);
type Reply = oneshot::Sender<ApiResult<Snapshot>>;

#[derive(Debug)]
struct Pending {
    id: u64,
    user: i64,
    mirror: bool,
    request: Option<Request>,
    reply: Reply,
}
#[derive(Debug)]
struct Player {
    owner: i64,
    browser_session: Option<String>,
    name: String,
    shared: bool,
    seen: Instant,
    snapshot: Snapshot,
    wake: Arc<Notify>,
    pending: Option<Pending>,
}
impl Player {
    fn view(&self, user: i64) -> Snapshot {
        let mut s = self.snapshot.clone();
        if self.owner != user {
            s.continuation = None;
            s.radio = None;
            s.radio_handoff = false;
        }
        s
    }
    fn visible(&self, user: i64) -> bool {
        (self.owner == user || self.shared) && self.seen.elapsed() < TTL
    }
    fn job(&mut self) -> Option<Job> {
        let p = self.pending.as_mut()?;
        if p.reply.is_closed() {
            self.pending = None;
            return None;
        }
        let request = p.request.take()?;
        if (!self.shared && self.owner != p.user) || !request.matches(&self.snapshot) {
            if let Some(p) = self.pending.take() {
                let _ = p.reply.send(Err(changed()));
            }
            return None;
        }
        Some(Job {
            id: p.id,
            guest: p.user != self.owner,
            mirror: p.mirror,
            request,
        })
    }
}
fn changed() -> ApiError {
    ApiError::Conflict("Playback changed. Try again.".into())
}
fn unavailable() -> ApiError {
    ApiError::NotFound("available Connect player")
}
#[derive(Debug, Default)]
pub struct Hub {
    sendspin: Option<Arc<super::sendspin::Service>>,
    players: Mutex<HashMap<String, Player>>,
    counter: AtomicU64,
}
impl Hub {
    pub(crate) fn with_sendspin(service: Arc<super::sendspin::Service>) -> Self {
        Self {
            sendspin: Some(service),
            ..Self::default()
        }
    }
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Player>> {
        let mut players = self.players.lock().unwrap_or_else(PoisonError::into_inner);
        players.retain(|_, p| {
            p.seen.elapsed() < TTL || p.pending.as_ref().is_some_and(|j| !j.reply.is_closed())
        });
        players
    }

    fn update(
        &self,
        key: &str,
        user: i64,
        report: Report,
        browser_session: Option<&str>,
    ) -> ApiResult<Option<Arc<Notify>>> {
        let mut players = self.lock();
        if report.name.trim().is_empty()
            || report.name.len() > 256
            || u32::try_from(report.position_ms).is_err()
        {
            return Err(ApiError::BadRequest("Invalid player details.".into()));
        }
        if let Some(snapshot) = report.snapshot {
            if snapshot.connect.is_none()
                || snapshot.session_id.is_empty()
                || !(snapshot.queue.is_empty() || Queue::from_snapshot(&snapshot).valid())
            {
                return Err(ApiError::BadRequest("Invalid player state.".into()));
            }
            let p = players.entry(key.into()).or_insert_with(|| Player {
                owner: user,
                browser_session: browser_session.map(str::to_owned),
                name: String::new(),
                shared: false,
                seen: Instant::now(),
                snapshot: Snapshot::default(),
                wake: Arc::default(),
                pending: None,
            });
            if p.owner != user || p.browser_session.as_deref() != browser_session {
                return Err(ApiError::Forbidden);
            }
            if p.snapshot.session_id != snapshot.session_id {
                p.pending = None;
            }
            p.snapshot = snapshot;
        }
        let Some(p) = players.get_mut(key).filter(|p| p.owner == user) else {
            return Ok(None);
        };
        p.name = report.name;
        p.shared = browser_session.is_none() && report.shared;
        p.snapshot.position_ms = report.position_ms;
        p.seen = Instant::now();
        if let Some(ack) = report.ack
            && p.pending
                .as_ref()
                .is_some_and(|j| j.id == ack.id && j.request.is_none())
            && let Some(j) = p.pending.take()
        {
            let result = if !p.shared && p.owner != j.user {
                Err(unavailable())
            } else if let Some(e) = ack.error {
                Err(ApiError::Conflict(e))
            } else {
                Ok(p.view(j.user))
            };
            let _ = j.reply.send(result);
        }
        Ok(Some(p.wake.clone()))
    }
    pub(super) fn owned(&self, user: i64, id: &str) -> bool {
        self.lock()
            .get(id)
            .is_some_and(|p| p.owner == user && p.visible(user))
    }

    /// Position reports arrive about a second apart. Project a playing
    /// snapshot to the instant the room samples it, without changing its revision.
    pub(super) fn observe(&self, user: i64, id: &str) -> ApiResult<(String, Snapshot)> {
        if is_sendspin(id)
            && let Some(s) = &self.sendspin
        {
            return s.observe(user, id);
        }
        let players = self.lock();
        let player = players
            .get(id)
            .filter(|p| p.visible(user))
            .ok_or_else(unavailable)?;
        let mut snapshot = player.view(user);
        snapshot.continuation = None;
        if snapshot.state == tonearm_cast::State::Playing {
            snapshot.position_ms = snapshot.position_ms.saturating_add(
                u64::try_from(player.seen.elapsed().as_millis()).unwrap_or_default(),
            );
        }
        Ok((player.name.clone(), snapshot))
    }

    pub(super) async fn dispatch(
        &self,
        user: i64,
        id: &str,
        request: Request,
    ) -> ApiResult<Snapshot> {
        self.deliver(user, id, request, false).await
    }

    pub(super) async fn deliver(
        &self,
        user: i64,
        id: &str,
        request: Request,
        mirror: bool,
    ) -> ApiResult<Snapshot> {
        if is_sendspin(id)
            && let Some(s) = &self.sendspin
        {
            return s.control(user, id, request, mirror);
        }
        if !request.valid_for(id) {
            return Err(ApiError::BadRequest(
                "Choose tracks from the server library.".into(),
            ));
        }
        let (reply, rx) = oneshot::channel();
        {
            let mut players = self.lock();
            let p = players
                .get_mut(id)
                .filter(|p| p.visible(user))
                .ok_or_else(unavailable)?;
            if (p.owner != user || mirror)
                && (matches!(
                    request.action,
                    Action::AdoptRadio { .. } | Action::Scene { .. }
                ) || matches!(&request.action, Action::Transfer{queue,..} if queue.continuation.is_some()))
            {
                return Err(ApiError::Forbidden);
            }
            // A station must never evaluate a guest's seed against the
            // player's private playlists or listening history.
            if p.owner != user
                && let tonearm_cast::connect::Action::Transport { control } = &request.action
                && control.command.selects_radio()
            {
                return Err(ApiError::Conflict(
                    "Start radio on a player signed into your account.".into(),
                ));
            }
            if p.owner != user && introduces_provider_tracks(&request) {
                return Err(ApiError::Conflict(
                    "Choose a player on your account for provider music.".into(),
                ));
            }
            if matches!(request.action, tonearm_cast::connect::Action::Align { .. })
                && !p.snapshot.connect.as_ref().is_some_and(|d| d.timed_play)
            {
                return Err(ApiError::Conflict(
                    "Update the player to use timed playback.".into(),
                ));
            }
            if !request.matches(&p.snapshot) {
                return Err(changed());
            }
            if p.pending.as_ref().is_some_and(|j| !j.reply.is_closed()) {
                return Err(ApiError::Conflict("This player is busy. Try again.".into()));
            }
            p.pending = Some(Pending {
                id: self.counter.fetch_add(1, Ordering::Relaxed),
                user,
                mirror,
                request: Some(request),
                reply,
            });
            p.wake.notify_one();
        }
        tokio::time::timeout(TIMEOUT, rx)
            .await
            .map_err(|_| ApiError::Conflict("The player didn't respond in time.".into()))?
            .map_err(|_| unavailable())?
    }
}

fn access(p: &Principal) -> ApiResult<i64> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    p.session_id.ok_or(ApiError::Forbidden)
}

fn introduces_provider_tracks(request: &Request) -> bool {
    use tonearm_cast::{Command, connect::Action};
    let ids = match &request.action {
        Action::Transfer { queue, .. } => &queue.ids,
        Action::Transport { control } => match &control.command {
            Command::Load { ids, .. } | Command::Insert { ids, .. } => ids,
            _ => return false,
        },
        _ => return false,
    };
    ids.iter().copied().any(tonearm_core::is_provider_id)
}

/// Row IDs can be reused after logout. Derive a public opaque player ID
/// from the login's verifier, so a new session cannot inherit old alarms.
pub(super) async fn player_id(s: &AppState, p: &Principal) -> ApiResult<String> {
    let hash: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM sessions WHERE id=? AND user_id=?")
            .bind(access(p)?)
            .bind(p.user_id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::Unauthorized)?;
    Ok(public_id(&hash))
}

pub(super) fn public_id(hash: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(hash))
}

#[utoipa::path(post,path="/connect/report",tag="connect",request_body=Report,responses((status=200,body=Poll)),security(("bearer"=[])))]
pub async fn report(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Report>,
) -> ApiResult<Json<Poll>> {
    let id = player_id(&s, &p).await?;
    poll(&s, p.user_id, &id, body, None).await
}

pub(super) async fn poll(
    s: &AppState,
    user: i64,
    id: &str,
    body: Report,
    browser_session: Option<&str>,
) -> ApiResult<Json<Poll>> {
    let Some(wake) = s.connect.update(id, user, body, browser_session)? else {
        return Ok(Json(Poll {
            refresh: true,
            job: None,
        }));
    };
    // A notify permit survives the race between updating state and going to sleep.
    let _ = tokio::time::timeout(Duration::from_secs(1), wake.notified()).await;
    let mut players = s.connect.lock();
    let player = players.get_mut(id).filter(|v| Arc::ptr_eq(&v.wake, &wake));
    Ok(Json(Poll {
        refresh: player.is_none(),
        job: player.and_then(Player::job),
    }))
}

#[utoipa::path(delete,path="/connect/report",tag="connect",responses((status=204)),security(("bearer"=[])))]
pub async fn withdraw(State(s): State<AppState>, p: Principal) -> ApiResult<StatusCode> {
    let id = player_id(&s, &p).await?;
    remove_player(s.connect.as_ref(), &id);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn remove_browser_tabs(hub: &Hub, session: &str) {
    hub.lock().retain(|_, player| {
        if player.browser_session.as_deref() == Some(session) {
            player.wake.notify_one();
            false
        } else {
            true
        }
    });
}

pub(super) fn remove_player(hub: &Hub, id: &str) {
    if let Some(old) = hub.lock().remove(id) {
        old.wake.notify_one();
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub(super) struct ConnectPlayer {
    pub id: String,
    pub name: String,
    pub mine: bool,
    pub here: bool,
    state: tonearm_cast::State,
    current: Option<i64>,
    output: String,
    outputs: Vec<Choice>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct Checkpoint {
    saved_at: i64,
    queue: Queue,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ConnectDirectory {
    players: Vec<ConnectPlayer>,
    resume: Option<Checkpoint>,
    schedules: Vec<schedules::Alarm>,
}

pub(super) fn players(s: &AppState, user: i64, me: &str) -> Vec<ConnectPlayer> {
    let mut players: Vec<_> = s
        .connect
        .lock()
        .iter()
        .filter(|(_, player)| player.visible(user))
        .filter_map(|(id, player)| {
            let view = &player.snapshot;
            let details = view.connect.as_ref()?;
            Some(ConnectPlayer {
                id: id.clone(),
                name: player.name.clone(),
                mine: player.owner == user,
                here: id == me,
                state: view.state,
                current: view.queue.get(view.index).copied(),
                output: details.output.clone(),
                outputs: details.outputs.clone(),
            })
        })
        .collect();
    players.extend(s.sendspin.list(user).into_iter().map(|view| ConnectPlayer {
        id: view.id,
        name: view.name,
        mine: true,
        here: false,
        state: view.state,
        current: view.current,
        output: "Sendspin".into(),
        outputs: vec![],
    }));
    players.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    players
}

/// Live players visible to this login plus private resume and schedule data.
#[utoipa::path(get,path="/connect",tag="connect",responses((status=200,body=ConnectDirectory)),security(("bearer"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<ConnectDirectory>> {
    let me = player_id(&s, &p).await?;
    let players = players(&s, p.user_id, &me);
    let resume: Option<(i64, sqlx::types::Json<Queue>)> =
        sqlx::query_as("SELECT saved_at,queue FROM connect_resume WHERE user_id=?")
            .bind(p.user_id)
            .fetch_optional(&s.db)
            .await?;
    let resume = resume.map(|(saved_at, q)| Checkpoint {
        saved_at,
        queue: q.0,
    });
    let schedules = schedules::list(&s.db, p.user_id).await?;
    Ok(Json(ConnectDirectory {
        players,
        resume,
        schedules,
    }))
}

#[utoipa::path(get,path="/connect/players/{id}",tag="connect",params(("id"=String,Path)),responses((status=200,body=Snapshot)),security(("bearer"=[])))]
pub async fn player(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Snapshot>> {
    access(&p)?;
    if is_sendspin(&id) {
        return Ok(Json(s.sendspin.observe(p.user_id, &id)?.1));
    }
    let players = s.connect.lock();
    let v = players
        .get(&id)
        .filter(|v| v.visible(p.user_id))
        .ok_or_else(unavailable)?;
    Ok(Json(v.view(p.user_id)))
}

#[utoipa::path(post,path="/connect/players/{id}",tag="connect",params(("id"=String,Path)),request_body=Request,responses((status=200,body=Snapshot),(status=409)),security(("bearer"=[])))]
pub async fn control(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(r): Json<Request>,
) -> ApiResult<Json<Snapshot>> {
    access(&p)?;
    if matches!(r.action, Action::Scene { .. }) {
        return Err(ApiError::Forbidden);
    }
    Ok(Json(s.connect.dispatch(p.user_id, &id, r).await?))
}

#[utoipa::path(post,path="/connect/resume",tag="connect",request_body=Queue,responses((status=204)),security(("bearer"=[])))]
pub async fn save(
    State(s): State<AppState>,
    p: Principal,
    Json(q): Json<Queue>,
) -> ApiResult<StatusCode> {
    access(&p)?;
    if !q.valid() {
        return Err(ApiError::BadRequest("Invalid saved queue.".into()));
    }
    sqlx::query(
        "INSERT INTO connect_resume(user_id,saved_at,queue) VALUES(?,?,?)
         ON CONFLICT(user_id) DO UPDATE SET saved_at=excluded.saved_at,queue=excluded.queue",
    )
    .bind(p.user_id)
    .bind(now_ms())
    .bind(sqlx::types::Json(q))
    .execute(&s.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete,path="/connect/resume",tag="connect",responses((status=204)),security(("bearer"=[])))]
pub async fn forget(State(s): State<AppState>, p: Principal) -> ApiResult<StatusCode> {
    access(&p)?;
    sqlx::query("DELETE FROM connect_resume WHERE user_id=?")
        .bind(p.user_id)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

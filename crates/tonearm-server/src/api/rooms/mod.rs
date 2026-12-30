//! Listening rooms live only while the host's login is valid. The leader
//! retains its regular queue and stays usable when every controller closes.
mod playback;
pub mod requests;
mod sync;

use super::casting;
use crate::{
    AppState,
    auth::{self, Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
pub(super) use playback::{Endpoint, Target};
use requests::{Board, HOST, Song};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sync::Follower;
use tokio::sync::Mutex as AsyncMutex;
use tonearm_cast::{Command, Snapshot, State as Transport};
use tonearm_listening::now_ms;
use utoipa::ToSchema;

const LIFETIME_MS: i64 = 12 * 60 * 60 * 1000;

#[derive(Default)]
pub(crate) struct Rooms(Mutex<HashMap<String, Arc<Room>>>);

impl Rooms {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Arc<Room>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn get(&self, id: &str) -> ApiResult<Arc<Room>> {
        self.lock().get(id).cloned().ok_or_else(missing)
    }
    fn available(map: &HashMap<String, Arc<Room>>, target: &Target) -> ApiResult<()> {
        if map.values().any(|r| {
            r.leader.target == *target
                || r.data()
                    .followers
                    .iter()
                    .any(|f| f.output.target == *target)
        }) {
            Err(ApiError::Conflict(
                "That output is already in a listening room.".into(),
            ))
        } else {
            Ok(())
        }
    }
    fn add(&self, room: &Arc<Room>) -> ApiResult<()> {
        let mut map = self.lock();
        Self::available(&map, &room.leader.target)?;
        if map.len() >= 64 || map.values().filter(|r| r.user == room.user).count() >= 4 {
            return Err(ApiError::Conflict(
                "End another listening room first.".into(),
            ));
        }
        map.insert(room.id.clone(), room.clone());
        Ok(())
    }
    fn attach(&self, room: &Room, follower: Arc<Follower>) -> ApiResult<()> {
        let map = self.lock();
        if !map.contains_key(&room.id) {
            return Err(missing());
        }
        Self::available(&map, &follower.output.target)?;
        let mut data = room.data();
        if data.followers.len() >= 7 {
            return Err(ApiError::Conflict(
                "Use at most eight outputs per room.".into(),
            ));
        }
        data.followers.push(follower);
        Ok(())
    }
}

struct Room {
    id: String,
    user: i64,
    login: Vec<u8>,
    name: String,
    expires_at: i64,
    leader: Endpoint,
    pause_history: bool,
    searches: tokio::sync::Semaphore,
    inner: Mutex<Data>,
    // Serializes automatic queue edits, host commands and closing this room.
    controls: AsyncMutex<()>,
}
#[derive(Default)]
struct Data {
    board: Board,
    followers: Vec<Arc<Follower>>,
    status: Option<playback::Status>,
    committed: Option<(usize, Song)>,
    held: bool,
    error: Option<String>,
    closed: bool,
}
fn missing() -> ApiError {
    ApiError::NotFound("listening room")
}
fn label(input: &str) -> ApiResult<String> {
    let name = input.trim();
    if !(1..=64).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ApiError::Unprocessable(
            "Choose a name of 1 to 64 characters.".into(),
        ));
    }
    Ok(name.into())
}
impl Room {
    fn data(&self) -> MutexGuard<'_, Data> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
    async fn authorized(&self, s: &AppState) -> ApiResult<()> {
        if self.expires_at <= now_ms() || self.data().closed {
            return Err(missing());
        }
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sessions
             WHERE user_id=? AND token_hash=? AND expires_at>unixepoch())",
        )
        .bind(self.user)
        .bind(&self.login)
        .fetch_one(&s.db)
        .await?;
        if live && !self.data().closed {
            Ok(())
        } else {
            Err(missing())
        }
    }
    fn view(&self, data: &Data, who: u64) -> Value {
        let mut value = json!({
            "id":self.id,"name":self.name,"expiresAt":self.expires_at,
            "playback":data.status,"queued":data.committed.as_ref().map(|(_,song)|song),
            "held":data.held,"requests":data.board.view(who),"serverMs":now_ms(),
        });
        if who == HOST {
            value["leader"] = json!(self.leader);
            value["followers"] = json!(data.followers.iter().map(|f| f.view()).collect::<Vec<_>>());
            value["guests"] = json!(data.board.roster());
            value["invitesEnabled"] = json!(data.board.enabled());
            value["error"] = json!(data.error);
        }
        value
    }
    fn host_view(&self) -> Json<Value> {
        Json(self.view(&self.data(), HOST))
    }

    // Both components are URL-safe tokens. Let the host supply the reachable
    // server base URL, including any reverse proxy prefix. The fragment never
    // goes to the server when a guest opens the link.
    fn invitation(&self, invite: Option<&str>) -> Json<Value> {
        let Json(mut view) = self.host_view();
        let path = invite.map(|token| format!("listen#room={}&invite={token}", self.id));
        view["invite"] = json!(invite);
        view["invitePath"] = json!(path);
        Json(view)
    }
}

fn access(p: &Principal) -> ApiResult<i64> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    p.session_id.ok_or(ApiError::Forbidden)
}
async fn owned(s: &AppState, p: &Principal, id: &str) -> ApiResult<Arc<Room>> {
    access(p)?;
    let room = s.rooms.get(id)?;
    if room.user != p.user_id {
        return Err(missing());
    }
    room.authorized(s).await?;
    Ok(room)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoomCreate {
    name: String,
    leader: Target,
    #[serde(default)]
    guests: bool,
    #[serde(default)]
    pause_history: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ListeningAction {
    Invite {
        enabled: bool,
    },
    Kick {
        guest_id: u64,
    },
    Request {
        track_id: i64,
    },
    Vote {
        request_id: u64,
        up: bool,
    },
    Dismiss {
        request_id: u64,
    },
    Attach {
        target: Target,
        #[serde(default)]
        offset_ms: i64,
    },
    Detach {
        target: Target,
    },
    Offset {
        target: Target,
        offset_ms: i64,
    },
    Resync {
        target: Target,
    },
    /// Guard scheduled transport against a different queue or a new leader session.
    SceneTransport {
        session_id: String,
        revision: u64,
        play: bool,
    },
    Play,
    Pause,
    Stop,
    Next,
    Seek {
        position_ms: u32,
    },
}

/// Clock sample for native Connect players. Do not cache.
#[utoipa::path(get,path="/rooms/clock",tag="rooms",responses((status=200,body=Object)),security(("bearer"=[])))]
pub async fn clock(p: Principal) -> ApiResult<Json<Value>> {
    access(&p)?;
    Ok(Json(json!({"serverMs":now_ms()})))
}

#[utoipa::path(get,path="/rooms",tag="rooms",responses((status=200,body=Object)),security(("bearer"=[]),("cookie"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Value>> {
    access(&p)?;
    let rooms: Vec<_> = s
        .rooms
        .lock()
        .values()
        .filter(|r| r.user == p.user_id)
        .cloned()
        .collect();
    let mut rows = Vec::new();
    for room in rooms {
        if room.authorized(&s).await.is_ok() {
            rows.push(json!({"id":room.id,"name":room.name,"leader":room.leader,"expiresAt":room.expires_at}));
        }
    }
    Ok(Json(json!({"rooms":rows})))
}

/// Attach to the selected output without replacing the current queue.
#[utoipa::path(post,path="/rooms",tag="rooms",request_body=RoomCreate,responses((status=201,body=Object)),security(("bearer"=[]),("cookie"=[])))]
pub async fn create(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<RoomCreate>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let session = access(&p)?;
    let name = label(&body.name)?;
    let login = sqlx::query_scalar("SELECT token_hash FROM sessions WHERE id=? AND user_id=?")
        .bind(session)
        .bind(p.user_id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let (leader, snapshot) = Endpoint::resolve(&s, p.user_id, body.leader).await?;
    let mut data = Data::default();
    let invite = data.board.invite(body.guests)?;
    data.status = Some(playback::status(&s, &snapshot, None).await?);
    let room = Arc::new(Room {
        id: auth::new_token("room_")?.0,
        user: p.user_id,
        login,
        name,
        expires_at: now_ms() + LIFETIME_MS,
        leader,
        pause_history: body.pause_history,
        searches: tokio::sync::Semaphore::new(2),
        inner: Mutex::new(data),
        controls: AsyncMutex::new(()),
    });
    s.rooms.add(&room)?;
    let view = room.invitation(invite.as_deref());
    tokio::spawn(playback::run(s, room));
    Ok((StatusCode::CREATED, view))
}

#[utoipa::path(get,path="/rooms/{id}",tag="rooms",params(("id"=String,Path)),responses((status=200,body=Object)),security(("bearer"=[]),("cookie"=[])))]
pub async fn get(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    Ok(owned(&s, &p, &id).await?.host_view())
}

#[utoipa::path(post,path="/rooms/{id}",tag="rooms",params(("id"=String,Path)),request_body=ListeningAction,responses((status=200,body=Object)),security(("bearer"=[]),("cookie"=[])))]
pub async fn act(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(action): Json<ListeningAction>,
) -> ApiResult<Json<Value>> {
    let room = owned(&s, &p, &id).await?;
    // If a webview closes after sending Next, finish the ordered edit and
    // release its ballot reservation even when the response is abandoned.
    tokio::spawn(apply(s, room, action))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
}

async fn apply(s: AppState, room: Arc<Room>, action: ListeningAction) -> ApiResult<Json<Value>> {
    let _guard = room.controls.lock().await;
    room.authorized(&s).await?;
    match action {
        ListeningAction::Invite { enabled } => {
            let invite = room.data().board.invite(enabled)?;
            return Ok(room.invitation(invite.as_deref()));
        }
        ListeningAction::Kick { guest_id } => room.data().board.kick(guest_id)?,
        ListeningAction::Request { track_id } => {
            let track = requests::song(&s, track_id).await?;
            room.data().board.request(HOST, track)?;
        }
        ListeningAction::Vote { request_id, up } => room.data().board.vote(HOST, request_id, up)?,
        ListeningAction::Dismiss { request_id } => room.data().board.dismiss(request_id)?,
        ListeningAction::Attach { target, offset_ms } => {
            sync::attach(&s, &room, target, offset_ms).await?;
        }
        ListeningAction::Detach { target } => sync::detach(&s, &room, &target).await?,
        ListeningAction::Offset { target, offset_ms } => {
            sync::configure(&room, &target, Some(offset_ms))?;
        }
        ListeningAction::Resync { target } => sync::configure(&room, &target, None)?,
        other => playback::host(&s, &room, other).await?,
    }
    Ok(room.host_view())
}

#[utoipa::path(delete,path="/rooms/{id}",tag="rooms",params(("id"=String,Path)),responses((status=204)),security(("bearer"=[]),("cookie"=[])))]
pub async fn end(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let room = owned(&s, &p, &id).await?;
    tokio::spawn(async move {
        let _guard = room.controls.lock().await;
        sync::close(&s, &room).await;
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

//! A bounded, room-local ballot. Guest credentials are separate from logins.
//! The key used to detect a rescan is never included in the public song DTO.
use super::{ApiError, ApiResult, AppState, Json, Path, Room, State, Value, json};
use crate::auth::{hash_token, new_token};
use axum::http::{HeaderMap, header::AUTHORIZATION};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};
use utoipa::ToSchema;

pub(super) const HOST: u64 = 0;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct Song {
    pub id: i64,
    title: String,
    artist: String,
    album: String,
    pub duration_ms: i64,
    #[serde(skip)]
    key: String,
}

pub(super) async fn song(s: &AppState, id: i64) -> ApiResult<Song> {
    sqlx::query_as("SELECT id,title,artist,album,duration_ms,key FROM listening_tracks WHERE id=?")
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound("library track"))
}

async fn search(s: &AppState, query: &str) -> ApiResult<Vec<Song>> {
    let q = query.trim();
    if !(2..=100).contains(&q.chars().count()) {
        return Err(ApiError::BadRequest(
            "Search with 2 to 100 characters.".into(),
        ));
    }
    Ok(sqlx::query_as(
        "SELECT id,title,artist,album,duration_ms,key FROM listening_tracks
        WHERE instr(lower(title || ' ' || artist || ' ' || album),lower(?1))>0
        ORDER BY title=?1 COLLATE NOCASE DESC,title COLLATE NOCASE,id LIMIT 25",
    )
    .bind(q)
    .fetch_all(&s.db)
    .await?)
}

#[derive(Debug)]
struct Guest {
    hash: Vec<u8>,
    name: String,
    period: Instant,
    actions: u8,
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub id: u64,
    pub song: Song,
    by: u64,
    name: String,
    votes: HashSet<u64>,
    pub since: Instant,
}

#[derive(Default, Debug)]
pub(super) struct Board {
    invite: Option<Vec<u8>>,
    guests: BTreeMap<u64, Guest>,
    entries: Vec<Entry>,
    serial: u64,
    locked: Option<u64>,
}

fn invalid() -> ApiError {
    ApiError::Unauthorized
}
impl Board {
    pub fn enabled(&self) -> bool {
        self.invite.is_some()
    }
    pub fn invite(&mut self, enabled: bool) -> ApiResult<Option<String>> {
        let issued = enabled.then(|| new_token("tai_")).transpose()?;
        self.invite = issued.as_ref().map(|(_, hash)| hash.clone());
        self.guests.clear();
        // Rotating the link revokes existing sessions as well as future joins.
        self.entries
            .retain(|e| e.by == HOST || Some(e.id) == self.locked);
        for e in &mut self.entries {
            e.votes.retain(|id| *id == HOST);
        }
        Ok(issued.map(|(token, _)| token))
    }
    fn join(&mut self, invite: &str, name: &str) -> ApiResult<(u64, String)> {
        if invite.len() != 47 || self.invite.as_ref() != Some(&hash_token(invite)) {
            return Err(invalid());
        }
        let name = super::label(name)?;
        if self.guests.len() >= 64 {
            return Err(ApiError::TooManyRequests);
        }
        let (token, hash) = new_token("tag_")?;
        self.serial += 1;
        self.guests.insert(
            self.serial,
            Guest {
                hash,
                name,
                period: Instant::now(),
                actions: 0,
            },
        );
        Ok((self.serial, token))
    }
    fn identify(&mut self, headers: &HeaderMap, charge: bool) -> ApiResult<u64> {
        let token = headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer tag_"))
            .filter(|v| v.len() == 43)
            .ok_or_else(invalid)?;
        let hash = hash_token(&format!("tag_{token}"));
        let (&id, guest) = self
            .guests
            .iter_mut()
            .find(|(_, g)| g.hash == hash)
            .ok_or_else(invalid)?;
        if charge {
            if guest.period.elapsed() >= Duration::from_secs(60) {
                guest.period = Instant::now();
                guest.actions = 0;
            }
            if guest.actions >= 40 {
                return Err(ApiError::TooManyRequests);
            }
            guest.actions += 1;
        }
        Ok(id)
    }
    pub fn kick(&mut self, guest: u64) -> ApiResult<()> {
        self.guests
            .remove(&guest)
            .ok_or(ApiError::NotFound("guest"))?;
        self.entries.retain_mut(|e| {
            e.votes.remove(&guest);
            e.by != guest || Some(e.id) == self.locked
        });
        Ok(())
    }
    pub fn roster(&self) -> Vec<Value> {
        self.guests
            .iter()
            .map(|(&id, g)| json!({"id":id,"name":g.name}))
            .collect()
    }
    pub fn request(&mut self, who: u64, song: Song) -> ApiResult<()> {
        let name = if who == HOST {
            "Host".to_owned()
        } else {
            self.guests.get(&who).ok_or_else(invalid)?.name.clone()
        };
        if let Some(e) = self.entries.iter_mut().find(|e| e.song.key == song.key) {
            if Some(e.id) != self.locked {
                e.votes.insert(who);
            }
            return Ok(());
        }
        if self.entries.len() >= 100
            || (who != HOST && self.entries.iter().filter(|e| e.by == who).count() >= 3)
        {
            return Err(ApiError::Conflict(
                "Wait for a request to play before adding more.".into(),
            ));
        }
        self.serial += 1;
        self.entries.push(Entry {
            id: self.serial,
            song,
            by: who,
            name,
            votes: HashSet::from([who]),
            since: Instant::now(),
        });
        Ok(())
    }
    fn editable(&self, id: u64) -> ApiResult<()> {
        if self.locked == Some(id) {
            return Err(ApiError::Conflict(
                "That request is already being queued.".into(),
            ));
        }
        if !self.entries.iter().any(|e| e.id == id) {
            return Err(ApiError::NotFound("request"));
        }
        Ok(())
    }
    pub fn vote(&mut self, who: u64, id: u64, up: bool) -> ApiResult<()> {
        self.editable(id)?;
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            if up {
                e.votes.insert(who);
            } else {
                e.votes.remove(&who);
            }
        }
        Ok(())
    }
    pub fn dismiss(&mut self, id: u64) -> ApiResult<()> {
        self.editable(id)?;
        self.entries.retain(|e| e.id != id);
        Ok(())
    }
    fn ranked(&self) -> Vec<&Entry> {
        let mut rows: Vec<_> = self.entries.iter().collect();
        rows.sort_by_key(|e| (std::cmp::Reverse(e.votes.len()), e.id));
        rows
    }
    pub fn view(&self, who: u64) -> Vec<Value> {
        self.ranked()
            .into_iter()
            .map(|e| {
                let mut item = json!({
                    "id":e.id, "track":e.song, "votes":e.votes.len(),
                    "voted":e.votes.contains(&who), "mine":e.by==who,
                    "requestedBy":e.name, "queuing":Some(e.id)==self.locked
                });
                if who == HOST {
                    item["guestId"] = json!(e.by);
                }
                item
            })
            .collect()
    }
    pub fn reserve(&mut self) -> Option<Entry> {
        let entry = (*self.ranked().first()?).clone();
        self.locked = Some(entry.id);
        Some(entry)
    }
    pub fn oldest(&self) -> Option<Duration> {
        self.entries.first().map(|e| e.since.elapsed())
    }
    pub fn finish(&mut self, id: u64, remove: bool) {
        self.locked = None;
        self.entries.retain(|e| {
            (!remove || e.id != id) && (e.by == HOST || self.guests.contains_key(&e.by))
        });
    }
}

impl Song {
    pub fn matches(&self, other: &Self) -> bool {
        self.key == other.key && self.id == other.id
    }
}

#[derive(Deserialize, ToSchema)]
pub struct Join {
    invite: String,
    name: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GuestAction {
    Search { query: String },
    Request { track_id: i64 },
    Vote { request_id: u64, up: bool },
}

#[utoipa::path(post,path="/rooms/{id}/join",tag="rooms",params(("id"=String,Path)),request_body=Join,responses((status=200,body=Object)))]
pub async fn join(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Join>,
) -> ApiResult<Json<Value>> {
    let room = s.rooms.get(&id)?;
    room.authorized(&s).await?;
    let mut data = room.data();
    if data.closed {
        return Err(super::missing());
    }
    let (guest, token) = data.board.join(&body.invite, &body.name)?;
    Ok(Json(
        json!({"token":token,"guestId":guest,"room":room.view(&data,guest)}),
    ))
}

impl Room {
    fn guest_view(&self, who: u64) -> ApiResult<Json<Value>> {
        let data = self.data();
        if data.closed || !data.board.guests.contains_key(&who) {
            return Err(invalid());
        }
        Ok(Json(self.view(&data, who)))
    }
}

async fn authenticate(
    s: &AppState,
    id: &str,
    headers: &HeaderMap,
    charge: bool,
) -> ApiResult<(std::sync::Arc<Room>, u64)> {
    let room = s.rooms.get(id)?;
    let who = room.data().board.identify(headers, charge)?;
    room.authorized(s).await?;
    Ok((room, who))
}

/// Use only the guest bearer issued by join. A normal login cookie is ignored.
#[utoipa::path(get,path="/rooms/{id}/guest",tag="rooms",params(("id"=String,Path)),responses((status=200,body=Object)),security(("bearer"=[])))]
pub async fn status(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let (room, who) = authenticate(&s, &id, &headers, false).await?;
    room.guest_view(who)
}

#[utoipa::path(post,path="/rooms/{id}/guest",tag="rooms",params(("id"=String,Path)),request_body=GuestAction,responses((status=200,body=Object)),security(("bearer"=[])))]
pub async fn act(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(action): Json<GuestAction>,
) -> ApiResult<Json<Value>> {
    let (room, who) = authenticate(&s, &id, &headers, true).await?;
    match action {
        GuestAction::Search { query } => {
            let _slot = room
                .searches
                .try_acquire()
                .map_err(|_| ApiError::TooManyRequests)?;
            let tracks = search(&s, &query).await?;
            room.data().board.identify(&headers, false)?;
            return Ok(Json(json!({"tracks":tracks})));
        }
        GuestAction::Request { track_id } => {
            let track = song(&s, track_id).await?;
            room.data().board.request(who, track)?;
        }
        GuestAction::Vote { request_id, up } => {
            let mut data = room.data();
            data.board.identify(&headers, false)?;
            data.board.vote(who, request_id, up)?;
        }
    }
    room.guest_view(who)
}

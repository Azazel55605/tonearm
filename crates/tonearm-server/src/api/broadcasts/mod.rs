//! Private scheduled stations. Only the owner can change a published programme.
//! Concrete server tracks are frozen until republished so every listener hears
//! the same draw, independent of their own favourites or when they joined.
mod clock;
mod publish;

use super::listening::ServerItems;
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
use clock::Clock;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, types::Json as DbJson};
use tonearm_listening::{Catalog, now_ms};

fn invalid(message: &str) -> ApiError {
    ApiError::Unprocessable(message.into())
}
fn missing() -> ApiError {
    ApiError::NotFound("station")
}
fn access(p: &Principal) -> ApiResult<()> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Source {
    Tracks { track_ids: Vec<i64> },
    Playlist { id: String },
    Mix { id: String },
    Recipe { id: String },
    Station { id: String },
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Programme {
    name: String,
    days: Vec<i8>,
    minute: i16,
    source: Source,
}

#[derive(sqlx::FromRow)]
struct Station {
    id: String,
    owner: i64,
    name: String,
    zone: String,
    artwork_id: Option<i64>,
    requests: bool,
    schedule: DbJson<Vec<Programme>>,
    revision: i64,
    published_ms: i64,
}

async fn station(db: &mut SqliteConnection, user: i64, id: &str) -> ApiResult<Station> {
    sqlx::query_as(
        "SELECT * FROM broadcasts WHERE id=?1 AND (owner=?2 OR EXISTS(
        SELECT 1 FROM broadcast_members WHERE station=?1 AND user_id=?2))",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(db)
    .await?
    .ok_or_else(missing)
}
async fn owned(db: &mut SqliteConnection, user: i64, id: &str) -> ApiResult<Station> {
    let s = station(db, user, id).await?;
    if user != s.owner {
        return Err(ApiError::Forbidden);
    }
    Ok(s)
}
fn summary(s: &Station, user: i64) -> Value {
    json!({"id":s.id,"name":s.name,"timeZone":s.zone,"artworkId":s.artwork_id,"requests":s.requests,
      "revision":s.revision,"publishedMs":s.published_ms,"owner":user==s.owner,"programmeCount":s.schedule.len()})
}
async fn detail(db: &mut SqliteConnection, s: &Station, user: i64) -> ApiResult<Value> {
    let mut out = summary(s, user);
    out["programmes"] = Value::Array(
        s.schedule
            .iter()
            .map(|show| {
                let mut v = json!({"name":show.name,"days":show.days,"minute":show.minute});
                if user == s.owner {
                    v["source"] = json!(show.source);
                }
                v
            })
            .collect(),
    );
    if user == s.owner {
        let members: Vec<(i64, String)> = sqlx::query_as(
            "SELECT u.id,u.username FROM users u JOIN broadcast_members m ON m.user_id=u.id
             WHERE m.station=? ORDER BY u.username",
        )
        .bind(&s.id)
        .fetch_all(&mut *db)
        .await?;
        out["members"] = Value::Array(
            members
                .into_iter()
                .map(|(id, name)| json!({"userId":id,"username":name}))
                .collect(),
        );
        let missing: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM broadcast_tracks b
             LEFT JOIN tracks t ON t.id=b.track_id AND b.duration_ms=t.duration_ms
             WHERE b.station=? AND t.id IS NULL",
        )
        .bind(&s.id)
        .fetch_one(db)
        .await?;
        out["unavailable"] = json!(missing);
    }
    Ok(out)
}

#[utoipa::path(get,path="/broadcasts",tag="broadcasts",responses((status=200,body=Value)),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    let rows: Vec<Station> = sqlx::query_as(
        "SELECT * FROM broadcasts WHERE owner=?1 OR id IN
        (SELECT station FROM broadcast_members WHERE user_id=?1) ORDER BY name COLLATE NOCASE,id",
    )
    .bind(p.user_id)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(Value::Array(
        rows.iter().map(|b| summary(b, p.user_id)).collect(),
    )))
}

#[utoipa::path(get,path="/broadcasts/{id}",tag="broadcasts",params(("id"=String,Path)),responses((status=200,body=Value)),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn get(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    let mut db = s.db.begin().await?;
    let b = station(&mut db, p.user_id, &id).await?;
    let result = detail(&mut db, &b, p.user_id).await?;
    db.commit().await?;
    Ok(Json(result))
}

#[utoipa::path(post,path="/broadcasts",tag="broadcasts",request_body=Value,responses((status=201,body=Value)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn create(
    State(s): State<AppState>,
    p: Principal,
    Json(input): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    Ok((
        StatusCode::CREATED,
        Json(publish::save(&s, &p, None, input).await?),
    ))
}
#[utoipa::path(put,path="/broadcasts/{id}",tag="broadcasts",params(("id"=String,Path)),request_body=Value,responses((status=200,body=Value),(status=409,description="Schedule changed")),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn edit(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(input): Json<Value>,
) -> ApiResult<Json<Value>> {
    Ok(Json(publish::save(&s, &p, Some(id), input).await?))
}
#[utoipa::path(delete,path="/broadcasts/{id}",tag="broadcasts",params(("id"=String,Path)),responses((status=204)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn delete(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    access(&p)?;
    let rows = sqlx::query("DELETE FROM broadcasts WHERE id=? AND owner=?")
        .bind(id)
        .bind(p.user_id)
        .execute(&s.db)
        .await?;
    if rows.rows_affected() == 0 {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    username: String,
}

#[utoipa::path(put,path="/broadcasts/{id}/members",tag="broadcasts",params(("id"=String,Path)),request_body=Value,responses((status=204)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn invite(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(input): Json<Invite>,
) -> ApiResult<StatusCode> {
    access(&p)?;
    let mut db = s.db.begin_with("BEGIN IMMEDIATE").await?;
    owned(&mut db, p.user_id, &id).await?;
    let user: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username=?")
        .bind(crate::auth::check_username(&input.username)?)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ApiError::NotFound("user"))?;
    if user == p.user_id {
        return Err(invalid("You already own this station."));
    }
    sqlx::query("INSERT OR IGNORE INTO broadcast_members(station,user_id) VALUES(?,?)")
        .bind(&id)
        .bind(user)
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete,path="/broadcasts/{id}/members/{user}",tag="broadcasts",params(("id"=String,Path),("user"=i64,Path)),responses((status=204)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn revoke(
    State(s): State<AppState>,
    p: Principal,
    Path((id, user)): Path<(String, i64)>,
) -> ApiResult<StatusCode> {
    access(&p)?;
    let mut db = s.db.begin_with("BEGIN IMMEDIATE").await?;
    if p.user_id != user {
        owned(&mut db, p.user_id, &id).await?;
    }
    if sqlx::query("DELETE FROM broadcast_members WHERE station=? AND user_id=?")
        .bind(&id)
        .bind(user)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(missing());
    }
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    track_id: i64,
}

#[utoipa::path(post,path="/broadcasts/{id}/requests",tag="broadcasts",params(("id"=String,Path)),request_body=Value,responses((status=200,body=Value)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn request(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(input): Json<Request>,
) -> ApiResult<Json<Value>> {
    access(&p)?;
    let mut db = s.db.begin_with("BEGIN IMMEDIATE").await?;
    let b = station(&mut db, p.user_id, &id).await?;
    if !b.requests {
        return Err(ApiError::Forbidden);
    }
    let ms: i64 = sqlx::query_scalar(
        "SELECT duration_ms FROM tracks WHERE id=? AND duration_ms BETWEEN 1000 AND 1800000
         AND id NOT IN (SELECT id FROM discovery_exclusions)",
    )
    .bind(input.track_id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| invalid("Choose a library track up to 30 minutes long."))?;
    let now = now_ms();
    sqlx::query("DELETE FROM broadcast_requests WHERE station=? AND at_ms<?")
        .bind(&id)
        .bind(now - 16 * tonearm_listening::DAY_MS)
        .execute(&mut *db)
        .await?;
    let (total, duplicate): (i64, bool) = sqlx::query_as(
        "SELECT count(*),coalesce(max(requester=? OR track_id=?),0)
        FROM broadcast_requests WHERE station=? AND at_ms>?",
    )
    .bind(p.user_id)
    .bind(input.track_id)
    .bind(&id)
    .bind(now)
    .fetch_one(&mut *db)
    .await?;
    if total >= 20 || duplicate {
        return Err(ApiError::Conflict(
            "The request queue is full or this request is already pending.".into(),
        ));
    }
    let start = Clock::read(&mut db, &b, now).await?.next_slot(now, ms)?;
    sqlx::query(
        "INSERT INTO broadcast_requests(station,requester,at_ms,duration_ms,track_id) VALUES(?,?,?,?,?)",
    )
    .bind(&id)
    .bind(p.user_id)
    .bind(start)
    .bind(ms)
    .bind(input.track_id)
    .execute(&mut *db)
    .await?;
    db.commit().await?;
    Ok(Json(json!({"startMs":start,"endMs":start+ms})))
}

#[utoipa::path(get,path="/broadcasts/{id}/live",tag="broadcasts",params(("id"=String,Path)),responses((status=200,body=Value)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn live(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    access(&p)?;
    let mut db = s.db.begin().await?;
    let b = station(&mut db, p.user_id, &id).await?;
    let now = now_ms();
    let clock = Clock::read(&mut db, &b, now).await?;
    let queue = clock.line(now, 1, 6);
    let recent = queue
        .first()
        .map_or_else(Vec::new, |t| clock.line(t.start_ms - 1, -1, 5));
    let ids: Vec<_> = queue.iter().chain(&recent).map(|t| t.track_id).collect();
    let tracks = ServerItems(p.role, p.user_id).tracks(&mut db, &ids).await?;
    let render = |entries: &[clock::Slot]| {
        entries
            .iter()
            .map(|t| {
                json!({
                    "track":tracks.get(&t.track_id),
                    "programme":b.schedule[t.programme].name,
                    "requested":t.requested,
                    "startMs":t.start_ms,
                    "endMs":t.end_ms
                })
            })
            .collect::<Vec<_>>()
    };
    db.commit().await?;
    Ok(Json(json!({
        "station":summary(&b,p.user_id),
        "serverTimeMs":now,
        "nextProgrammeMs":clock.next_show(now),
        "positionMs":queue.first().map(|t|now-t.start_ms),
        "queue":render(&queue),
        "recent":render(&recent)
    })))
}

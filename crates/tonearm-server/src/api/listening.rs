//! Favourites, listening history, stats and mixes of the authenticated account.
use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, RawQuery, State, rejection::JsonRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use sqlx::SqliteConnection;
use tonearm_listening::{Catalog, Error, Scope as ListeningScope, execute, now_ms, request};

use super::dto::{Album, Artist, Track};
use super::library::{AlbumRow, ArtistRow, TrackRow, track_dto};
use crate::AppState;
use crate::auth::{Principal, Role, Scope};
use crate::error::{ApiError, ApiResult, ErrorBody};

/// Library objects as the library endpoints return them.
pub(super) struct ServerItems(pub(super) Role, pub(super) i64);

impl Catalog for ServerItems {
    type Track = Track;
    type Album = Album;
    type Artist = Artist;
    async fn tracks(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Track>> {
        let rows: Vec<TrackRow> = sqlx::query_as(
            "SELECT * FROM track_details WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(sqlx::types::Json(ids))
        .fetch_all(&mut *db)
        .await?;
        let remote = super::providers::library::tracks(db, self.1, ids).await?;
        Ok(rows
            .into_iter()
            .map(|t| (t.id, track_dto(t, self.0 == Role::Admin)))
            .chain(remote.into_iter().map(|t| (t.id, t)))
            .collect())
    }
    async fn albums(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Album>> {
        let rows: Vec<AlbumRow> = sqlx::query_as(
            "SELECT * FROM album_summaries WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(sqlx::types::Json(ids))
        .fetch_all(db)
        .await?;
        Ok(rows
            .into_iter()
            .map(Album::from)
            .map(|a| (a.id, a))
            .collect())
    }
    async fn artists(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Artist>> {
        let rows: Vec<ArtistRow> = sqlx::query_as(
            "SELECT * FROM artist_summaries WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(sqlx::types::Json(ids))
        .fetch_all(db)
        .await?;
        Ok(rows
            .into_iter()
            .map(Artist::from)
            .map(|a| (a.id, a))
            .collect())
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        match e {
            Error::Conflict => Self::Conflict(e.to_string()),
            Error::Forbidden => Self::Forbidden,
            Error::NotFound(what) => Self::NotFound(what),
            Error::Invalid(message) => Self::Unprocessable(message),
            Error::Route | Error::Body(_) => Self::BadRequest(e.to_string()),
            Error::Database(e) => e.into(),
        }
    }
}

type Input = Result<Json<Value>, JsonRejection>;

fn body(b: Input) -> ApiResult<Option<Value>> {
    b.map(|Json(v)| Some(v))
        .map_err(|e| ApiError::BadRequest(e.body_text()))
}

/// Parses with the shared router (the device bridge uses the same one), checks scopes, runs.
async fn call(
    s: &AppState,
    p: &Principal,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> ApiResult<Response> {
    let req = request(method, path, body)?;
    let origin = matches!(
        req,
        tonearm_listening::Request::Discovery(tonearm_listening::discovery::Action::Origin(_))
    );
    p.require(if origin { Scope::Admin } else { Scope::Read })?;
    if req.writes() && !origin {
        // Changing personal data or reporting plays needs a playback-capable token, as for playlists.
        p.require(Scope::Stream)?;
    }
    let reply = execute(
        &s.db,
        ListeningScope::Server(p.user_id),
        &ServerItems(p.role, p.user_id),
        req,
        now_ms(),
    )
    .await?;
    Ok(match reply {
        Some(v) => Json(v).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// Private library tools. Mutations also require stream scope.
#[utoipa::path(post,path="/personal",tag="listening",request_body=Value,responses((status=200,description="Personal library result"),(status=204),(status=409)),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn personal(
    State(s): State<AppState>,
    p: Principal,
    input: Input,
) -> ApiResult<Response> {
    call(&s, &p, "POST", "personal", body(input)?).await
}

/// Every favourite id, per kind.
#[utoipa::path(get, path="/favourites/ids", tag="listening",
    responses((status=200, description="`{tracks, albums, artists}` id lists, newest first")),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn favourite_ids(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "GET", "favourites/ids", None).await
}

/// Favourites of one kind (`track`, `album` or `artist`), newest first.
#[utoipa::path(get, path="/favourites", tag="listening", params(("kind"=String, Query)),
    responses((status=200, description="`{items: [{addedAt, item}]}`"), (status=400, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn favourites(
    State(s): State<AppState>,
    p: Principal,
    RawQuery(q): RawQuery,
) -> ApiResult<Response> {
    call(
        &s,
        &p,
        "GET",
        &format!("favourites?{}", q.unwrap_or_default()),
        None,
    )
    .await
}

/// Adds a favourite.
#[utoipa::path(put, path="/favourites/{kind}/{id}", tag="listening", params(("kind"=String, Path), ("id"=i64, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn favourite_add(
    State(s): State<AppState>,
    p: Principal,
    Path((kind, id)): Path<(String, String)>,
) -> ApiResult<Response> {
    call(&s, &p, "PUT", &format!("favourites/{kind}/{id}"), None).await
}

/// Removes a favourite.
#[utoipa::path(delete, path="/favourites/{kind}/{id}", tag="listening", params(("kind"=String, Path), ("id"=i64, Path)),
    responses((status=204)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn favourite_remove(
    State(s): State<AppState>,
    p: Principal,
    Path((kind, id)): Path<(String, String)>,
) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("favourites/{kind}/{id}"), None).await
}

/// Records plays: a batch of at most 5,000, each once by its id.
#[utoipa::path(post, path="/plays", tag="listening",
    responses((status=200, description="Newly recorded count and optional deferredIds for future-dated plays. An entirely future-dated batch returns 422."), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn plays_record(
    State(s): State<AppState>,
    p: Principal,
    b: Input,
) -> ApiResult<Response> {
    call(&s, &p, "POST", "plays", body(b)?).await
}

/// Counted plays, newest first, in pages.
#[utoipa::path(get, path="/plays", tag="listening", params(("before"=Option<i64>, Query), ("limit"=Option<i64>, Query)),
    responses((status=200, description="`{plays, next}`")), security(("bearer"=["read"]),("cookie"=[])))]
pub async fn plays_list(
    State(s): State<AppState>,
    p: Principal,
    RawQuery(q): RawQuery,
) -> ApiResult<Response> {
    call(
        &s,
        &p,
        "GET",
        &format!("plays?{}", q.unwrap_or_default()),
        None,
    )
    .await
}

/// Clears the whole history.
#[utoipa::path(delete, path="/plays", tag="listening", responses((status=204)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn plays_clear(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "DELETE", "plays", None).await
}

/// Removes one play.
#[utoipa::path(delete, path="/plays/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn play_remove(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("plays/{id}"), None).await
}

/// Totals and top 10 artists, albums and tracks for a period.
#[utoipa::path(get, path="/stats", tag="listening", params(("period"=String, Query)),
    responses((status=200, description="`{period, listenedMs, plays, artists, albums, tracks, hours}`; `hours` lists `[startMs, listenedMs]` per UTC hour, at most for the last year")),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn stats(
    State(s): State<AppState>,
    p: Principal,
    RawQuery(q): RawQuery,
) -> ApiResult<Response> {
    call(
        &s,
        &p,
        "GET",
        &format!("stats?{}", q.unwrap_or_default()),
        None,
    )
    .await
}

/// Ready-made mixes that have tracks, then smart playlists.
#[utoipa::path(get, path="/mixes", tag="listening", responses((status=200, description="Mix summaries")),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn mixes(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "GET", "mixes", None).await
}

/// One mix or smart playlist with its tracks.
#[utoipa::path(get, path="/mixes/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="`{mix, tracks}`"), (status=404, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn mix(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "GET", &format!("mixes/{id}"), None).await
}

/// Creates a smart playlist.
#[utoipa::path(post, path="/smart-playlists", tag="listening",
    responses((status=201, description="The smart playlist"), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn smart_create(
    State(s): State<AppState>,
    p: Principal,
    b: Input,
) -> ApiResult<Response> {
    let reply = call(&s, &p, "POST", "smart-playlists", body(b)?).await?;
    Ok((StatusCode::CREATED, reply).into_response())
}

/// Counts what a set of rules matches, for the editor.
#[utoipa::path(post, path="/smart-playlists/preview", tag="listening",
    responses((status=200, description="`{trackCount, durationMs}`"), (status=422, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn smart_preview(
    State(s): State<AppState>,
    p: Principal,
    b: Input,
) -> ApiResult<Response> {
    call(&s, &p, "POST", "smart-playlists/preview", body(b)?).await
}

/// One smart playlist's name and rules.
#[utoipa::path(get, path="/smart-playlists/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="The smart playlist"), (status=404, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn smart_get(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "GET", &format!("smart-playlists/{id}"), None).await
}

/// Replaces a smart playlist's name and rules.
#[utoipa::path(put, path="/smart-playlists/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="The smart playlist"), (status=404, body=ErrorBody), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn smart_update(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    b: Input,
) -> ApiResult<Response> {
    call(&s, &p, "PUT", &format!("smart-playlists/{id}"), body(b)?).await
}

/// Deletes a smart playlist.
#[utoipa::path(delete, path="/smart-playlists/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn smart_delete(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("smart-playlists/{id}"), None).await
}

/// Fresh library radio selection for an authenticated listener. Does not record plays.
#[utoipa::path(post,path="/radio/next",tag="listening",request_body=Value,
    responses((status=200,description="Ordered tracks from a station seed"),(status=404,body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn radio_next(State(s): State<AppState>, p: Principal, b: Input) -> ApiResult<Response> {
    call(&s, &p, "POST", "radio/next", body(b)?).await
}

/// Private reusable radio stations, most recently edited first.
#[utoipa::path(get,path="/radio/stations",tag="listening",
    responses((status=200,description="Saved stations")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn stations(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "GET", "radio/stations", None).await
}

/// Creates a radio station.
#[utoipa::path(post, path="/radio/stations", tag="listening", request_body=Value,
    responses((status=201, description="The radio station"), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn station_create(
    State(s): State<AppState>,
    p: Principal,
    b: Input,
) -> ApiResult<Response> {
    let reply = call(&s, &p, "POST", "radio/stations", body(b)?).await?;
    Ok((StatusCode::CREATED, reply).into_response())
}

/// One radio station's name and seed and discovery level.
#[utoipa::path(get, path="/radio/stations/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="The radio station"), (status=404, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn station_get(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "GET", &format!("radio/stations/{id}"), None).await
}

/// Replaces a radio station's name and seed and discovery level.
#[utoipa::path(put, path="/radio/stations/{id}", request_body=Value, tag="listening", params(("id"=String, Path)),
    responses((status=200, description="The radio station"), (status=404, body=ErrorBody), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn station_update(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    b: Input,
) -> ApiResult<Response> {
    call(&s, &p, "PUT", &format!("radio/stations/{id}"), body(b)?).await
}

/// Deletes a radio station.
#[utoipa::path(delete, path="/radio/stations/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn station_delete(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("radio/stations/{id}"), None).await
}

#[utoipa::path(post,path="/discovery/picks",tag="listening", request_body=Value, responses((status=200,description="Personal discovery")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn picks(State(s): State<AppState>, p: Principal, input: Input) -> ApiResult<Response> {
    call(&s, &p, "POST", "discovery/picks", body(input)?).await
}

#[utoipa::path(post,path="/discovery/preview",tag="listening", request_body=Value, responses((status=200,description="Personal discovery")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn preview(State(s): State<AppState>, p: Principal, input: Input) -> ApiResult<Response> {
    call(&s, &p, "POST", "discovery/preview", body(input)?).await
}

#[utoipa::path(get,path="/discovery/recipes",tag="listening", responses((status=200,description="Personal discovery")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn recipes(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "GET", "discovery/recipes", None).await
}

#[utoipa::path(post,path="/discovery/recipes",tag="listening", request_body=Value, responses((status=200,description="Personal discovery")),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn create_recipe(
    State(s): State<AppState>,
    p: Principal,
    input: Input,
) -> ApiResult<Response> {
    call(&s, &p, "POST", "discovery/recipes", body(input)?).await
}

#[utoipa::path(get,path="/discovery/recipes/{id}",tag="listening", params(("id"=String,Path)), responses((status=200,description="Personal discovery")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn recipe(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "GET", &format!("discovery/recipes/{id}"), None).await
}

#[utoipa::path(put,path="/discovery/recipes/{id}",tag="listening", params(("id"=String,Path)), request_body=Value, responses((status=200,description="Personal discovery")),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn update_recipe(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    input: Input,
) -> ApiResult<Response> {
    call(
        &s,
        &p,
        "PUT",
        &format!("discovery/recipes/{id}"),
        body(input)?,
    )
    .await
}

#[utoipa::path(delete,path="/discovery/recipes/{id}",tag="listening", params(("id"=String,Path)), responses((status=204,description="Personal discovery")),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn delete_recipe(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("discovery/recipes/{id}"), None).await
}
#[utoipa::path(post,path="/discovery/map",tag="listening",request_body=Value,responses((status=200,description="Artist origins and unmapped artists")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn music_map(
    State(s): State<AppState>,
    p: Principal,
    input: Input,
) -> ApiResult<Response> {
    call(&s, &p, "POST", "discovery/map", body(input)?).await
}

#[utoipa::path(post,path="/discovery/universe",tag="listening",request_body=Value,responses((status=200,description="Audio similarity graph")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn universe(
    State(s): State<AppState>,
    p: Principal,
    input: Input,
) -> ApiResult<Response> {
    call(&s, &p, "POST", "discovery/universe", body(input)?).await
}

#[utoipa::path(put,path="/discovery/origin",tag="listening",request_body=Value,responses((status=204,description="Shared library origin saved or reset")),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn origin(State(s): State<AppState>, p: Principal, input: Input) -> ApiResult<Response> {
    p.require(Scope::Admin)?;
    call(&s, &p, "PUT", "discovery/origin", body(input)?).await
}

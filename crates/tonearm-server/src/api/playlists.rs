//! Playlists visible to the authenticated account.
pub mod members;
use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use sqlx::SqliteConnection;
use tonearm_playlists::{
    AddResult, Catalog, Change, Create, Edit, Entries, Error, Order, Playlist, Reply, Request,
    Scope as PlaylistScope, Summary, Tracks, execute,
};

use super::dto::Track;
use super::library::{TrackRow, track_dto};
use crate::AppState;
use crate::auth::{Principal, Role, Scope};
use crate::error::{ApiError, ApiResult, ErrorBody};

struct ServerTracks(Role);

impl Catalog for ServerTracks {
    type Track = Track;
    async fn tracks(
        &self,
        db: &mut SqliteConnection,
        playlist: &str,
    ) -> sqlx::Result<HashMap<i64, Track>> {
        let rows: Vec<TrackRow> = sqlx::query_as(
            "SELECT td.* FROM playlist_entries e JOIN track_details td ON td.id=e.track_id WHERE e.playlist_id=?",
        ).bind(playlist).fetch_all(db).await?;
        Ok(rows
            .into_iter()
            .map(|t| (t.id, track_dto(t, self.0 == Role::Admin)))
            .collect())
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        match e {
            Error::NotFound => Self::NotFound("playlist"),
            Error::Forbidden => Self::Forbidden,
            Error::Conflict => Self::Conflict(e.to_string()),
            Error::MissingTracks | Error::Limit | Error::Invalid(_) => {
                Self::Unprocessable(e.to_string())
            }
            Error::Body(_) | Error::Route => Self::BadRequest(e.to_string()),
            Error::Database(e) => e.into(),
        }
    }
}

type Input<T> = Result<Json<T>, JsonRejection>;

fn input<T>(body: Input<T>) -> ApiResult<T> {
    body.map(|Json(value)| value).map_err(|e| match e.status() {
        StatusCode::UNPROCESSABLE_ENTITY => ApiError::Unprocessable(e.body_text()),
        _ => ApiError::BadRequest(e.body_text()),
    })
}

async fn run(state: &AppState, p: &Principal, req: Request<'_>) -> ApiResult<Json<Reply<Track>>> {
    p.require(Scope::Read)?;
    if !matches!(req, Request::List | Request::Get(_)) {
        // Editing personal playback requires a playback-capable token; browsing tokens stay read-only.
        p.require(Scope::Stream)?;
    }
    Ok(Json(
        execute(
            &state.db,
            PlaylistScope::Server(p.user_id),
            &ServerTracks(p.role),
            req,
        )
        .await?,
    ))
}

/// Lists owned and shared playlists, most recently changed first.
#[utoipa::path(get, path="/playlists", tag="playlists",
    responses((status=200,body=Vec<Summary>)), security(("bearer"=["read"]),("cookie"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Reply<Track>>> {
    run(&s, &p, Request::List).await
}

/// Creates a playlist, retaining the first occurrence of each track.
#[utoipa::path(post, path="/playlists", tag="playlists", request_body=Create,
    responses((status=201,body=Playlist<Track>),(status=422,body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn create(
    State(s): State<AppState>,
    p: Principal,
    body: Input<Create>,
) -> ApiResult<(StatusCode, Json<Reply<Track>>)> {
    Ok((
        StatusCode::CREATED,
        run(&s, &p, Request::Create(input(body)?)).await?,
    ))
}

/// Gets the ordered entries, including any unavailable tracks.
#[utoipa::path(get, path="/playlists/{id}", tag="playlists", params(("id"=String,Path)),
    responses((status=200,body=Playlist<Track>),(status=404,body=ErrorBody)), security(("bearer"=["read"]),("cookie"=[])))]
pub async fn get(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Reply<Track>>> {
    run(&s, &p, Request::Get(&id)).await
}

/// Changes the name or description.
#[utoipa::path(patch, path="/playlists/{id}", tag="playlists", params(("id"=String,Path)), request_body=Edit,
    responses((status=200,body=Playlist<Track>),(status=404,body=ErrorBody),(status=422,body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn edit(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    body: Input<Edit>,
) -> ApiResult<Json<Reply<Track>>> {
    run(&s, &p, Request::Change(&id, Change::Edit(input(body)?))).await
}

/// Appends missing tracks in the requested order.
#[utoipa::path(post, path="/playlists/{id}/tracks", tag="playlists", params(("id"=String,Path)), request_body=Tracks,
    responses((status=200,body=AddResult<Track>),(status=404,body=ErrorBody),(status=422,body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn add(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    body: Input<Tracks>,
) -> ApiResult<Json<Reply<Track>>> {
    run(&s, &p, Request::Change(&id, Change::Add(input(body)?))).await
}

/// Removes the specified entries, ignoring already removed entries.
#[utoipa::path(post, path="/playlists/{id}/tracks/remove", tag="playlists", params(("id"=String,Path)), request_body=Entries,
    responses((status=200,body=Playlist<Track>),(status=404,body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn remove(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    body: Input<Entries>,
) -> ApiResult<Json<Reply<Track>>> {
    run(&s, &p, Request::Change(&id, Change::Remove(input(body)?))).await
}

/// Reorders every entry once. A stale version or entry list returns a conflict.
#[utoipa::path(put, path="/playlists/{id}/order", tag="playlists", params(("id"=String,Path)), request_body=Order,
    responses((status=200,body=Playlist<Track>),(status=404,body=ErrorBody),(status=409,body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn reorder(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    body: Input<Order>,
) -> ApiResult<Json<Reply<Track>>> {
    run(&s, &p, Request::Change(&id, Change::Reorder(input(body)?))).await
}

/// Deletes a playlist and its entries.
#[utoipa::path(delete, path="/playlists/{id}", tag="playlists", params(("id"=String,Path)),
    responses((status=204),(status=404,body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn delete(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = run(&s, &p, Request::Change(&id, Change::Delete)).await?;
    Ok(StatusCode::NO_CONTENT)
}

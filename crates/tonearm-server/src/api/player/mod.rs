//! Signed-in listeners. The player has a separate cookie, routes and session
//! namespace from admin, native clients, guest invites and kiosk pairing.
mod audio;
mod tabs;

use super::{
    auth, casting, connect,
    dto::{Credentials, Page, Paging, Track},
    folders, library, listening, media, playback, playlists,
};
use crate::{
    AppState,
    auth::{self as identity, PLAYER_PREFIX, PlayerCredential, Principal},
    error::{ApiError, ApiResult},
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use serde_json::{Value, json};
use tonearm_cast::{Control, Snapshot};

const COOKIE: &str = "tonearm_player";
const CLIENT: &str = "x-tonearm-player";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/logout", post(logout))
        .route("/library/stats", get(library::stats))
        .route("/library/folders", get(folders::list_folders))
        .route("/library/folders/tracks", get(folders::folder_tracks))
        .route("/artists", get(library::list_artists))
        .route("/artists/{id}", get(library::get_artist))
        .route("/artists/{id}/tracks", get(library::artist_tracks))
        .route("/albums", get(library::list_albums))
        .route("/albums/{id}", get(library::get_album))
        .route("/tracks", get(tracks))
        .route("/tracks/{id}", get(library::get_track))
        .route("/tracks/{id}/lyrics", get(library::get_lyrics))
        .route("/tracks/{id}/audio", get(audio::stream))
        .route("/artwork/{id}", get(media::artwork))
        .route("/search", get(library::search))
        .route("/discovery/map", post(listening::music_map))
        .route("/discovery/universe", post(listening::universe))
        .route("/playlists", get(playlists::list).post(playlists::create))
        .route(
            "/playlists/{id}",
            get(playlists::get)
                .patch(playlists::edit)
                .delete(playlists::delete),
        )
        .route("/playlists/{id}/tracks", post(playlists::add))
        .route("/playlists/{id}/tracks/remove", post(playlists::remove))
        .route("/playlists/{id}/order", put(playlists::reorder))
        .route(
            "/playlists/{id}/members",
            get(playlists::members::list).put(playlists::members::share),
        )
        .route(
            "/playlists/{id}/members/{user}",
            delete(playlists::members::remove),
        )
        .route("/outputs", get(outputs))
        .route(
            "/connect/tabs/{tab}",
            post(tabs::report).delete(tabs::withdraw),
        )
        .route(
            "/connect/players/{id}",
            get(connect::player).post(control_player),
        )
        .route(
            "/cast/devices/{id}/session",
            get(casting::session).post(control_receiver),
        )
        .route("/cast/queue/tracks", get(casting::tracks))
        .route("/playback", post(playback::report))
        .route_layer(middleware::from_fn(bound))
        .route("/login", post(login))
        .route("/session", get(session))
        .layer(middleware::from_fn(protect))
}

fn credential(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(name, value)| *name == COOKIE && value.starts_with(PLAYER_PREFIX))
        .map(|(_, v)| v)
}

fn cookie(headers: &HeaderMap, value: &str, age: i64) -> HeaderValue {
    // Origin reflects the public scheme even behind a TLS terminating proxy.
    let secure = if headers
        .get(header::ORIGIN)
        .is_some_and(|h| h.as_bytes().starts_with(b"https://"))
    {
        "; Secure"
    } else {
        ""
    };
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; Path=/api/v1/player; HttpOnly; SameSite=Strict; Max-Age={age}{secure}"
    ))
    .expect("session token contains only cookie-safe characters")
}

async fn protect(req: Request, next: Next) -> ApiResult<Response> {
    if (!req.method().is_safe() && !req.headers().contains_key(CLIENT))
        || req
            .headers()
            .get("sec-fetch-site")
            .is_some_and(|s| s == "cross-site" || s == "same-site")
    {
        return Err(ApiError::Forbidden);
    }
    let mut res = next.run(req).await;
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(res)
}

// A stale tab must never play or write as the account that replaced it.
// The public Connect identifier has no authority without the HttpOnly cookie.
fn context(token: &str) -> String {
    connect::public_id(&identity::hash_token(token))
}

async fn bound(mut req: Request, next: Next) -> ApiResult<Response> {
    let token = credential(req.headers()).ok_or(ApiError::Unauthorized)?;
    let expected = context(token);
    let matches = req
        .headers()
        .get(CLIENT)
        .is_some_and(|v| v == expected.as_str())
        || (req.method().is_safe()
            && url::form_urlencoded::parse(req.uri().query().unwrap_or_default().as_bytes())
                .any(|(k, v)| k == "context" && v == expected));
    if !matches {
        return Err(ApiError::Unauthorized);
    }
    let credential = PlayerCredential(token.to_owned());
    req.extensions_mut().insert(credential);
    Ok(next.run(req).await)
}

async fn describe(s: &AppState, token: &str) -> ApiResult<Json<Value>> {
    let p = identity::authenticate_for(s, token, true)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let u = auth::load_user(s, p.user_id).await?;
    Ok(Json(json!({
        "context": context(token),
        "user": { "id": u.id, "username": u.username, "displayName": u.display_name },
        "audio": audio::capabilities().await
    })))
}

async fn login(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Credentials>,
) -> ApiResult<Response> {
    let id = auth::verify_login(&s, body).await?;
    let token =
        identity::session_with_prefix(&s, id, Some("Tonearm browser player".into()), PLAYER_PREFIX)
            .await?;
    let mut res = describe(&s, &token).await?.into_response();
    if let Some(old) = credential(&headers) {
        revoke(&s, old).await?;
    }
    let age = i64::from(s.settings.config.auth.session_days) * 86_400;
    res.headers_mut()
        .insert(header::SET_COOKIE, cookie(&headers, &token, age));
    Ok(res)
}

async fn session(State(s): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    describe(&s, credential(&headers).ok_or(ApiError::Unauthorized)?).await
}

async fn revoke(s: &AppState, token: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash=?")
        .bind(identity::hash_token(token))
        .execute(&s.db)
        .await?;
    connect::remove_browser_tabs(&s.connect, &context(token));
    Ok(())
}

async fn logout(
    State(s): State<AppState>,
    headers: HeaderMap,
    _p: Principal,
) -> ApiResult<Response> {
    revoke(&s, credential(&headers).ok_or(ApiError::Unauthorized)?).await?;
    Ok((
        [(header::SET_COOKIE, cookie(&headers, "", 0))],
        StatusCode::NO_CONTENT,
    )
        .into_response())
}

async fn tracks(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<Paging>,
) -> ApiResult<Json<Page<Track>>> {
    p.require(identity::Scope::Read)?;
    let (offset, limit) = q.resolve();
    let total = sqlx::query_scalar("SELECT COUNT(*) FROM tracks")
        .fetch_one(&s.db)
        .await?;
    let rows: Vec<library::TrackRow> = sqlx::query_as(
        // Match enriched_tracks.title. Merge two narrow title indexes first,
        // then look up only the page the browser will display.
        "WITH identified AS MATERIALIZED (
             SELECT m.track_id id,m.title FROM recording_matches m
             JOIN recording_tags g ON g.track_id=m.track_id
             WHERE m.title IS NOT NULL AND g.missing_title
         ), page AS MATERIALIZED (
             SELECT id,title COLLATE NOCASE AS name FROM tracks WHERE id NOT IN (SELECT id FROM identified)
             UNION ALL SELECT id,title COLLATE NOCASE FROM identified
             ORDER BY name,id LIMIT ? OFFSET ?
         )
         SELECT t.* FROM page p CROSS JOIN track_details t ON t.id=p.id
         ORDER BY p.name COLLATE NOCASE,p.id",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(Page {
        items: rows
            .into_iter()
            .map(|r| library::track_dto(r, false))
            .collect(),
        total,
        offset,
        limit,
    }))
}

// Deliberately omit device addresses, setup actions, private schedules and alarms.
async fn outputs(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<tabs::Current>,
) -> ApiResult<Json<Value>> {
    let session = connect::player_id(&s, &p).await?;
    let me = if let Some(tab) = q.tab {
        tabs::id(&session, &tab)?
    } else {
        session
    };
    let players = connect::players(&s, p.user_id, &me);
    let Json(devices) = casting::devices(State(s), p).await?;
    let receivers: Vec<_> = devices
        .into_iter()
        .map(|d| {
            json!({
                "id": d.id,
                "name": d.device.name,
                "protocol": d.device.protocol,
                "active": d.active,
                "status": d.status
            })
        })
        .collect();
    Ok(Json(json!({ "players": players, "receivers": receivers })))
}

// Only transport commands are available here. Never allow a button in a
// stale tab to replace a different queue or change device configuration.
fn checked(control: Control) -> ApiResult<Control> {
    if control.session_id.is_none() || control.revision.is_none() {
        return Err(ApiError::BadRequest(
            "Refresh the playback session first.".into(),
        ));
    }
    Ok(control)
}

async fn control_player(
    state: State<AppState>,
    p: Principal,
    id: Path<String>,
    Json(c): Json<Control>,
) -> ApiResult<Json<Snapshot>> {
    connect::control(
        state,
        p,
        id,
        Json(tonearm_cast::connect::Request::transport(checked(c)?)),
    )
    .await
}

async fn control_receiver(
    state: State<AppState>,
    p: Principal,
    id: Path<i64>,
    Json(c): Json<Control>,
) -> ApiResult<Json<Snapshot>> {
    casting::control(state, p, id, Json(checked(c)?)).await
}

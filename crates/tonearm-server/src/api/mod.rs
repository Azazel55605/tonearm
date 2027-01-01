//! The REST API under `/api/v1`, with its OpenAPI document at
//! `/api/v1/openapi.json`.

// Handler doc comments become the OpenAPI descriptions; their errors are
// listed there as responses, not in `# Errors` sections.
#![allow(clippy::missing_errors_doc)]

pub mod auth;
mod broadcasts;
pub mod cast_media;
pub mod cast_video;
pub mod casting;
pub mod connect;
mod downloads;
pub mod dto;
mod enrichment;
pub mod folders;
mod jukebox;
pub mod library;
pub(crate) mod lighting;
pub mod listening;
mod maintenance;
mod materials;
pub mod media;
mod mixes;
mod people;
pub mod playback;
mod player;
pub mod playlists;
pub(crate) mod providers;
pub mod recap;
mod rooms;
pub(crate) use rooms::Rooms;
pub mod scans;
pub mod scenes;
pub mod sendspin;
pub mod users;

use axum::Json;
use axum::Router;
use axum::routing::get;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, Http, HttpAuthScheme, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Tonearm API",
        description = "Browse, search and stream a Tonearm library. Authenticate with \
            `Authorization: Bearer <token>` (a session token from /auth/login or an API token) \
            or the `tonearm_session` cookie set by login."
    ),
    modifiers(&Security),
    tags(
        (name = "auth", description = "Setup, login, sessions and API tokens"),
        (name = "users", description = "Accounts (admins)"),
        (name = "library", description = "Browsing, search and library folders"),
        (name = "broadcasts",description = "Private scheduled radio and shared programme clocks"),
        (name = "listening", description = "Favourites, listening history, stats and mixes"),
        (name = "playlists", description = "Personal and collaborative playlists"),
        (name = "casting", description = "Receiver discovery, shared playback and direct streaming"),
        (name = "lighting", description = "Govee LAN lights assigned to server receivers"),
        (name = "sendspin",description = "Paired players, kiosks and synchronized groups"),
        (name = "connect",description = "Native players, resume and playback schedules"),
        (name = "rooms", description = "Shared listening, requests, voting and synchronized outputs"),
        (name = "media", description = "Streaming and artwork"),
        (name = "integrations", description = "Listening, podcasts and Discogs"),
        (name = "providers", description = "External music and live radio"),
        (name = "scans", description = "Library scans"),
        (name = "scenes", description = "Private listening scenes"),
        (name = "jukebox", description = "Music cards, readers and Home Assistant"),
        (name = "system", description = "Health"),
    )
)]
struct ApiDoc;

struct Security;

impl Modify for Security {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
        components.add_security_scheme(
            "cookie",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(
                crate::auth::SESSION_COOKIE,
            ))),
        );
    }
}

/// Server health; no authentication.
#[utoipa::path(get, path = "/healthz", tag = "system",
    responses((status = 200, body = dto::Health)))]
pub async fn healthz() -> Json<dto::Health> {
    Json(dto::Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

fn metadata_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(materials::list))
        .routes(routes!(materials::file))
        .routes(routes!(people::list))
        .routes(routes!(people::recordings))
        .routes(routes!(people::detail, people::decide))
        .routes(routes!(enrichment::get, enrichment::configure))
        .routes(routes!(enrichment::album_match, enrichment::set_match))
        .routes(routes!(enrichment::acoustid, enrichment::set_acoustid))
        .routes(routes!(enrichment::recording, enrichment::decide_recording))
}

/// Builds the API routes and the OpenAPI document.
pub fn routes() -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let v1 = OpenApiRouter::new()
        .routes(routes!(auth::setup_status, auth::setup))
        .routes(routes!(auth::login))
        .routes(routes!(auth::logout))
        .routes(routes!(auth::me, auth::update_me))
        .routes(routes!(auth::change_password))
        .routes(routes!(auth::list_tokens, auth::create_token))
        .routes(routes!(auth::delete_token))
        .routes(routes!(users::list, users::create))
        .routes(routes!(users::update, users::delete))
        .routes(routes!(users::sign_out))
        .routes(routes!(scenes::list, scenes::save))
        .routes(routes!(sendspin::directory, sendspin::action))
        .routes(routes!(sendspin::pair))
        .routes(routes!(connect::list))
        .routes(routes!(connect::report, connect::withdraw))
        .routes(routes!(connect::player, connect::control))
        .routes(routes!(connect::save, connect::forget))
        .routes(routes!(connect::schedules::schedule))
        .routes(routes!(connect::schedules::cancel))
        .routes(routes!(library::stats))
        .merge(metadata_routes())
        .merge(jukebox::routes())
        .merge(maintenance::routes())
        .routes(routes!(library::changes))
        .routes(routes!(downloads::candidates))
        .routes(routes!(library::analysis))
        .routes(routes!(library::chapters))
        .routes(routes!(recap::annual))
        .routes(routes!(library::list_roots, library::add_root))
        .routes(routes!(library::delete_root))
        .routes(routes!(folders::add_exclude))
        .routes(routes!(folders::delete_exclude))
        .routes(routes!(folders::list_folders))
        .routes(routes!(folders::folder_tracks))
        .routes(routes!(folders::track_folder))
        .routes(routes!(folders::browse_server))
        .routes(routes!(library::list_artists))
        .routes(routes!(library::get_artist))
        .routes(routes!(library::artist_tracks))
        .routes(routes!(library::list_albums))
        .routes(routes!(library::get_album))
        .routes(routes!(library::get_track))
        .routes(routes!(library::get_lyrics))
        .routes(routes!(library::random_tracks))
        .routes(routes!(library::search))
        .routes(routes!(playlists::list, playlists::create))
        .routes(routes!(playlists::get, playlists::edit, playlists::delete))
        .routes(routes!(playlists::add))
        .routes(routes!(playlists::remove))
        .routes(routes!(playlists::reorder))
        .routes(routes!(playlists::members::list, playlists::members::share))
        .routes(routes!(playlists::members::remove))
        .merge(listening_routes())
        .routes(routes!(broadcasts::list, broadcasts::create))
        .routes(routes!(
            broadcasts::get,
            broadcasts::edit,
            broadcasts::delete
        ))
        .routes(routes!(broadcasts::invite))
        .routes(routes!(broadcasts::revoke))
        .routes(routes!(broadcasts::request))
        .routes(routes!(broadcasts::live))
        .merge(room_routes())
        .merge(casting_routes())
        .routes(routes!(media::stream))
        .routes(routes!(media::rendition))
        .routes(routes!(media::artwork))
        .merge(providers::routes())
        .routes(routes!(playback::diagnostics))
        .routes(routes!(playback::mark))
        .routes(routes!(playback::report))
        .routes(routes!(playback::list))
        .routes(routes!(playback::command))
        .routes(routes!(scans::list, scans::start))
        .routes(routes!(scans::cancel))
        .routes(routes!(scans::events))
        .routes(routes!(scans::get));
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(healthz))
        .nest("/api/v1", v1)
        .split_for_parts();
    let doc = api.clone();
    let router = router.route(
        "/api/v1/openapi.json",
        get(move || {
            let doc = doc.clone();
            async move { Json(doc) }
        }),
    );
    // The first-party browser adapter uses its own cookie and explicitly
    // selected routes. Keep it out of the bearer-token client contract.
    (router.nest("/api/v1/player", player::routes()), api)
}

fn casting_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(casting::devices, casting::add))
        .routes(routes!(lighting::status, lighting::save))
        .routes(routes!(lighting::discover))
        .routes(routes!(casting::remove))
        .routes(routes!(casting::check))
        .routes(routes!(casting::display))
        .routes(routes!(casting::normalization, casting::set_normalization))
        .routes(routes!(mixes::settings, mixes::set_settings))
        .routes(routes!(mixes::prepare))
        .routes(routes!(casting::room))
        .routes(routes!(casting::discover))
        .routes(routes!(casting::tracks))
        .routes(routes!(casting::session, casting::control))
        .routes(routes!(cast_media::description))
        .routes(routes!(cast_media::direct))
}

fn room_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(rooms::clock))
        .routes(routes!(rooms::list, rooms::create))
        .routes(routes!(rooms::get, rooms::act, rooms::end))
        .routes(routes!(rooms::requests::join))
        .routes(routes!(rooms::requests::status, rooms::requests::act))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
        .layer(axum::middleware::map_response(
            |mut response: axum::response::Response| async move {
                response.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
}

fn listening_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(listening::personal))
        .routes(routes!(listening::favourite_ids))
        .routes(routes!(listening::favourites))
        .routes(routes!(
            listening::favourite_add,
            listening::favourite_remove
        ))
        // An offline batch may include 5,000 titles, artists and album names.
        .merge(
            OpenApiRouter::new()
                .routes(routes!(
                    listening::plays_list,
                    listening::plays_record,
                    listening::plays_clear
                ))
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .routes(routes!(listening::play_remove))
        .routes(routes!(listening::stats))
        .routes(routes!(listening::music_map))
        .routes(routes!(listening::universe))
        .routes(routes!(listening::origin))
        .routes(routes!(people::lookup_origin))
        .routes(routes!(people::placement, people::control_placement))
        .routes(routes!(listening::picks))
        .routes(routes!(listening::preview))
        .routes(routes!(listening::recipes, listening::create_recipe))
        .routes(routes!(
            listening::recipe,
            listening::update_recipe,
            listening::delete_recipe
        ))
        .routes(routes!(listening::radio_next))
        .routes(routes!(listening::stations, listening::station_create))
        .routes(routes!(
            listening::station_get,
            listening::station_update,
            listening::station_delete
        ))
        .routes(routes!(listening::mixes))
        .routes(routes!(listening::mix))
        .routes(routes!(listening::smart_create))
        .routes(routes!(listening::smart_preview))
        .routes(routes!(
            listening::smart_get,
            listening::smart_update,
            listening::smart_delete
        ))
}

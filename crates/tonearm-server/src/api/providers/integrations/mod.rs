//! Account-only integrations. Secrets never go in a URL on the Tonearm API.
mod brainz;
pub(super) mod discogs;
pub(super) mod podcasts;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::{Json, extract::State};
use ring::aead::LessSafeKey;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tonearm_listening::now_ms;
use utoipa::ToSchema;

use super::{Provider, Providers, credentials, http, library};
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

#[derive(Clone, Copy)]
struct Host<'a> {
    db: &'a SqlitePool,
    dir: &'a Path,
    providers: &'a Providers,
}

const RELINK: &str = "The integration key is missing or changed. Connect again.";

fn key(dir: &Path, create: bool) -> ApiResult<LessSafeKey> {
    credentials::file_key(dir, "integrations.key", create, RELINK)
}

fn token(input: &str) -> ApiResult<&str> {
    let v = input.trim();
    if !(8..=256).contains(&v.len()) || !v.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ApiError::BadRequest("Enter a valid access token.".into()));
    }
    Ok(v)
}

// A browser, app or automation can use the same commands. All changes to the
// Discogs credential and shared edition matches require admin scope.
#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Action {
    Status,
    ListenBrainzLink {
        token: String,
    },
    ListenBrainzSharing {
        enabled: bool,
    },
    ListenBrainzUnlink,
    ListenBrainzRetry,
    ListenBrainzDiscover,
    DeviceListens {
        generation: String,
        plays: Vec<brainz::DeviceListen>,
    },
    PodcastAdd {
        url: String,
    },
    PodcastReplace {
        id: String,
        url: String,
    },
    PodcastRefresh {
        id: String,
    },
    PodcastRemove {
        id: String,
    },
    DiscogsLink {
        token: String,
    },
    DiscogsUnlink,
    DiscogsSearch {
        album_id: i64,
    },
    DiscogsPreview {
        release_id: i64,
    },
    DiscogsMatch {
        album_id: i64,
        release_id: Option<i64>,
    },
    DiscogsRelease {
        album_id: i64,
    },
}

#[utoipa::path(post,path="/integrations",tag="integrations",request_body=Action,
    responses((status=200,body=Object),(status=403),(status=409)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub(super) async fn handle(
    State(s): State<AppState>,
    p: Principal,
    input: Result<Json<Action>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    // Deserialization errors can echo the offending value, including secrets.
    let Json(action) =
        input.map_err(|_| ApiError::BadRequest("Invalid integration request.".into()))?;
    let user = p.user_id;
    let host = Host {
        db: &s.db,
        dir: &s.settings.paths.config_dir,
        providers: &s.providers,
    };
    if let Action::DiscogsRelease { album_id } = action {
        return discogs::matched(host, album_id).await.map(Json);
    }
    p.require(Scope::Stream)?;
    match action {
        Action::Status => (),
        Action::ListenBrainzLink { token } => brainz::link(host, user, &token).await?,
        Action::ListenBrainzSharing { enabled } => {
            brainz::sharing(host, user, Some(enabled)).await?;
        }
        Action::ListenBrainzUnlink => brainz::sharing(host, user, None).await?,
        Action::ListenBrainzRetry => brainz::deliver(host, user, true).await?,
        Action::ListenBrainzDiscover => return brainz::discover(host, user).await.map(Json),
        Action::DeviceListens { generation, plays } => {
            return brainz::device(host, user, &generation, plays)
                .await
                .map(Json);
        }
        Action::PodcastAdd { url } => podcasts::subscribe(host, user, None, &url).await?,
        Action::PodcastReplace { id, url } => {
            podcasts::subscribe(host, user, Some(&id), &url).await?;
        }
        Action::PodcastRemove { id } => podcasts::remove(host, user, &id).await?,
        Action::PodcastRefresh { id } => podcasts::refresh(host, user, &id).await?,
        other => {
            p.require(Scope::Admin)?;
            return discogs::admin(host, other).await.map(Json);
        }
    }
    let linked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM discogs_account)")
        .fetch_one(host.db)
        .await?;
    Ok(Json(json!({
        "listenBrainz":brainz::status(host,user).await?,
        "podcasts":podcasts::status(host,user).await?,
        "discogs":{"linked":linked,"canManage":p.require(Scope::Admin).is_ok()}
    })))
}

/// Run once per server. A blocked feed does not hold up listen submission.
/// Keep only a weak reference to the clients between ticks.
pub(crate) fn start(s: &AppState) {
    s.providers.workers.call_once(|| {
        for feeds in [false, true] {
            let providers = Arc::downgrade(&s.providers);
            let dir = s.settings.paths.config_dir.clone();
            let db = s.db.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(if feeds { 30 } else { 10 })).await;
                    let Some(providers) = providers.upgrade() else {
                        break;
                    };
                    let h = Host {
                        db: &db,
                        dir: &dir,
                        providers: &providers,
                    };
                    let result = if feeds {
                        podcasts::tick(h).await
                    } else {
                        brainz::tick(h).await
                    };
                    if result.is_err() {
                        tracing::warn!(feeds, "Integration maintenance failed, will retry");
                    }
                }
            });
        }
    });
}

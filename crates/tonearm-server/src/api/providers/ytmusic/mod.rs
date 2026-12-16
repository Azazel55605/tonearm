//! Experimental `YouTube Music`. One short-lived worker per request, isolated
//! from the server's environment. There is no listener or separate service.
mod worker;

use std::io::Write;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use ring::aead;
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::library::Context;
use super::{
    Browse, ItemKind, Provider, ProviderItem, ProviderPage, ProviderQuality, credentials, enabled,
    http, invalid, manage, valid_id,
};
use crate::AppState;
use crate::auth::{Principal, Scope};
use crate::error::{ApiError, ApiResult};
pub(super) use worker::Client;

pub(super) const SETUP: &str =
    "YouTube Music needs the full or NVIDIA server image with its playback helper.";
const RELINK: &str = "Link your YouTube Music account again. The session expired or was rejected.";
const PURPOSE: &str = "ytmusic/session/v1";
const PAGE: usize = 50;

pub(super) fn quality(key: Option<&str>) -> ProviderQuality {
    if key == Some("normal") {
        ProviderQuality::Normal
    } else {
        ProviderQuality::High
    }
}

// Store the key separately from SQLite. A new key is created only on the
// first successful link, with owner-only permissions and atomic no-clobber.
fn key(s: &Context, create: bool) -> ApiResult<aead::LessSafeKey> {
    let dir = &s.settings.paths.config_dir;
    let path = dir.join("ytmusic.key");
    if create && !path.try_exists()? {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|_| credentials::crypto_error())?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&path)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
    }
    let bytes = std::fs::read(path).map_err(|_| ApiError::Conflict(RELINK.into()))?;
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &bytes)
            .map_err(|_| credentials::crypto_error())?,
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Login {
    /// This user's `YouTube Music` session. Write only.
    cookie: Option<String>,
    /// Admin only. Consume the single-use file for the current Tonearm user.
    #[serde(default)]
    import_and_remove: bool,
}

fn session_cookie(raw: &str) -> ApiResult<&str> {
    let raw = raw.trim();
    let value = raw
        .strip_prefix("Cookie:")
        .or_else(|| raw.strip_prefix("cookie:"))
        .unwrap_or(raw)
        .trim();
    if value.len() > 16384
        || !value.bytes().all(|b| (32..=126).contains(&b))
        || !value.split(';').all(|pair| {
            pair.trim().split_once('=').is_some_and(|(key, _)| {
                !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            })
        })
        || !value.split(';').any(|pair| {
            pair.trim()
                .strip_prefix("__Secure-3PAPISID=")
                .is_some_and(|s| !s.is_empty())
        })
    {
        return Err(ApiError::Unprocessable(
            "Enter the Cookie value from your own signed-in YouTube Music session.".into(),
        ));
    }
    Ok(value)
}

/// Validate a private `YouTube Music` session before replacing an existing link.
#[utoipa::path(post,path="/providers/ytmusic/login",tag="providers",request_body=Login,
    responses((status=204),(status=409),(status=422),(status=502)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub(super) async fn login(
    State(s): State<AppState>,
    p: Principal,
    Json(input): Json<Login>,
) -> ApiResult<StatusCode> {
    manage(&p)?;
    enabled(&s, Provider::Ytmusic).await?;
    let _guard = s.providers.account(p.user_id).lock().await;
    let path = s
        .settings
        .paths
        .config_dir
        .join(format!("ytmusic-{}.txt", p.user_id));
    let raw = match (input.cookie, input.import_and_remove) {
        (Some(value), false) => value,
        (None, true) => {
            p.require(Scope::Admin)?;
            let missing = || {
                ApiError::Unprocessable("Check the session file name, size and permissions in the server config folder.".into())
            };
            let meta = tokio::fs::symlink_metadata(&path)
                .await
                .map_err(|_| missing())?;
            if !meta.is_file() || meta.len() > 16_400 {
                return Err(missing());
            }
            tokio::fs::read_to_string(&path)
                .await
                .map_err(|_| missing())?
        }
        _ => {
            return Err(ApiError::BadRequest(
                "Choose one YouTube Music session source.".into(),
            ));
        }
    };
    let cookie = session_cookie(&raw)?;
    let reply = s
        .providers
        .ytmusic()?
        .request(json!({"kind":"login","cookie":cookie}))
        .await?;
    let name = reply["name"]
        .as_str()
        .filter(|n| !n.is_empty() && n.chars().count() <= 128)
        .ok_or_else(http::malformed)?;
    let sealed = credentials::seal(&key(&Context::from(&s), true)?, p.user_id, PURPOSE, &cookie)?;
    // Disabling the source while the account check ran must cancel linking.
    let mut tx = s.db.begin().await?;
    let result = sqlx::query("INSERT INTO provider_accounts(user_id,provider,username,credentials)
        SELECT ?,'ytmusic',?,? FROM providers WHERE provider='ytmusic' AND enabled=1
        ON CONFLICT(user_id,provider) DO UPDATE SET username=excluded.username, credentials=excluded.credentials")
        .bind(p.user_id).bind(name).bind(sealed).execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::Conflict("YouTube Music is disabled.".into()));
    }
    if input.import_and_remove {
        if tokio::fs::read_to_string(&path).await.as_deref().ok() != Some(raw.as_str()) {
            return Err(ApiError::Conflict(
                "The session file changed. Try again.".into(),
            ));
        }
        tokio::fs::remove_file(path).await.map_err(|_| {
            ApiError::Conflict(
                "Couldn't remove the session file. Check permissions and try again.".into(),
            )
        })?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn session(s: &Context, user: i64) -> ApiResult<(String, ProviderQuality)> {
    let (sealed, preference): (Vec<u8>, Option<String>) = sqlx::query_as(
        "SELECT credentials,quality FROM provider_accounts
         WHERE user_id=? AND provider='ytmusic' AND credentials IS NOT NULL",
    )
    .bind(user)
    .fetch_optional(&s.db)
    .await?
    .ok_or_else(|| ApiError::Conflict("Link your YouTube Music account first.".into()))?;
    let cookie = credentials::open(&key(s, false)?, RELINK, user, PURPOSE, sealed)?;
    Ok((cookie, quality(preference.as_deref())))
}

fn track_id(id: &str) -> bool {
    id.len() == 11 && valid_id(id)
}

fn item(row: &Value) -> Option<ProviderItem> {
    let id = row["id"].as_str().filter(|id| valid_id(id))?;
    let kind = match row["kind"].as_str()? {
        "track" if track_id(id) => ItemKind::Track,
        "artist" => ItemKind::Artist,
        "album" => ItemKind::Album,
        "playlist" => ItemKind::Playlist,
        _ => return None,
    };
    let title = row["title"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let mut entry = ProviderItem::new(Provider::Ytmusic, kind, id.into(), title.into());
    if row["available"] == false {
        entry.stream = None;
    }
    entry.subtitle = row["subtitle"].as_str().map(str::to_owned);
    let remote = |field: &str| {
        row[field]
            .as_str()
            .filter(|s| valid_id(s))
            .map(str::to_owned)
    };
    let integer = |field: &str| {
        row[field]
            .as_i64()
            .or_else(|| row[field].as_str()?.parse().ok())
    };
    entry.details.album = row["album"].as_str().map(str::to_owned);
    entry.details.album_id = remote("albumId");
    entry.details.artist_id = remote("artistId");
    entry.details.year = integer("year").filter(|n| (1..=9999).contains(n));
    entry.details.number = integer("number").filter(|n| *n > 0);
    entry.details.explicit = row["explicit"].as_bool();
    entry.details.lyrics_available = row["lyricsAvailable"].as_bool();
    entry.duration_ms = row["seconds"].as_u64().and_then(|n| n.checked_mul(1000));
    entry.artwork = row["artwork"]
        .as_str()
        .filter(|url| {
            url::Url::parse(url).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.username().is_empty()
                    && u.password().is_none()
                    && matches!(
                        u.host_str(),
                        Some(
                            "i.ytimg.com"
                                | "lh3.googleusercontent.com"
                                | "yt3.googleusercontent.com"
                                | "yt3.ggpht.com"
                        )
                    )
            })
        })
        .map(str::to_owned);
    Some(entry)
}

async fn page(
    s: &AppState,
    user: i64,
    mut request: Value,
    offset: usize,
) -> ApiResult<ProviderPage> {
    let (cookie, _) = session(&Context::from(s), user).await?;
    request["cookie"] = Value::String(cookie);
    let response = s.providers.ytmusic()?.request(request).await?;
    let rows = response["items"].as_array().ok_or_else(http::malformed)?;
    Ok(ProviderPage {
        items: rows.iter().take(PAGE).filter_map(item).collect(),
        next: (response["more"] == true && offset + PAGE < 5000)
            .then(|| (offset + PAGE).to_string()),
    })
}

pub(super) async fn search(s: &AppState, user: i64, q: &str) -> ApiResult<ProviderPage> {
    page(s, user, json!({"kind":"search","q":q}), 0).await
}

pub(super) async fn browse(s: &AppState, user: i64, query: &Browse) -> ApiResult<ProviderPage> {
    if query.kind == "track"
        && (query.cursor.is_some() || !query.id.as_deref().is_some_and(track_id))
    {
        return Err(invalid());
    }
    if !matches!(
        (query.kind.as_str(), query.id.is_some()),
        (
            "tracks" | "liked" | "albums" | "artists" | "playlists",
            false
        ) | ("album" | "artist" | "playlist" | "track", true)
    ) {
        return Err(invalid());
    }
    let offset = query
        .cursor
        .as_deref()
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|_| invalid())?;
    if offset >= 5000 || !offset.is_multiple_of(PAGE) {
        return Err(invalid());
    }
    page(
        s,
        user,
        json!({"kind":query.kind,"id":query.id,"offset":offset}),
        offset,
    )
    .await
}

pub(super) async fn lyrics(s: &Context, user: i64, id: &str) -> ApiResult<crate::api::dto::Lyrics> {
    use crate::api::dto::{LyricLine, Lyrics};
    let (cookie, _) = session(s, user).await?;
    let data = s
        .providers
        .ytmusic()?
        .request(json!({"kind":"lyrics","cookie":cookie,"id":id}))
        .await?;
    let mut lines: Vec<LyricLine> = data["lines"]
        .as_array()
        .ok_or_else(http::malformed)?
        .iter()
        .filter_map(|line| {
            Some(LyricLine {
                time_ms: line["timeMs"].as_u64(),
                text: line["text"].as_str()?.to_owned(),
            })
        })
        .collect();
    if lines.iter().all(|l| l.text.trim().is_empty()) {
        return Err(ApiError::NotFound("lyrics"));
    }
    let synced = lines.iter().all(|l| l.time_ms.is_some());
    if synced {
        lines.sort_by_key(|l| l.time_ms);
    }
    let mut source = String::from("YouTube Music");
    if let Some(credit) = data["source"].as_str().filter(|s| !s.trim().is_empty()) {
        source.push_str(" · ");
        source.push_str(credit.trim());
    }
    Ok(Lyrics {
        lines,
        source,
        synced,
    })
}

pub(super) async fn stream(
    s: &Context,
    user: i64,
    id: &str,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    if !track_id(id) {
        return Err(invalid());
    }
    let range = http::range(headers)?.and_then(|r| r.to_str().ok());
    let (cookie, preference) = session(s, user).await?;
    s.providers
        .ytmusic()?
        .audio(json!({
            "kind":"stream", "cookie":cookie, "quality":preference.key(), "id":id, "range":range
        }))
        .await
}

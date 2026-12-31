//! Share only newly counted plays after opt-in. The local device protocol
//! uses a revocable generation and sends metadata without local IDs or paths.
use axum::http::{StatusCode, header::AUTHORIZATION};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{Host, RELINK, credentials, http, key, now_ms, token};
use crate::{
    api::library::{TrackRow, track_dto},
    error::{ApiError, ApiResult},
};

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::api::providers) struct DeviceListen {
    id: String,
    started_at: i64,
    title: String,
    artist: String,
    album: String,
}

const WINDOW: i64 = 90 * 86_400_000;
const LINK: &str = "Link your ListenBrainz account first.";

#[derive(sqlx::FromRow)]
struct State {
    username: String,
    since_ms: Option<i64>,
    generation: String,
    last_sent: Option<i64>,
    retry_at: i64,
    error: Option<String>,
    pending: i64,
}

pub(super) async fn status(h: Host<'_>, user: i64) -> ApiResult<Value> {
    let state: Option<State> = sqlx::query_as(
        "SELECT username,since_ms,generation,last_sent,retry_at,error,
        (SELECT count(*) FROM brainz_queue WHERE user_id=a.user_id) pending
        FROM brainz_accounts a WHERE user_id=?",
    )
    .bind(user)
    .fetch_optional(h.db)
    .await?;
    Ok(match state {
        None => json!({"linked":false,"sharing":false,"pending":0,"generation":null}),
        Some(r) => json!({"linked":true,"username":r.username,"sharing":r.since_ms.is_some(),
            "generation":r.since_ms.map(|_|r.generation),"since":r.since_ms,"lastSent":r.last_sent,
            "retryAt":(r.retry_at>0).then_some(r.retry_at),"error":r.error,"pending":r.pending}),
    })
}

pub(super) async fn link(h: Host<'_>, user: i64, input: &str) -> ApiResult<()> {
    let t = token(input)?;
    let _lock = h.providers.listens(user).lock().await;
    let (code, body) = http::document(
        h.providers
            .http
            .api
            .get(format!("{}/validate-token", h.providers.brainz))
            .header(AUTHORIZATION, format!("Token {t}")),
    )
    .await?;
    let name = body["user_name"]
        .as_str()
        .filter(|n| !n.is_empty() && n.len() <= 256 && code.is_success() && body["valid"] == true)
        .ok_or_else(|| {
            ApiError::Unprocessable("ListenBrainz couldn't validate that token.".into())
        })?;
    let bytes = credentials::seal(&key(h.dir, true)?, user, "listenbrainz", &t)?;
    // Replacing a credential never inherits the previous account's consent.
    let mut tx = h.db.begin().await?;
    sqlx::query("DELETE FROM brainz_accounts WHERE user_id=?")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO brainz_accounts(user_id,username,token) VALUES(?,?,?)")
        .bind(user)
        .bind(name)
        .bind(bytes)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn sharing(h: Host<'_>, user: i64, enabled: Option<bool>) -> ApiResult<()> {
    let _lock = h.providers.listens(user).lock().await;
    let mut tx = h.db.begin().await?;
    if let Some(on) = enabled {
        let changed = sqlx::query(
            "UPDATE brainz_accounts SET since_ms=CASE WHEN ? THEN coalesce(since_ms,?) END,
            generation=CASE WHEN ? THEN generation ELSE lower(hex(randomblob(16))) END,
            error=NULL,retry_at=0,failures=0 WHERE user_id=?",
        )
        .bind(on)
        .bind(now_ms())
        .bind(on)
        .bind(user)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 {
            return Err(ApiError::Conflict(LINK.into()));
        }
        if !on {
            sqlx::query("DELETE FROM brainz_queue WHERE user_id=?")
                .bind(user)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM brainz_receipts WHERE user_id=?")
                .bind(user)
                .execute(&mut *tx)
                .await?;
        }
    } else {
        sqlx::query("DELETE FROM brainz_accounts WHERE user_id=?")
            .bind(user)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn device(
    h: Host<'_>,
    user: i64,
    generation: &str,
    batch: Vec<DeviceListen>,
) -> ApiResult<Value> {
    if batch.len() > 100 {
        return Err(ApiError::BadRequest("Send at most 100 listens.".into()));
    }
    let _lock = h.providers.listens(user).lock().await;
    // A native client preflights with no metadata on reconnect.
    if batch.is_empty() {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM brainz_accounts WHERE user_id=? AND generation=? AND since_ms IS NOT NULL)")
            .bind(user).bind(generation).fetch_one(h.db).await?;
        return Ok(json!({"active":active,"accepted":0}));
    }
    let mut tx = h.db.begin_with("BEGIN IMMEDIATE").await?;
    let from: Option<i64> = sqlx::query_scalar(
        "SELECT since_ms FROM brainz_accounts
        WHERE user_id=? AND generation=? AND since_ms IS NOT NULL",
    )
    .bind(user)
    .bind(generation)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(from) = from else {
        return Ok(json!({"active":false,"accepted":0}));
    };
    let now = now_ms();
    sqlx::query("DELETE FROM brainz_receipts WHERE user_id=? AND started_at<?")
        .bind(user)
        .bind(now - WINDOW)
        .execute(&mut *tx)
        .await?;
    let mut count = 0;
    for play in batch {
        if play.started_at < from.max(now - WINDOW)
            || play.started_at > now + 60_000
            || !super::super::valid_id(&play.id)
            || play.title.trim().is_empty()
            || play.artist.trim().is_empty()
            || [&play.title, &play.artist, &play.album]
                .iter()
                .any(|v| v.len() > 2048)
        {
            continue;
        }
        let receipt = sqlx::query("INSERT OR IGNORE INTO brainz_receipts VALUES(?,?,?)")
            .bind(user)
            .bind(&play.id)
            .bind(play.started_at)
            .execute(&mut *tx)
            .await?;
        if receipt.rows_affected() == 1 {
            sqlx::query(
                "INSERT INTO brainz_queue(user_id,device,play_id,started_at,title,artist,album)
                 VALUES(?,1,?,?,?,?,?)",
            )
            .bind(user)
            .bind(play.id)
            .bind(play.started_at)
            .bind(play.title)
            .bind(play.artist)
            .bind(play.album)
            .execute(&mut *tx)
            .await?;
            count += 1;
        }
    }
    tx.commit().await?;
    Ok(json!({"active":true,"accepted":count}))
}

fn mbid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

#[derive(sqlx::FromRow)]
struct Listen {
    play_id: String,
    device: bool,
    started_at: i64,
    title: String,
    artist: String,
    album: String,
    recording: Option<String>,
}

impl Listen {
    fn payload(&self) -> Value {
        let mut info = json!({"media_player":"Tonearm","submission_client":"Tonearm",
            "submission_client_version":env!("CARGO_PKG_VERSION")});
        if let Some(id) = self.recording.as_deref().filter(|id| mbid(id)) {
            info["recording_mbid"] = json!(id);
        }
        let mut metadata =
            json!({"track_name":self.title,"artist_name":self.artist,"additional_info":info});
        if !self.album.is_empty() {
            metadata["release_name"] = json!(self.album);
        }
        json!({"listened_at":self.started_at/1000,"track_metadata":metadata})
    }
}

async fn send(h: Host<'_>, user: i64, secret: Vec<u8>, rows: &[Listen]) -> ApiResult<StatusCode> {
    let t: String = credentials::open(&key(h.dir, false)?, RELINK, user, "listenbrainz", secret)?;
    let payload: Vec<_> = rows.iter().map(Listen::payload).collect();
    let kind = if rows.len() == 1 { "single" } else { "import" };
    let (code, answer) = http::document(
        h.providers
            .http
            .api
            .post(format!("{}/submit-listens", h.providers.brainz))
            .header(AUTHORIZATION, format!("Token {t}"))
            .header("Content-Type", "application/json")
            .body(json!({"listen_type":kind,"payload":payload}).to_string()),
    )
    .await?;
    if code.is_success() && answer["status"] != "ok" {
        return Err(http::malformed());
    }
    Ok(code)
}

pub(super) async fn deliver(h: Host<'_>, user: i64, manual: bool) -> ApiResult<()> {
    let _lock = h.providers.listens(user).lock().await;
    let Some((secret, failures)) = sqlx::query_as::<_, (Vec<u8>, i64)>(
        "SELECT token,failures FROM brainz_accounts WHERE user_id=? AND since_ms IS NOT NULL AND (? OR retry_at<=?)")
        .bind(user)
        .bind(manual)
        .bind(now_ms())
        .fetch_optional(h.db)
        .await? else {return Ok(())};
    let rows: Vec<Listen> = sqlx::query_as(
        "SELECT play_id,device,started_at,title,artist,album,recording FROM brainz_queue
        WHERE user_id=? AND started_at<=? ORDER BY started_at LIMIT ?",
    )
    .bind(user)
    .bind(now_ms())
    .bind(if failures > 0 { 1 } else { 50 })
    .fetch_all(h.db)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let result = send(h, user, secret, &rows).await;
    let success = matches!(&result, Ok(code) if code.is_success());
    let invalid = matches!(
        result,
        Ok(StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY)
    ) && rows.len() == 1;
    let mut tx = h.db.begin().await?;
    if success || invalid {
        for row in rows {
            sqlx::query("DELETE FROM brainz_queue WHERE user_id=? AND play_id=? AND device=? AND started_at=?")
                .bind(user)
                .bind(row.play_id).bind(row.device)
                .bind(row.started_at)
                .execute(&mut *tx)
                .await?;
        }
    }
    if success {
        sqlx::query("UPDATE brainz_accounts SET last_sent=?,error=NULL,failures=0,retry_at=0 WHERE user_id=?")
            .bind(now_ms()).bind(user).execute(&mut *tx).await?;
    } else {
        let (reason, delay) = match result {
            Ok(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) | Err(ApiError::Conflict(_)) => {
                ("relink", 3_600_000_i64)
            }
            _ if invalid => ("skipped", 0),
            _ => ("retry", 60_000_i64 << failures.clamp(0, 6)),
        };
        sqlx::query(
            "UPDATE brainz_accounts SET error=?,failures=failures+1,retry_at=? WHERE user_id=?",
        )
        .bind(reason)
        .bind(now_ms() + delay)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn tick(h: Host<'_>) -> ApiResult<()> {
    let users: Vec<i64> = sqlx::query_scalar(
        "SELECT user_id FROM brainz_accounts a WHERE since_ms IS NOT NULL AND retry_at<=?
        AND EXISTS(SELECT 1 FROM brainz_queue WHERE user_id=a.user_id AND started_at<=?) ORDER BY coalesce(last_sent,0) LIMIT 8")
        .bind(now_ms()).bind(now_ms()).fetch_all(h.db).await?;
    for user in users {
        deliver(h, user, false).await?;
    }
    Ok(())
}
async fn fetch(h: Host<'_>, parts: &[&str], count: u16) -> ApiResult<Value> {
    let mut url = url::Url::parse(&h.providers.brainz).map_err(|_| http::malformed())?;
    url.path_segments_mut()
        .map_err(|()| http::malformed())?
        .extend(parts);
    let (status, v) =
        http::document(h.providers.http.api.get(url).query(&[("count", count)])).await?;
    if status == StatusCode::NOT_FOUND {
        return Ok(Value::Null);
    }
    if !status.is_success() {
        return Err(http::unreachable());
    }
    Ok(v["payload"].clone())
}

/// Map recommendations to actual library files by recording MBID. The
/// provider never receives a catalogue dump or search for missing tracks.
pub(super) async fn discover(h: Host<'_>, user: i64) -> ApiResult<Value> {
    let name: String = sqlx::query_scalar("SELECT username FROM brainz_accounts WHERE user_id=?")
        .bind(user)
        .fetch_optional(h.db)
        .await?
        .ok_or_else(|| ApiError::Conflict(LINK.into()))?;
    let rec = fetch(
        h,
        &["cf", "recommendation", "user", &name, "recording"],
        100,
    )
    .await?;
    let ids: Vec<_> = rec["mbids"]
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
        .filter_map(|row| row["recording_mbid"].as_str().filter(|v| mbid(v)))
        .collect();
    let rows: Vec<TrackRow> = if ids.is_empty() {
        vec![]
    } else {
        // Filter the full library once, then order just the matching IDs.
        sqlx::query_as(
            "WITH wanted AS MATERIALIZED (SELECT lower(value) AS recording, min(key) AS place
                FROM json_each(?) GROUP BY lower(value)),
             matches AS (SELECT min(id) AS id, lower(musicbrainz_recording_id) AS recording
                FROM enriched_tracks
                WHERE lower(musicbrainz_recording_id) IN (SELECT recording FROM wanted)
                GROUP BY lower(musicbrainz_recording_id))
             SELECT d.* FROM matches m JOIN wanted w USING(recording)
             JOIN track_details d ON d.id=m.id ORDER BY w.place",
        )
        .bind(sqlx::types::Json(&ids))
        .fetch_all(h.db)
        .await?
    };
    let tracks: Vec<_> = rows.into_iter().map(|row| track_dto(row, false)).collect();
    let history = fetch(h, &["user", &name, "listens"], 20).await;
    let recent: Vec<_> = history
        .as_ref()
        .ok()
        .and_then(|v| v["listens"].as_array())
        .into_iter()
        .flatten()
        .take(20)
        .filter_map(|row| {
            let t = &row["track_metadata"];
            Some(json!({
                "title": t["track_name"].as_str()?,
                "artist": t["artist_name"].as_str()?,
                "album": t["release_name"].as_str(),
                "startedAt": row["listened_at"].as_i64()?.checked_mul(1000)?
            }))
        })
        .collect();
    Ok(json!({
        "tracks": tracks, "recommended": ids.len(), "recent": recent,
        "recentUnavailable": history.is_err()
    }))
}

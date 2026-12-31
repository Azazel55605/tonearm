//! Admin-confirmed edition links. No scanner writes, arbitrary upstream URLs,
//! marketplace/user data or persistent copies of Discogs metadata.
use super::{Action, ApiError, ApiResult, Host, RELINK, credentials, http, key, token};
use axum::http::{
    StatusCode,
    header::{AUTHORIZATION, USER_AGENT},
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(in crate::api::providers) struct Cache {
    last: Option<Instant>,
    entries: std::collections::HashMap<i64, (Instant, Value)>,
}

impl Cache {
    async fn get(
        &mut self,
        h: Host<'_>,
        access: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> ApiResult<Value> {
        if let Some(last) = self.last {
            tokio::time::sleep(Duration::from_millis(1100).saturating_sub(last.elapsed())).await;
        }
        self.last = Some(Instant::now());
        let request = h
            .providers
            .http
            .api
            .get(format!("{}{path}", h.providers.discogs))
            .header(
                USER_AGENT,
                concat!(
                    "Tonearm/",
                    env!("CARGO_PKG_VERSION"),
                    " +https://tonearm-app.org"
                ),
            )
            .header(AUTHORIZATION, format!("Discogs token={access}"))
            .query(query);
        let (code, data) = http::document(request).await?;
        match code {
            StatusCode::OK => Ok(data),
            StatusCode::NOT_FOUND => Err(ApiError::NotFound("Discogs release")),
            StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => Err(ApiError::Unprocessable(
                "Discogs rejected the access token.".into(),
            )),
            _ => Err(http::unreachable()),
        }
    }

    async fn release(&mut self, h: Host<'_>, id: i64) -> ApiResult<Value> {
        if !(1..=i64::from(u32::MAX)).contains(&id) {
            return Err(ApiError::BadRequest(
                "Enter a Discogs release number.".into(),
            ));
        }
        self.entries
            .retain(|_, (stamp, _)| stamp.elapsed() < Duration::from_mins(15));
        if let Some((_, r)) = self.entries.get(&id) {
            return Ok(r.clone());
        }
        let access = secret(h).await?;
        let data = self
            .get(h, &access, &format!("/releases/{id}"), &[])
            .await?;
        if data["id"] != id || !data["title"].is_string() {
            return Err(http::malformed());
        }
        let result = release_info(&data, id);
        if self.entries.len() >= 64 {
            self.entries.clear();
        }
        self.entries.insert(id, (Instant::now(), result.clone()));
        Ok(result)
    }
}

async fn secret(h: Host<'_>) -> ApiResult<String> {
    let bytes = sqlx::query_scalar("SELECT token FROM discogs_account")
        .fetch_optional(h.db)
        .await?
        .ok_or_else(|| ApiError::Conflict("Ask an admin to connect Discogs first.".into()))?;
    credentials::open(&key(h.dir, false)?, RELINK, 0, "discogs", bytes)
}

fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten().take(500)
}

fn strings(v: &Value) -> Vec<&str> {
    rows(v).filter_map(Value::as_str).collect()
}

fn credits(v: &Value) -> Vec<Value> {
    rows(v)
        .filter_map(|c| {
            Some(json!({
                "name": c["name"].as_str()?,
                "role": c["role"].as_str(),
                "tracks": c["tracks"].as_str()
            }))
        })
        .collect()
}

fn link(id: i64) -> String {
    format!("https://www.discogs.com/release/{id}")
}

fn release_info(v: &Value, id: i64) -> Value {
    let tracks: Vec<_> = rows(&v["tracklist"])
        .map(|t| {
            json!({
                "position": t["position"].as_str(), "title": t["title"].as_str(),
                "duration": t["duration"].as_str(), "artists": credits(&t["artists"]),
                "credits": credits(&t["extraartists"])
            })
        })
        .collect();
    let labels: Vec<_> = rows(&v["labels"])
        .map(|l| json!({"name": l["name"].as_str(), "catalogueNumber": l["catno"].as_str()}))
        .collect();
    let formats: Vec<_> = rows(&v["formats"])
        .map(|f| {
            json!({
                "name": f["name"].as_str(), "quantity": f["qty"].as_str(),
                "descriptions": strings(&f["descriptions"])
            })
        })
        .collect();
    json!({
        "id": id, "url": link(id), "title": v["title"].as_str(), "year": v["year"].as_i64(),
        "country": v["country"].as_str(), "released": v["released"].as_str(),
        "artists": credits(&v["artists"]), "genres": strings(&v["genres"]),
        "styles": strings(&v["styles"]), "credits": credits(&v["extraartists"]),
        "labels": labels, "formats": formats, "tracks": tracks
    })
}

fn candidate(v: &Value) -> Option<Value> {
    let id = v["id"].as_i64().filter(|n| *n > 0)?;
    Some(json!({
        "id": id, "url": link(id), "title": v["title"].as_str()?,
        "year": v["year"].as_str(), "country": v["country"].as_str(),
        "labels": strings(&v["label"]), "formats": strings(&v["format"]),
        "catalogueNumber": v["catno"].as_str()
    }))
}

async fn album(h: Host<'_>, id: i64) -> ApiResult<(String, String)> {
    sqlx::query_as(
        "SELECT a.title,r.name FROM albums a JOIN artists r ON a.artist_id=r.id WHERE a.id=?",
    )
    .bind(id)
    .fetch_optional(h.db)
    .await?
    .ok_or(ApiError::NotFound("album"))
}

pub(super) async fn matched(h: Host<'_>, album: i64) -> ApiResult<Value> {
    let mut cache = h.providers.discogs_gate.lock().await;
    let id: Option<i64> =
        sqlx::query_scalar("SELECT release_id FROM discogs_releases WHERE album_id=?")
            .bind(album)
            .fetch_optional(h.db)
            .await?;
    let release = if let Some(id) = id {
        cache.release(h, id).await?
    } else {
        Value::Null
    };
    Ok(json!({"release":release}))
}

pub(super) async fn admin(h: Host<'_>, action: Action) -> ApiResult<Value> {
    let mut cache = h.providers.discogs_gate.lock().await;
    match action {
        Action::DiscogsLink { token: access } => {
            let access = token(&access)?;
            let who = cache.get(h, access, "/oauth/identity", &[]).await?;
            if !who["username"].is_string() {
                return Err(http::malformed());
            }
            let sealed = credentials::seal(&key(h.dir, true)?, 0, "discogs", &access)?;
            sqlx::query("INSERT INTO discogs_account(id,token) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET token=excluded.token")
                .bind(sealed).execute(h.db).await?;
            cache.entries.clear();
            Ok(json!({"linked":true}))
        }
        Action::DiscogsUnlink => {
            let mut tx = h.db.begin().await?;
            sqlx::query("DELETE FROM discogs_account")
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM discogs_releases")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            cache.entries.clear();
            Ok(json!({"linked":false}))
        }
        Action::DiscogsSearch { album_id } => {
            let (title, artist) = album(h, album_id).await?;
            let access = secret(h).await?;
            let data = cache
                .get(
                    h,
                    &access,
                    "/database/search",
                    &[
                        ("type", "release"),
                        ("artist", &artist),
                        ("release_title", &title),
                        ("per_page", "20"),
                    ],
                )
                .await?;
            let items: Vec<_> = rows(&data["results"])
                .take(20)
                .filter_map(candidate)
                .collect();
            Ok(json!({"items":items}))
        }
        Action::DiscogsPreview { release_id } => {
            Ok(json!({"release":cache.release(h,release_id).await?}))
        }
        Action::DiscogsMatch {
            album_id,
            release_id,
        } => {
            let before = album(h, album_id).await?;
            let release = if let Some(id) = release_id {
                let result = cache.release(h, id).await?;
                let changed=sqlx::query("INSERT INTO discogs_releases(album_id,release_id)
                    SELECT a.id,? FROM albums a JOIN artists r ON r.id=a.artist_id WHERE a.id=? AND a.title=? AND r.name=?
                    ON CONFLICT(album_id) DO UPDATE SET release_id=excluded.release_id")
                    .bind(id).bind(album_id).bind(before.0).bind(before.1).execute(h.db).await?;
                if changed.rows_affected() != 1 {
                    return Err(ApiError::Conflict(
                        "This album has changed. Search again.".into(),
                    ));
                }
                result
            } else {
                sqlx::query("DELETE FROM discogs_releases WHERE album_id=?")
                    .bind(album_id)
                    .execute(h.db)
                    .await?;
                Value::Null
            };
            Ok(json!({"release":release}))
        }
        _ => Err(ApiError::BadRequest("Unknown Discogs command.".into())),
    }
}

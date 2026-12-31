//! The server subscribes and resolves enclosure URLs. Only opaque account-
//! scoped IDs, plain titles and Tonearm's own audio/art links leave the server.
mod feed;
use axum::{
    http::{HeaderMap, header},
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, types::Json};
use url::Url;

use super::{Host, Provider, RELINK, credentials, http, key, library, now_ms};
use crate::{
    AppState, ArtworkStore,
    api::providers::{self, Browse, ItemKind, ProviderItem, ProviderPage},
    error::{ApiError, ApiResult},
};

const REFRESH: i64 = 6 * 3_600_000;

#[derive(Serialize, Deserialize)]
struct Source {
    url: String,
    cover: Option<String>,
}

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Subscription {
    id: String,
    title: String,
    author: Option<String>,
    artwork_id: Option<i64>,
    episodes: i64,
    refreshed: i64,
    next_refresh: i64,
    failed: bool,
}

async fn subscriptions(h: Host<'_>, user: i64) -> ApiResult<Vec<Subscription>> {
    Ok(sqlx::query_as(
        "SELECT id,title,author,artwork_id,refreshed,next_refresh,failed,
        (SELECT count(*) FROM podcast_episodes WHERE feed_id=f.id) episodes
        FROM podcast_feeds f WHERE user_id=? ORDER BY title COLLATE NOCASE,id",
    )
    .bind(user)
    .fetch_all(h.db)
    .await?)
}

pub(super) async fn status(h: Host<'_>, user: i64) -> ApiResult<Value> {
    let enabled: bool =
        sqlx::query_scalar("SELECT enabled FROM providers WHERE provider='podcasts'")
            .fetch_one(h.db)
            .await?;
    Ok(json!({"enabled":enabled,"feeds":subscriptions(h,user).await?}))
}

pub(super) async fn subscribe(
    h: Host<'_>,
    user: i64,
    replace: Option<&str>,
    url: &str,
) -> ApiResult<()> {
    providers::check_enabled(h.db, h.providers, Provider::Podcasts).await?;
    let mut url = Url::parse(url.trim())
        .ok()
        .filter(feed::allowed)
        .ok_or_else(|| {
            ApiError::BadRequest(
                "Enter a public HTTPS feed URL without a username or password.".into(),
            )
        })?;
    url.set_fragment(None);
    let digest = ArtworkStore::hash(format!("{user}:{url}").as_bytes());
    let _lock = h.providers.feeds(user).lock().await;
    let (count, exists): (i64, bool) = sqlx::query_as(
        "SELECT count(*),coalesce(max(digest=?),0) FROM podcast_feeds WHERE user_id=?",
    )
    .bind(&digest)
    .bind(user)
    .fetch_one(h.db)
    .await?;
    if exists {
        return Err(ApiError::Conflict(
            "You already subscribe to this podcast.".into(),
        ));
    }
    if let Some(id) = replace {
        let own: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM podcast_feeds WHERE user_id=? AND id=?)",
        )
        .bind(user)
        .bind(id)
        .fetch_one(h.db)
        .await?;
        if !own {
            return Err(ApiError::NotFound("podcast"));
        }
        return save(h, user, id, &digest, url.into()).await;
    }
    if count >= 100 {
        return Err(ApiError::Conflict(
            "You can subscribe to up to 100 feeds.".into(),
        ));
    }
    let id: String = sqlx::query_scalar("SELECT lower(hex(randomblob(16)))")
        .fetch_one(h.db)
        .await?;
    save(h, user, &id, &digest, url.into()).await
}

async fn save(h: Host<'_>, user: i64, id: &str, digest: &str, url: String) -> ApiResult<()> {
    let data = feed::fetch(&h.providers.http, &url).await?;
    let secret = key(h.dir, true)?;
    let source = Source {
        url,
        cover: data.cover,
    };
    let sealed = credentials::seal(&secret, user, &format!("feed-{id}"), &source)?;
    let mut tx = h.db.begin().await?;
    let cover: Option<i64> = if source.cover.is_some() {
        Some(
            sqlx::query_scalar(
                "INSERT INTO provider_artwork(user_id,provider,url) VALUES(?,'podcasts',?)
            ON CONFLICT(user_id,provider,url) DO UPDATE SET hash=NULL RETURNING id",
            )
            .bind(user)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?,
        )
    } else {
        None
    };
    let now = now_ms();
    sqlx::query("INSERT INTO podcast_feeds(id,user_id,digest,source,title,author,artwork_id,refreshed,next_refresh)
        VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET digest=excluded.digest,source=excluded.source,title=excluded.title,
        author=excluded.author,artwork_id=excluded.artwork_id,refreshed=excluded.refreshed,
        next_refresh=excluded.next_refresh,failed=0")
        .bind(id).bind(user).bind(digest).bind(sealed).bind(&data.title).bind(&data.author)
        .bind(cover).bind(now).bind(now+REFRESH).execute(&mut *tx).await?;
    let mut current = vec![];
    for (pos, ep) in (0_i64..).zip(data.episodes) {
        let remote = ArtworkStore::hash(format!("{id}:{}", ep.guid).as_bytes());
        let sealed = credentials::seal(&secret, user, &format!("episode-{remote}"), &ep.url)?;
        let artist = data.author.as_ref().unwrap_or(&data.title);
        let details = Json(json!({"codec":ep.codec,"album_id":id}));
        let track: i64 = sqlx::query_scalar(
            "INSERT INTO provider_tracks(user_id,provider,remote_id,title,artist,album,duration_ms,artwork_id,details)
            VALUES(?,'podcasts',?,?,?,?,?,?,?) ON CONFLICT(user_id,provider,remote_id) DO UPDATE SET
            title=excluded.title,artist=excluded.artist,album=excluded.album,duration_ms=excluded.duration_ms,
            artwork_id=excluded.artwork_id,details=excluded.details RETURNING id")
            .bind(user).bind(&remote).bind(ep.title).bind(artist).bind(&data.title)
            .bind(ep.duration).bind(cover).bind(details).fetch_one(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO podcast_episodes(track_id,feed_id,position,published,enclosure)
            VALUES(?,?,?,?,?) ON CONFLICT(track_id) DO UPDATE SET position=excluded.position,
            published=excluded.published,enclosure=excluded.enclosure",
        )
        .bind(track)
        .bind(id)
        .bind(pos)
        .bind(ep.published)
        .bind(sealed)
        .execute(&mut *tx)
        .await?;
        current.push(track);
    }
    prune(&mut tx, user, id, &current).await?;
    tx.commit().await?;
    Ok(())
}

async fn prune(db: &mut SqliteConnection, user: i64, id: &str, keep: &[i64]) -> ApiResult<()> {
    sqlx::query("DELETE FROM provider_tracks WHERE provider='podcasts' AND user_id=?
        AND id IN (SELECT track_id FROM podcast_episodes WHERE feed_id=?) AND id NOT IN(SELECT value FROM json_each(?))")
        .bind(user).bind(id).bind(Json(keep)).execute(&mut *db).await?;
    sqlx::query(
        "DELETE FROM provider_artwork WHERE provider='podcasts' AND user_id=? AND url=?
        AND NOT EXISTS(SELECT 1 FROM podcast_feeds WHERE id=? AND artwork_id=provider_artwork.id)",
    )
    .bind(user)
    .bind(id)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn remove(h: Host<'_>, user: i64, id: &str) -> ApiResult<()> {
    let _lock = h.providers.feeds(user).lock().await;
    let mut tx = h.db.begin().await?;
    prune(&mut tx, user, id, &[]).await?;
    let removed = sqlx::query("DELETE FROM podcast_feeds WHERE id=? AND user_id=?")
        .bind(id)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound("podcast"));
    }
    sqlx::query("DELETE FROM provider_artwork WHERE provider='podcasts' AND user_id=? AND url=?")
        .bind(user)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn source(h: Host<'_>, user: i64, id: &str) -> ApiResult<(Source, String)> {
    let (bytes, digest): (Vec<u8>, String) =
        sqlx::query_as("SELECT source,digest FROM podcast_feeds WHERE user_id=? AND id=?")
            .bind(user)
            .bind(id)
            .fetch_optional(h.db)
            .await?
            .ok_or(ApiError::NotFound("podcast"))?;
    Ok((
        credentials::open(
            &key(h.dir, false)?,
            RELINK,
            user,
            &format!("feed-{id}"),
            bytes,
        )?,
        digest,
    ))
}

pub(super) async fn refresh(h: Host<'_>, user: i64, id: &str) -> ApiResult<()> {
    let _lock = h.providers.feeds(user).lock().await;
    providers::check_enabled(h.db, h.providers, Provider::Podcasts).await?;
    let result = async {
        let (source, digest) = source(h, user, id).await?;
        save(h, user, id, &digest, source.url).await
    }
    .await;
    if result.is_err() {
        sqlx::query("UPDATE podcast_feeds SET failed=1,next_refresh=? WHERE id=? AND user_id=?")
            .bind(now_ms() + 3_600_000)
            .bind(id)
            .bind(user)
            .execute(h.db)
            .await?;
    }
    result
}

pub(super) async fn tick(h: Host<'_>) -> ApiResult<()> {
    let due: Vec<(i64,String)> = sqlx::query_as(
        "SELECT user_id,id FROM podcast_feeds WHERE next_refresh<=?
        AND (SELECT enabled FROM providers WHERE provider='podcasts') ORDER BY next_refresh LIMIT 8")
        .bind(now_ms()).fetch_all(h.db).await?;
    for (user, id) in due {
        // Individual failures retain the previous snapshot and schedule a retry.
        let _ = refresh(h, user, &id).await;
    }
    Ok(())
}
pub(in crate::api::providers) async fn page(
    s: &AppState,
    user: i64,
    query: Option<&Browse>,
    term: Option<&str>,
) -> ApiResult<ProviderPage> {
    let cursor = query
        .and_then(|q| q.cursor.as_deref())
        .unwrap_or("0")
        .parse::<u32>()
        .ok()
        .filter(|n| *n <= 50_000)
        .ok_or_else(providers::invalid)?;
    let id = query.and_then(|q| q.id.as_deref());
    if let Some(q) = query {
        match (q.kind.as_str(), id, term) {
            ("subscriptions", None, None) if cursor == 0 => {
                let h = Host {
                    db: &s.db,
                    dir: &s.settings.paths.config_dir,
                    providers: &s.providers,
                };
                let mut page = ProviderPage::default();
                for f in subscriptions(h, user).await? {
                    let mut item =
                        ProviderItem::new(Provider::Podcasts, ItemKind::Album, f.id, f.title);
                    item.subtitle = f.author;
                    item.artwork_id = f.artwork_id;
                    page.items.push(item);
                }
                return Ok(page);
            }
            ("album", Some(_), None) | ("search", None, Some(_)) => (),
            _ => return Err(providers::invalid()),
        }
    }
    let mut conn = s.db.acquire().await?;
    let rows: Vec<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT t.id,e.published FROM provider_tracks t JOIN podcast_episodes e ON e.track_id=t.id
        WHERE t.user_id=? AND t.provider='podcasts' AND (? IS NULL OR e.feed_id=?)
        AND instr(lower(t.title||' '||t.album||' '||t.artist),lower(?))>0
        ORDER BY CASE WHEN ? IS NULL THEN e.published END DESC,e.position,t.id LIMIT 51 OFFSET ?",
    )
    .bind(user)
    .bind(id)
    .bind(id)
    .bind(term.unwrap_or(""))
    .bind(id)
    .bind(cursor)
    .fetch_all(&mut *conn)
    .await?;
    let mut page = ProviderPage::default();
    let ids: Vec<_> = rows.iter().map(|(id, _)| *id).collect();
    if ids.len() > 50 {
        page.next = Some((cursor + 50).to_string());
    }
    let mut tracks: std::collections::HashMap<_, _> = library::tracks(&mut conn, user, &ids)
        .await?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    for (key, published) in rows.iter().take(50) {
        let Some(track) = tracks.remove(key) else {
            continue;
        };
        let info = track.provider.as_ref().ok_or_else(providers::invalid)?;
        let mut item = ProviderItem::new(
            Provider::Podcasts,
            ItemKind::Track,
            info.id.clone(),
            track.title.clone(),
        );
        item.subtitle = Some(track.album.name.clone());
        item.duration_ms = u64::try_from(track.duration_ms).ok().filter(|d| *d != 0);
        item.published_at = *published;
        item.artwork_id = track.artwork_id;
        item.track = Some(track);
        page.items.push(item);
    }
    Ok(page)
}

pub(in crate::api::providers) async fn cover(
    ctx: &library::Context,
    user: i64,
    id: &str,
) -> ApiResult<String> {
    let h = Host {
        db: &ctx.db,
        dir: &ctx.settings.paths.config_dir,
        providers: &ctx.providers,
    };
    source(h, user, id)
        .await?
        .0
        .cover
        .ok_or(ApiError::NotFound("artwork"))
}

pub(in crate::api::providers) async fn stream(
    ctx: &library::Context,
    user: i64,
    id: &str,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let (sealed, codec): (Vec<u8>, String) = sqlx::query_as(
        "SELECT e.enclosure,json_extract(t.details,'$.codec')
        FROM provider_tracks t JOIN podcast_episodes e ON e.track_id=t.id
        WHERE t.user_id=? AND t.provider='podcasts' AND t.remote_id=?",
    )
    .bind(user)
    .bind(id)
    .fetch_optional(&ctx.db)
    .await?
    .ok_or(ApiError::NotFound("episode"))?;
    let secret = key(&ctx.settings.paths.config_dir, false)?;
    let url: String = credentials::open(&secret, RELINK, user, &format!("episode-{id}"), sealed)?;
    let response = ctx
        .providers
        .http
        .open(&url, false, http::range(headers)?)
        .await?;
    let content = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !content.starts_with("audio/")
        && !matches!(
            content.as_str(),
            "" | "application/octet-stream" | "application/ogg" | "video/mp4"
        )
    {
        return Err(http::malformed());
    }
    let mime = match codec.as_str() {
        "AAC" if content == "audio/aac" => "audio/aac",
        "AAC" => "audio/mp4",
        "FLAC" => "audio/flac",
        "Ogg" => "audio/ogg",
        _ => "audio/mpeg",
    };
    Ok(http::relay(response, mime, false))
}

//! Receiver playback needs a seekable input for HEAD, ranges, Sonos
//! conversion and the video encoder. Only stage finite tracks. A cache slot
//! briefly shares the input between a direct relay's separate HTTP requests.
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use tempfile::NamedTempFile;
use tokio::{io::AsyncWriteExt, sync::Mutex};

use super::{
    Provider, check_enabled, http,
    library::{self, Context},
    replay,
};
use crate::{
    ArtworkStore,
    error::{ApiError, ApiResult},
};

#[derive(Debug)]
pub(crate) struct File {
    pub temp: Arc<NamedTempFile>,
    pub rate: Option<i64>,
    pub size: i64,
}

#[derive(Debug)]
struct Entry {
    id: i64,
    session: String,
    file: Arc<File>,
}

#[derive(Debug, Default)]
pub(crate) struct Inputs([Arc<Mutex<Option<Entry>>>; 4]);

impl Inputs {
    /// Share a file already prepared by the receiver without initiating a second download.
    pub(crate) async fn staged(&self, id: i64) -> Option<Arc<File>> {
        let slot = self.0[usize::from(id.to_le_bytes()[0]) % self.0.len()]
            .lock()
            .await;
        slot.as_ref().filter(|e| e.id == id).map(|e| e.file.clone())
    }

    pub(crate) async fn get(&self, ctx: &Context, user: i64, id: i64) -> ApiResult<Arc<File>> {
        let bucket = &self.0[usize::from(id.to_le_bytes()[0]) % self.0.len()];
        let mut slot = bucket.lock().await;
        let track = library::track(&ctx.db, user, id).await?;
        let info = track.provider.ok_or(ApiError::NotFound("track"))?;
        let provider = Provider::parse(&info.provider)?;
        check_enabled(&ctx.db, &ctx.providers, provider).await?;
        let (session, extension, limit) = match provider {
            Provider::Ytmusic => {
                // Never reuse a previous account's bytes on a relink or quality change.
                let (credentials, quality): (Vec<u8>, Option<String>) = sqlx::query_as(
                    "SELECT credentials,quality FROM provider_accounts
                     WHERE user_id=? AND provider='ytmusic' AND credentials IS NOT NULL",
                )
                .bind(user)
                .fetch_optional(&ctx.db)
                .await?
                .ok_or_else(|| {
                    ApiError::Conflict("Link your YouTube Music account first.".into())
                })?;
                (
                    format!(
                        "{}:{}",
                        ArtworkStore::hash(&credentials),
                        quality.as_deref().unwrap_or_default()
                    ),
                    ".m4a",
                    128,
                )
            }
            Provider::Podcasts => (
                format!("podcasts-{user}-{}", info.id),
                match track.format.codec.as_str() {
                    "AAC" => ".m4a",
                    "Ogg" => ".ogg",
                    "FLAC" => ".flac",
                    _ => ".mp3",
                },
                512,
            ),
            Provider::Archive => (
                format!("archive-{user}-{}", info.id),
                if track.format.codec == "FLAC" {
                    ".flac"
                } else {
                    ".mp3"
                },
                512,
            ),
            Provider::Orf | Provider::Ard if !info.live => {
                (format!("{}-{user}-{}", info.provider, info.id), ".mp3", 512)
            }
            _ => return Err(ApiError::NotFound("recording")),
        };
        if let Some(entry) = slot.as_ref().filter(|e| e.id == id && e.session == session) {
            // Staging must not extend a broadcaster's catch-up window.
            if replay::recording(provider, &info.id) {
                replay::resolve(&ctx.providers, provider, &info.id).await?;
            }
            return Ok(entry.file.clone());
        }
        let file = Arc::new(
            tokio::time::timeout(
                Duration::from_secs(90),
                stage(ctx, user, id, extension, limit),
            )
            .await
            .map_err(|_| ApiError::Provider("Preparing the receiver audio timed out."))??,
        );
        *slot = Some(Entry {
            id,
            session,
            file: file.clone(),
        });
        let bucket = Arc::downgrade(bucket);
        let expired = Arc::downgrade(&file);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(300)).await;
            if let Some(bucket) = bucket.upgrade() {
                let mut slot = bucket.lock().await;
                if slot
                    .as_ref()
                    .is_some_and(|e| expired.ptr_eq(&Arc::downgrade(&e.file)))
                {
                    *slot = None;
                }
            }
        });
        Ok(file)
    }
}

async fn stage(ctx: &Context, user: i64, id: i64, extension: &str, limit: i64) -> ApiResult<File> {
    let res = library::stream(ctx, user, id, &axum::http::HeaderMap::new()).await?;
    let headers = res.headers();
    let number = |key: &str| headers.get(key)?.to_str().ok()?.parse::<i64>().ok();
    let size = number("content-length")
        .filter(|n| (1..=limit * 1024 * 1024).contains(n))
        .ok_or(ApiError::Provider(
            "This track is too large to prepare for a receiver.",
        ))?;
    let rate = number("x-tonearm-sample-rate");
    let temp = Arc::new(tempfile::Builder::new().suffix(extension).tempfile()?);
    let mut out = tokio::fs::File::from_std(temp.reopen()?);
    let mut body = res.into_body().into_data_stream();
    let mut remaining = size;
    while let Some(chunk) = body.next().await {
        let bytes = chunk.map_err(|_| http::unreachable())?;
        remaining -= i64::try_from(bytes.len()).map_err(|_| http::malformed())?;
        if remaining < 0 {
            return Err(http::malformed());
        }
        out.write_all(&bytes).await?;
    }
    out.flush().await?;
    if remaining != 0 {
        return Err(http::unreachable());
    }
    Ok(File { temp, rate, size })
}

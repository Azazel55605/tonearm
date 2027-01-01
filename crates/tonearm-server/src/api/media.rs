//! Streaming original files and serving artwork.

use std::fmt::Write as _;
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::sync::Mutex;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use utoipa::IntoParams;

use super::library::{TrackRow, track_row};
use crate::AppState;
use crate::auth::{Principal, Scope};
use crate::error::{ApiError, ApiResult, ErrorBody};

/// Streams the original file, untouched, with HTTP Range support. For CUE
/// tracks this is the whole file; play from the track's `startMs` to `endMs`.
#[utoipa::path(get, path = "/tracks/{id}/stream", tag = "media", params(("id" = i64, Path)),
    responses(
        (status = 200, description = "The whole file", content_type = "application/octet-stream"),
        (status = 206, description = "The requested byte range"),
        (status = 404, body = ErrorBody),
        (status = 416, description = "Range outside the file")),
    security(("bearer" = ["stream"]), ("cookie" = [])))]
pub async fn stream(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    req: Request,
) -> ApiResult<Response> {
    p.require(Scope::Stream)?;
    if tonearm_core::is_provider_id(id) {
        return super::providers::library::stream(
            &super::providers::library::Context::from(&state),
            p.user_id,
            id,
            req.headers(),
        )
        .await;
    }
    let row = track_row(&state, id).await?;
    let version = version(&row).await?;
    serve(std::path::Path::new(&row.path), req, &version).await
}

pub(super) async fn version(row: &TrackRow) -> ApiResult<String> {
    let path = row.path.as_str();
    let m = tokio::fs::metadata(path)
        .await
        .map_err(|_| ApiError::NotFound("file"))?;
    if !m.is_file() {
        return Err(ApiError::NotFound("file"));
    }
    let nanos = m
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut hash = Sha256::new();
    hash.update(path);
    hash.update(m.len().to_le_bytes());
    hash.update(nanos.to_le_bytes());
    // A copy tool can preserve both size and mtime when replacing a file.
    // A new scan must invalidate cached ranges and converted renditions too.
    if let Some(digest) = &row.file_digest {
        hash.update(digest);
    }
    let mut stamp = String::with_capacity(64);
    for byte in hash.finalize() {
        let _ = write!(stamp, "{byte:02x}");
    }
    Ok(stamp)
}

pub(super) async fn serve(
    path: &std::path::Path,
    req: Request,
    version: &str,
) -> ApiResult<Response> {
    // ServeFile reports I/O problems as responses; its error type is Infallible.
    let Ok(res) = ServeFile::new(path).oneshot(req).await;
    let mut res = res.map(Body::new);
    res.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, no-transform"),
    );
    if let Ok(value) = HeaderValue::from_str(version) {
        res.headers_mut().insert("x-tonearm-version", value);
    }
    Ok(res)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Quality {
    /// MP3 target bitrate, 128, 192 or 320 kbps.
    kbps: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Encoding {
    Mp3(u16),
    Flac,
}

#[derive(Debug)]
struct Encoded {
    version: String,
    encoding: Encoding,
    file: Arc<NamedTempFile>,
}

/// Keep the same seekable representation across range requests. The lock
/// bounds encoder concurrency independently of original streams and casting.
#[derive(Debug, Default)]
pub(crate) struct Renditions {
    files: Mutex<VecDeque<Encoded>>,
    encode: Mutex<()>,
}

impl Renditions {
    async fn cached(&self, stamp: &str, encoding: Encoding) -> Option<Arc<NamedTempFile>> {
        let mut files = self.files.lock().await;
        if let Some(i) = files
            .iter()
            .position(|f| f.version == stamp && f.encoding == encoding)
            && let Some(hit) = files.remove(i)
        {
            let file = hit.file.clone();
            files.push_back(hit);
            return Some(file);
        }
        None
    }

    pub(super) async fn get(
        &self,
        row: &TrackRow,
        stamp: &str,
        encoding: Encoding,
    ) -> ApiResult<Arc<NamedTempFile>> {
        let path = row.path.as_str();
        // Never stall range reads on an existing stream behind a new encode.
        if let Some(hit) = self.cached(stamp, encoding).await {
            return Ok(hit);
        }
        let _guard = self.encode.lock().await;
        if let Some(hit) = self.cached(stamp, encoding).await {
            return Ok(hit);
        }
        let file = Arc::new(NamedTempFile::new()?);
        // Keep the entire file timeline. The engine already applies CUE boundaries.
        let mut cmd = tokio::process::Command::new("ffmpeg");
        cmd.kill_on_drop(true).args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-protocol_whitelist",
            "file",
            "-i",
            path,
            "-map",
            "0:a:0",
            "-map_metadata",
            "-1",
        ]);
        match encoding {
            Encoding::Mp3(kbps) => cmd.args([
                "-ar",
                "48000",
                "-ac",
                "2",
                "-c:a",
                "libmp3lame",
                "-b:a",
                &format!("{kbps}k"),
                "-f",
                "mp3",
            ]),
            // Preserve the decoded sample rate and channel layout. Never imply
            // that a lossy source becomes lossless by wrapping its PCM in FLAC.
            Encoding::Flac => cmd.args(["-c:a", "flac", "-compression_level", "3", "-f", "flac"]),
        };
        cmd.arg(file.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let status = tokio::time::timeout(Duration::from_secs(90), cmd.status())
            .await
            .map_err(|_| ApiError::BadRequest("Preparing the track took too long.".into()))?
            .map_err(|_| {
                ApiError::BadRequest(
                    "Audio conversion needs FFmpeg on the server. Choose Original quality.".into(),
                )
            })?;
        if !status.success()
            || file.as_file().metadata()?.len() == 0
            || version(row).await? != stamp
        {
            return Err(ApiError::BadRequest(
                "Couldn't convert this file. Choose Original quality.".into(),
            ));
        }
        let mut files = self.files.lock().await;
        if files.len() == 8 {
            files.pop_front();
        }
        files.push_back(Encoded {
            version: stamp.into(),
            encoding,
            file: file.clone(),
        });
        Ok(file)
    }
}

/// A seekable, size-known alternative to the original for app streams and downloads.
#[utoipa::path(get, path = "/tracks/{id}/rendition", tag = "media", params(("id" = i64, Path), Quality),
    responses((status = 200, description = "MP3 audio"), (status = 206, description = "Audio range"),
              (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("bearer" = ["stream"]), ("cookie" = [])))]
pub async fn rendition(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Query(q): Query<Quality>,
    req: Request,
) -> ApiResult<Response> {
    p.require(Scope::Stream)?;
    if !matches!(q.kbps, 128 | 192 | 320) {
        return Err(ApiError::BadRequest("Choose 128, 192 or 320 kbps.".into()));
    }
    if tonearm_core::is_provider_id(id) {
        return Err(ApiError::NotFound("library track"));
    }
    let row = track_row(&s, id).await?;
    let stamp = version(&row).await?;
    let file = s
        .renditions
        .get(&row, &stamp, Encoding::Mp3(q.kbps))
        .await?;
    let mut res = serve(file.path(), req, &stamp).await?;
    res.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("audio/mpeg"));
    Ok(res)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ArtworkQuery {
    /// Longest side in pixels; rounded up to 64, 128, 256, 512 or 1024.
    /// Omit for the original image.
    pub size: Option<u32>,
}

/// Album artwork, original or as a JPEG thumbnail.
#[utoipa::path(get, path = "/artwork/{id}", tag = "media",
    params(("id" = i64, Path), ArtworkQuery),
    responses((status = 200, description = "Image", content_type = "image/jpeg"),
              (status = 304, description = "Not modified"),
              (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn artwork(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Query(q): Query<ArtworkQuery>,
    req: Request,
) -> ApiResult<Response> {
    p.require(Scope::Read)?;
    if tonearm_core::is_provider_id(id) {
        let bytes = super::providers::library::artwork(
            &super::providers::library::Context::from(&state),
            p.user_id,
            id,
            q.size,
        )
        .await?;
        return Ok((
            [
                (CONTENT_TYPE, "image/jpeg"),
                (CACHE_CONTROL, "private, no-store"),
            ],
            bytes,
        )
            .into_response());
    }
    let r = sqlx::query!("SELECT hash, mime FROM artwork WHERE id = ?", id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("artwork"))?;
    let etag = format!(
        "\"{}-{}\"",
        &r.hash[..16],
        q.size
            .map_or(0, crate::artwork_store::ArtworkStore::round_size)
    );
    if req
        .headers()
        .get(IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == etag)
    {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let bytes = state.artwork.read(&r.hash, q.size).await?;
    let mime = if q.size.is_some() {
        "image/jpeg".to_owned()
    } else {
        r.mime
    };
    let mut res = bytes.into_response();
    let h = res.headers_mut();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&mime).unwrap_or(HeaderValue::from_static("image/jpeg")),
    );
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=604800"),
    );
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(ETAG, v);
    }
    Ok(res)
}

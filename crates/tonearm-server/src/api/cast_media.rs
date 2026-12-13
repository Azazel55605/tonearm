//! A renderer can fetch exactly the current track. Original files and prepared
//! CUE cuts both support HEAD and byte ranges.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as Param, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use sqlx::SqlitePool;
use tempfile::NamedTempFile;
use tokio::sync::Mutex;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use utoipa::ToSchema;

use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
struct Source {
    id: i64,
    title: String,
    artist: String,
    album: String,
    artwork_id: Option<i64>,
    path: String,
    mtime: i64,
    size: i64,
    duration_ms: i64,
    start_ms: i64,
    end_ms: Option<i64>,
    cut: bool,
    codec: String,
    chromecast: bool,
    sample_rate: Option<i64>,
    channels: Option<i64>,
}
impl Source {
    fn convert(&self) -> bool {
        tonearm_cast::representation::needs_conversion(
            Path::new(&self.path),
            &self.codec,
            self.sample_rate,
            self.channels,
            self.cut,
            self.chromecast,
        )
    }
    fn mime(&self) -> String {
        if self.convert() {
            "audio/flac".into()
        } else {
            tonearm_cast::representation::original_mime(Path::new(&self.path))
        }
    }
}

#[derive(Debug, Default)]
pub struct MediaCache(Mutex<VecDeque<(Source, Arc<NamedTempFile>)>>);

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Description {
    pub title: String,
    pub mime: String,
    pub duration_ms: u64,
    #[serde(flatten)]
    pub metadata: tonearm_cast::CastMetadata,
}

pub(super) struct Prepared {
    pub description: Description,
    pub(super) path: PathBuf,
    pub(super) keep: Option<Arc<NamedTempFile>>,
}

impl MediaCache {
    pub(super) async fn prepare(
        &self,
        db: &SqlitePool,
        id: i64,
        chromecast: bool,
    ) -> ApiResult<Prepared> {
        let row:Source=sqlx::query_as(
            "SELECT t.id,t.title,ar.name AS artist,al.title AS album,al.artwork_id,
                    f.path,f.mtime,f.size,t.duration_ms,t.start_ms,t.end_ms,
                    t.cue_file_id IS NOT NULL AS cut,t.codec,t.sample_rate,t.channels,? AS chromecast
             FROM tracks t JOIN files f ON f.id=t.file_id
             JOIN artists ar ON ar.id=t.artist_id JOIN albums al ON al.id=t.album_id WHERE t.id=?")
            .bind(chromecast).bind(id).fetch_optional(db).await?.ok_or(ApiError::NotFound("track"))?;
        if !tokio::fs::metadata(&row.path)
            .await
            .is_ok_and(|m| m.is_file())
        {
            return Err(ApiError::NotFound("audio file"));
        }
        let description = Description {
            title: row.title.clone(),
            mime: row.mime(),
            duration_ms: u64::try_from(row.duration_ms).unwrap_or_default(),
            metadata: tonearm_cast::CastMetadata {
                artist: row.artist.clone(),
                album: row.album.clone(),
                artwork_id: row.artwork_id,
            },
        };
        if !row.convert() {
            return Ok(Prepared {
                description,
                path: row.path.into(),
                keep: None,
            });
        }
        // Serialize preparation so simultaneous HEAD/Range requests share the same cut.
        let mut cache = self.0.lock().await;
        let file = if let Some((_, file)) = cache.iter().find(|(key, _)| key == &row) {
            file.clone()
        } else {
            let file = Arc::new(NamedTempFile::new()?);
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.kill_on_drop(true)
                .args(["-nostdin", "-v", "error", "-y"]);
            if row.start_ms > 0 {
                cmd.arg("-ss").arg(format!("{}ms", row.start_ms));
            }
            cmd.arg("-i").arg(&row.path);
            if let Some(end) = row.end_ms {
                cmd.arg("-t")
                    .arg(format!("{}ms", end.saturating_sub(row.start_ms)));
            }
            if row.chromecast && row.sample_rate.is_some_and(|rate| rate > 96_000) {
                cmd.args(["-ar", "48000"]);
            }
            if row.chromecast && row.channels.is_some_and(|n| n > 2) {
                cmd.args(["-ac", "2"]);
            }
            cmd.args(["-map", "0:a:0", "-c:a", "flac", "-f", "flac"])
                .arg(file.path())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let status = tokio::time::timeout(Duration::from_secs(120), cmd.status())
                .await
                .map_err(|_| ApiError::BadRequest("Preparing the track took too long.".into()))?
                .map_err(|_| {
                    ApiError::BadRequest(
                        "This track needs ffmpeg on the server to prepare a playable FLAC file."
                            .into(),
                    )
                })?;
            if !status.success() {
                return Err(ApiError::BadRequest(
                    "ffmpeg could not prepare this track.".into(),
                ));
            }
            if cache.len() >= 8 {
                cache.pop_front();
            }
            cache.push_back((row, file.clone()));
            file
        };
        Ok(Prepared {
            description,
            path: file.path().into(),
            keep: Some(file),
        })
    }
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct Profile {
    #[serde(default)]
    chromecast: bool,
}

/// Metadata and actual representation that a direct sender will relay.
#[utoipa::path(get,path="/cast/tracks/{id}",tag="casting",params(("id"=i64,Path),Profile),responses((status=200,body=Description)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn description(
    State(s): State<AppState>,
    p: Principal,
    Param(id): Param<i64>,
    axum::extract::Query(profile): axum::extract::Query<Profile>,
) -> ApiResult<Json<Description>> {
    p.require(Scope::Stream)?;
    Ok(Json(
        s.casting
            .cache
            .prepare(&s.db, id, profile.chromecast)
            .await?
            .description,
    ))
}

async fn serve(s: &AppState, id: i64, profile: Profile, req: Request) -> ApiResult<Response> {
    let file = s
        .casting
        .cache
        .prepare(&s.db, id, profile.chromecast)
        .await?;
    let Ok(response) = ServeFile::new(&file.path).oneshot(req).await;
    let mut res = response.map(Body::new);
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&file.description.mime)
            .map_err(|e| ApiError::Internal(e.to_string()))?,
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, no-transform"),
    );
    h.insert(
        "transfermode.dlna.org",
        HeaderValue::from_static("Streaming"),
    );
    h.insert(
        "contentfeatures.dlna.org",
        HeaderValue::from_static("DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000"),
    );
    Ok(res)
}

/// Range-capable audio for an authenticated native relay.
#[utoipa::path(get,path="/cast/tracks/{id}/audio",tag="casting",params(("id"=i64,Path),Profile),responses((status=200),(status=206)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn direct(
    State(s): State<AppState>,
    p: Principal,
    Param(id): Param<i64>,
    axum::extract::Query(profile): axum::extract::Query<Profile>,
    req: Request,
) -> ApiResult<Response> {
    p.require(Scope::Stream)?;
    serve(&s, id, profile, req).await
}

pub async fn granted(
    State(s): State<AppState>,
    Param(key): Param<String>,
    axum::extract::Query(profile): axum::extract::Query<Profile>,
    req: Request,
) -> ApiResult<Response> {
    let id = s
        .casting
        .grants
        .lookup(&key)
        .ok_or(ApiError::NotFound("cast stream"))?;
    let mut res = serve(&s, id, profile, req).await?;
    cors(&mut res);
    Ok(res)
}

fn private_display(mut res: Response) -> Response {
    cors(&mut res);
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    res
}

pub async fn cover(State(s): State<AppState>, Param(key): Param<String>) -> ApiResult<Response> {
    let id = s
        .casting
        .grants
        .cover(&key)
        .ok_or(ApiError::NotFound("cast artwork"))?;
    let jpeg = artwork(&s.db, &s.artwork, id).await?;
    Ok(private_display(
        ([(header::CONTENT_TYPE, "image/jpeg")], jpeg).into_response(),
    ))
}

pub(super) async fn artwork(
    db: &SqlitePool,
    store: &crate::ArtworkStore,
    id: i64,
) -> ApiResult<Vec<u8>> {
    let hash: String = sqlx::query_scalar("SELECT hash FROM artwork WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("artwork"))?;
    store.read(&hash, Some(1024)).await
}

/// Public only for the lifetime of this track's random grant. Never use a
/// receiver-provided filename as a path on the server.
pub async fn video(
    State(s): State<AppState>,
    Param((key, file)): Param<(String, String)>,
) -> ApiResult<Response> {
    let video = s
        .casting
        .grants
        .video(&key)
        .ok_or(ApiError::NotFound("cast video"))?;
    let res = if file == "index.m3u8" {
        (
            [(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")],
            video.playlist(),
        )
            .into_response()
    } else {
        let index = file
            .strip_suffix(".ts")
            .and_then(|n| n.parse::<u64>().ok())
            .filter(|&n| file == format!("{n}.ts") && n < video.segments())
            .ok_or(ApiError::NotFound("video segment"))?;
        let bytes = video.segment(index).await.map_err(ApiError::Internal)?;
        ([(header::CONTENT_TYPE, "video/mp2t")], bytes).into_response()
    };
    Ok(private_display(res))
}

fn cors(res: &mut Response) {
    let h = res.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, OPTIONS"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(
            "Range, Content-Type, getcontentFeatures.dlna.org, transferMode.dlna.org",
        ),
    );
    h.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Accept-Ranges, Content-Length, Content-Range"),
    );
}

pub async fn preflight() -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    cors(&mut res);
    res
}

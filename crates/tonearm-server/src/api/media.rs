//! Streaming original files and serving artwork.

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use utoipa::IntoParams;

use super::library::track_row;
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
    if tokio::fs::metadata(&row.path).await.is_err() {
        return Err(ApiError::NotFound("file"));
    }
    // ServeFile reports I/O problems as responses; its error type is Infallible.
    let Ok(res) = ServeFile::new(&row.path).oneshot(req).await;
    let mut res = res.map(Body::new);
    res.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, no-transform"),
    );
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

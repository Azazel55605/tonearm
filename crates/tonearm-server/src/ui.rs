//! The admin and player UIs, built from `ui/packages/admin` and embedded in the binary.
//!
//! Release builds embed `ui/packages/admin/dist`; debug builds read it from
//! disk, so `pnpm --filter @tonearm/admin build` updates a running dev server.
//! If the UI wasn't built, a short page says how to build it.

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../ui/packages/admin/dist"]
#[allow_missing = true]
struct Assets;

const NOT_BUILT: &str = "<!doctype html><meta charset=utf-8><title>Tonearm</title>\
<body style=\"font-family:system-ui;background:#141312;color:#f0ebe4;padding:3rem\">\
<h1>Tonearm is running</h1><p>The admin interface wasn't included in this build. \
Build it with <code>pnpm --filter @tonearm/admin build</code> and rebuild the server. \
The API is available at <code>/api/v1</code>.</p>";

fn file(path: &str) -> Option<Response> {
    let asset = Assets::get(path)?;
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut res = Body::from(asset.data.into_owned()).into_response();
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(mime.as_ref()) {
        h.insert(CONTENT_TYPE, v);
    }
    // Vite puts a content hash in asset file names.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    h.insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    Some(res)
}

/// Serves UI files, falling back to `index.html` for client-side routes.
pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }
    // A deep link into the signed-in player must never boot the admin app.
    if path == "player" || path.starts_with("player/") {
        return file("player.html").unwrap_or_else(|| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Build the Tonearm browser player with the server UI.",
            )
                .into_response()
        });
    }
    if !path.is_empty()
        && let Some(res) = file(path)
    {
        return res;
    }
    file("index.html").unwrap_or_else(|| Html(NOT_BUILT).into_response())
}

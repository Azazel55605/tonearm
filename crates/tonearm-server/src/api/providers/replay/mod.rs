//! Public broadcaster recordings use the ordinary track and album contract.
//! Keep only stable identifiers. Refetch the published audio and rights at play
//! time, even for an old favourite, a seek or a newly prepared receiver.
mod ard;
mod orf;
mod podcasts;

use super::{
    ApiError, ApiResult, Browse, ItemKind, Provider, ProviderItem, ProviderPage, Providers, http,
    invalid, radio,
};
use axum::{
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use reqwest::RequestBuilder;
use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const PAGE: usize = 30;

fn page_offset(cursor: Option<&str>) -> ApiResult<usize> {
    cursor
        .unwrap_or("0")
        .parse::<usize>()
        .ok()
        .filter(|n| *n < 1_000_000 && n.is_multiple_of(PAGE))
        .ok_or_else(invalid)
}

fn unavailable() -> ApiError {
    ApiError::Conflict("This programme is no longer available for replay.".into())
}

fn restricted() -> ApiError {
    ApiError::Provider("The broadcaster declined playback from this server's location.")
}

async fn document(request: RequestBuilder) -> ApiResult<Value> {
    let (status, data) = http::document(request).await?;
    match status {
        StatusCode::OK => Ok(data),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(unavailable()),
        StatusCode::FORBIDDEN | StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS => Err(restricted()),
        _ => Err(http::unreachable()),
    }
}

fn timestamp(value: &Value) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value.as_str()?, &Rfc3339).ok()
}

fn published(start: &Value, end: &Value, now: OffsetDateTime) -> bool {
    timestamp(start).is_some_and(|t| t <= now)
        && (end.is_null() || timestamp(end).is_some_and(|t| t > now))
}

fn text<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn numeric(s: &str) -> bool {
    !s.is_empty() && s.len() <= 19 && s.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn recording(provider: Provider, id: &str) -> bool {
    matches!(provider, Provider::Orf | Provider::Ard) && id.starts_with("replay-")
}

pub(super) fn collection(query: &Browse) -> bool {
    matches!(
        query.kind.as_str(),
        "replay" | "programmes" | "album" | "podcasts"
    ) || (query.kind == "category"
        && query.id.as_deref().is_some_and(|id| {
            id.starts_with("shows-") || id.starts_with("day-") || id.starts_with("podcasts-")
        }))
}

pub(super) async fn browse(
    p: &Providers,
    provider: Provider,
    query: &Browse,
) -> ApiResult<ProviderPage> {
    if query.format.is_some() {
        return Err(invalid());
    }
    match provider {
        Provider::Orf if podcasts::collection(query) => podcasts::browse(p, query).await,
        Provider::Orf => orf::browse(p, query).await,
        Provider::Ard => ard::browse(p, query).await,
        _ => Err(invalid()),
    }
}

pub(super) async fn search(p: &Providers, provider: Provider, q: &str) -> ApiResult<ProviderPage> {
    let mut page = radio::catalogue(provider, None, Some(q))?;
    let result = match provider {
        Provider::Orf => orf::search(p, q).await,
        Provider::Ard => ard::search(p, q).await,
        _ => return Err(invalid()),
    };
    match result {
        Ok(items) => page.items.extend(items),
        Err(err) if page.items.is_empty() => return Err(err),
        // A temporary catalogue outage must not remove matching live stations.
        Err(_) => {}
    }
    Ok(page)
}

pub(super) async fn resolve(p: &Providers, provider: Provider, id: &str) -> ApiResult<String> {
    let key = id.strip_prefix("replay-").ok_or_else(invalid)?;
    match provider {
        Provider::Orf if key.starts_with("pod-") => podcasts::resolve(p, &key[4..]).await,
        Provider::Orf => orf::resolve(p, key).await,
        Provider::Ard => ard::resolve(p, key).await,
        _ => Err(invalid()),
    }
}

pub(super) async fn stream(
    p: &Providers,
    provider: Provider,
    id: &str,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let range = http::range(headers)?;
    let url = resolve(p, provider, id).await?;
    let upstream = p
        .http
        .recording(&url, range)
        .await
        .map_err(|err| match err {
            ApiError::Forbidden => restricted(),
            ApiError::NotFound(_) => unavailable(),
            other => other,
        })?;
    let mime = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        mime.as_str(),
        "audio/mpeg" | "audio/mp3" | "audio/x-mpeg" | "application/octet-stream"
    ) || (range.is_some()
        && (upstream.status() != StatusCode::PARTIAL_CONTENT
            || !upstream.headers().contains_key(header::CONTENT_RANGE)))
    {
        return Err(http::malformed());
    }
    let mut response = http::relay(upstream, "audio/mpeg", false);
    // ORF sends "0-<length>" instead of an HTTP range unit.
    if range.is_some()
        || response
            .headers()
            .get(header::ACCEPT_RANGES)
            .is_some_and(|v| v.as_bytes().starts_with(b"0-"))
    {
        response
            .headers_mut()
            .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    }
    Ok(response)
}

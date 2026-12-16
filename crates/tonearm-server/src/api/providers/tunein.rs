//! Radio directory integration. Rebuild API requests from guide IDs instead
//! of following directory links. Only the Tune response can supply audio URLs.
use std::collections::HashSet;
use std::time::Duration;

use axum::http::header;
use axum::response::Response;
use serde_json::Value;

use super::{Browse, ItemKind, Provider, ProviderItem, ProviderPage, Providers, http, invalid};
use crate::AppState;
use crate::error::{ApiError, ApiResult};

async fn directory(
    providers: &Providers,
    action: &str,
    params: &[(&str, &str)],
) -> ApiResult<Vec<Value>> {
    let request = providers
        .http
        .api
        .get(format!("{}/{action}.ashx", providers.tunein))
        .query(params)
        .query(&[("render", "json"), ("formats", "mp3,aac")]);
    let (status, mut data) = http::document(request).await?;
    if !status.is_success() || !matches!(&data["head"]["status"], v if v=="200" || v==200) {
        return Err(ApiError::Provider(
            "TuneIn couldn't load this list. Check the station or public profile.",
        ));
    }
    data["body"]
        .as_array_mut()
        .map(std::mem::take)
        .ok_or_else(http::malformed)
}

fn guide(id: &str, prefixes: &str) -> bool {
    id.len() <= 24
        && id.len() > 1
        && id.starts_with(|c: char| prefixes.contains(c))
        && id.bytes().skip(1).all(|c| c.is_ascii_digit())
}

fn image(src: &str) -> Option<String> {
    let mut url = url::Url::parse(src).ok()?;
    let domain = url.domain()?;
    if !domain.ends_with(".tunein.com") && !domain.ends_with(".radiotime.com") {
        return None;
    }
    url.set_scheme("https").ok()?;
    Some(url.into())
}

fn items(rows: &[Value], categories: bool) -> ProviderPage {
    let mut page = ProviderPage::default();
    let mut seen = HashSet::new();
    let mut todo: Vec<_> = rows.iter().rev().collect();
    while let Some(row) = todo.pop() {
        if let Some(children) = row["children"].as_array() {
            todo.extend(children.iter().rev());
        }
        let (Some(id), Some(name)) = (row["guide_id"].as_str(), row["text"].as_str()) else {
            continue;
        };
        let kind = match row["type"].as_str() {
            Some("audio") if guide(id, "s") => ItemKind::Station,
            Some("link") if categories && guide(id, "cgmr") => ItemKind::Category,
            _ => continue,
        };
        if !seen.insert(id) {
            continue;
        }
        let mut item = ProviderItem::new(Provider::Tunein, kind, id.to_string(), name.to_string());
        item.subtitle = ["current_track", "subtext"]
            .iter()
            .find_map(|k| row[k].as_str().filter(|v| !v.is_empty()))
            .map(str::to_owned);
        item.artwork = row["image"].as_str().and_then(image);
        item.details.genre = row["genre"].as_str().map(str::to_owned);
        item.details.bitrate = row["bitrate"]
            .as_i64()
            .or_else(|| row["bitrate"].as_str()?.parse().ok())
            .filter(|n| *n > 0);
        page.items.push(item);
    }
    page
}

pub(super) async fn search(providers: &Providers, q: &str) -> ApiResult<ProviderPage> {
    Ok(items(
        &directory(providers, "Search", &[("query", q)]).await?,
        false,
    ))
}

pub(super) async fn browse(s: &AppState, user: i64, query: &Browse) -> ApiResult<ProviderPage> {
    if query.cursor.is_some() {
        return Err(invalid());
    }
    let mut params = vec![];
    let username: String;
    match (query.kind.as_str(), query.id.as_deref()) {
        ("category", Some(id)) if guide(id, "cgmr") => params.push(("id", id)),
        (kind @ ("trending" | "local" | "music" | "sports" | "talk"), None) => {
            params.push(("c", kind));
        }
        ("presets", None) => {
            username = sqlx::query_scalar(
                "SELECT username FROM provider_accounts WHERE user_id=? AND provider='tunein'",
            )
            .bind(user)
            .fetch_optional(&s.db)
            .await?
            .ok_or_else(|| ApiError::Conflict("Add your public TuneIn username first.".into()))?;
            params.extend([("c", "presets"), ("username", &username)]);
        }
        _ => return Err(invalid()),
    }
    Ok(items(
        &directory(&s.providers, "Browse", &params).await?,
        true,
    ))
}

pub(super) async fn stream(
    providers: &Providers,
    id: &str,
    prefer_mp3: bool,
) -> ApiResult<Response> {
    if !guide(id, "s") {
        return Err(invalid());
    }
    let mut sources = directory(providers, "Tune", &[("id", id)]).await?;
    sources.retain(|v| {
        matches!(v["media_type"].as_str(), Some("mp3" | "aac" | "aacp"))
            && v["is_hls_advanced"] != "true"
            && v["is_hls_advanced"] != true
            && v["url"].is_string()
    });
    sources.sort_by_key(|v| {
        std::cmp::Reverse((
            prefer_mp3 && v["media_type"] == "mp3",
            v["url"].as_str().is_some_and(|s| s.starts_with("https://")),
            v["bitrate"].as_u64().unwrap_or_default(),
        ))
    });
    for src in sources.iter().take(4) {
        let url = src["url"].as_str().unwrap_or_default();
        let Ok(Ok(response)) =
            tokio::time::timeout(Duration::from_secs(8), providers.http.open(url, true, None))
                .await
        else {
            continue;
        };
        let mime = match response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
        {
            Some("audio/mpeg" | "audio/mp3") => "audio/mpeg",
            Some("application/octet-stream") | None if src["media_type"] == "mp3" => "audio/mpeg",
            Some("audio/aac" | "audio/aacp" | "audio/x-aac" | "application/octet-stream")
            | None => "audio/aac",
            _ => continue,
        };
        return Ok(http::relay(response, mime, true));
    }
    Err(ApiError::Provider(
        "No working direct MP3 or AAC stream for this station. Try another station.",
    ))
}

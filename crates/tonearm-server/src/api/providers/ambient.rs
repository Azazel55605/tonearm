//! Ambient queues are lightweight descriptions, never multi-gigabyte files.
use super::{
    ApiError, ApiResult, AppState, Browse, ItemKind, Json, Principal, Provider, ProviderItem,
    ProviderPage, Response, State, enabled, http, invalid, library, manage,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use tonearm_core::ambient::{Format, Mix, Preset, Settings, catalogue, soundscapes, timelines};

mod ranges;
pub(super) use ranges::Readers;

pub(super) fn snapshot(id: &str) -> Option<Mix> {
    let (key, name) = id.split_once('_')?;
    if name.len() != 24 || !super::valid_id(name) {
        return None;
    }
    Mix::from_key(key)
}

fn item(name: String, sound: &Mix) -> ApiResult<ProviderItem> {
    use sha2::{Digest, Sha256};
    // Keep distinct names for identical mixes in favourites and on other
    // devices. Browsing the built-ins must never rename a custom preset.
    let key = if sound.timeline.is_empty() && sound.settings == Settings::default() {
        let digest = Sha256::digest(name.as_bytes());
        format!("{}_{}", sound.key(), B64.encode(&digest[..18]))
    } else {
        let bytes = serde_json::to_vec(&(&name, sound)).map_err(|_| invalid())?;
        format!("mix2-{}", B64.encode(Sha256::digest(bytes)))
    };
    let mut row = ProviderItem::new(Provider::Ambient, ItemKind::Track, key, name);
    row.details.codec = Some("PCM".into());
    row.details.bitrate = Some(i64::from(
        sound
            .settings
            .format(Format::STANDARD)
            .kbps_for(sound.channels()),
    ));
    row.details.ambient = Some(Box::new(sound.clone()));
    row.duration_ms = Some(sound.duration_ms());
    row.subtitle = Some("Ambient sound".into());
    Ok(row)
}

pub(super) fn browse(query: Option<&Browse>, term: Option<&str>) -> ApiResult<ProviderPage> {
    if query.is_some_and(|q| {
        q.kind != "sounds" || q.id.is_some() || q.cursor.is_some() || q.format.is_some()
    }) {
        return Err(invalid());
    }
    let term = term.unwrap_or_default().to_lowercase();
    let items = Mix::presets()
        .into_iter()
        .chain(catalogue::starters())
        .map(|(name, mut mix)| {
            mix.settings.scene.layout = tonearm_core::ambient::Layout::Auto;
            Preset {
                name: name.into(),
                mix,
            }
        })
        .chain(soundscapes())
        .filter(|preset| preset.name.to_lowercase().contains(&term))
        .map(|preset| item(preset.name, &preset.mix))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(ProviderPage { items, next: None })
}

/// Control metadata for the additional generators. Reading this endpoint
/// never registers a track or writes a preset.
#[utoipa::path(get,path="/providers/ambient/catalogue",tag="providers",
    responses((status=200,body=Object)),security(("bearer"=["read"]),("cookie"=[])))]
pub(super) async fn catalogue(
    State(s): State<AppState>,
    p: Principal,
) -> ApiResult<Json<serde_json::Value>> {
    p.require(crate::auth::Scope::Read)?;
    enabled(&s, Provider::Ambient).await?;
    Ok(Json(
        serde_json::json!({"sounds":catalogue::sounds(), "soundscapes":soundscapes(), "timelines":timelines()}),
    ))
}

/// Register an immutable mix for playback on this account's server queue.
#[utoipa::path(post,path="/providers/ambient/mix",tag="providers",request_body=Object,
    responses((status=200,body=ProviderItem)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub(super) async fn mix(
    State(s): State<AppState>,
    p: Principal,
    Json(input): Json<Preset>,
) -> ApiResult<Json<ProviderItem>> {
    manage(&p)?;
    enabled(&s, Provider::Ambient).await?;
    let preset = input.checked().map_err(ApiError::Unprocessable)?;
    let page = ProviderPage {
        items: vec![item(preset.name, &preset.mix)?],
        next: None,
    };
    library::register(&s, p.user_id, page)
        .await?
        .items
        .pop()
        .map(Json)
        .ok_or_else(invalid)
}

fn bounds(headers: &HeaderMap, size: u64) -> ApiResult<(u64, u64)> {
    let Some(header) = http::range(headers)? else {
        return Ok((0, size));
    };
    let (a, b) = header
        .to_str()
        .ok()
        .and_then(|s| s.strip_prefix("bytes="))
        .and_then(|s| s.split_once('-'))
        .ok_or(ApiError::RangeNotSatisfiable)?;
    let parse = |s: &str| s.parse::<u64>().map_err(|_| ApiError::RangeNotSatisfiable);
    let (start, end) = if a.is_empty() {
        (size.saturating_sub(parse(b)?), size)
    } else {
        (
            parse(a)?,
            if b.is_empty() {
                size
            } else {
                size.min(parse(b)?.saturating_add(1))
            },
        )
    };
    if start >= end {
        return Err(ApiError::RangeNotSatisfiable);
    }
    Ok((start, end))
}

pub(super) async fn by_key(
    s: &AppState,
    user: i64,
    id: &str,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let mix = if id.starts_with("mix2-") {
        sqlx::query_scalar::<_, sqlx::types::Json<library::Details>>(
            "SELECT details FROM provider_tracks WHERE provider='ambient' AND user_id=? AND remote_id=?")
            .bind(user).bind(id).fetch_optional(&s.db).await?
            .and_then(|details| details.ambient.as_deref().cloned())
            .ok_or(ApiError::NotFound("mix"))?
    } else {
        snapshot(id).ok_or_else(invalid)?
    };
    stream(
        &s.providers,
        user,
        &mix,
        mix.settings.format(Format::STANDARD),
        mix.channels(),
        headers,
    )
}

pub(in crate::api) fn stream(
    providers: &super::Providers,
    user: i64,
    mix: &Mix,
    format: Format,
    channels: u8,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let mime = if format.fits_wav_for(mix.minutes, channels) {
        "audio/wav"
    } else {
        "audio/x-caf"
    };
    let size = format.stream_len_for(mix.minutes, channels);
    let (start, end) = bounds(headers, size)?;
    let len = end - start;
    let body = providers
        .ambient
        .body(user, mix, format, channels, start..end)?;
    let mut response = http::audio(body, mime);
    if headers.contains_key(header::RANGE) {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        response.headers_mut().insert(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{size}", end - 1)
                .parse()
                .map_err(|_| invalid())?,
        );
    }
    let h = response.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, no-transform"),
    );
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(
        "x-tonearm-bitrate",
        HeaderValue::from(format.kbps_for(channels)),
    );
    if mime == "audio/x-caf" {
        return Ok(response);
    }
    h.insert(
        "transfermode.dlna.org",
        HeaderValue::from_static("Streaming"),
    );
    h.insert(
        "contentfeatures.dlna.org",
        HeaderValue::from_static(
            "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000",
        ),
    );
    Ok(response)
}

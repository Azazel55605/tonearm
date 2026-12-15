//! Request the full stereo asset at play time. Direct files keep range
//! support. For clear FLAC in fragmented MP4, remux segments without decoding.
use std::io;
use std::process::Stdio;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::stream;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::super::{ProviderQuality, invalid};
use super::{Access, get, http};
use crate::{
    AppState,
    error::{ApiError, ApiResult},
};

fn unsupported() -> ApiError {
    ApiError::Provider(
        "TIDAL didn't provide a supported, unencrypted full track. Check the client permissions or try another quality.",
    )
}

pub(in crate::api::providers) async fn stream(
    s: &AppState,
    user: i64,
    id: &str,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    if !id.bytes().all(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    let range = http::range(headers)?;
    let quality: Option<String> = sqlx::query_scalar(
        "SELECT quality FROM provider_accounts
         WHERE user_id=? AND provider='tidal' AND quality IS NOT NULL",
    )
    .bind(user)
    .fetch_optional(&s.db)
    .await?;
    let data = get(
        s,
        user,
        Access::Playback,
        &format!("tracks/{id}/playbackinfopostpaywall"),
        &[
            (
                "audioquality",
                match super::quality(quality.as_deref()) {
                    ProviderQuality::High => "HIGH",
                    ProviderQuality::Max => "HI_RES_LOSSLESS",
                    _ => "LOSSLESS",
                },
            ),
            ("playbackmode", "STREAM"),
            ("assetpresentation", "FULL"),
        ],
    )
    .await?
    .data;
    if data["assetPresentation"]
        .as_str()
        .is_some_and(|v| v != "FULL")
        || data["preview"] == true
    {
        return Err(unsupported());
    }
    let bytes = STANDARD
        .decode(data["manifest"].as_str().ok_or_else(unsupported)?)
        .map_err(|_| http::malformed())?;
    let mut res = match data["manifestMimeType"].as_str() {
        Some("application/vnd.tidal.bts") => direct(&s.providers.http, &bytes, range).await?,
        Some("application/dash+xml") => {
            if range.is_some_and(|v| v != "bytes=0-") {
                return Err(ApiError::RangeNotSatisfiable);
            }
            dash(&s.providers.http, Segments::parse(&bytes)?).await?
        }
        _ => return Err(unsupported()),
    };
    if let Some(q @ ("HIGH" | "LOW" | "LOSSLESS" | "HI_RES_LOSSLESS" | "HIRES_LOSSLESS")) =
        data["audioQuality"].as_str()
        && let Ok(value) = HeaderValue::try_from(q)
    {
        res.headers_mut().insert("x-tonearm-quality", value);
    }
    for (field, key) in [
        ("bitDepth", "x-tonearm-bit-depth"),
        ("sampleRate", "x-tonearm-sample-rate"),
    ] {
        if let Some(n) = data[field].as_u64() {
            res.headers_mut().insert(key, HeaderValue::from(n));
        }
    }
    Ok(res)
}

async fn direct(
    http: &http::Http,
    bytes: &[u8],
    range: Option<&HeaderValue>,
) -> ApiResult<Response> {
    let doc: Value = serde_json::from_slice(bytes).map_err(|_| http::malformed())?;
    if doc["encryptionType"].as_str().is_some_and(|v| v != "NONE") || !doc["keyId"].is_null() {
        return Err(unsupported());
    }
    let codec = doc["codecs"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime = match doc["mimeType"].as_str() {
        Some("audio/flac" | "audio/x-flac") => "audio/flac",
        Some("audio/mp4" | "audio/m4a") => "audio/mp4",
        Some("audio/aac") => "audio/aac",
        _ if codec == "flac" => "audio/flac",
        _ if codec.starts_with("mp4a") => "audio/mp4",
        _ => return Err(unsupported()),
    };
    let urls = doc["urls"].as_array().ok_or_else(unsupported)?;
    for src in urls.iter().take(3).filter_map(Value::as_str) {
        match http.open(src, false, range).await {
            Ok(upstream) => return Ok(http::relay(upstream, mime, false)),
            Err(ApiError::RangeNotSatisfiable) => return Err(ApiError::RangeNotSatisfiable),
            Err(_) => (),
        }
    }
    Err(http::unreachable())
}

struct Segments {
    init: String,
    pattern: String,
    numbers: std::ops::Range<u32>,
}

impl Segments {
    fn parse(bytes: &[u8]) -> ApiResult<Self> {
        let xml = std::str::from_utf8(bytes).map_err(|_| http::malformed())?;
        let doc = roxmltree::Document::parse(xml).map_err(|_| http::malformed())?;
        if doc
            .descendants()
            .any(|n| n.has_tag_name("ContentProtection"))
            || !doc.descendants().any(|n| {
                n.attribute("codecs")
                    .is_some_and(|c| c.eq_ignore_ascii_case("flac"))
            })
        {
            return Err(unsupported());
        }
        let mut templates = doc
            .descendants()
            .filter(|n| n.has_tag_name("SegmentTemplate"));
        let template = templates.next().ok_or_else(unsupported)?;
        if templates.next().is_some() {
            return Err(unsupported());
        }
        let init = template
            .attribute("initialization")
            .ok_or_else(unsupported)?
            .to_owned();
        let pattern = template
            .attribute("media")
            .filter(|p| p.contains("$Number$"))
            .ok_or_else(unsupported)?
            .to_owned();
        let start = template
            .attribute("startNumber")
            .unwrap_or("1")
            .parse::<u32>()
            .map_err(|_| unsupported())?;
        let mut count = 0u32;
        for entry in template.descendants().filter(|n| n.has_tag_name("S")) {
            let repeat = entry
                .attribute("r")
                .unwrap_or("0")
                .parse::<u32>()
                .map_err(|_| unsupported())?;
            count = count.saturating_add(repeat).saturating_add(1);
        }
        if !(1..=100_000).contains(&count) {
            return Err(unsupported());
        }
        Ok(Self {
            init,
            pattern,
            numbers: start..start.checked_add(count).ok_or_else(unsupported)?,
        })
    }
}

async fn dash(http: &http::Http, segments: Segments) -> ApiResult<Response> {
    let init = http.open(&segments.init, false, None).await?;
    // Only vetted bytes on stdin, never an XML manifest or a URL on the command line.
    let mut child = tokio::process::Command::new("ffmpeg")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-f",
            "mov",
            "-i",
            "pipe:0",
            "-map",
            "0:a:0",
            "-c:a",
            "copy",
            "-f",
            "flac",
            "pipe:1",
        ])
        .spawn()
        .map_err(|_| {
            ApiError::Provider("This TIDAL track needs FFmpeg. Use the full server image.")
        })?;
    let mut input = child.stdin.take().ok_or_else(unsupported)?;
    let output = child.stdout.take().ok_or_else(unsupported)?;
    let http = http.clone();
    let mut writers = tokio::task::JoinSet::new();
    writers.spawn(async move {
        let mut response = init;
        let mut numbers = segments.numbers;
        loop {
            while let Some(bytes) = response.chunk().await.map_err(|_| http::unreachable())? {
                input.write_all(&bytes).await?;
            }
            let Some(number) = numbers.next() else { break };
            let url = segments.pattern.replace("$Number$", &number.to_string());
            response = http.open(&url, false, None).await?;
        }
        Ok::<_, ApiError>(())
    });
    let body = Body::from_stream(stream::try_unfold(
        (child, output, writers),
        |(mut child, mut out, mut writers)| async move {
            let mut chunk = vec![0; 65536];
            let n = out.read(&mut chunk).await?;
            if n == 0 {
                let success = child.wait().await?.success();
                if !success || !matches!(writers.join_next().await, Some(Ok(Ok(())))) {
                    return Err(io::Error::other("TIDAL audio interrupted"));
                }
                return Ok(None);
            }
            chunk.truncate(n);
            Ok(Some((chunk, (child, out, writers))))
        },
    ));
    let mut response = http::audio(body, "audio/flac");
    response
        .headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("none"));
    Ok(response)
}

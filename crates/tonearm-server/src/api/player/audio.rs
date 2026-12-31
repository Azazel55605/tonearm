//! Same-origin, seekable library audio. The requested representation is
//! explicit: the element can retry another one after a real decoder failure.
use super::{
    library,
    media::{self, Encoding},
    playback::Representation,
};
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    extract::{Path, Query, Request, State},
    http::{HeaderValue, header},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::{sync::OnceCell, time::timeout};

pub(super) async fn capabilities() -> Value {
    static ENCODERS: OnceCell<Value> = OnceCell::const_new();
    ENCODERS
        .get_or_init(|| async {
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.kill_on_drop(true)
                .args(["-nostdin", "-hide_banner", "-encoders"])
                .stderr(Stdio::null());
            let output = timeout(Duration::from_secs(3), cmd.output())
                .await
                .ok()
                .and_then(Result::ok)
                .filter(|o| o.status.success())
                .map(|o| o.stdout)
                .unwrap_or_default();
            let text = String::from_utf8_lossy(&output);
            let has = |name: &str| {
                text.lines()
                    .any(|l| l.split_whitespace().nth(1) == Some(name))
            };
            json!({"flac":has("flac"),"mp3":has("libmp3lame")})
        })
        .await
        .clone()
}

#[derive(Deserialize)]
pub(super) struct Selection {
    format: Representation,
}

fn original_type(codec: &str, path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    match codec {
        "FLAC" => "audio/flac",
        "MP3" => "audio/mpeg",
        "AAC" if ext.eq_ignore_ascii_case("aac") => "audio/aac",
        "AAC" | "ALAC" => "audio/mp4",
        "WAV" => "audio/wav",
        "Opus" | "Vorbis" | "Speex" => "audio/ogg",
        "AIFF" => "audio/aiff",
        _ => "application/octet-stream",
    }
}

pub(super) async fn stream(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Query(q): Query<Selection>,
    req: Request,
) -> ApiResult<Response> {
    p.require(Scope::Stream)?;
    let row = library::track_row(&s, id).await?;
    let stamp = media::version(&row.path).await?;
    let (encoding, mime) = match q.format {
        Representation::Original => (None, original_type(&row.codec, &row.path)),
        Representation::Flac => (Some(Encoding::Flac), "audio/flac"),
        Representation::Mp3 => (Some(Encoding::Mp3(320)), "audio/mpeg"),
    };
    let mut res = if let Some(enc) = encoding {
        let file = s.renditions.get(&row.path, &stamp, enc).await.map_err(|_| {
            ApiError::Unprocessable(
                "The server couldn't prepare this audio format. Try another format or check FFmpeg.".into()
            )
        })?;
        media::serve(file.path(), req, &stamp).await?
    } else {
        media::serve(std::path::Path::new(&row.path), req, &stamp).await?
    };
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    Ok(res)
}

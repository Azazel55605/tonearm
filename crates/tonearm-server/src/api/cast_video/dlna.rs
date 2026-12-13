//! Present a single progressive URL to a renderer, reusing the short, aligned
//! batches from the Cast encoder. A disconnected TV cannot retain the grant.
use std::io;
use std::process::Stdio;
use std::sync::{Arc, Weak};

use axum::{
    body::Body,
    extract::Request,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::stream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tonearm_cast::{Video, upnp::Delivery};

use super::SEGMENT_MS;
use crate::error::{ApiError, ApiResult};

struct Segments {
    source: Weak<dyn Video>,
    next: u64,
    // MPEG-TS uses 13-bit PIDs, each with a separate 4-bit continuity counter.
    continuity: Box<[u8; 8192]>,
}

impl Segments {
    async fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        let Some(video) = self.source.upgrade() else {
            return Ok(None);
        };
        if self.next >= video.segments() {
            return Ok(None);
        }
        let mut data = video.segment(self.next).await.map_err(io::Error::other)?;
        // Each FFmpeg batch starts fresh counters. Both progressive TVs and
        // the MP4 demuxer consume one continuous timeline across batches.
        let (packets, tail) = data.as_chunks_mut::<188>();
        if !tail.is_empty() {
            return Err(io::Error::other("Incomplete transport stream."));
        }
        for packet in packets {
            if packet[0] != 0x47 {
                return Err(io::Error::other("Invalid transport stream."));
            }
            let pid = u16::from_be_bytes([packet[1], packet[2]]) & 0x1fff;
            let cc = &mut self.continuity[usize::from(pid)];
            if packet[3] & 0x10 != 0 {
                *cc = (*cc + 1) & 0xf;
            }
            packet[3] = (packet[3] & 0xf0) | *cc;
        }
        self.next += 1;
        Ok(Some(data))
    }

    fn ts(self) -> Body {
        Body::from_stream(stream::try_unfold(self, |mut s| async move {
            Ok::<_, io::Error>(s.read().await?.map(|data| (data, s)))
        }))
    }

    // Remux H.264/HEVC and AAC without a second encode. Piping one segment
    // at a time gives backpressure even for a long album or a paused TV.
    fn mp4(mut self, hevc: bool) -> io::Result<Body> {
        let mut cmd = tokio::process::Command::new("ffmpeg");
        cmd.kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "mpegts",
                "-i",
                "pipe:0",
                "-map",
                "0:v",
                "-map",
                "0:a",
                "-c",
                "copy",
                "-bsf:a",
                "aac_adtstoasc",
                "-movflags",
                "frag_keyframe+empty_moov+default_base_moof",
            ]);
        if hevc {
            cmd.args(["-tag:v", "hvc1"]);
        }
        let mut child = cmd.args(["-f", "mp4", "pipe:1"]).spawn()?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing MP4 input."))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Missing MP4 output."))?;
        let mut writers = tokio::task::JoinSet::new();
        // Dropping the body also cancels a pending encoder read.
        writers.spawn(async move {
            while let Some(bytes) = self.read().await? {
                input.write_all(&bytes).await?;
            }
            Ok::<_, io::Error>(())
        });
        Ok(Body::from_stream(stream::try_unfold(
            (child, output, writers),
            |(mut child, mut out, mut writers)| async move {
                let mut chunk = vec![0; 65536];
                let n = out.read(&mut chunk).await?;
                if n == 0 {
                    let status = child.wait().await?;
                    if let Some(result) = writers.join_next().await {
                        result.map_err(io::Error::other)??;
                    }
                    if !status.success() {
                        return Err(io::Error::other("Could not remux video."));
                    }
                    return Ok(None);
                }
                chunk.truncate(n);
                Ok(Some((chunk, (child, out, writers))))
            },
        )))
    }
}

fn seek_ms(start: &str) -> Option<u64> {
    let (minutes, seconds) = if let Some((hours, rest)) = start.split_once(':') {
        let (minutes, seconds) = rest.split_once(':')?;
        let mins = minutes.parse::<u64>().ok().filter(|n| *n < 60)?;
        (
            hours
                .parse::<u64>()
                .ok()?
                .checked_mul(60)?
                .checked_add(mins)?,
            seconds,
        )
    } else {
        (0, start)
    };
    let ms = std::time::Duration::try_from_secs_f64(seconds.parse().ok()?)
        .ok()?
        .as_millis();
    minutes
        .checked_mul(60_000)?
        .checked_add(u64::try_from(ms).ok()?)
}

fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

pub(in crate::api) fn response(
    video: &Arc<dyn Video>,
    delivery: Delivery,
    req: &Request,
) -> ApiResult<Response> {
    let headers = req.headers();
    // Progressive content has no known byte length. Accept an initial open
    // range, and support DLNA time seeks at an independent keyframe.
    if headers.get(header::RANGE).is_some_and(|v| v != "bytes=0-") {
        return Ok(StatusCode::RANGE_NOT_SATISFIABLE.into_response());
    }
    let duration = video.duration_ms();
    let mut index = 0;
    if let Some(range) = headers.get("timeseekrange.dlna.org") {
        let start = range
            .to_str()
            .ok()
            .and_then(|v| v.strip_prefix("npt="))
            .and_then(|v| v.split_once('-'))
            .and_then(|(a, _)| seek_ms(a));
        let Some(ms) = start.filter(|&n| n < duration) else {
            return Ok(StatusCode::RANGE_NOT_SATISFIABLE.into_response());
        };
        index = ms / SEGMENT_MS;
    }
    let segments = Segments {
        source: Arc::downgrade(video),
        next: index,
        continuity: Box::new([0; 8192]),
    };
    let body = if req.method() == axum::http::Method::HEAD {
        // Preserve the unknown body length on HEAD. A zero Content-Length
        // would tell some renderers to skip the media entirely.
        Body::from_stream(stream::empty::<io::Result<Vec<u8>>>())
    } else if delivery.mp4() {
        segments
            .mp4(delivery.hevc())
            .map_err(|e| ApiError::Internal(e.to_string()))?
    } else {
        segments.ts()
    };
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, delivery.mime())
        .header(header::ACCEPT_RANGES, "none")
        .header("transferMode.dlna.org", "Streaming")
        .header(
            "contentFeatures.dlna.org",
            "DLNA.ORG_OP=10;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000",
        )
        .header("content-duration", seconds(duration));
    if headers.contains_key("timeseekrange.dlna.org") {
        let end = seconds(duration);
        builder = builder.header(
            "TimeSeekRange.dlna.org",
            format!("npt={}-{end}/{end}", seconds(index * SEGMENT_MS)),
        );
    }
    builder
        .body(body)
        .map_err(|e| ApiError::Internal(e.to_string()))
}

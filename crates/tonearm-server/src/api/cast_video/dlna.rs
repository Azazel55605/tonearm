//! Present a single progressive URL to a renderer, reusing the short, aligned
//! batches from the Cast encoder. A disconnected TV cannot retain the grant.
//!
//! Some players, the Xbox's among them, stop reading for seconds at a time when
//! a stream has no known length, and then run dry. A transport stream is
//! therefore padded to a fixed size per segment and served like a file, with a
//! length and byte ranges, although it is still being encoded.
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

const PACKET: usize = 188;

/// A packet that every demuxer skips.
const NULL_PACKET: [u8; PACKET] = {
    let mut packet = [0xff; PACKET];
    packet[0] = 0x47;
    packet[1] = 0x1f;
    packet[3] = 0x10;
    packet
};

/// Spread null packets evenly through `data` until it is `size` bytes long.
fn pad(data: Vec<u8>, size: usize) -> Vec<u8> {
    let used = data.len() / PACKET;
    let total = size / PACKET;
    if used >= total {
        return data;
    }
    let mut packets = data.as_chunks::<PACKET>().0.iter();
    let mut out = Vec::with_capacity(total * PACKET);
    for i in 0..total {
        // The first packet stays first: it starts the segment's tables.
        let real = (i * used).div_ceil(total) < ((i + 1) * used).div_ceil(total);
        let next = if real { packets.next() } else { None };
        out.extend_from_slice(next.unwrap_or(&NULL_PACKET));
    }
    out
}

/// The part of a padded stream that one response sends.
struct Window {
    segment: u64,
    /// Where the next segment starts.
    at: u64,
    skip: u64,
    left: u64,
}

impl Window {
    fn new(segment: u64, first: u64, left: u64) -> Self {
        Self {
            segment,
            at: first / segment * segment,
            skip: first % segment,
            left,
        }
    }

    /// Pad segment `index` up to where the next one belongs. One that is too
    /// large takes the room from the padding of those after it.
    fn cut(&mut self, index: u64, data: Vec<u8>) -> io::Result<Vec<u8>> {
        let room = ((index + 1) * self.segment).saturating_sub(self.at);
        let mut data = pad(data, usize::try_from(room).map_err(io::Error::other)?);
        self.at += data.len() as u64;
        let skip = self.skip.min(data.len() as u64);
        self.skip -= skip;
        data.drain(..usize::try_from(skip).map_err(io::Error::other)?);
        data.truncate(usize::try_from(self.left).unwrap_or(usize::MAX));
        self.left -= data.len() as u64;
        Ok(data)
    }
}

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

    fn ts(self, window: Window) -> Body {
        Body::from_stream(stream::try_unfold(
            (self, window),
            |(mut s, mut window)| async move {
                if window.left == 0 {
                    return Ok(None);
                }
                let index = s.next;
                let Some(data) = s.read().await? else {
                    return Ok::<_, io::Error>(None);
                };
                Ok(Some((window.cut(index, data)?, (s, window))))
            },
        ))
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

/// The first byte and the length of a single range in `total` bytes.
fn byte_range(range: &str, total: u64) -> Option<(u64, u64)> {
    let (first, last) = range.strip_prefix("bytes=")?.split_once('-')?;
    let end = total.checked_sub(1)?;
    let (first, last) = if first.is_empty() {
        let count = last.parse::<u64>().ok().filter(|n| *n > 0)?;
        (total.saturating_sub(count), end)
    } else {
        let last = if last.is_empty() {
            end
        } else {
            last.parse::<u64>().ok()?.min(end)
        };
        (first.parse().ok()?, last)
    };
    (first <= last).then(|| (first, last - first + 1))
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
    // Remuxed MP4 has no known byte length, so it only accepts an initial open
    // range. Both support DLNA time seeks at an independent keyframe.
    let segment = video.padded_segment().filter(|_| !delivery.mp4());
    let total = segment.map(|size| size * video.segments());
    let range = headers.get(header::RANGE);
    let mut bytes = total.map(|total| (0, total));
    if let (Some(range), Some(total)) = (range, total) {
        bytes = range.to_str().ok().and_then(|v| byte_range(v, total));
        if bytes.is_none() {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total}"))],
            )
                .into_response());
        }
    } else if range.is_some_and(|v| v != "bytes=0-") {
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
        if let (Some(size), Some(total)) = (segment, total) {
            bytes = Some((index * size, total - index * size));
        }
    } else if let (Some(size), Some((first, _))) = (segment, bytes) {
        index = first / size;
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
    } else if let (Some(size), Some((first, length))) = (segment, bytes) {
        segments.ts(Window::new(size, first, length))
    } else {
        segments
            .mp4(delivery.hevc())
            .map_err(|e| ApiError::Internal(e.to_string()))?
    };
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, delivery.mime())
        .header(
            header::ACCEPT_RANGES,
            if segment.is_some() { "bytes" } else { "none" },
        )
        .header("transferMode.dlna.org", "Streaming")
        .header(
            "contentFeatures.dlna.org",
            if segment.is_some() {
                "DLNA.ORG_OP=11;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000"
            } else {
                "DLNA.ORG_OP=10;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000"
            },
        )
        .header("content-duration", seconds(duration));
    if let (Some((first, length)), Some(total)) = (bytes, total) {
        builder = builder.header(header::CONTENT_LENGTH, length);
        if range.is_some() && !headers.contains_key("timeseekrange.dlna.org") {
            let last = first + length - 1;
            builder = builder.status(StatusCode::PARTIAL_CONTENT).header(
                header::CONTENT_RANGE,
                format!("bytes {first}-{last}/{total}"),
            );
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn packets(count: usize) -> Vec<u8> {
        (0..count)
            .flat_map(|n| [u8::try_from(n).unwrap(); PACKET])
            .collect()
    }

    #[test]
    fn padding_keeps_every_packet_in_order_and_spreads_the_rest() {
        let data = pad(packets(3), 9 * PACKET);
        let firsts: Vec<_> = data.chunks(PACKET).map(|p| p[0]).collect();
        assert_eq!(firsts, [0, 0x47, 0x47, 1, 0x47, 0x47, 2, 0x47, 0x47]);
        assert_eq!(pad(packets(3), 2 * PACKET), packets(3));
    }

    #[test]
    fn a_large_segment_takes_room_from_the_next() {
        let size = 4 * PACKET as u64;
        let mut all = Window::new(size, 0, size * 3);
        let lengths: Vec<_> = [6, 1, 2]
            .into_iter()
            .zip(0..)
            .map(|(n, i)| all.cut(i, packets(n)).unwrap().len() / PACKET)
            .collect();
        assert_eq!(lengths, [6, 2, 4]);
        assert_eq!(all.left, 0);
        // A range within the second segment.
        let mut part = Window::new(size, size + 10, 100);
        assert_eq!(part.cut(1, packets(2)).unwrap().len(), 100);
    }

    #[test]
    fn byte_ranges() {
        assert_eq!(byte_range("bytes=0-", 100), Some((0, 100)));
        assert_eq!(byte_range("bytes=10-19", 100), Some((10, 10)));
        assert_eq!(byte_range("bytes=90-500", 100), Some((90, 10)));
        assert_eq!(byte_range("bytes=-5", 100), Some((95, 5)));
        for bad in [
            "bytes=100-",
            "bytes=9-3",
            "bytes=-0",
            "bytes=0-1,4-5",
            "items=0-",
        ] {
            assert_eq!(byte_range(bad, 100), None, "{bad}");
        }
    }
}

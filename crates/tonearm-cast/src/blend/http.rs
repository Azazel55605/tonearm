//! Byte ranges are on the final PCM timeline. Neither a seek nor a HEAD
//! probe needs to render the preceding tracks.
use super::{FRAME_BYTES, HEADER, Program};
use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::stream;
use std::{io, sync::Arc};
use tokio::sync::{Semaphore, mpsc};

static READERS: Semaphore = Semaphore::const_new(16);

fn header_bytes(p: &Program) -> Vec<u8> {
    let bytes = u32::try_from(p.frames() * FRAME_BYTES).expect("six hour WAV limit");
    let mut buf = Vec::with_capacity(44);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(bytes + 36).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    buf.extend_from_slice(&p.rate.to_le_bytes());
    buf.extend_from_slice(&(p.rate * 4).to_le_bytes());
    buf.extend_from_slice(b"\x04\0\x10\0data");
    buf.extend_from_slice(&bytes.to_le_bytes());
    buf
}

type Output = mpsc::Sender<io::Result<Bytes>>;
fn pump(p: &Arc<Program>, start: u64, end: u64, tx: &Output) -> io::Result<()> {
    if start < HEADER {
        let header = header_bytes(p);
        let lo = usize::try_from(start).expect("header");
        let hi = usize::try_from(end.min(HEADER)).expect("header");
        if tx
            .blocking_send(Ok(Bytes::copy_from_slice(&header[lo..hi])))
            .is_err()
        {
            return Ok(());
        }
    }
    let byte = start.saturating_sub(HEADER);
    let mut skip = usize::try_from(byte % FRAME_BYTES).expect("partial frame");
    let mut reader = p.cursor(byte / FRAME_BYTES);
    let mut left = end.saturating_sub(start.max(HEADER));
    while left > 0 && !tx.is_closed() {
        let size = usize::try_from(left.min(32768)).expect("bounded");
        let mut bytes = Vec::with_capacity(size + 8);
        let n = reader.read_pcm((size + skip).div_ceil(4), &mut bytes)?;
        if n == 0 {
            break;
        }
        let count = (bytes.len() - skip).min(size);
        if tx
            .blocking_send(Ok(Bytes::from(bytes).slice(skip..skip + count)))
            .is_err()
        {
            break;
        }
        left -= count as u64;
        skip = 0;
    }
    Ok(())
}

/// Serve a pinned program after the caller validates the grant or session.
pub fn serve(p: Arc<Program>, method: &Method, headers: &HeaderMap, mime: &str) -> Response {
    let len = HEADER + p.frames() * FRAME_BYTES;
    let mut res = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-store, no-transform")
        .header("transfermode.dlna.org", "Streaming")
        .header(
            "contentfeatures.dlna.org",
            "DLNA.ORG_OP=01;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000",
        );
    let (start, end) = if let Some(value) = headers.get(header::RANGE) {
        let range = value
            .to_str()
            .ok()
            .and_then(|s| http_range_header::parse_range_header(s).ok())
            .and_then(|r| r.validate(len).ok());
        let Some([r]) = range.as_deref() else {
            return res
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        };
        res = res.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{len}", r.start(), r.end()),
        );
        (*r.start(), r.end() + 1)
    } else {
        (0, len)
    };
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let Ok(permit) = READERS.try_acquire() else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let (tx, rx) = mpsc::channel(4);
        tokio::task::spawn_blocking(move || {
            let _slot = permit;
            if let Err(e) = pump(&p, start, end, &tx) {
                let _ = tx.blocking_send(Err(e));
            }
        });
        Body::from_stream(stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|v| (v, rx))
        }))
    };
    res.header(header::CONTENT_LENGTH, end - start)
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

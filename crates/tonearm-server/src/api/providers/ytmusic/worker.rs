//! Bound the worker lifetime, output and concurrency. The response owns the
//! child so a cancelled request (including stopping audio) kills it.
use std::{ffi::OsString, io, process::Stdio, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use futures_util::stream;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use super::{RELINK, SETUP, http};
use crate::error::{ApiError, ApiResult};

const MAX_LINE: u64 = 512 * 1024;
const DEADLINE: Duration = Duration::from_secs(60);
const INTERRUPTED: &str = "YouTube Music interrupted the stream.";

pub(in crate::api::providers) struct Client {
    python: OsString,
    script: &'static str,
    slots: Arc<Semaphore>,
}

struct Job {
    child: Child,
    out: BufReader<ChildStdout>,
    _permit: OwnedSemaphorePermit,
}

fn failure(code: &str) -> ApiError {
    match code {
        "setup" => ApiError::Conflict(SETUP.into()),
        "session" => ApiError::Conflict(RELINK.into()),
        "range" => ApiError::RangeNotSatisfiable,
        "limited" => ApiError::TooManyRequests,
        "format" => {
            ApiError::Provider("YouTube Music didn't offer a supported AAC stream for this track.")
        }
        "denied" => ApiError::Provider(
            "YouTube Music denied this request. Check your Premium session. This server has no proof-of-origin service.",
        ),
        "stream" => ApiError::Provider(
            "Couldn't open this YouTube Music track. Check the session and try another track.",
        ),
        _ => ApiError::Provider(
            "Couldn't load YouTube Music. Check your session and the server's Internet connection.",
        ),
    }
}

impl Client {
    pub(in crate::api::providers) fn from_env() -> Option<Self> {
        let python = std::env::var_os("TONEARM_YTMUSIC_PYTHON").filter(|p| !p.is_empty())?;
        Some(Self::new(python, include_str!("worker.py")))
    }

    pub(in crate::api::providers) fn new(python: OsString, script: &'static str) -> Self {
        Self {
            python,
            script,
            slots: Arc::new(Semaphore::new(4)),
        }
    }

    async fn start(&self, request: &Value) -> ApiResult<(Job, Value)> {
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError::TooManyRequests)?;
        let mut command = Command::new(&self.python);
        command.env_clear();
        for name in ["PATH", "SystemRoot"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        let mut child = command
            .args(["-I", "-B", "-X", "utf8", "-c", self.script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| failure("setup"))?;
        let mut input = child.stdin.take().ok_or_else(http::malformed)?;
        input
            .write_all(&serde_json::to_vec(request).map_err(|_| http::malformed())?)
            .await
            .map_err(|_| failure("setup"))?;
        drop(input);
        let mut out = BufReader::new(child.stdout.take().ok_or_else(http::malformed)?);
        let mut line = Vec::new();
        (&mut out)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| http::unreachable())?;
        if line.last() != Some(&b'\n') {
            return Err(http::malformed());
        }
        let reply: Value = serde_json::from_slice(&line).map_err(|_| http::malformed())?;
        if let Some(code) = reply["error"].as_str() {
            return Err(failure(code));
        }
        Ok((
            Job {
                child,
                out,
                _permit: permit,
            },
            reply,
        ))
    }

    pub(super) async fn request(&self, request: Value) -> ApiResult<Value> {
        timeout(DEADLINE, async {
            let (mut job, reply) = self.start(&request).await?;
            if !job.child.wait().await?.success() {
                return Err(http::malformed());
            }
            Ok(reply)
        })
        .await
        .map_err(|_| http::unreachable())?
    }

    pub(super) async fn audio(&self, request: Value) -> ApiResult<Response> {
        let (job, reply) = timeout(DEADLINE, self.start(&request))
            .await
            .map_err(|_| http::unreachable())??;
        let length = reply["length"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or_else(http::malformed)?;
        let body = Body::from_stream(stream::try_unfold(
            (job, length),
            |(mut job, remaining)| async move {
                if remaining == 0 {
                    return Ok(None);
                }
                let mut chunk = vec![0; 65536];
                let n = timeout(Duration::from_secs(25), job.out.read(&mut chunk))
                    .await
                    .map_err(|_| io::Error::other(INTERRUPTED))??;
                if n == 0 || n as u64 > remaining {
                    return Err(io::Error::other(INTERRUPTED));
                }
                chunk.truncate(n);
                Ok(Some((chunk, (job, remaining - n as u64))))
            },
        ));
        let mut response = http::audio(body, "audio/mp4");
        if let Some(part) = reply["range"].as_str() {
            check_range(request["range"].as_str(), part, length)?;
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
            response.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::try_from(part).map_err(|_| http::malformed())?,
            );
        } else if request["range"].as_str().is_some_and(|r| r != "bytes=0-") {
            return Err(ApiError::RangeNotSatisfiable);
        }
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        if let Some(rate) = reply["rate"].as_u64() {
            headers.insert("x-tonearm-sample-rate", HeaderValue::from(rate));
        }
        if let Some(kbps) = reply["bitrate"].as_u64().filter(|n| *n > 0) {
            headers.insert("x-tonearm-bitrate", HeaderValue::from(kbps));
            headers.insert(
                "x-tonearm-quality",
                HeaderValue::from_static(if kbps >= 200 { "HIGH" } else { "NORMAL" }),
            );
        }
        Ok(response)
    }
}

// Rebuild the expected response from the client's range. A stale or ignored
// offset must never be treated as a successful seek.
fn check_range(request: Option<&str>, part: &str, length: u64) -> ApiResult<()> {
    let bad = || ApiError::RangeNotSatisfiable;
    let total = part
        .rsplit_once('/')
        .and_then(|(_, n)| n.parse().ok())
        .ok_or_else(bad)?;
    let ranges = http_range_header::parse_range_header(request.ok_or_else(bad)?)
        .and_then(|r| r.validate(total))
        .map_err(|_| bad())?;
    let [span] = ranges.as_slice() else {
        return Err(bad());
    };
    let (a, b) = (span.start(), span.end());
    if part != format!("bytes {a}-{b}/{total}") || b - a + 1 != length {
        return Err(bad());
    }
    Ok(())
}

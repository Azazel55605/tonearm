//! Blocking client for the Tonearm server API, used by the apps.
//!
//! [`Client`] signs in and reads the API; [`RangeReader`] streams a track's
//! original file with HTTP Range requests and can seek, so the engine decodes
//! server tracks exactly like local files. HTTPS uses rustls with the
//! operating system's certificate store.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

mod provider;
pub mod release;
pub mod weather;
pub use provider::ProviderStream;

/// Cache and seek granularity. Playback can consume each piece as it arrives.
const CHUNK: u64 = 256 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("Can't reach the server: {0}")]
    Network(String),
    #[error("Sign in to the server again.")]
    Unauthorized,
    #[error("{message}")]
    Server { status: u16, message: String },
    #[error("That isn't a server address: {0}")]
    InvalidUrl(String),
    #[error("The server sent something unexpected: {0}")]
    Decode(String),
}

pub type Result<T, E = ClientError> = std::result::Result<T, E>;

/// The signed-in user, as the server describes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: i64,
    pub username: String,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
struct LoginResponse {
    token: String,
    user: User,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub status: String,
    pub version: String,
}

#[derive(Debug, Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    message: String,
}

/// rustls with the ring crypto provider. rustls marks ring as deprecated
/// because it lacks post-quantum key exchange; the alternative (aws-lc) brings
/// the OpenSSL licence, which `deny.toml` doesn't allow. Revisit when ring
/// gains PQ support or another permissive provider is available.
#[allow(deprecated)]
fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn agent(check_certificate: bool) -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .user_agent(concat!("Tonearm/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(crypto_provider())
                .disable_verification(!check_certificate)
                .build(),
        )
        .build()
        .new_agent()
}

/// Turns what someone typed (`nas.local:8350`, `http://host/`) into a base URL.
///
/// # Errors
/// Fails for empty input or a scheme other than HTTP(S).
pub fn normalize_base_url(input: &str) -> Result<String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        return Err(ClientError::InvalidUrl(input.to_owned()));
    }
    let url = if s.contains("://") {
        s.to_owned()
    } else {
        format!("http://{s}")
    };
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ClientError::InvalidUrl(input.to_owned()));
    }
    Ok(url)
}

fn network(e: &ureq::Error) -> ClientError {
    ClientError::Network(e.to_string())
}

/// Maps an error response to a [`ClientError`] with the server's message.
fn check(mut res: ureq::http::Response<ureq::Body>) -> Result<ureq::http::Response<ureq::Body>> {
    let status = res.status().as_u16();
    if status < 400 {
        return Ok(res);
    }
    if status == 401 {
        return Err(ClientError::Unauthorized);
    }
    let message = res.body_mut().read_json::<ErrorEnvelope>().map_or_else(
        |_| format!("The server answered with status {status}."),
        |e| e.error.message,
    );
    Err(ClientError::Server { status, message })
}

/// A distinct representation of a file-library track. Provider streams never use these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    #[serde(rename = "original")]
    Original,
    #[serde(rename = "128")]
    Small,
    #[serde(rename = "192")]
    Medium,
    #[serde(rename = "320")]
    High,
}
impl Quality {
    #[must_use]
    pub fn kbps(self) -> Option<u16> {
        match self {
            Self::Original => None,
            Self::Small => Some(128),
            Self::Medium => Some(192),
            Self::High => Some(320),
        }
    }
    fn path(self, id: i64) -> String {
        self.kbps().map_or_else(
            || format!("tracks/{id}/stream"),
            |bitrate| format!("tracks/{id}/rendition?kbps={bitrate}"),
        )
    }
}

/// A complete HTTP response, read incrementally by an offline or cache worker.
pub struct Audio {
    pub length: Option<u64>,
    pub version: Option<String>,
    pub reader: Box<dyn Read + Send>,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audio")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

/// Receives validated HTTP chunks outside the read-ahead lock.
pub type Observe = Arc<dyn Fn(u64, &[u8]) + Send + Sync>;

fn version(response: &ureq::http::Response<ureq::Body>) -> Option<String> {
    response
        .headers()
        .get("x-tonearm-version")?
        .to_str()
        .ok()
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_owned)
}

fn allowed(flag: &AtomicBool) -> Result<()> {
    if flag.load(Ordering::Acquire) {
        return Err(ClientError::Network("Offline mode is on.".into()));
    }
    Ok(())
}

/// A connection to one server.
#[derive(Clone)]
pub struct Client {
    offline: Arc<AtomicBool>,
    agent: Agent,
    base: String,
    token: Option<String>,
    check_certificate: bool,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .field("signed_in", &self.token.is_some())
            .field("check_certificate", &self.check_certificate)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// All clones, including active range workers, share the same gate.
    pub fn set_offline(&self, offline: bool) {
        self.offline.store(offline, Ordering::Release);
    }

    #[must_use]
    pub fn offline(&self) -> bool {
        self.offline.load(Ordering::Acquire)
    }

    fn allowed(&self) -> Result<()> {
        allowed(&self.offline)
    }

    /// A client for the server at `base_url` (see [`normalize_base_url`]).
    ///
    /// # Errors
    /// Fails if the address isn't usable.
    pub fn new(base_url: &str) -> Result<Self> {
        Self::with_options(base_url, true)
    }

    /// Like [`Client::new`]; with `check_certificate` false, HTTPS accepts any
    /// certificate, e.g. a self-signed one on a home server. The connection is
    /// still encrypted, but nothing proves it reaches the right server.
    ///
    /// # Errors
    /// Fails if the address isn't usable.
    pub fn with_options(base_url: &str, check_certificate: bool) -> Result<Self> {
        Ok(Self {
            agent: agent(check_certificate),
            offline: Arc::default(),
            base: normalize_base_url(base_url)?,
            token: None,
            check_certificate,
        })
    }

    /// False when HTTPS certificates aren't checked.
    #[must_use]
    pub fn checks_certificate(&self) -> bool {
        self.check_certificate
    }

    /// Uses a token from an earlier sign-in.
    #[must_use]
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base
    }

    #[must_use]
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v1/{}", self.base, path.trim_start_matches('/'))
    }

    fn auth(&self) -> Option<String> {
        self.token.as_ref().map(|t| format!("Bearer {t}"))
    }

    /// Checks that a Tonearm server answers at this address.
    ///
    /// # Errors
    /// Fails if nothing answers or it isn't a Tonearm server.
    pub fn health(&self) -> Result<Health> {
        self.allowed()?;
        let res = self
            .agent
            .get(format!("{}/healthz", self.base))
            .call()
            .map_err(|e| network(&e))?;
        check(res)?
            .body_mut()
            .read_json()
            .map_err(|_| ClientError::Decode("this doesn't look like a Tonearm server".into()))
    }

    /// Signs in and keeps the session token.
    ///
    /// # Errors
    /// Fails on wrong credentials (with the server's message) or network errors.
    pub fn login(&mut self, username: &str, password: &str) -> Result<User> {
        self.allowed()?;
        let res = self
            .agent
            .post(self.url("auth/login"))
            .send_json(serde_json::json!({ "username": username, "password": password }))
            .map_err(|e| network(&e))?;
        let mut res = res;
        let status = res.status().as_u16();
        if status == 401 {
            // The server explains why (wrong password, locked); keep its words.
            let message = res.body_mut().read_json::<ErrorEnvelope>().map_or_else(
                |_| "That username and password don't match.".into(),
                |e| e.error.message,
            );
            return Err(ClientError::Server { status, message });
        }
        let mut res = check(res)?;
        let body: LoginResponse = res
            .body_mut()
            .read_json()
            .map_err(|e| ClientError::Decode(e.to_string()))?;
        self.token = Some(body.token);
        Ok(body.user)
    }

    /// Ends the session on the server. The token is dropped either way.
    pub fn logout(&mut self) {
        if !self.offline()
            && let Some(auth) = self.auth()
        {
            let _ = self
                .agent
                .post(self.url("auth/logout"))
                .header("Authorization", auth)
                .send_empty();
        }
        self.token = None;
    }

    /// GETs an API path (relative to `/api/v1/`, with any query) as JSON.
    ///
    /// # Errors
    /// Fails on network errors, error responses or invalid JSON.
    pub fn get_json(&self, path: &str) -> Result<serde_json::Value> {
        self.allowed()?;
        let mut req = self.agent.get(self.url(path));
        if path.starts_with("providers/")
            || path.ends_with("/lyrics")
            || path.starts_with("cast/tracks/")
        {
            req = req
                .config()
                .timeout_per_read(Some(Duration::from_secs(75)))
                .build();
        }
        if let Some(a) = self.auth() {
            req = req.header("Authorization", a);
        }
        check(req.call().map_err(|e| network(&e))?)?
            .body_mut()
            .read_json()
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// Sends an authenticated API request, including an optional JSON body.
    ///
    /// # Errors
    /// Preserves server error messages and distinguishes an interrupted connection from invalid JSON.
    pub fn send_json(
        &self,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value> {
        self.allowed()?;
        let mut req = ureq::http::Request::builder()
            .method(method)
            .uri(self.url(path));
        if let Some(auth) = self.auth() {
            req = req.header("Authorization", auth);
        }
        let invalid = |e: ureq::http::Error| ClientError::Decode(e.to_string());
        let res = match body {
            Some(body) => self.agent.run(
                req.header("Content-Type", "application/json")
                    .body(body.to_string())
                    .map_err(invalid)?,
            ),
            None => self.agent.run(req.body(()).map_err(invalid)?),
        }
        .map_err(|e| network(&e))?;
        let mut res = check(res)?;
        if res.status().as_u16() == 204 {
            return Ok(serde_json::Value::Null);
        }
        // A 10,000-track playlist can exceed the HTTP helper's default JSON buffer.
        serde_json::from_reader(io::BufReader::new(res.body_mut().as_reader())).map_err(|e| {
            if e.is_io() {
                ClientError::Network(e.to_string())
            } else {
                ClientError::Decode(e.to_string())
            }
        })
    }

    /// POSTs JSON to an API path and returns the JSON reply (`null` for an
    /// empty one).
    ///
    /// # Errors
    /// Fails on network errors or error responses.
    pub fn post_json(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        self.allowed()?;
        let mut req = self.agent.post(self.url(path));
        if let Some(a) = self.auth() {
            req = req.header("Authorization", a);
        }
        let mut res = check(req.send_json(body).map_err(|e| network(&e))?)?;
        if res.status().as_u16() == 204 {
            return Ok(serde_json::Value::Null);
        }
        let text = res.body_mut().read_to_string().map_err(|e| network(&e))?;
        if text.trim().is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&text).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// Opens one authenticated cast representation, preserving upstream Range and HEAD responses.
    /// # Errors
    /// Returns an error when the server cannot be reached.
    pub fn cast_audio(
        &self,
        id: i64,
        head: bool,
        profile: &str,
        range: Option<&str>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        self.allowed()?;
        let url = self.url(&format!("cast/tracks/{id}/audio?{profile}"));
        let mut req = if head {
            self.agent.head(url)
        } else {
            self.agent.get(url)
        };
        if let Some(a) = self.auth() {
            req = req.header("Authorization", a);
        }
        if let Some(range) = range {
            req = req.header("Range", range);
        }
        req.config()
            .timeout_per_read(Some(Duration::from_secs(75)))
            .build()
            .call()
            .map_err(|e| network(&e))
    }

    /// GETs an API path as bytes, with its content type (e.g. artwork).
    ///
    /// # Errors
    /// Fails on network errors or error responses.
    pub fn get_bytes(&self, path: &str) -> Result<(Vec<u8>, Option<String>)> {
        self.allowed()?;
        let mut req = self.agent.get(self.url(path));
        if let Some(a) = self.auth() {
            req = req.header("Authorization", a);
        }
        let mut res = check(req.call().map_err(|e| network(&e))?)?;
        let mime = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = res
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| network(&e))?;
        Ok((bytes, mime))
    }

    /// Opens the authenticated original for an offline copy. A single response keeps all
    /// bytes from one representation even if the library changes during a transfer.
    ///
    /// # Errors
    /// Fails if the server cannot provide the full file of the expected length.
    pub fn original(&self, id: i64, expected: u64) -> Result<impl Read + Send + use<>> {
        let audio = self.audio(id, Quality::Original)?;
        if audio.length.is_some_and(|n| n != expected) {
            return Err(ClientError::Decode("The file has changed since it was added. Refresh the library and download it again.".into()));
        }
        Ok(audio.reader)
    }

    /// # Errors
    /// Fails for a missing track, a partial response or an unsupported rendition.
    pub fn audio(&self, id: i64, quality: Quality) -> Result<Audio> {
        self.allowed()?;
        let mut req = self.agent.get(self.url(&quality.path(id)));
        if quality != Quality::Original {
            req = req
                .config()
                .timeout_per_read(Some(Duration::from_secs(110)))
                .build();
        }
        if let Some(auth) = self.auth() {
            req = req.header("Authorization", auth);
        }
        let response = check(req.call().map_err(|e| network(&e))?)?;
        let length = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse().ok());
        if response.status().as_u16() != 200
            || (quality != Quality::Original
                && (length.is_none()
                    || response
                        .headers()
                        .get("content-type")
                        .is_none_or(|v| v != "audio/mpeg")))
        {
            return Err(ClientError::Decode(
                "Invalid audio response. Update the server or choose Original quality.".into(),
            ));
        }
        Ok(Audio {
            length,
            version: version(&response),
            reader: Box::new(response.into_body().into_reader()),
        })
    }

    /// Check a local cache hit against the original without re-encoding or fetching audio.
    /// # Errors
    /// Fails if the server refuses or cannot serve the file.
    pub fn audio_version(&self, id: i64) -> Result<Option<String>> {
        self.allowed()?;
        let mut req = self.agent.head(self.url(&Quality::Original.path(id)));
        if let Some(auth) = self.auth() {
            req = req.header("Authorization", auth);
        }
        Ok(version(&check(req.call().map_err(|e| network(&e))?)?))
    }

    /// Opens a track's original file and primes the reader with its first range.
    /// # Errors
    /// Fails if the server can't be reached or refuses the stream.
    pub fn stream(&self, track_id: i64) -> Result<RangeReader> {
        self.stream_quality(track_id, Quality::Original, |_, _| None)
    }

    /// Open with optional disk caching, after checking the first range and version.
    /// # Errors
    /// Fails for an unavailable track or invalid range.
    pub fn stream_quality(
        &self,
        id: i64,
        quality: Quality,
        observe: impl FnOnce(&str, u64) -> Option<Observe>,
    ) -> Result<RangeReader> {
        self.stream_recoverable(id, quality, observe, None)
    }

    /// The range worker reports retries and recovery. Returning true on a retry
    /// releases the decoder to reopen a completed local copy immediately.
    /// # Errors
    /// Fails for an unavailable track or invalid range.
    pub fn stream_recoverable(
        &self,
        id: i64,
        quality: Quality,
        observe: impl FnOnce(&str, u64) -> Option<Observe>,
        recovery: Option<Recovery>,
    ) -> Result<RangeReader> {
        RangeReader::open_with(
            Fetcher {
                recovery,
                agent: self.agent.clone(),
                url: self.url(&quality.path(id)),
                auth: self.auth(),
                offline: self.offline.clone(),
                version: None,
                observe: None,
            },
            observe,
        )
    }
}

/// Reads a file from the server with HTTP Range requests.
///
/// A background thread keeps up to [`AHEAD`] chunks fetched ahead of the read
/// position, so playback doesn't wait on the network after the first chunk.
/// A seek moves the read-ahead to the new position; chunks far behind it are
/// dropped.
pub struct RangeReader {
    shared: Arc<Shared>,
    fetcher: Option<Fetcher>,
    /// Old socket the decoder can read past until the worker reaches the new position.
    bypass_fetch: Option<u64>,
    len: u64,
    pos: u64,
}

/// At most 32 MiB ahead per reader, about eleven seconds of stereo 32/384 PCM.
const AHEAD: u64 = 128;
/// Amortize request latency without making the decoder wait for the full 2 MiB.
const REQUEST_CHUNKS: u64 = 8;

#[derive(Default)]
struct State {
    chunks: BTreeMap<u64, Arc<Vec<u8>>>,
    /// The chunk the reader needs next.
    want: u64,
    /// Piece the background socket is currently waiting for.
    fetching: Option<u64>,
    /// Piece being fetched by the decoder after a seek.
    demand: Option<u64>,
    /// A chunk that failed to download, with the reason.
    error: Option<(u64, String)>,
    closed: bool,
}

impl State {
    fn next_chunk(&self, count: u64) -> Option<u64> {
        let next = (self.want..self.want.saturating_add(AHEAD).min(count))
            .find(|c| !self.chunks.contains_key(c))?;
        (self.demand != Some(next) && self.error.as_ref().is_none_or(|(c, _)| *c != next))
            .then_some(next)
    }

    fn store(&mut self, index: u64, bytes: Vec<u8>) {
        let lo = self.want.saturating_sub(2);
        let hi = self.want.saturating_add(AHEAD);
        self.chunks.retain(|c, _| (lo..hi).contains(c));
        self.chunks.insert(index, Arc::new(bytes));
    }

    fn next_request(&self, count: u64) -> Option<u64> {
        let next = self.next_chunk(count)?;
        let room = self.want.saturating_add(AHEAD).min(count) - next;
        // Refill in bursts. A seek or a nearly empty buffer always takes priority.
        (next - self.want < REQUEST_CHUNKS || room >= REQUEST_CHUNKS || next + room == count)
            .then_some(next)
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl std::fmt::Debug for RangeReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeReader")
            .field("len", &self.len)
            .field("pos", &self.pos)
            .finish_non_exhaustive()
    }
}

/// Byte bounds in an HTTP 206 response are inclusive.
fn content_range(response: &ureq::http::Response<ureq::Body>) -> Result<(u64, u64, u64)> {
    response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_range)
        .ok_or_else(|| ClientError::Decode("Missing or invalid Content-Range.".into()))
}

fn parse_range(value: &str) -> Option<(u64, u64, u64)> {
    let (bounds, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = bounds.split_once('-')?;
    let (start, end, total) = (start.parse().ok()?, end.parse().ok()?, total.parse().ok()?);
    (start <= end && end < total).then_some((start, end, total))
}

/// The argument is true when the range succeeded after a failure.
pub type Recovery = Arc<dyn Fn(bool) -> bool + Send + Sync>;

#[derive(Clone)]
struct Fetcher {
    recovery: Option<Recovery>,
    offline: Arc<AtomicBool>,
    version: Option<String>,
    observe: Option<Observe>,
    agent: Agent,
    url: String,
    auth: Option<String>,
}

impl Fetcher {
    fn request(&self, start: u64, end: u64) -> Result<ureq::http::Response<ureq::Body>> {
        allowed(&self.offline)?;
        let mut req = self
            .agent
            .get(&self.url)
            .header("Range", format!("bytes={start}-{end}"));
        if let Some(a) = &self.auth {
            req = req.header("Authorization", a);
        }
        if self.url.contains("/rendition?") {
            req = req
                .config()
                .timeout_per_read(Some(Duration::from_secs(110)))
                .build();
        }
        let res = check(req.call().map_err(|e| network(&e))?)?;
        if self.version.is_some() && self.version != version(&res) {
            return Err(ClientError::Decode("Audio changed while streaming.".into()));
        }
        Ok(res)
    }

    /// A server may cap a batch. Consume every complete cache piece it returned.
    fn range(&self, start: u64, end: u64, len: u64) -> Result<(ureq::Body, u64)> {
        let res = self.request(start, end)?;
        let (from, through, total) = content_range(&res)?;
        let next = through + 1;
        if res.status().as_u16() != 206
            || from != start
            || total != len
            || through > end
            || next < start.saturating_add(CHUNK).min(len)
        {
            return Err(ClientError::Decode(
                "The server returned a different byte range.".into(),
            ));
        }
        Ok((res.into_body(), next))
    }

    fn read_piece(body: &mut impl Read, chunk: u64, len: u64) -> Result<Vec<u8>> {
        let size = usize::try_from(CHUNK.min(len - chunk * CHUNK)).expect("bounded cache chunk");
        let mut bytes = vec![0; size];
        body.read_exact(&mut bytes)
            .map_err(|e| ClientError::Network(e.to_string()))?;
        Ok(bytes)
    }

    fn fill(&self, shared: &Shared, first: u64, len: u64) -> Result<()> {
        let count = len.div_ceil(CHUNK);
        let limit = {
            let mut st = shared.lock();
            if st.closed || st.next_chunk(count) != Some(first) {
                return Ok(());
            }
            st.fetching = Some(first);
            shared.changed.notify_all();
            (first + REQUEST_CHUNKS)
                .min(st.want.saturating_add(AHEAD))
                .min(count)
        };
        if first >= limit {
            return Ok(());
        }
        let start = first * CHUNK;
        let end = limit.saturating_mul(CHUNK).min(len) - 1;
        let (body, next) = self.range(start, end, len)?;
        let mut body = body.into_reader();
        let pieces = if next == len { count } else { next / CHUNK };
        for index in first..pieces {
            {
                let mut st = shared.lock();
                if st.closed || st.next_chunk(count) != Some(index) {
                    break;
                }
                if st.fetching != Some(index) {
                    st.fetching = Some(index);
                    shared.changed.notify_all();
                }
            }
            allowed(&self.offline)?;
            let bytes = Self::read_piece(&mut body, index, len)?;
            if let Some(write) = &self.observe {
                write(index * CHUNK, &bytes);
            }
            let mut st = shared.lock();
            if st.closed || st.next_chunk(count) != Some(index) {
                break;
            }
            st.store(index, bytes);
            shared.changed.notify_all();
        }
        Ok(())
    }
}

/// Waits between attempts at a chunk: about 15 s in all, so a server that is
/// briefly busy (a big scan, a NAS waking its disks) doesn't stop playback.
const RETRY_DELAYS_MS: &[u64] = &[0, 250, 750, 1500, 3000, 4500, 5000];

fn fetch_with_retries(
    shared: &Shared,
    fetcher: &Fetcher,
    chunk: u64,
    len: u64,
) -> Option<Result<()>> {
    let count = len.div_ceil(CHUNK);
    let mut last = None;
    for delay in RETRY_DELAYS_MS {
        // A seek or close can abandon a failed speculative request immediately.
        // Do not spend the new position's buffer time retrying the old one.
        {
            let needed = |st: &State| !st.closed && st.next_chunk(count) == Some(chunk);
            let (st, _) = shared
                .changed
                .wait_timeout_while(
                    shared.lock(),
                    std::time::Duration::from_millis(*delay),
                    |st| needed(st),
                )
                .unwrap_or_else(PoisonError::into_inner);
            if !needed(&st) {
                return None;
            }
        }
        if let Err(e) = allowed(&fetcher.offline) {
            return Some(Err(e));
        }
        match fetcher.fill(shared, chunk, len) {
            Ok(()) => {
                if last.is_some()
                    && let Some(recovery) = &fetcher.recovery
                {
                    recovery(true);
                }
                return Some(Ok(()));
            }
            // A missing track or lost permission won't fix itself.
            Err(
                e @ (ClientError::Unauthorized
                | ClientError::Decode(_)
                | ClientError::Server {
                    status: 400..=499, ..
                }),
            ) => {
                return Some(Err(e));
            }
            Err(e) => {
                if fetcher.recovery.as_ref().is_some_and(|check| check(false)) {
                    return Some(Err(e));
                }
                last = Some(e);
            }
        }
    }
    Some(Err(
        last.unwrap_or_else(|| ClientError::Network("stopped".into()))
    ))
}

fn worker(shared: &Shared, fetcher: &Fetcher, len: u64) {
    let chunks = len.div_ceil(CHUNK);
    loop {
        let target = {
            let mut st = shared.lock();
            loop {
                if st.closed {
                    return;
                }
                if let Some(t) = st.next_request(chunks) {
                    break t;
                }
                st = shared
                    .changed
                    .wait(st)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let result = fetch_with_retries(shared, fetcher, target, len);
        let mut st = shared.lock();
        st.fetching = None;
        if let Some(Err(error)) = result
            && !st.closed
            && st.next_chunk(chunks) == Some(target)
        {
            st.error = Some((target, error.to_string()));
        }
        shared.changed.notify_all();
    }
}

impl RangeReader {
    #[cfg(test)]
    fn open(agent: Agent, url: String, auth: Option<String>) -> Result<Self> {
        Self::open_with(
            Fetcher {
                recovery: None,
                agent,
                url,
                auth,
                offline: Arc::default(),
                version: None,
                observe: None,
            },
            |_, _| None,
        )
    }

    fn open_with(
        mut fetcher: Fetcher,
        observe: impl FnOnce(&str, u64) -> Option<Observe>,
    ) -> Result<Self> {
        // The first chunk also tells us the file's length and surfaces errors
        // (missing track, no permission) right away.
        let mut first = fetcher.request(0, CHUNK - 1)?;
        let partial = first.status().as_u16() == 206;
        let mut state = State::default();
        let len = if partial {
            let (start, end, len) = content_range(&first)?;
            if len == 0 || start != 0 || end != len.min(CHUNK) - 1 {
                return Err(ClientError::Decode("Invalid initial byte range.".into()));
            }
            let bytes = first
                .body_mut()
                .with_config()
                .limit(CHUNK)
                .read_to_vec()
                .map_err(|e| network(&e))?;
            if bytes.len() as u64 != end + 1 {
                return Err(ClientError::Network(
                    "Incomplete initial byte range.".into(),
                ));
            }
            fetcher.version = version(&first);
            if let Some(tag) = &fetcher.version {
                fetcher.observe = observe(tag, len);
                if let Some(write) = &fetcher.observe {
                    write(0, &bytes);
                }
            }
            state.chunks.insert(0, Arc::new(bytes));
            len
        } else if first.status().as_u16() == 200 {
            // Compatibility with servers that only return the whole file.
            let mut body = first.body_mut().as_reader();
            let mut len = 0;
            loop {
                let mut bytes = Vec::new();
                (&mut body)
                    .take(CHUNK)
                    .read_to_end(&mut bytes)
                    .map_err(|e| ClientError::Network(e.to_string()))?;
                if bytes.is_empty() {
                    break;
                }
                let index = len / CHUNK;
                len += bytes.len() as u64;
                state.chunks.insert(index, Arc::new(bytes));
            }
            len
        } else {
            return Err(ClientError::Decode(format!(
                "Unexpected stream status {}.",
                first.status()
            )));
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            changed: Condvar::new(),
        });
        if partial && len > CHUNK {
            let (s, f) = (Arc::clone(&shared), fetcher.clone());
            std::thread::Builder::new()
                .name("tonearm-read-ahead".into())
                .spawn(move || worker(&s, &f, len))
                .map_err(|e| ClientError::Network(e.to_string()))?;
        }
        Ok(Self {
            shared,
            fetcher: partial.then_some(fetcher),
            bypass_fetch: None,
            len,
            pos: 0,
        })
    }

    /// The file's size in bytes.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.len
    }

    /// True for an empty file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Bytes downloaded ahead of the read position, for diagnostics.
    #[must_use]
    pub fn buffered_ahead(&self) -> u64 {
        let st = self.shared.lock();
        let mut c = self.pos / CHUNK;
        let mut n = 0;
        while let Some(b) = st.chunks.get(&c) {
            n += b.len() as u64;
            c += 1;
        }
        n.saturating_sub(self.pos % CHUNK)
    }

    /// Observes the contiguous cache at the reader's current chunk. Returns its
    /// exclusive byte end and the file size without opening another request.
    pub fn buffer_monitor(&self) -> impl Fn() -> Option<(u64, u64)> + Send + Sync + 'static {
        let shared = Arc::clone(&self.shared);
        let len = self.len;
        move || {
            let st = shared.lock();
            let mut chunk = st.want;
            let mut end = None;
            while let Some(bytes) = st.chunks.get(&chunk) {
                end = Some((chunk * CHUNK + bytes.len() as u64, len));
                chunk += 1;
            }
            end
        }
    }
}

impl Drop for RangeReader {
    fn drop(&mut self) {
        // The thread notices and ends after its current request.
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
    }
}

impl Read for RangeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        let chunk = self.pos / CHUNK;
        let data = {
            let mut st = self.shared.lock();
            if st.want != chunk {
                st.want = chunk;
                self.shared.changed.notify_all();
            }
            let mut tried_demand = false;
            loop {
                if let Some(b) = st.chunks.get(&chunk) {
                    break Arc::clone(b);
                }
                if let Some((c, e)) = &st.error
                    && *c == chunk
                {
                    let e = e.clone();
                    // Let a later read try again.
                    st.error = None;
                    self.shared.changed.notify_all();
                    return Err(io::Error::other(e));
                }
                // Continue past a stalled pre-seek socket until the worker catches up.
                if !tried_demand
                    && st
                        .fetching
                        .is_some_and(|c| Some(c) == self.bypass_fetch && c != chunk)
                    && let Some(fetcher) = &self.fetcher
                {
                    tried_demand = true;
                    st.demand = Some(chunk);
                    drop(st);
                    let start = chunk * CHUNK;
                    let end = start.saturating_add(CHUNK).min(self.len) - 1;
                    let piece = fetcher.range(start, end, self.len).and_then(|(body, _)| {
                        Fetcher::read_piece(&mut body.into_reader(), chunk, self.len)
                    });
                    st = self.shared.lock();
                    st.demand = None;
                    if let Ok(bytes) = piece {
                        st.store(chunk, bytes);
                    }
                    self.shared.changed.notify_all();
                    continue;
                }
                st = self
                    .shared
                    .changed
                    .wait(st)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let offset = usize::try_from(self.pos - chunk * CHUNK).unwrap_or(usize::MAX);
        let Some(available) = data.get(offset..) else {
            return Ok(0);
        };
        let n = available.len().min(out.len());
        out[..n].copy_from_slice(&available[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for RangeReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::End(d) => i128::from(self.len) + i128::from(d),
            SeekFrom::Current(d) => i128::from(self.pos) + i128::from(d),
        };
        self.pos = u64::try_from(target)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
        let chunk = self.pos.min(self.len) / CHUNK;
        let mut st = self.shared.lock();
        if st.want != chunk {
            self.bypass_fetch = st.fetching;
            st.want = chunk;
            self.shared.changed.notify_all();
        }
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeking_moves_the_read_ahead_window_before_the_next_read() {
        let len = CHUNK * 4 + 30;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        });
        let full = usize::try_from(CHUNK).unwrap();
        for (chunk, bytes) in [(0, full), (3, full), (4, 30)] {
            shared.lock().chunks.insert(chunk, Arc::new(vec![0; bytes]));
        }
        let mut reader = RangeReader {
            shared,
            fetcher: None,
            bypass_fetch: None,
            len,
            pos: 0,
        };
        let cached = reader.buffer_monitor();
        assert_eq!(cached(), Some((CHUNK, len)));
        reader.seek(SeekFrom::Start(CHUNK + 1)).unwrap();
        assert_eq!(cached(), None);
        reader.seek(SeekFrom::Start(CHUNK * 3 + 16)).unwrap();
        assert_eq!(cached(), Some((len, len)));
    }

    #[test]
    fn base_urls_are_normalised() {
        assert_eq!(
            normalize_base_url("nas.local:8350/").unwrap(),
            "http://nas.local:8350"
        );
        assert_eq!(
            normalize_base_url(" https://music.example.org ").unwrap(),
            "https://music.example.org"
        );
        assert!(normalize_base_url("ftp://x").is_err());
        assert!(normalize_base_url("  ").is_err());
    }

    #[test]
    fn reads_total_length_from_content_range() {
        assert_eq!(
            parse_range("bytes 0-524287/9876543"),
            Some((0, 524_287, 9_876_543))
        );
        assert_eq!(parse_range("bytes */12"), None);
        assert_eq!(parse_range("bytes 3-2/12"), None);
        assert_eq!(parse_range("bytes 0-12/12"), None);
    }
}

#[cfg(test)]
mod range_tests;

//! Blocking client for the Tonearm server API, used by the apps.
//!
//! [`Client`] signs in and reads the API; [`RangeReader`] streams a track's
//! original file with HTTP Range requests and can seek, so the engine decodes
//! server tracks exactly like local files. HTTPS uses rustls with the
//! operating system's certificate store.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

/// How much of a track each Range request fetches.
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

/// A connection to one server.
#[derive(Clone)]
pub struct Client {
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
        if let Some(auth) = self.auth() {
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
        let mut req = self.agent.get(self.url(path));
        if let Some(a) = self.auth() {
            req = req.header("Authorization", a);
        }
        check(req.call().map_err(|e| network(&e))?)?
            .body_mut()
            .read_json()
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// POSTs JSON to an API path and returns the JSON reply (`null` for an
    /// empty one).
    ///
    /// # Errors
    /// Fails on network errors or error responses.
    pub fn post_json(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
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
        chromecast: bool,
        range: Option<&str>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let url = self.url(&format!("cast/tracks/{id}/audio?chromecast={chromecast}"));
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
        req.call().map_err(|e| network(&e))
    }

    /// GETs an API path as bytes, with its content type (e.g. artwork).
    ///
    /// # Errors
    /// Fails on network errors or error responses.
    pub fn get_bytes(&self, path: &str) -> Result<(Vec<u8>, Option<String>)> {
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

    /// Opens a track's original file for reading. Nothing is downloaded until
    /// the first read.
    ///
    /// # Errors
    /// Fails if the server can't be reached or refuses the stream.
    pub fn stream(&self, track_id: i64) -> Result<RangeReader> {
        RangeReader::open(
            self.agent.clone(),
            self.url(&format!("tracks/{track_id}/stream")),
            self.auth(),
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
    len: u64,
    pos: u64,
}

/// Chunks fetched ahead of the read position (with 256 KiB chunks, 16 MiB:
/// over a minute of 24/192 FLAC).
const AHEAD: u64 = 64;

#[derive(Default)]
struct State {
    chunks: BTreeMap<u64, Arc<Vec<u8>>>,
    /// The chunk the reader needs next.
    want: u64,
    /// A chunk that failed to download, with the reason.
    error: Option<(u64, String)>,
    closed: bool,
}

impl State {
    fn next_chunk(&self, count: u64) -> Option<u64> {
        let failed = self.error.as_ref().map(|(chunk, _)| *chunk);
        (self.want..self.want.saturating_add(AHEAD).min(count))
            .find(|c| !self.chunks.contains_key(c) && Some(*c) != failed)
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

/// Parses the total length from `Content-Range: bytes 0-0/12345`.
fn total_from_content_range(v: &str) -> Option<u64> {
    v.rsplit('/').next()?.trim().parse().ok()
}

/// What the background thread needs to fetch chunks.
#[derive(Clone)]
struct Fetcher {
    agent: Agent,
    url: String,
    auth: Option<String>,
}

/// One response: the bytes, whether the server honoured the range, and the
/// file's total length if it said.
struct Fetched {
    bytes: Vec<u8>,
    partial: bool,
    total: Option<u64>,
}

impl Fetcher {
    fn fetch(&self, start: u64) -> Result<Fetched> {
        let end = start + CHUNK - 1;
        let mut req = self
            .agent
            .get(&self.url)
            .header("Range", format!("bytes={start}-{end}"));
        if let Some(a) = &self.auth {
            req = req.header("Authorization", a);
        }
        let mut res = check(req.call().map_err(|e| network(&e))?)?;
        let partial = res.status().as_u16() == 206;
        let header = |name: &str| {
            res.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let total = if partial {
            header("content-range")
                .as_deref()
                .and_then(total_from_content_range)
        } else {
            header("content-length").and_then(|v| v.parse().ok())
        };
        let bytes = res
            .body_mut()
            .with_config()
            .limit(if partial { CHUNK } else { u64::MAX })
            .read_to_vec()
            .map_err(|e| network(&e))?;
        Ok(Fetched {
            bytes,
            partial,
            total,
        })
    }
}

/// Waits between attempts at a chunk: about 15 s in all, so a server that is
/// briefly busy (a big scan, a NAS waking its disks) doesn't stop playback.
const RETRY_DELAYS_MS: &[u64] = &[0, 250, 750, 1500, 3000, 4500, 5000];

fn fetch_with_retries(
    shared: &Shared,
    fetcher: &Fetcher,
    chunk: u64,
    count: u64,
) -> Option<Result<Fetched>> {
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
        match fetcher.fetch(chunk * CHUNK) {
            Ok(f) => return Some(Ok(f)),
            // A missing track or lost permission won't fix itself.
            Err(
                e @ (ClientError::Unauthorized
                | ClientError::Server {
                    status: 400..=499, ..
                }),
            ) => {
                return Some(Err(e));
            }
            Err(e) => last = Some(e),
        }
    }
    Some(Err(
        last.unwrap_or_else(|| ClientError::Network("stopped".into()))
    ))
}

fn worker(shared: &Arc<Shared>, fetcher: &Fetcher, chunks: u64) {
    loop {
        let target = {
            let mut st = shared.lock();
            loop {
                if st.closed {
                    return;
                }
                if let Some(t) = st.next_chunk(chunks) {
                    break t;
                }
                st = shared
                    .changed
                    .wait(st)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Some(result) = fetch_with_retries(shared, fetcher, target, chunks) else {
            continue;
        };
        let mut st = shared.lock();
        match result {
            Ok(f) => {
                st.chunks.insert(target, Arc::new(f.bytes));
                if st.error.as_ref().is_some_and(|(c, _)| *c == target) {
                    st.error = None;
                }
                // Keep a little behind the reader for small backward seeks.
                let (lo, hi) = (st.want.saturating_sub(2), st.want + AHEAD + 2);
                st.chunks.retain(|c, _| (lo..=hi).contains(c));
            }
            Err(e) => st.error = Some((target, e.to_string())),
        }
        shared.changed.notify_all();
    }
}

impl RangeReader {
    fn open(agent: Agent, url: String, auth: Option<String>) -> Result<Self> {
        let fetcher = Fetcher { agent, url, auth };
        // The first chunk also tells us the file's length and surfaces errors
        // (missing track, no permission) right away.
        let first = fetcher.fetch(0)?;
        let len = first.total.unwrap_or(first.bytes.len() as u64);
        let count = len.div_ceil(CHUNK);
        let mut state = State::default();
        if first.partial {
            state.chunks.insert(0, Arc::new(first.bytes));
        } else {
            // A server that ignores Range sent the whole file: keep it all.
            for (i, c) in first
                .bytes
                .chunks(usize::try_from(CHUNK).unwrap_or(usize::MAX))
                .enumerate()
            {
                state.chunks.insert(i as u64, Arc::new(c.to_vec()));
            }
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            changed: Condvar::new(),
        });
        if first.partial && count > 1 {
            let (s, f) = (Arc::clone(&shared), fetcher);
            std::thread::Builder::new()
                .name("tonearm-read-ahead".into())
                .spawn(move || worker(&s, &f, count))
                .map_err(|e| ClientError::Network(e.to_string()))?;
        }
        Ok(Self {
            shared,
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
            total_from_content_range("bytes 0-524287/9876543"),
            Some(9_876_543)
        );
        assert_eq!(total_from_content_range("bytes */12"), Some(12));
    }
}

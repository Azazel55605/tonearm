//! Blocking client for the Tonearm server API, used by the apps.
//!
//! [`Client`] signs in and reads the API; [`RangeReader`] streams a track's
//! original file with HTTP Range requests and can seek, so the engine decodes
//! server tracks exactly like local files. HTTPS uses rustls with the
//! operating system's certificate store.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

/// How much of a track each Range request fetches.
const CHUNK: u64 = 512 * 1024;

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

/// Reads a file from the server in chunks with HTTP Range requests.
/// Sequential reads fetch the next chunk; seeks are free until the next read.
pub struct RangeReader {
    agent: Agent,
    url: String,
    auth: Option<String>,
    len: u64,
    pos: u64,
    buf: Vec<u8>,
    buf_start: u64,
}

impl std::fmt::Debug for RangeReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeReader")
            .field("url", &self.url)
            .field("len", &self.len)
            .field("pos", &self.pos)
            .finish_non_exhaustive()
    }
}

/// Parses the total length from `Content-Range: bytes 0-0/12345`.
fn total_from_content_range(v: &str) -> Option<u64> {
    v.rsplit('/').next()?.trim().parse().ok()
}

impl RangeReader {
    fn open(agent: Agent, url: String, auth: Option<String>) -> Result<Self> {
        let mut r = Self {
            agent,
            url,
            auth,
            len: 0,
            pos: 0,
            buf: Vec::new(),
            buf_start: 0,
        };
        // The first chunk also tells us the file's length.
        r.fetch(0).map_err(|e| match e.into_inner() {
            Some(inner) => match inner.downcast::<ClientError>() {
                Ok(c) => *c,
                Err(other) => ClientError::Network(other.to_string()),
            },
            None => ClientError::Network("the stream failed".into()),
        })?;
        Ok(r)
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

    fn fetch(&mut self, start: u64) -> io::Result<()> {
        let end = start + CHUNK - 1;
        let mut req = self
            .agent
            .get(&self.url)
            .header("Range", format!("bytes={start}-{end}"));
        if let Some(a) = &self.auth {
            req = req.header("Authorization", a);
        }
        let res = req.call().map_err(|e| io::Error::other(network(&e)))?;
        let mut res = check(res).map_err(io::Error::other)?;
        let status = res.status().as_u16();
        if status == 206 {
            if let Some(total) = res
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(total_from_content_range)
            {
                self.len = total;
            }
        } else if let Some(n) = res
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
        {
            // A server that ignores Range sends the whole file from the start.
            self.len = n;
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(if status == 206 { CHUNK } else { u64::MAX })
            .read_to_vec()
            .map_err(|e| io::Error::other(network(&e)))?;
        self.buf_start = if status == 206 { start } else { 0 };
        self.buf = bytes;
        Ok(())
    }
}

impl Read for RangeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        let in_buf =
            self.pos >= self.buf_start && self.pos < self.buf_start + self.buf.len() as u64;
        if !in_buf {
            self.fetch(self.pos)?;
        }
        let offset = usize::try_from(self.pos - self.buf_start).unwrap_or(usize::MAX);
        let Some(available) = self.buf.get(offset..) else {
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
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

//! Only public catalogue endpoints. No session credentials or library paths
//! accompany these requests, and upstream errors never log the query string.
use std::time::Duration;

use reqwest::{Client, StatusCode, Url, header};
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::StartError;
use crate::error::{ApiError, ApiResult};

const UNAVAILABLE: ApiError =
    ApiError::Provider("The lookup service is unavailable. Try again later.");
const INVALID: ApiError = ApiError::Provider("The lookup service sent an invalid response.");

const MUSIC_BUSY: &str = "MusicBrainz is busy or unreachable. Try again in a little while.";
const PLACES_BUSY: &str = "Open-Meteo is busy or unreachable. Try the place search again later.";

pub(super) struct Sources {
    pub acoustid: Remote,
    pub music: Remote,
    pub places: Remote,
    pub art: Remote,
    pub lyrics: Remote,
}

fn allowed_redirect(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(|host| {
            matches!(host, "coverartarchive.org" | "archive.org") || host.ends_with(".archive.org")
        })
}

impl Sources {
    pub fn new() -> Result<Self, StartError> {
        // The server installs its rustls provider before constructing this client.
        let client = Client::builder()
            .no_proxy()
            .user_agent(concat!(
                "Tonearm/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/Azazel55605/tonearm)"
            ))
            .connect_timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() <= 5
                    && allowed_redirect(attempt.url())
                    && attempt.previous().iter().all(allowed_redirect)
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|e| StartError::Setup(e.to_string()))?;
        Ok(Self {
            acoustid: Remote::new(&client, "https://api.acoustid.org/v2", 400, 12),
            places: Remote::new(&client, "https://geocoding-api.open-meteo.com/v1", 1000, 8)
                .retry(PLACES_BUSY),
            music: Remote::new(&client, "https://musicbrainz.org/ws/2", 1100, 12).retry(MUSIC_BUSY),
            art: Remote::new(&client, "https://coverartarchive.org", 1100, 15),
            lyrics: Remote::new(&client, "https://lrclib.net/api", 400, 5),
        })
    }

    #[cfg(test)]
    pub fn local(base: &str) -> Self {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let remote = || Remote::new(&client, base, 0, 3);
        Self {
            acoustid: remote(),
            music: remote().retry(MUSIC_BUSY),
            places: remote().retry(PLACES_BUSY),
            art: remote(),
            lyrics: remote(),
        }
    }
}

pub(super) struct Remote {
    client: Client,
    root: String,
    next: Mutex<Instant>,
    interval: Duration,
    timeout: Duration,
    retry_error: Option<&'static str>,
}

impl Remote {
    fn new(client: &Client, root: &str, gap_ms: u64, seconds: u64) -> Self {
        Self {
            client: client.clone(),
            root: root.into(),
            next: Mutex::new(Instant::now()),
            interval: Duration::from_millis(gap_ms),
            timeout: Duration::from_secs(seconds),
            retry_error: None,
        }
    }

    fn retry(mut self, message: &'static str) -> Self {
        self.retry_error = Some(message);
        self
    }

    pub(super) async fn retry_in(&self) -> Duration {
        self.next
            .lock()
            .await
            .saturating_duration_since(Instant::now())
    }

    // A server-wide backoff must not turn thousands of untouched albums
    // into failed lookups. Leave them queued until this source recovers.
    pub async fn cooling_down(&self) -> bool {
        self.next
            .lock()
            .await
            .saturating_duration_since(Instant::now())
            > self.interval
    }

    pub async fn json<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> ApiResult<Option<T>> {
        self.get(path, query, 2 * 1024 * 1024)
            .await?
            .map(|body| serde_json::from_slice(&body).map_err(|_| INVALID))
            .transpose()
    }

    pub async fn get(
        &self,
        path: &str,
        query: &[(&str, &str)],
        limit: usize,
    ) -> ApiResult<Option<Vec<u8>>> {
        let unavailable = || self.retry_error.map_or(UNAVAILABLE, ApiError::Provider);
        // All callers (including album scans and manual reviews) share one
        // clock per service. Short busy responses get a bounded second chance.
        // Leave a long Retry-After to the background queue.
        let started = Instant::now();
        let budget = self.timeout + Duration::from_secs(8);
        for attempt in 0..=5 {
            let mut next = self.next.lock().await;
            let delay = next.saturating_duration_since(Instant::now());
            if delay > self.interval
                && (self.retry_error.is_none()
                    || delay > Duration::from_secs(6)
                    || started.elapsed() + delay > budget)
            {
                return Err(unavailable());
            }
            tokio::time::sleep_until(*next).await;
            *next = Instant::now() + self.interval;
            let mut request = self.client.get(format!("{}{path}", self.root));
            if !query.is_empty() {
                request = request.query(query);
            }
            let response = request.timeout(self.timeout).send().await;
            if self.retry_error.is_some()
                && !response.as_ref().is_ok_and(|r| r.status().is_success())
            {
                tracing::debug!(service=%self.root, attempt=attempt+1, status=?response.as_ref().ok().map(reqwest::Response::status), "catalogue lookup failed");
            }
            let mut retry_after = None;
            if let Ok(response) = response {
                let status = response.status();
                if status == StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                if status.is_success() {
                    drop(next);
                    return Self::body(response, limit).await.map(Some);
                }
                if status != StatusCode::TOO_MANY_REQUESTS
                    && !status.is_server_error()
                    && status != StatusCode::REQUEST_TIMEOUT
                {
                    return Err(UNAVAILABLE);
                }
                retry_after = response
                    .headers()
                    .get(header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                    .map(|s| Duration::from_secs(s.clamp(1, 86_400)));
                if self.retry_error.is_none()
                    && !matches!(
                        status,
                        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
                    )
                {
                    return Err(UNAVAILABLE);
                }
            }
            let wait = if self.retry_error.is_some() && attempt < 5 && started.elapsed() < budget {
                Duration::from_secs((1 << attempt).min(4)).max(retry_after.unwrap_or_default())
            } else {
                *next =
                    (*next).max(Instant::now() + retry_after.unwrap_or(Duration::from_secs(30)));
                return Err(unavailable());
            };
            *next = (*next).max(Instant::now() + wait);
        }
        Err(unavailable())
    }

    pub async fn wait_turn(&self) {
        let mut next = self.next.lock().await;
        tokio::time::sleep_until(*next).await;
        *next = Instant::now() + self.interval;
    }

    pub async fn acoustid(
        &self,
        app: &str,
        user: Option<&str>,
        fields: &[(&str, &str)],
    ) -> Result<serde_json::Value, super::acoustid::Failure> {
        use super::acoustid::Failure;
        let secret = |value: &str| {
            let mut v = header::HeaderValue::from_str(value).map_err(|_| Failure::Keys)?;
            v.set_sensitive(true);
            Ok::<_, Failure>(v)
        };
        let mut req = self
            .client
            .post(format!("{}/lookup", self.root))
            .header("Acoustid-App-Key", secret(app)?)
            .form(fields)
            .timeout(self.timeout);
        if let Some(user) = user {
            req = req.header("Acoustid-User-Key", secret(user)?);
        }
        let response = req.send().await.map_err(|_| Failure::Retry(0))?;
        let status = response.status();
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            return Err(Failure::Keys);
        }
        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            let delay = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse::<i64>().ok())
                .unwrap_or_default();
            return Err(Failure::Retry(delay.clamp(0, 86_400)));
        }
        let data = Self::body(response, 2 * 1024 * 1024)
            .await
            .map_err(|_| Failure::Retry(0))?;
        let value: serde_json::Value =
            serde_json::from_slice(&data).map_err(|_| Failure::Retry(0))?;
        if status.is_success() && value["status"] == "ok" {
            return Ok(value);
        }
        let code = value["error"]["code"].as_i64();
        let message = value["error"]["message"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase();
        if code == Some(14) {
            return Err(Failure::Retry(0));
        }
        if code == Some(21)
            || message.contains("key")
            || message.contains("client")
            || message.contains("user")
        {
            return Err(Failure::Keys);
        }
        Err(Failure::Rejected)
    }

    async fn body(mut response: reqwest::Response, limit: usize) -> ApiResult<Vec<u8>> {
        if response.content_length().is_some_and(|n| n > limit as u64) {
            return Err(INVALID);
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
            if chunk.len() > limit - data.len() {
                return Err(INVALID);
            }
            data.extend_from_slice(&chunk);
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_archive_https_redirects() {
        for url in [
            "https://archive.org/download/a",
            "https://ia800100.us.archive.org/a",
        ] {
            assert!(allowed_redirect(&url.parse().unwrap()));
        }
        for url in [
            "http://archive.org/a",
            "https://archive.org.bad.test/a",
            "https://127.0.0.1/a",
            "https://evil@archive.org/",
            "https://archive.org:444/a",
        ] {
            assert!(!allowed_redirect(&url.parse().unwrap()));
        }
    }
}

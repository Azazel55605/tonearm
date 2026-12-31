//! Control requests have fixed destinations. Media locations are untrusted,
//! including each redirect. The resolver filters the addresses used by the
//! socket itself so there is no second DNS lookup after validation.
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use futures_util::TryStreamExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::Value;

use crate::StartError;
use crate::error::{ApiError, ApiResult};

#[derive(Clone)]
pub(super) struct Http {
    pub api: Client,
    media: Client,
}

const TIMEOUT: Duration = Duration::from_secs(15);

pub(super) fn unreachable() -> ApiError {
    ApiError::Provider("Can't reach the music provider. Try again later.")
}
pub(super) fn malformed() -> ApiError {
    ApiError::Provider("The music provider returned an unexpected response.")
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_link_local()
                && !v.is_loopback()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0 | 224..=255, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [192, 88, 99, _]
                        | [198, 18 | 19, ..]
                )
        }
        // Only global unicast. Exclude transition, documentation and protocol ranges.
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    v.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002 | 0x3fff, ..]
                )
        }
    }
}

struct PublicDns;
impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| public(a.ip()))
                .collect::<Vec<_>>();
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

pub(super) fn allowed(url: &Url, live: bool) -> bool {
    (url.scheme() == "https" || (live && url.scheme() == "http"))
        && url.username().is_empty()
        && url.password().is_none()
        && match url.host() {
            Some(url::Host::Domain(_)) => true,
            Some(url::Host::Ipv4(v)) => public(v.into()),
            Some(url::Host::Ipv6(v)) => public(v.into()),
            None => false,
        }
}

fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!("Tonearm/", env!("CARGO_PKG_VERSION")))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(6))
        .read_timeout(TIMEOUT)
}

impl Http {
    #[cfg(test)]
    pub fn use_test_cdn(&mut self, addr: std::net::SocketAddr, der: &[u8]) {
        self.media = builder()
            .resolve("cdn.test", addr)
            .tls_certs_only([reqwest::Certificate::from_der(der).unwrap()])
            .build()
            .unwrap();
        self.api = self.media.clone();
    }

    pub fn new() -> Result<Self, StartError> {
        // Respect an existing process-wide provider when embedded.
        #[allow(deprecated)] // Same TLS backend as the other Tonearm network clients.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let err = |e: reqwest::Error| StartError::Setup(format!("Provider HTTP client: {e}"));
        Ok(Self {
            api: builder().timeout(TIMEOUT).build().map_err(err)?,
            media: builder()
                .dns_resolver(Arc::new(PublicDns))
                .build()
                .map_err(err)?,
        })
    }

    /// Open a stream without sending API authorisation or client headers.
    pub async fn open(
        &self,
        src: &str,
        live: bool,
        range: Option<&HeaderValue>,
    ) -> ApiResult<reqwest::Response> {
        self.open_checked(src, live, range)
            .await
            .map_err(|err| match err {
                ApiError::Forbidden if !live => unreachable(),
                ApiError::NotFound(_) => unreachable(),
                other => other,
            })
    }

    /// Preserve upstream availability and regional refusals for catch-up audio.
    pub async fn recording(
        &self,
        src: &str,
        range: Option<&HeaderValue>,
    ) -> ApiResult<reqwest::Response> {
        self.open_checked(src, false, range).await
    }

    async fn open_checked(
        &self,
        src: &str,
        live: bool,
        range: Option<&HeaderValue>,
    ) -> ApiResult<reqwest::Response> {
        let mut url = Url::parse(src).map_err(|_| malformed())?;
        for _ in 0..=4 {
            if !allowed(&url, live) {
                return Err(malformed());
            }
            let mut request = self.media.get(url.clone());
            if live {
                request = request.header("icy-metadata", "1");
            }
            if let Some(value) = range {
                request = request.header(header::RANGE, value);
            }
            let response = request.send().await.map_err(|_| unreachable())?;
            match response.status() {
                StatusCode::OK | StatusCode::PARTIAL_CONTENT => return Ok(response),
                StatusCode::FORBIDDEN | StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS => {
                    return Err(ApiError::Forbidden);
                }
                StatusCode::NOT_FOUND | StatusCode::GONE => {
                    return Err(ApiError::NotFound("recording"));
                }
                StatusCode::RANGE_NOT_SATISFIABLE => return Err(ApiError::RangeNotSatisfiable),
                code if code.is_redirection() => {
                    let location = response
                        .headers()
                        .get(header::LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(malformed)?;
                    url = url.join(location).map_err(|_| malformed())?;
                }
                _ => return Err(unreachable()),
            }
        }
        Err(unreachable())
    }
}

/// Limit JSON documents even when the response is chunked. Upstream error
/// bodies and request URLs may contain secrets and never go to logs or clients.
pub(super) async fn document(request: RequestBuilder) -> ApiResult<(StatusCode, Value)> {
    let mut res = request.send().await.map_err(|_| unreachable())?;
    if res.status() == StatusCode::NO_CONTENT {
        return Ok((res.status(), Value::Null));
    }
    if res.status() == StatusCode::TOO_MANY_REQUESTS {
        return Err(ApiError::Provider(
            "The provider is busy. Please try again later.",
        ));
    }
    let mut data = vec![];
    while let Some(bytes) = res.chunk().await.map_err(|_| unreachable())? {
        if data.len() + bytes.len() > 4 * 1024 * 1024 {
            return Err(malformed());
        }
        data.extend_from_slice(&bytes);
    }
    // A proxy can replace a 401/403 body with HTML. Preserve the status for
    // token refresh and permission errors, without relaying that response.
    let value = match serde_json::from_slice(&data) {
        Ok(v) => v,
        Err(_) if !res.status().is_success() => Value::Null,
        Err(_) => return Err(malformed()),
    };
    Ok((res.status(), value))
}

pub(super) fn range(headers: &HeaderMap) -> ApiResult<Option<&HeaderValue>> {
    let Some(value) = headers.get(header::RANGE) else {
        return Ok(None);
    };
    let valid = value
        .to_str()
        .ok()
        .and_then(|s| s.strip_prefix("bytes="))
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(a, b)| {
            (!a.is_empty() || !b.is_empty())
                && [a, b]
                    .iter()
                    .all(|n| n.is_empty() || n.parse::<u64>().is_ok())
        });
    if !valid {
        return Err(ApiError::RangeNotSatisfiable);
    }
    Ok(Some(value))
}

pub(super) fn audio(body: Body, mime: &'static str) -> Response {
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

pub(super) fn relay(upstream: reqwest::Response, mime: &'static str, live: bool) -> Response {
    let mut response = audio(Body::empty(), mime);
    if live {
        response
            .headers_mut()
            .insert(header::ACCEPT_RANGES, HeaderValue::from_static("none"));
    } else {
        *response.status_mut() = upstream.status();
        for key in [
            header::CONTENT_LENGTH,
            header::CONTENT_RANGE,
            header::ACCEPT_RANGES,
        ] {
            if let Some(value) = upstream.headers().get(&key) {
                response.headers_mut().insert(key, value.clone());
            }
        }
    }
    *response.body_mut() = Body::from_stream(
        upstream
            .bytes_stream()
            .map_err(|_| std::io::Error::other("Audio stream interrupted")),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_local_addresses_and_unsafe_redirect_targets() {
        for url in [
            "http://[::1]/",
            "http://127.1/",
            "http://0x7f000001/",
            "http://192.168.10.1/",
            "http://169.254.169.254/",
            "http://[::ffff:10.0.0.1]/",
            "http://[fd00::1]/",
            "https://user:pass@radio.example/",
            "file:///etc/hosts",
            "https://100.64.1.1/",
            "http://[2002:7f00:1::]/",
        ] {
            assert!(!allowed(&Url::parse(url).unwrap(), true), "{url}");
        }
        let plain = Url::parse("http://radio.example:8000/").unwrap();
        assert!(allowed(&plain, true));
        assert!(!allowed(&plain, false));
        assert!(public("2001:4860:4860::8888".parse().unwrap()));
        assert!(public("8.8.8.8".parse().unwrap()));
    }
}

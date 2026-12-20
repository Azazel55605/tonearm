//! Shared, bounded radio resolver. Every hop (including a relative playlist
//! member) goes back through the same public-address and redirect checks.
mod catalogue;
mod icy;
use super::{
    ApiError, ApiResult, AppState, Json, Path, Principal, Provider, Providers, Scope, State,
    enabled, http, invalid, tunein, valid_id,
};
use axum::{
    body::Body,
    http::{HeaderValue, header},
    response::Response,
};
pub(super) use catalogue::{ORF, catalogue};
pub(super) use icy::NowPlaying;
use icy::{Icy, Playing};
use std::{
    collections::{HashSet, VecDeque},
    time::{Duration, Instant},
};
use url::Url;

#[utoipa::path(get,path="/providers/{provider}/now-playing/{id}",tag="providers",
    params(("provider"=Provider,Path),("id"=String,Path)),responses((status=200,body=Playing)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub(crate) async fn now(
    State(s): State<AppState>,
    p: Principal,
    Path((provider, id)): Path<(Provider, String)>,
) -> ApiResult<Json<Playing>> {
    p.require(Scope::Read)?;
    if !provider.live(&id) || !valid_id(&id) {
        return Err(invalid());
    }
    enabled(&s, provider).await?;
    Ok(Json(
        s.providers.radio.get(&format!("{}/{id}", provider.key())),
    ))
}

pub(super) struct Source {
    url: String,
    mime: &'static str,
    depth: u8,
}
fn extension(path: &str, ext: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, part)| part.eq_ignore_ascii_case(ext))
}
impl Source {
    pub fn new(url: &str, format: &str) -> Self {
        Self {
            url: url.into(),
            mime: if format.starts_with("aac") || extension(url, "aac") {
                "audio/aac"
            } else {
                "audio/mpeg"
            },
            depth: 0,
        }
    }
}

fn playlist(data: &[u8], base: &Url, source: &Source) -> Vec<Source> {
    let text = String::from_utf8_lossy(data);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.contains("#EXT-X-") {
        return vec![];
    }
    let pls = text.to_ascii_lowercase().starts_with("[playlist]");
    text.lines()
        .map(str::trim)
        .filter_map(|line| {
            if line.is_empty() || line.starts_with(['#', ';', '[']) {
                return None;
            }
            let entry = if pls {
                let (field, value) = line.split_once('=')?;
                field
                    .trim()
                    .to_ascii_lowercase()
                    .strip_prefix("file")?
                    .parse::<u16>()
                    .ok()?;
                value.trim()
            } else {
                line
            };
            if entry.len() > 4096 || entry.is_empty() {
                return None;
            }
            let url = base.join(entry).ok()?;
            if !matches!(url.scheme(), "http" | "https") {
                return None;
            }
            let mime = if extension(url.path(), "aac") {
                "audio/aac"
            } else {
                source.mime
            };
            Some(Source {
                url: url.into(),
                mime,
                depth: source.depth + 1,
            })
        })
        .take(8)
        .collect()
}

struct Feed {
    response: reqwest::Response,
    mime: &'static str,
    reader: Icy,
    first: Option<Vec<u8>>,
}
struct Candidates {
    pending: VecDeque<Source>,
    seen: HashSet<String>,
    http: http::Http,
    restricted: bool,
    provider: Provider,
}

impl Candidates {
    async fn open(&mut self, src: &Source) -> ApiResult<Option<Feed>> {
        let mut res = self.http.open(&src.url, true, None).await?;
        let mime = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let path = res.url().path().to_ascii_lowercase();
        let Some(first) = res.chunk().await.map_err(|_| http::unreachable())? else {
            return Ok(None);
        };
        let prefix = first.get(..first.len().min(64)).unwrap_or_default();
        let text = String::from_utf8_lossy(prefix).to_ascii_lowercase();
        if extension(&path, "m3u8") || text.contains("#ext-x-") {
            return Ok(None);
        }
        let is_list = matches!(
            mime.as_str(),
            "audio/x-scpls"
                | "application/pls+xml"
                | "audio/x-mpegurl"
                | "audio/mpegurl"
                | "application/x-mpegurl"
                | "text/plain"
        ) || extension(&path, "m3u")
            || extension(&path, "pls")
            || ["#extm3u", "[playlist]", "http://", "https://"]
                .iter()
                .any(|t| text.trim_start().starts_with(t));
        if is_list {
            if src.depth >= 3 {
                return Ok(None);
            }
            let mut data = first.to_vec();
            while data.len() <= 65536 {
                let Some(chunk) = res.chunk().await.map_err(|_| http::unreachable())? else {
                    for entry in playlist(&data, res.url(), src).into_iter().rev() {
                        self.pending.push_front(entry);
                    }
                    break;
                };
                if data.len() + chunk.len() > 65536 {
                    break;
                }
                data.extend_from_slice(&chunk);
            }
            return Ok(None);
        }
        let mime = match mime.as_str() {
            "audio/mpeg" | "audio/mp3" | "audio/x-mpeg" => "audio/mpeg",
            "audio/aac" | "audio/aacp" | "audio/x-aac" => "audio/aac",
            "" | "application/octet-stream" => src.mime,
            _ => return Ok(None),
        };
        let reader = Icy::new(
            res.headers(),
            if mime == "audio/mpeg" { "MP3" } else { "AAC" },
        );
        Ok(Some(Feed {
            response: res,
            mime,
            reader,
            first: Some(first.to_vec()),
        }))
    }

    async fn next(&mut self, required: Option<&str>) -> ApiResult<Feed> {
        let until = tokio::time::Instant::now() + Duration::from_secs(22);
        while let Some(src) = self.pending.pop_front() {
            if self.seen.len() >= 12 || tokio::time::Instant::now() >= until {
                break;
            }
            if !self.seen.insert(src.url.clone()) {
                continue;
            }
            let deadline = until.min(tokio::time::Instant::now() + Duration::from_secs(10));
            match tokio::time::timeout_at(deadline, self.open(&src)).await {
                Ok(Ok(Some(feed))) if required.is_none_or(|mime| mime == feed.mime) => {
                    return Ok(feed);
                }
                Ok(Err(ApiError::Forbidden)) => self.restricted = true,
                _ => {}
            }
        }
        let message = match (self.provider, self.restricted) {
            (Provider::Ard, true) => {
                "ARD refused this station at the server's location. Third-party streams are restricted outside Germany."
            }
            (Provider::Ard, false) => {
                "No working ARD stream. Third-party radio may be unavailable outside Germany from this server."
            }
            (_, true) => "The station refused playback from the server's location.",
            _ => "No working direct MP3 or AAC stream for this station. Try another station.",
        };
        Err(ApiError::Provider(message))
    }
}

struct Relay {
    candidates: Candidates,
    feed: Feed,
    cache: NowPlaying,
    key: String,
    last: Instant,
}

impl Relay {
    async fn read(&mut self) -> Option<Vec<u8>> {
        loop {
            let frame = if let Some(first) = self.feed.first.take() {
                first
            } else if let Ok(Some(bytes)) = self.feed.response.chunk().await {
                bytes.to_vec()
            } else {
                // Once the response has started, keep the same decoder.
                self.feed = self.candidates.next(Some(self.feed.mime)).await.ok()?;
                self.feed.reader.changed = true;
                continue;
            };
            let data = self.feed.reader.audio(&frame);
            if self.last.elapsed() > Duration::from_secs(15) || self.feed.reader.changed {
                self.cache.update(&self.key, &self.feed.reader.info);
                self.last = Instant::now();
                self.feed.reader.changed = false;
            }
            if !data.is_empty() {
                return Some(data);
            }
        }
    }
}

pub(super) async fn stream(
    providers: &Providers,
    provider: Provider,
    id: &str,
    prefer_mp3: bool,
) -> ApiResult<Response> {
    let urls = if provider == Provider::Tunein {
        tunein::sources(providers, id, prefer_mp3).await?
    } else {
        catalogue::sources(provider, id)?
    };
    let mut candidates = Candidates {
        http: providers.http.clone(),
        pending: urls.into(),
        seen: HashSet::new(),
        restricted: false,
        provider,
    };
    let feed = candidates.next(None).await?;
    let mime = feed.mime;
    let key = format!("{}/{id}", provider.key());
    let cache = providers.radio.clone();
    let cached = cache.get(&key);
    if cached.stream_title.is_none()
        || cached.codec != feed.reader.info.codec
        || cached.bitrate_kbps != feed.reader.info.bitrate_kbps
    {
        cache.update(&key, &feed.reader.info);
    }
    let relay = Relay {
        candidates,
        feed,
        key,
        cache,
        last: Instant::now(),
    };
    let body = Body::from_stream(futures_util::stream::unfold(relay, |mut r| async move {
        let bytes = r.read().await?;
        Some((Ok::<_, std::io::Error>(bytes), r))
    }));
    let mut out = http::audio(body, mime);
    out.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("none"));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playlists_resolve_relative_files_and_ignore_hls() {
        let base = Url::parse("https://radio.example/sub/index").unwrap();
        let src = Source::new(base.as_str(), "mp3");
        for text in [
            "#EXTM3U\n#EXTINF:-1,Station\n../audio\nfile:///x",
            "[playlist]\nFile1=../audio\nTitle1=x\nLength1=-1",
        ] {
            let items = playlist(text.as_bytes(), &base, &src);
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].url, "https://radio.example/audio");
        }
        assert!(playlist(b"#EXTM3U\n#EXT-X-TARGETDURATION:5\nsong.ts", &base, &src).is_empty());
    }
}

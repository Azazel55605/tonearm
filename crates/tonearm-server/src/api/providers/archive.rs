//! Public Internet Archive audio. Only the metadata service selects a file.
//! Recheck access and identity for every new stream, including restored IDs.
use super::{
    ApiError, ApiResult, Browse, ItemKind, Provider, ProviderItem, ProviderPage, Providers,
    Response, http, invalid,
};
use axum::http::HeaderMap;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema, Clone)]
#[schema(as=ArchiveSource)]
pub(super) struct Source {
    url: String,
    rights: Option<String>,
    license: Option<String>,
}

fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    let value = &v[k];
    value
        .as_str()
        .or_else(|| value.as_array()?.first()?.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
pub(super) fn safe(id: &str) -> bool {
    (1..=140).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

fn blocked(v: &Value) -> bool {
    [
        "access-restricted-item",
        "is_dark",
        "dark",
        "private",
        "is_restricted",
        "nodownload",
        "restricted",
        "noindex",
        "stream_only",
        "stream-only",
        "requires_auth",
    ]
    .iter()
    .any(|k| {
        let x = &v[k];
        !x.is_null()
            && x != false
            && x != 0
            && !matches!(text(v, k), Some("false" | "0" | "no" | "False"))
    })
}

fn eligible(v: &Value) -> bool {
    let restricted = |name: &Value| {
        matches!(
            name.as_str(),
            Some("stream_only" | "stream-only" | "inlibrary" | "printdisabled")
        )
    };
    let collections = &v["collection"];
    !blocked(v)
        && !restricted(collections)
        && !collections
            .as_array()
            .is_some_and(|a| a.iter().any(restricted))
        && matches!(text(v, "mediatype"), Some("etree" | "audio"))
}

fn attribution(id: &str, m: &Value) -> Source {
    Source {
        url: format!("https://archive.org/details/{id}"),
        rights: text(m, "rights").map(|s| s.chars().take(2048).collect()),
        license: text(m, "licenseurl")
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
            .map(str::to_owned),
    }
}
fn cover(id: &str) -> String {
    format!("https://archive.org/services/img/{id}")
}

fn page_number(cursor: Option<&str>) -> ApiResult<usize> {
    cursor
        .unwrap_or("1")
        .parse()
        .ok()
        .filter(|n| (1..=200).contains(n))
        .ok_or_else(invalid)
}

pub(super) async fn search(
    providers: &Providers,
    term: Option<&str>,
    concerts: bool,
    cursor: Option<&str>,
) -> ApiResult<ProviderPage> {
    let page = page_number(cursor)?;
    let kind = if concerts {
        "collection:etree AND mediatype:etree"
    } else if term.is_some() {
        "(mediatype:audio OR mediatype:etree)"
    } else {
        "mediatype:audio"
    };
    let mut q = format!(
        "({kind}) AND -access-restricted-item:true AND -is_dark:true AND (format:\"Flac\" OR format:\"VBR MP3\" OR format:\"MP3\" OR format:\"128Kbps MP3\" OR format:\"320Kbps MP3\")"
    );
    if let Some(term) = term {
        let term = term.replace(['\\', '"', '\r', '\n'], " ");
        let _ = write!(
            q,
            " AND (title:\"{term}\" OR creator:\"{term}\" OR identifier:\"{term}\")"
        );
    }
    let mut req = providers
        .http
        .api
        .get(format!("{}/advancedsearch.php", providers.archive))
        .query(&[("q", q.as_str()), ("rows", "30"), ("output", "json")])
        .query(&[("page", page)]);
    for field in [
        "identifier",
        "mediatype",
        "collection",
        "title",
        "creator",
        "rights",
        "licenseurl",
        "access-restricted-item",
        "is_dark",
        "nodownload",
    ] {
        req = req.query(&[("fl[]", field)]);
    }
    if term.is_none() {
        req = req.query(&[("sort[]", "downloads desc"), ("sort[]", "identifier asc")]);
    }
    let (status, json) = http::document(req).await?;
    if !status.is_success() {
        return Err(http::unreachable());
    }
    let results = &json["response"];
    let mut out = ProviderPage::default();
    for row in results["docs"].as_array().ok_or_else(http::malformed)? {
        let Some(id) = text(row, "identifier").filter(|id| safe(id) && eligible(row)) else {
            continue;
        };
        let mut item = ProviderItem::new(
            Provider::Archive,
            ItemKind::Album,
            id.into(),
            text(row, "title").unwrap_or(id).into(),
        );
        item.subtitle = text(row, "creator").map(str::to_owned);
        item.artwork = Some(cover(id));
        item.source = Some(attribution(id, row));
        out.items.push(item);
    }
    if page < 200 && results["numFound"].as_u64().unwrap_or_default() > (page * 30) as u64 {
        out.next = Some((page + 1).to_string());
    }
    Ok(out)
}

async fn metadata(providers: &Providers, id: &str) -> ApiResult<Value> {
    if !safe(id) {
        return Err(invalid());
    }
    let (status, data) = http::document(
        providers
            .http
            .api
            .get(format!("{}/metadata/{id}", providers.archive)),
    )
    .await?;
    let m = &data["metadata"];
    if !status.is_success() || blocked(&data) || !eligible(m) || text(m, "identifier") != Some(id) {
        return Err(ApiError::NotFound("public audio item"));
    }
    Ok(data)
}

fn filename(name: &str) -> bool {
    name.len() <= 1024
        && !name.chars().any(|c| c.is_control() || c == '\\')
        && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

struct Recording<'a> {
    row: &'a Value,
    name: &'a str,
    codec: &'static str,
}

impl Recording<'_> {
    fn key(&self, id: &str) -> String {
        let digest = Sha256::digest(self.name.as_bytes());
        format!("{}_{}", B64.encode(&digest[..18]), B64.encode(id))
    }
}

fn recordings(data: &Value) -> ApiResult<BTreeMap<String, Vec<Recording<'_>>>> {
    let files = data["files"].as_array().ok_or_else(http::malformed)?;
    let private: HashSet<_> = files
        .iter()
        .filter(|f| blocked(f))
        .filter_map(|f| text(f, "name"))
        .collect();
    let mut out: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for f in files {
        let Some(name) = text(f, "name").filter(|n| filename(n)) else {
            continue;
        };
        let original = text(f, "original").unwrap_or(name);
        if private.contains(original)
            || private.contains(name)
            || blocked(f)
            || text(f, "source") == Some("metadata")
        {
            continue;
        }
        let Some((_, ext)) = name.rsplit_once('.') else {
            continue;
        };
        let codec = match ext.to_ascii_lowercase().as_str() {
            "flac" => "flac",
            "mp3" => "mp3",
            _ => continue,
        };
        let stem = original.rsplit_once('.').map_or(original, |(base, _)| base);
        out.entry(stem.to_string()).or_default().push(Recording {
            row: f,
            name,
            codec,
        });
    }
    Ok(out)
}

fn duration(v: &str) -> Option<u64> {
    let seconds = v
        .split(':')
        .try_fold(0_f64, |n, part| Some(n * 60.0 + part.parse::<f64>().ok()?))?;
    if (0.0..=86_400.0).contains(&seconds) {
        u64::try_from(std::time::Duration::from_secs_f64(seconds).as_millis()).ok()
    } else {
        None
    }
}

fn album(data: &Value, id: &str, prefer: &str) -> ApiResult<ProviderPage> {
    let m = &data["metadata"];
    let mut out = ProviderPage::default();
    for (stem, mut versions) in recordings(data)? {
        versions.sort_by_key(|file| {
            (
                file.codec != prefer,
                std::cmp::Reverse(
                    text(file.row, "bitrate")
                        .and_then(|b| b.parse::<u32>().ok())
                        .unwrap_or_default(),
                ),
            )
        });
        let chosen = &versions[0];
        let field = |key: &str| versions.iter().find_map(|r| text(r.row, key));
        let mut item = ProviderItem::new(
            Provider::Archive,
            ItemKind::Track,
            chosen.key(id),
            field("title").unwrap_or(&stem).into(),
        );
        item.subtitle = field("creator")
            .or_else(|| text(m, "creator"))
            .map(str::to_owned);
        item.duration_ms = field("length").and_then(duration);
        item.details.album = Some(text(m, "title").unwrap_or(id).into());
        item.details.album_id = Some(id.into());
        item.details.number = field("track").and_then(|n| n.split('/').next()?.parse().ok());
        item.details.bitrate = text(chosen.row, "bitrate").and_then(|n| n.parse().ok());
        item.details.codec = Some(chosen.codec.to_ascii_uppercase());
        item.artwork = Some(cover(id));
        item.source = Some(attribution(id, m));
        for format in ["flac", "mp3"] {
            if versions.iter().any(|r| r.codec == format) {
                item.formats.push(format.into());
            }
        }
        out.items.push(item);
    }
    out.items
        .sort_by_key(|item| item.details.number.unwrap_or(i64::MAX));
    Ok(out)
}

pub(super) async fn browse(providers: &Providers, q: &Browse) -> ApiResult<ProviderPage> {
    match (q.kind.as_str(), q.id.as_deref()) {
        ("audio" | "concerts", None) if q.format.is_none() => {
            search(providers, None, q.kind == "concerts", q.cursor.as_deref()).await
        }
        ("album", Some(id)) if q.cursor.is_none() => {
            let prefer = q.format.as_deref().unwrap_or("flac");
            if !matches!(prefer, "flac" | "mp3") {
                return Err(invalid());
            }
            album(&metadata(providers, id).await?, id, prefer)
        }
        _ => Err(invalid()),
    }
}

pub(super) async fn stream(
    providers: &Providers,
    key: &str,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let range = http::range(headers)?;
    let encoded = key
        .get(24..)
        .and_then(|tail| tail.strip_prefix('_'))
        .filter(|part| part.len() <= 192)
        .ok_or_else(invalid)?;
    let id =
        String::from_utf8(B64.decode(encoded).map_err(|_| invalid())?).map_err(|_| invalid())?;
    let metadata = metadata(providers, &id).await?;
    let file = recordings(&metadata)?
        .into_values()
        .flatten()
        .find(|f| f.key(&id) == key)
        .ok_or(ApiError::NotFound("public audio file"))?;
    let mut url = url::Url::parse(&format!("{}/download/", providers.archive))
        .map_err(|_| http::malformed())?;
    url.path_segments_mut()
        .map_err(|()| invalid())?
        .pop_if_empty()
        .push(&id)
        .extend(file.name.split('/'));
    let upstream = providers.http.open(url.as_str(), false, range).await?;
    let mime = if file.codec == "flac" {
        "audio/flac"
    } else {
        "audio/mpeg"
    };
    if upstream
        .headers()
        .get("content-type")
        .is_some_and(|s| s.as_bytes().starts_with(b"text/"))
        || (range.is_some() && upstream.status() != axum::http::StatusCode::PARTIAL_CONTENT)
    {
        return Err(http::malformed());
    }
    Ok(http::relay(upstream, mime, false))
}

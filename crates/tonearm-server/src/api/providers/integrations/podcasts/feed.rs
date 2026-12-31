//! Bounded RSS 2.0 and Atom parser. The only persisted copies of private
//! enclosure and artwork URLs are in authenticated ciphertext.
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashSet;
use time::{
    OffsetDateTime,
    format_description::well_known::{Rfc2822, Rfc3339},
};
use url::Url;

use super::{ApiError, ApiResult, http};
use crate::ArtworkStore;

pub(super) struct Feed {
    pub title: String,
    pub author: Option<String>,
    pub cover: Option<String>,
    pub episodes: Vec<Episode>,
}

pub(super) struct Episode {
    pub guid: String,
    pub title: String,
    pub published: Option<i64>,
    pub duration: Option<i64>,
    pub url: String,
    pub codec: &'static str,
}

fn field<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .filter(|n| n.has_tag_name(name))
        .find_map(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn display(value: &str) -> Option<String> {
    let s = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty() && !s.contains("://") && !s.contains(['<', '>']))
        .then(|| s.chars().take(400).collect())
}

pub(super) fn allowed(url: &Url) -> bool {
    url.as_str().len() <= 8192 && http::allowed(url, false)
}

fn link(base: &Url, value: &str) -> Option<Url> {
    if value.trim().is_empty() {
        return None;
    }
    let mut url = base.join(value.trim()).ok()?;
    url.set_fragment(None);
    allowed(&url).then_some(url)
}

fn duration(s: &str) -> Option<i64> {
    let mut total = 0_i64;
    for (count, part) in s.split('.').next()?.split(':').enumerate() {
        let num = part.parse::<i64>().ok()?;
        if num < 0 || (count > 0 && num >= 60) || count >= 3 {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(num)?;
    }
    (1..=7 * 86_400).contains(&total).then(|| total * 1000)
}

fn enclosure(node: Node<'_, '_>, base: &Url) -> Option<(Url, &'static str)> {
    let source = if node.has_tag_name("enclosure") {
        node.attribute("url")?
    } else if node.has_tag_name("link") && node.attribute("rel") == Some("enclosure") {
        node.attribute("href")?
    } else {
        return None;
    };
    let url = link(base, source)?;
    let mime = node
        .attribute("type")
        .unwrap_or("")
        .split(';')
        .next()?
        .trim()
        .to_ascii_lowercase();
    let codec = match mime.as_str() {
        "audio/mpeg" | "audio/mp3" | "audio/x-mp3" => "MP3",
        "audio/x-m4a" | "audio/mp4" | "audio/m4a" | "audio/aac" | "audio/x-aac" => "AAC",
        "audio/flac" | "audio/x-flac" => "FLAC",
        "audio/ogg" | "application/ogg" => "Ogg",
        "" | "application/octet-stream" => {
            match url.path().rsplit('.').next()?.to_ascii_lowercase().as_str() {
                "mp3" => "MP3",
                "m4a" | "mp4" | "aac" => "AAC",
                "flac" => "FLAC",
                "ogg" => "Ogg",
                _ => return None,
            }
        }
        _ => return None,
    };
    Some((url, codec))
}

fn episode(node: Node<'_, '_>, base: &Url) -> Option<Episode> {
    let (url, codec) = node.children().find_map(|n| enclosure(n, base))?;
    let title = display(field(node, "title")?)?;
    let published = ["pubDate", "published", "updated"]
        .into_iter()
        .find_map(|tag| field(node, tag))
        .and_then(|date| {
            OffsetDateTime::parse(date, &Rfc2822)
                .or_else(|_| OffsetDateTime::parse(date, &Rfc3339))
                .ok()
        })
        .map(|t| t.unix_timestamp() * 1000);
    let guid = field(node, "guid")
        .or_else(|| field(node, "id"))
        .map_or_else(
            || ArtworkStore::hash(format!("{}|{title}|{published:?}", url.path()).as_bytes()),
            |id| ArtworkStore::hash(id.as_bytes()),
        );
    Some(Episode {
        guid,
        title,
        published,
        duration: field(node, "duration").and_then(duration),
        url: url.into(),
        codec,
    })
}

fn parse(xml: &str, base: &Url) -> ApiResult<Feed> {
    let opts = ParsingOptions {
        nodes_limit: 120_000,
        ..Default::default()
    };
    let doc = Document::parse_with_options(xml, opts)
        .map_err(|_| ApiError::Unprocessable("Enter a valid RSS or Atom podcast feed.".into()))?;
    let root = doc.root_element();
    let feed = if root.has_tag_name("feed") {
        root
    } else {
        root.children()
            .find(|n| n.has_tag_name("channel"))
            .ok_or_else(http::malformed)?
    };
    let title = field(feed, "title")
        .and_then(display)
        .unwrap_or_else(|| "Podcast".to_owned());
    let author = feed
        .children()
        .filter(|n| n.has_tag_name("author"))
        .find_map(|n| field(n, "name").or_else(|| n.text()).and_then(display));
    let cover = feed.children().find_map(|n| {
        let value = if n.has_tag_name("image") {
            n.attribute("href").or_else(|| field(n, "url"))
        } else if n.has_tag_name("logo") || n.has_tag_name("icon") {
            n.text()
        } else {
            None
        }?;
        link(base, value).map(String::from)
    });
    let mut seen = HashSet::new();
    let episodes: Vec<_> = feed
        .children()
        .filter(|n| n.has_tag_name("item") || n.has_tag_name("entry"))
        .filter_map(|n| episode(n, base))
        .filter(|ep| seen.insert(ep.guid.clone()))
        .take(500)
        .collect();
    if episodes.is_empty() {
        return Err(ApiError::Unprocessable(
            "No supported HTTPS audio episodes were found.".into(),
        ));
    }
    Ok(Feed {
        title,
        author,
        cover,
        episodes,
    })
}

pub(super) async fn fetch(client: &http::Http, url: &str) -> ApiResult<Feed> {
    let (data, base) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let mut response = client.open(url, false, None).await?;
        let mut data = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| http::unreachable())? {
            if data.len() + chunk.len() > 4 * 1024 * 1024 {
                return Err(ApiError::Provider("This podcast feed exceeds 4 MiB."));
            }
            data.extend_from_slice(&chunk);
        }
        Ok((data, response.url().clone()))
    })
    .await
    .map_err(|_| http::unreachable())??;
    tokio::task::spawn_blocking(move || {
        parse(
            std::str::from_utf8(&data).map_err(|_| http::malformed())?,
            &base,
        )
    })
    .await
    .map_err(|_| http::malformed())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atom_relative_link_duration_and_duplicates() {
        let url = Url::parse("https://example.com/pod/feed?token=private").unwrap();
        let data = parse(r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Show</title>
            <author><name>Host</name></author><logo>/art.jpg</logo>
            <entry><title>A &amp; B</title><link rel="enclosure" href="01.m4a"/><duration>1:03:02</duration>
            <id>1</id><updated>2025-01-01T00:00:00Z</updated></entry>
            <entry><title>Duplicate</title><id>1</id><link rel="enclosure" href="b.mp3"/></entry>
            <entry><title>Unsafe</title><link rel="enclosure" href="https://127.0.0.1/a.mp3"/></entry>
            </feed>"#,&url).unwrap();
        assert_eq!(data.author.as_deref(), Some("Host"));
        assert_eq!(data.cover.as_deref(), Some("https://example.com/art.jpg"));
        assert_eq!(data.episodes.len(), 1);
        let one = &data.episodes[0];
        assert_eq!(one.title, "A & B");
        assert_eq!(one.duration, Some(3_782_000));
        assert_eq!(one.published, Some(1_735_689_600_000));
        assert_eq!(one.url, "https://example.com/pod/01.m4a");
        assert_eq!(duration("0:70"), None);
        assert!(parse("<!DOCTYPE a [<!ENTITY x 'boom'>]><feed>&x;</feed>", &url).is_err());
    }
}

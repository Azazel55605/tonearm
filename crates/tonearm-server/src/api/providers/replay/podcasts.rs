//! ORF's podcast series are separate from the station schedule. Resolve
//! each GUID against the current episode before using an MP3 enclosure.
use super::{
    ApiResult, Browse, ItemKind, OffsetDateTime, PAGE, Provider, ProviderItem, ProviderPage,
    Providers, Value, document, http, invalid, numeric, page_offset, published, radio::ORF, text,
    timestamp, unavailable,
};
use crate::api::providers::valid_id;

fn stations() -> impl Iterator<Item = (&'static str, &'static str)> {
    ORF.iter()
        .copied()
        .chain([("orf", "ORF"), ("tv", "ORF TV")])
}

pub(super) fn collection(q: &Browse) -> bool {
    q.kind == "podcasts"
        || q.id
            .as_deref()
            .is_some_and(|s| s.starts_with("podcast-") || s.starts_with("podcasts-"))
}

fn cover(row: &Value) -> Option<String> {
    let versions = &row["image"]["versions"];
    ["id3art", "standard"]
        .iter()
        .find_map(|k| text(&versions[*k], "path").filter(|s| s.starts_with("https://")))
        .map(str::to_owned)
}

fn series(row: &Value) -> Option<ProviderItem> {
    if row["entity"] != "Podcast"
        || row["isOnline"] != true
        || row["isGeoProtected"] == true
        || row["episodeCount"] == 0
    {
        return None;
    }
    let id = row["id"].as_u64()?;
    let mut item = ProviderItem::new(
        Provider::Orf,
        ItemKind::Album,
        format!("podcast-{id}"),
        text(row, "title")?.into(),
    );
    item.artwork = cover(row);
    item.subtitle = stations()
        .find(|(code, _)| row["station"] == *code)
        .map(|(_, label)| format!("{label} · Podcast"));
    Some(item)
}

fn audio(row: &Value, now: OffsetDateTime) -> Option<&str> {
    if row["entity"] != "Episode"
        || row["isGeoProtected"] == true
        || !published(&row["published"], &row["expiry"], now)
    {
        return None;
    }
    row["enclosures"]
        .as_array()?
        .iter()
        .filter(|file| file["type"] == "audio/mpeg")
        .find_map(|file| text(file, "url").filter(|s| s.starts_with("https://")))
}

fn episode(row: &Value, show: &ProviderItem, now: OffsetDateTime) -> Option<ProviderItem> {
    audio(row, now)?;
    let key = format!("replay-pod-{}", text(row, "guid")?);
    if !valid_id(&key) {
        return None;
    }
    let mut item = ProviderItem::new(
        Provider::Orf,
        ItemKind::Track,
        key,
        text(row, "title")?.into(),
    );
    let date = timestamp(&row["published"])?.date();
    item.duration_ms = Some(row["duration"].as_u64().filter(|n| *n > 0)?);
    item.subtitle = Some(format!("{} · {date}", show.title));
    item.artwork = cover(row).or_else(|| show.artwork.clone());
    item.details.album = Some(show.title.clone());
    item.details.album_id = Some(show.id.clone());
    item.details.codec = Some("MP3".into());
    Some(item)
}

pub(super) fn search_hit(row: &Value, now: OffsetDateTime) -> Option<(ProviderItem, ProviderItem)> {
    let show = series(&row["podcast"])?;
    let item = episode(row, &show, now)?;
    Some((show, item))
}

pub(super) async fn browse(p: &Providers, q: &Browse) -> ApiResult<ProviderPage> {
    let base = format!("{}/radiothek/api/2.0", p.orf);
    let mut page = ProviderPage::default();
    match (q.kind.as_str(), q.id.as_deref(), q.cursor.as_deref()) {
        ("podcasts", None, None) => {
            page.items = stations()
                .map(|(code, name)| {
                    ProviderItem::new(
                        Provider::Orf,
                        ItemKind::Category,
                        format!("podcasts-{code}"),
                        name.into(),
                    )
                })
                .collect();
        }
        ("category", Some(key), None) => {
            let code = key
                .strip_prefix("podcasts-")
                .filter(|s| stations().any(|(code, _)| code == *s))
                .ok_or_else(invalid)?;
            let doc = document(p.http.api.get(format!("{base}/podcasts/{code}"))).await?;
            page.items = doc["payload"]
                .as_array()
                .ok_or_else(http::malformed)?
                .iter()
                .filter_map(series)
                .collect();
        }
        ("album", Some(key), cursor) => {
            let id = key
                .strip_prefix("podcast-")
                .filter(|s| numeric(s))
                .ok_or_else(invalid)?;
            let offset = page_offset(cursor)?;
            let doc = document(p.http.api.get(format!("{base}/podcast/{id}?episodes"))).await?;
            let row = &doc["payload"];
            let show = series(row)
                .filter(|s| s.id == key)
                .ok_or_else(unavailable)?;
            let now = OffsetDateTime::now_utc();
            // The upstream response is one document even for long-running shows.
            let mut episodes = row["episodes"]
                .as_array()
                .ok_or_else(unavailable)?
                .iter()
                .filter_map(|row| episode(row, &show, now))
                .skip(offset);
            page.items = episodes.by_ref().take(PAGE).collect();
            if episodes.next().is_some() {
                page.next = Some((offset + PAGE).to_string());
            }
        }
        _ => return Err(invalid()),
    }
    Ok(page)
}

pub(super) async fn resolve(p: &Providers, guid: &str) -> ApiResult<String> {
    if !valid_id(guid) {
        return Err(invalid());
    }
    let data = document(
        p.http
            .api
            .get(format!("{}/radiothek/api/2.0/episode/{guid}", p.orf)),
    )
    .await?;
    let row = &data["payload"];
    if row["guid"] != guid || series(&row["podcast"]).is_none() {
        return Err(unavailable());
    }
    audio(row, OffsetDateTime::now_utc())
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

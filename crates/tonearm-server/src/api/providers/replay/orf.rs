//! ORF's broadcast days can straddle midnight. The day endpoint supplies
//! Austrian airtime and separate, rights-edited sections in the detail view.
use super::{
    ApiResult, Browse, ItemKind, OffsetDateTime, Provider, ProviderItem, ProviderPage, Providers,
    Value, document, http, invalid, numeric, radio::ORF, restricted, text, timestamp, unavailable,
};
use time::{Date, Duration, UtcOffset};

fn station(code: &str) -> Option<&'static str> {
    ORF.iter().find(|(s, _)| *s == code).map(|(_, name)| *name)
}

fn days() -> impl Iterator<Item = (Date, String)> {
    let today = OffsetDateTime::now_utc().date();
    (0..=30).map(move |n| {
        let date = today - Duration::days(n);
        (date, date.to_string().replace('-', ""))
    })
}

fn offset(doc: &Value) -> Option<UtcOffset> {
    let seconds = i32::try_from(doc["timezoneOffset"].as_i64()? / -1000).ok()?;
    UtcOffset::from_whole_seconds(seconds).ok()
}

fn label(row: &Value, zone: Option<UtcOffset>) -> Option<String> {
    let station = station(text(row, "station")?)?;
    let time = timestamp(&row["niceTime"]).or_else(|| timestamp(&row["start"]))?;
    Some(if let Some(zone) = zone {
        let time = time.checked_to_offset(zone)?;
        format!(
            "{station} · {} · {:02}:{:02}",
            time.date(),
            time.hour(),
            time.minute()
        )
    } else {
        format!("{station} · {}", time.date())
    })
}

fn available(row: &Value, now: OffsetDateTime) -> bool {
    row["entity"] == "Broadcast"
        && row["state"] == "C"
        && row["isOnDemand"] == true
        && row["isGeoProtected"] == false
        && timestamp(&row["end"]).is_some_and(|end| end <= now)
        && timestamp(&row["expiry"]).is_some_and(|end| now < end)
}

fn artwork(row: &Value) -> Option<String> {
    row["images"]
        .as_array()?
        .iter()
        .flat_map(|image| image["versions"].as_array().into_iter().flatten())
        .filter_map(|v| Some((v["width"].as_u64()?.abs_diff(600), text(v, "path")?)))
        .filter(|(_, s)| s.starts_with("https://"))
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, url)| url.to_owned())
}

fn programme(row: &Value, zone: Option<UtcOffset>, now: OffsetDateTime) -> Option<ProviderItem> {
    if !available(row, now) {
        return None;
    }
    let code = text(row, "station")?;
    let id = row["id"].as_u64()?;
    let mut item = ProviderItem::new(
        Provider::Orf,
        ItemKind::Album,
        format!("show-{code}-{id}"),
        text(row, "title")?.into(),
    );
    item.subtitle = Some(label(row, zone)?);
    item.artwork = artwork(row);
    Some(item)
}

pub(super) async fn search(p: &Providers, q: &str) -> ApiResult<Vec<ProviderItem>> {
    let request = p
        .http
        .api
        .get(format!("{}/radiothek/api/2.0/search/", p.orf))
        .query(&[
            ("q", q),
            ("entity", "Broadcast"),
            ("entity", "Podcast"),
            ("limit", "30"),
        ]);
    let data = document(request).await?;
    let now = OffsetDateTime::now_utc();
    let zone = offset(&data);
    let mut items = Vec::new();
    for hit in data["payload"].as_array().ok_or_else(http::malformed)? {
        let row = &hit["data"];
        if let Some(item) = programme(row, zone, now) {
            items.push(item);
        } else if let Some((show, episode)) = super::podcasts::search_hit(row, now) {
            if !items.iter().any(|i| i.id == show.id) {
                items.push(show);
            }
            items.push(episode);
        }
    }
    Ok(items)
}

pub(super) async fn browse(p: &Providers, q: &Browse) -> ApiResult<ProviderPage> {
    if q.cursor.is_some() {
        return Err(invalid());
    }
    let items = match (q.kind.as_str(), q.id.as_deref()) {
        ("replay", None) => ORF
            .iter()
            .map(|(code, name)| {
                ProviderItem::new(
                    Provider::Orf,
                    ItemKind::Category,
                    format!("shows-{code}"),
                    (*name).into(),
                )
            })
            .collect(),
        ("category", Some(id)) if id.starts_with("shows-") => {
            let code = &id["shows-".len()..];
            let name = station(code).ok_or_else(invalid)?;
            days()
                .map(|(day, key)| {
                    let mut item = ProviderItem::new(
                        Provider::Orf,
                        ItemKind::Category,
                        format!("day-{code}-{key}"),
                        format!("{} · {day}", day.weekday()),
                    );
                    item.subtitle = Some(name.into());
                    item
                })
                .collect()
        }
        ("category", Some(id)) => {
            let (code, key) = id
                .strip_prefix("day-")
                .and_then(|s| s.split_once('-'))
                .ok_or_else(invalid)?;
            if station(code).is_none() || !days().any(|(_, k)| k == key) {
                return Err(invalid());
            }
            let data = document(
                p.http
                    .api
                    .get(format!("{}/{code}/api/json/5.0/broadcasts/{key}", p.orf)),
            )
            .await?;
            let now = OffsetDateTime::now_utc();
            let zone = offset(&data);
            data["payload"]
                .as_array()
                .ok_or_else(http::malformed)?
                .iter()
                .filter(|row| row["station"] == code)
                .filter_map(|row| programme(row, zone, now))
                .collect()
        }
        ("album", Some(id)) => {
            let key = id.strip_prefix("show-").ok_or_else(invalid)?;
            parts(p, key)
                .await?
                .into_iter()
                .map(|(item, _)| item)
                .collect()
        }
        _ => return Err(invalid()),
    };
    Ok(ProviderPage { items, next: None })
}

// Only expand optional parameters on the published progressive URL. Never
// reconstruct a continuous recording from loopStreamId or uriTemplates.
fn progressive(stream: &Value) -> Option<String> {
    let template = text(&stream["urls"], "progressive")?;
    let raw = template.split_once("{&").map_or(template, |(url, _)| url);
    let mut url = url::Url::parse(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    if template.contains("{&shoutcast}") {
        url.query_pairs_mut().append_pair("shoutcast", "0");
    }
    Some(url.into())
}

async fn parts(p: &Providers, key: &str) -> ApiResult<Vec<(ProviderItem, String)>> {
    let (code, id) = key.split_once('-').ok_or_else(invalid)?;
    if station(code).is_none() || !numeric(id) {
        return Err(invalid());
    }
    let data = document(
        p.http
            .api
            .get(format!("{}/{code}/api/json/5.0/broadcast/{id}", p.orf)),
    )
    .await?;
    let row = &data["payload"];
    if row["station"] != code || row["id"].as_u64() != id.parse().ok() {
        return Err(unavailable());
    }
    if row["isGeoProtected"] == true {
        return Err(restricted());
    }
    let show = programme(row, offset(&data), OffsetDateTime::now_utc()).ok_or_else(unavailable)?;
    let streams = row["streams"]
        .as_array()
        .filter(|s| !s.is_empty())
        .ok_or_else(unavailable)?;
    let mut items = Vec::new();
    for (i, stream) in streams.iter().enumerate() {
        let url = progressive(stream).ok_or_else(unavailable)?;
        let duration = stream["duration"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or_else(unavailable)?;
        // A removed section must not silently shift an old favourite to the next part.
        let start = timestamp(&stream["start"])
            .ok_or_else(unavailable)?
            .unix_timestamp_nanos()
            / 1_000_000;
        let number = i + 1;
        let title = if streams.len() > 1 {
            format!("{} · {number}/{}", show.title, streams.len())
        } else {
            show.title.clone()
        };
        let mut item = ProviderItem::new(
            Provider::Orf,
            ItemKind::Track,
            format!("replay-{key}-{start}"),
            title,
        );
        item.subtitle.clone_from(&show.subtitle);
        item.artwork.clone_from(&show.artwork);
        item.duration_ms = Some(duration);
        item.details.album = Some(show.title.clone());
        item.details.album_id = Some(show.id.clone());
        item.details.number = i64::try_from(number).ok();
        item.details.codec = Some("MP3".into());
        items.push((item, url));
    }
    Ok(items)
}

pub(super) async fn resolve(p: &Providers, key: &str) -> ApiResult<String> {
    let (show, _) = key
        .rsplit_once('-')
        .filter(|(_, s)| numeric(s))
        .ok_or_else(invalid)?;
    let expected = format!("replay-{key}");
    parts(p, show)
        .await?
        .into_iter()
        .find(|(item, _)| item.id == expected)
        .map(|(_, url)| url)
        .ok_or_else(unavailable)
}

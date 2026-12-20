//! ARD Sounds exposes publication services, programme series and episodes.
//! Only use the episode's streaming links, never a download link or a feed.
use super::{
    ApiResult, Browse, ItemKind, OffsetDateTime, PAGE, Provider, ProviderItem, ProviderPage,
    Providers, Value, document, http, invalid, numeric, page_offset, published, text, timestamp,
    unavailable,
};

fn id(row: &Value) -> Option<&str> {
    text(row, "id").filter(|s| numeric(s))
}

fn artwork(row: &Value) -> Option<String> {
    let image = &row["image"];
    text(image, "url1X1")
        .or_else(|| text(image, "url"))
        .filter(|s| s.starts_with("https://"))
        .map(|s| s.replace("{width}", "600"))
}

fn nodes<'a>(parent: &'a Value, key: &str) -> Option<&'a Vec<Value>> {
    parent[key]["nodes"].as_array()
}

fn container(row: &Value, kind: ItemKind, prefix: &str) -> Option<ProviderItem> {
    let mut item = ProviderItem::new(
        Provider::Ard,
        kind,
        format!("{prefix}-{}", id(row)?),
        text(row, "title")?.into(),
    );
    item.artwork = artwork(row);
    Some(item)
}

fn series(row: &Value) -> Option<ProviderItem> {
    if row["numberOfElements"] == 0 {
        return None;
    }
    let mut item = container(row, ItemKind::Album, "show")?;
    item.subtitle = text(&row["publicationService"], "title").map(str::to_owned);
    Some(item)
}

fn audio(row: &Value, now: OffsetDateTime) -> Option<&str> {
    if !published(
        &row["publicationStartDateAndTime"],
        &row["publicationEndDateAndTime"],
        now,
    ) {
        return None;
    }
    row["audios"]
        .as_array()?
        .iter()
        .filter_map(|a| text(a, "url"))
        .find(|s| {
            url::Url::parse(s).is_ok_and(|url| {
                url.scheme() == "https" && url.path().to_ascii_lowercase().ends_with(".mp3")
            })
        })
}

fn episode(row: &Value, now: OffsetDateTime) -> Option<ProviderItem> {
    audio(row, now)?;
    let mut item = container(row, ItemKind::Track, "replay")?;
    let show = &row["programSet"];
    let title = text(show, "title")?;
    let date = timestamp(&row["publicationStartDateAndTime"])?.date();
    item.duration_ms = Some(
        row["duration"]
            .as_u64()
            .filter(|n| *n > 0)?
            .checked_mul(1000)?,
    );
    item.subtitle = Some(format!("{title} · {date}"));
    item.artwork = item.artwork.or_else(|| artwork(show));
    item.details.album = Some(title.to_owned());
    item.details.album_id = id(show).map(|id| format!("show-{id}"));
    item.details.codec = Some("MP3".into());
    Some(item)
}

pub(super) async fn search(p: &Providers, q: &str) -> ApiResult<Vec<ProviderItem>> {
    let request = p
        .http
        .api
        .get(format!("{}/search", p.ard))
        .query(&[("query", q), ("limit", "12")]);
    let data = document(request).await?;
    let result = &data["data"]["search"];
    // ARD may report unrelated errors on the editorial fields.
    let shows = nodes(result, "programSets");
    let episodes = nodes(result, "items");
    if shows.is_none() && episodes.is_none() {
        return Err(http::malformed());
    }
    let now = OffsetDateTime::now_utc();
    Ok(shows
        .into_iter()
        .flatten()
        .filter_map(series)
        .chain(
            episodes
                .into_iter()
                .flatten()
                .filter_map(|r| episode(r, now)),
        )
        .collect())
}

pub(super) async fn browse(p: &Providers, q: &Browse) -> ApiResult<ProviderPage> {
    let mut page = ProviderPage::default();
    match (q.kind.as_str(), q.id.as_deref(), q.cursor.as_deref()) {
        ("programmes", None, None) => {
            let data = document(p.http.api.get(format!("{}/organizations", p.ard))).await?;
            for org in nodes(&data["data"], "organizations").ok_or_else(http::malformed)? {
                for service in nodes(org, "publicationServices").into_iter().flatten() {
                    if nodes(service, "programSets").is_none_or(Vec::is_empty) {
                        continue;
                    }
                    if let Some(mut item) = container(service, ItemKind::Category, "shows") {
                        item.subtitle = text(org, "name").map(str::to_owned);
                        page.items.push(item);
                    }
                }
            }
        }
        ("category", Some(key), None) => {
            let code = key
                .strip_prefix("shows-")
                .filter(|s| numeric(s))
                .ok_or_else(invalid)?;
            let data = document(
                p.http
                    .api
                    .get(format!("{}/publicationservices/{code}", p.ard)),
            )
            .await?;
            let service = &data["data"]["publicationService"];
            if id(service) != Some(code) {
                return Err(unavailable());
            }
            page.items = nodes(service, "programSets")
                .ok_or_else(http::malformed)?
                .iter()
                .filter_map(series)
                .collect();
        }
        ("album", Some(key), cursor) => {
            let code = key
                .strip_prefix("show-")
                .filter(|s| numeric(s))
                .ok_or_else(invalid)?;
            let offset = page_offset(cursor)?;
            let request = p
                .http
                .api
                .get(format!("{}/programsets/{code}", p.ard))
                .query(&[("offset", offset), ("limit", PAGE)]);
            let data = document(request).await?;
            let show = &data["data"]["programSet"];
            if id(show) != Some(code) {
                return Err(unavailable());
            }
            let rows = nodes(show, "items").ok_or_else(http::malformed)?;
            // Count all upstream entries for the next page, including hidden ones.
            let next = offset + rows.len();
            if rows.len() == PAGE
                && show["numberOfElements"]
                    .as_u64()
                    .is_none_or(|n| n > next as u64)
            {
                page.next = Some(next.to_string());
            }
            let now = OffsetDateTime::now_utc();
            page.items = rows.iter().filter_map(|row| episode(row, now)).collect();
        }
        _ => return Err(invalid()),
    }
    Ok(page)
}

pub(super) async fn resolve(p: &Providers, key: &str) -> ApiResult<String> {
    if !numeric(key) {
        return Err(invalid());
    }
    let data = document(p.http.api.get(format!("{}/items/{key}", p.ard))).await?;
    let row = &data["data"]["item"];
    if id(row) != Some(key) {
        return Err(unavailable());
    }
    audio(row, OffsetDateTime::now_utc())
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

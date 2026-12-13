//! Read the JSON:API relationship order, including repeated playlist entries.
//! Never follow a server-supplied link. Only the opaque next cursor is used.
use serde_json::Value;
use std::collections::HashMap;

use super::super::{Browse, ItemKind, Provider, ProviderItem, ProviderPage, invalid, valid_id};
use super::{Access, Reply, get, http};
use crate::{AppState, error::ApiResult};

pub(in crate::api::providers) async fn search(
    s: &AppState,
    user: i64,
    q: &str,
) -> ApiResult<ProviderPage> {
    let include = "tracks.artists,tracks.albums.coverArt,albums.coverArt,artists.profileArt,playlists.coverArt";
    let reply = get(
        s,
        user,
        Access::Catalog,
        "searchResults",
        &[("filter[query]", q), ("include", include)],
    )
    .await?;
    page(&reply, true)
}

pub(in crate::api::providers) async fn browse(
    s: &AppState,
    user: i64,
    query: &Browse,
) -> ApiResult<ProviderPage> {
    let tracks = "items.artists,items.albums.coverArt";
    let (path, includes, access) = match (query.kind.as_str(), query.id.as_deref()) {
        ("tracks", None) => (
            "userCollectionTracks/me/relationships/items".into(),
            tracks,
            Access::Collection,
        ),
        ("albums", None) => (
            "userCollectionAlbums/me/relationships/items".into(),
            "items.artists,items.coverArt",
            Access::Collection,
        ),
        ("artists", None) => (
            "userCollectionArtists/me/relationships/items".into(),
            "items.profileArt",
            Access::Collection,
        ),
        ("playlists", None) => (
            "userCollectionPlaylists/me/relationships/items".into(),
            "items.coverArt",
            Access::Collection,
        ),
        ("album", Some(id)) => (
            format!("albums/{id}/relationships/items"),
            tracks,
            Access::Catalog,
        ),
        ("playlist", Some(id)) => (
            format!("playlists/{id}/relationships/items"),
            tracks,
            Access::Catalog,
        ),
        ("artist", Some(id)) => (
            format!("artists/{id}/relationships/albums"),
            "albums.artists,albums.coverArt",
            Access::Catalog,
        ),
        _ => return Err(invalid()),
    };
    let mut params = vec![("include", includes)];
    if let Some(cursor) = &query.cursor {
        params.push(("page[cursor]", cursor));
    }
    let reply = get(s, user, access, &path, &params).await?;
    page(&reply, false)
}

fn duration_ms(duration: &str) -> Option<u64> {
    let mut rest = duration.strip_prefix("PT")?;
    let mut millis = 0_u64;
    for (unit, factor) in [('H', 3_600_000), ('M', 60_000), ('S', 1_000)] {
        if let Some((number, tail)) = rest.split_once(unit) {
            let (whole, frac) = number.split_once('.').unwrap_or((number, ""));
            millis = millis.checked_add(whole.parse::<u64>().ok()?.checked_mul(factor)?)?;
            if !frac.is_empty() && unit == 'S' {
                let ms = format!("{frac:0<3}");
                millis = millis.checked_add(ms.get(..3)?.parse().ok()?)?;
            }
            rest = tail;
        }
    }
    (rest.is_empty() && millis > 0).then_some(millis)
}

fn key(row: &Value) -> Option<(&str, &str)> {
    Some((row["type"].as_str()?, row["id"].as_str()?))
}
struct Index<'a>(HashMap<(&'a str, &'a str), &'a Value>);

impl<'a> Index<'a> {
    fn resolve(&self, row: &'a Value) -> Option<&'a Value> {
        if row["attributes"].is_object() {
            return Some(row);
        }
        self.0.get(&key(row)?).copied()
    }
    fn related(&self, row: &'a Value, rel: &str) -> Vec<&'a Value> {
        let data = &row["relationships"][rel]["data"];
        if let Some(rows) = data.as_array() {
            rows.iter().filter_map(|v| self.resolve(v)).collect()
        } else {
            self.resolve(data).into_iter().collect()
        }
    }

    fn artwork(&self, row: &'a Value) -> Option<String> {
        let parent = self.related(row, "albums").first().copied().unwrap_or(row);
        let art = self.related(
            parent,
            if parent["type"] == "artists" {
                "profileArt"
            } else {
                "coverArt"
            },
        );
        art.first()?["attributes"]["files"]
            .as_array()?
            .iter()
            .filter_map(|f| {
                Some((
                    f["meta"]["width"].as_u64().unwrap_or_default(),
                    f["href"].as_str()?,
                ))
            })
            .filter(|(_, href)| href.starts_with("https://resources.tidal.com/"))
            .min_by_key(|(width, _)| width.abs_diff(320))
            .map(|(_, href)| href.to_owned())
    }

    fn item(&self, row: &'a Value, personal: bool) -> Option<ProviderItem> {
        let (ty, id) = key(row)?;
        if !valid_id(id) {
            return None;
        }
        let kind = match ty {
            "tracks" => ItemKind::Track,
            "albums" => ItemKind::Album,
            "artists" => ItemKind::Artist,
            "playlists" => ItemKind::Playlist,
            _ => return None,
        };
        let attrs = &row["attributes"];
        let name = attrs["title"].as_str().or_else(|| attrs["name"].as_str())?;
        let mut item = ProviderItem::new(Provider::Tidal, kind, id.to_owned(), name.to_owned());
        let artists = self
            .related(row, "artists")
            .iter()
            .filter_map(|v| v["attributes"]["name"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        item.subtitle = (!artists.is_empty()).then_some(artists);
        item.artwork = self.artwork(row);
        item.duration_ms = attrs["duration"].as_str().and_then(duration_ms);
        if !personal
            || attrs["availability"]
                .as_array()
                .is_some_and(|options| !options.iter().any(|o| o == "STREAM"))
        {
            item.stream = None;
        }
        Some(item)
    }
}

fn page(reply: &Reply, search: bool) -> ApiResult<ProviderPage> {
    let data = &reply.data;
    let lookup = Index(
        data["included"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| Some((key(v)?, v)))
            .collect(),
    );
    let rows = data["data"].as_array().ok_or_else(http::malformed)?;
    let resources = if search {
        rows.iter()
            .flat_map(|v| {
                ["tracks", "albums", "artists", "playlists"].map(|rel| lookup.related(v, rel))
            })
            .flatten()
            .collect()
    } else {
        rows.iter()
            .filter_map(|v| lookup.resolve(v))
            .collect::<Vec<_>>()
    };
    let items = resources
        .iter()
        .filter_map(|r| lookup.item(r, reply.personal))
        .collect();
    let next = data["links"]["next"]
        .as_str()
        .and_then(|link| link.split_once('?'))
        .and_then(|(_, q)| {
            url::form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "page[cursor]")
        })
        .map(|(_, c)| c.into_owned())
        .filter(|c| !search && c.len() <= 2048 && !c.is_empty());
    Ok(ProviderPage { items, next })
}

//! Music-map previews and conservative, opt-in placement. These lookups
//! never modify the shared People identity or the files in the library.
mod jobs;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::{
    Enrichment,
    people::{artist, field},
    same,
};
use crate::error::{ApiError, ApiResult};
pub(crate) use jobs::{OriginAction, OriginStatus};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify};
use tonearm_library::tags::valid_id;
use utoipa::ToSchema;

#[derive(Default)]
pub(super) struct Origins {
    wake: Notify,
    // Short lived and bounded. Artist searches often include the full
    // begin-area, and many artists share a single GeoNames entry.
    cache: Mutex<HashMap<String, (Instant, Value)>>,
}

impl Origins {
    pub(super) async fn clear(&self) {
        self.cache.lock().await.clear();
        self.wake.notify_one();
    }

    async fn cached(&self, key: &str) -> Option<Value> {
        self.cache
            .lock()
            .await
            .get(key)
            .filter(|(at, _)| at.elapsed() < Duration::from_hours(6))
            .map(|(_, value)| value.clone())
    }

    async fn remember(&self, key: String, data: &Value) {
        let mut cache = self.cache.lock().await;
        if cache.len() >= 512
            && let Some(old) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&old);
        }
        cache.insert(key, (Instant::now(), data.clone()));
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct OriginLookup {
    artist_id: i64,
    online: bool,
    #[serde(rename = "musicBrainzId")]
    music_brainz_id: Option<String>,
    place: Option<String>,
}

#[derive(sqlx::FromRow)]
struct LocalArtist {
    name: String,
    mbid: Option<String>,
}

#[derive(Clone, Debug)]
struct Resolution {
    places: Vec<Value>,
    // Only an unambiguous begin area can be used without a review.
    certain: bool,
    warning: Option<&'static str>,
}

fn place(v: &Value) -> Option<Value> {
    let lat = v["latitude"].as_f64()?;
    let lon = v["longitude"].as_f64()?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    Some(
        json!({"name":field(v,"name")?,"latitude":lat,"longitude":lon,
        "admin1":field(v,"admin1"),"country":field(v,"country"),"countryCode":field(v,"country_code"),
        "id":v["id"].as_u64()}),
    )
}

// Never fetch a URL supplied by an upstream. Only carry a numeric ID
// through to the fixed Open-Meteo endpoint.
fn geonames_id(rel: &Value) -> Option<u64> {
    if rel["type"] != "geonames" || rel["ended"] == true {
        return None;
    }
    let url = reqwest::Url::parse(field(&rel["url"], "resource")?).ok()?;
    if !matches!(
        url.host_str()?,
        "sws.geonames.org" | "www.geonames.org" | "geonames.org"
    ) {
        return None;
    }
    url.path_segments()?.next()?.parse().ok()
}

fn label(p: &Value) -> String {
    let mut parts = Vec::new();
    for key in ["name", "admin1", "country"] {
        if let Some(s) = field(p, key)
            && !parts.contains(&s)
        {
            parts.push(s);
        }
    }
    parts.join(", ")
}

fn exact_candidate(search: &Value, name: &str) -> Option<Value> {
    let hits = search["artists"].as_array()?;
    // A truncated list may be hiding a namesake.
    if search["count"].as_u64()? != hits.len() as u64 {
        return None;
    }
    let mut exact = hits
        .iter()
        .filter(|a| field(a, "name").is_some_and(|n| same(n, name)));
    let chosen = exact.next()?;
    if exact.next().is_some() || chosen["score"] != 100 {
        return None;
    }
    Some(chosen.clone())
}

impl Enrichment {
    async fn origins_enabled(&self) -> ApiResult<()> {
        if !self.settings().await?.music_brainz {
            return Err(ApiError::BadRequest(
                "Enable MusicBrainz under Online metadata first.".into(),
            ));
        }
        Ok(())
    }

    async fn origin_search(&self, name: &str) -> ApiResult<Value> {
        let key = format!("search/{name}");
        if let Some(hit) = self.origins.cached(&key).await {
            return Ok(hit);
        }
        let query = format!("artist:\"{}\"", super::musicbrainz::phrase(name));
        let v = self
            .sources
            .music
            .json::<Value>(
                "/artist",
                &[("query", &query), ("fmt", "json"), ("limit", "10")],
            )
            .await?
            .unwrap_or_else(|| json!({"artists":[],"count":0}));
        let artists = v["artists"]
            .as_array()
            .ok_or(ApiError::Provider("Invalid MusicBrainz search results."))?;
        let mut compact = Vec::new();
        for a in artists.iter().take(10) {
            if let Some(mut item) = artist(a) {
                if item["beginArea"].is_string() {
                    self.origins
                        .remember(
                            format!("artist/{}", item["id"].as_str().unwrap_or_default()),
                            &item,
                        )
                        .await;
                }
                item["score"] = a["score"].clone();
                compact.push(item);
            }
        }
        let result = json!({"artists":compact,"count":v["count"]});
        self.origins.remember(key, &result).await;
        Ok(result)
    }

    async fn origin_artist(&self, id: &str) -> ApiResult<Value> {
        if !valid_id(id) {
            return Err(ApiError::BadRequest(
                "Enter a MusicBrainz artist ID.".into(),
            ));
        }
        let id = id.to_ascii_lowercase();
        let key = format!("artist/{id}");
        if let Some(hit) = self.origins.cached(&key).await {
            return Ok(hit);
        }
        // Reuse a reviewed profile across restarts without making another
        // artist request, including while MusicBrainz is throttled.
        if let Some(sqlx::types::Json(hit)) = sqlx::query_scalar::<_, sqlx::types::Json<Value>>(
            "SELECT json_remove(profile,'$.relationships','$.links') FROM person_matches
             WHERE profile->>'$.id'=? AND status IN ('selected','tagged')
               AND profile->>'$.beginArea' IS NOT NULL LIMIT 1",
        )
        .bind(&id)
        .fetch_optional(&self.db)
        .await?
        {
            self.origins.remember(key, &hit).await;
            return Ok(hit);
        }
        // Origin placement needs the small artist record, not all of
        // their collaborators, aliases and website relationships.
        let raw = self
            .sources
            .music
            .json::<Value>(&format!("/artist/{id}"), &[("fmt", "json")])
            .await?
            .ok_or(ApiError::NotFound("MusicBrainz artist"))?;
        let result = artist(&raw)
            .filter(|a| a["id"] == id)
            .ok_or(ApiError::Provider(
                "MusicBrainz returned a different artist.",
            ))?;
        self.origins.remember(key, &result).await;
        Ok(result)
    }

    async fn place_search(&self, term: &str) -> ApiResult<Vec<Value>> {
        let q = term.trim();
        if !(2..=128).contains(&q.chars().count()) || q.chars().any(char::is_control) {
            return Err(ApiError::BadRequest(
                "Enter a place name of 2–128 characters.".into(),
            ));
        }
        let key = format!("place/{q}");
        if let Some(Value::Array(hits)) = self.origins.cached(&key).await {
            return Ok(hits);
        }
        self.origins_enabled().await?;
        let raw = self
            .sources
            .places
            .json::<Value>("/search", &[("name", q), ("count", "20")])
            .await?
            .unwrap_or_default();
        let places: Vec<_> = raw["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(place)
            .take(20)
            .collect();
        self.origins.remember(key, &json!(places)).await;
        Ok(places)
    }

    async fn area_ids(&self, id: &str) -> ApiResult<Vec<u64>> {
        let key = format!("area/{id}");
        if let Some(Value::Array(ids)) = self.origins.cached(&key).await {
            return Ok(ids.iter().filter_map(Value::as_u64).collect());
        }
        self.origins_enabled().await?;
        let area = self
            .sources
            .music
            .json::<Value>(
                &format!("/area/{id}"),
                &[("fmt", "json"), ("inc", "url-rels")],
            )
            .await?
            .unwrap_or_default();
        if area["id"] != id {
            return Ok(vec![]);
        }
        let ids: Vec<_> = area["relations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(geonames_id)
            .collect();
        self.origins.remember(key, &json!(ids)).await;
        Ok(ids)
    }

    async fn linked_place(&self, id: &str, hits: &mut Vec<Value>) -> ApiResult<bool> {
        let ids = self.area_ids(id).await?;
        if let Some(index) = hits
            .iter()
            .position(|v| v["id"].as_u64().is_some_and(|n| ids.contains(&n)))
        {
            hits.swap(0, index);
            return Ok(true);
        }
        let [id] = ids.as_slice() else {
            return Ok(false);
        };
        let key = format!("geo/{id}");
        let found = if let Some(hit) = self.origins.cached(&key).await {
            hit
        } else {
            self.origins_enabled().await?;
            let raw = self
                .sources
                .places
                .json::<Value>("/get", &[("id", &id.to_string())])
                .await?
                .unwrap_or_default();
            let Some(hit) = place(&raw).filter(|hit| hit["id"] == *id) else {
                return Ok(false);
            };
            self.origins.remember(key, &hit).await;
            hit
        };
        hits.insert(0, found);
        Ok(true)
    }

    async fn resolve_place(&self, profile: &Value, manual: bool) -> ApiResult<Resolution> {
        let begin = field(profile, "beginArea");
        let mut result = Resolution {
            places: vec![],
            certain: false,
            warning: None,
        };
        // A current base is useful for a *manual* draft, never for a job.
        let Some(q) = begin.or_else(|| manual.then(|| field(profile, "area")).flatten()) else {
            return Ok(result);
        };
        let mut hits = self.place_search(q).await?;
        let country = field(profile, "country");
        let country_match = |p: &Value| country.is_some() && field(p, "countryCode") == country;
        let exact = |p: &Value| field(p, "name").is_some_and(|v| same(q, v));
        hits.sort_by_key(|p| (!exact(p), !country_match(p)));
        let unique =
            hits.first().is_some_and(exact) && !hits.get(1).is_some_and(exact) && hits.len() < 20;
        if begin.is_some() {
            result.certain = unique && (country.is_none() || country_match(&hits[0]));
            if !result.certain
                && let Some(id) = field(profile, "beginAreaId").filter(|id| valid_id(id))
            {
                match self.linked_place(id, &mut hits).await {
                    Ok(found) => result.certain = found,
                    // Verification is optional for the form. Preserve the
                    // geocoder results even when MusicBrainz is throttled.
                    Err(ApiError::Provider(message)) if manual => result.warning = Some(message),
                    Err(e) => return Err(e),
                }
            }
        }
        result.places = hits;
        Ok(result)
    }

    /// Preview only. Preserve the selected identity even if the second
    /// service fails, so a manual place search can finish the job.
    pub(crate) async fn lookup_origin(&self, input: OriginLookup) -> ApiResult<Value> {
        if !input.online {
            return Err(ApiError::BadRequest(
                "Allow online place lookup first.".into(),
            ));
        }
        self.origins_enabled().await?;
        let local: LocalArtist = sqlx::query_as(
            "SELECT name,mbid FROM origin_artists WHERE id=? AND mbid IS NOT 'ignored'",
        )
        .bind(input.artist_id)
        .fetch_optional(&self.db)
        .await?
        .ok_or(ApiError::NotFound("artist"))?;
        if let Some(q) = input.place {
            return Ok(
                json!({"candidates":[],"selected":null,"places":self.place_search(&q).await?}),
            );
        }
        let selected = if let Some(id) = input
            .music_brainz_id
            .or_else(|| local.mbid.clone().filter(|id| valid_id(id)))
        {
            self.origin_artist(&id).await?
        } else {
            let hits = self.origin_search(&local.name).await?;
            let exact = exact_candidate(&hits, &local.name)
                .filter(|_| local.mbid.is_none() && hits["count"] == 1);
            let Some(hit) = exact else {
                return Ok(json!({"candidates":hits["artists"],"selected":null,"places":[]}));
            };
            self.origin_artist(hit["id"].as_str().unwrap_or_default())
                .await?
        };
        match self.resolve_place(&selected, true).await {
            Ok(res) => Ok(
                json!({"candidates":[],"selected":selected,"places":res.places,"certain":res.certain,"warning":res.warning}),
            ),
            Err(e @ (ApiError::Provider(_) | ApiError::BadRequest(_))) => {
                Ok(json!({"candidates":[],"selected":selected,"places":[],"warning":e.to_string()}))
            }
            Err(e) => Err(e),
        }
    }
}

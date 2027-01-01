//! Shared, administrator-reviewed identities. A matching name is never enough to
//! attach a MusicBrainz profile, even if a search returns only one result.
use super::Enrichment;
use crate::{
    db::now,
    error::{ApiError, ApiResult},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::types::Json;
use tonearm_library::{materials::valid_key, tags::valid_id};
use utoipa::ToSchema;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Decision {
    Lookup,
    Select {
        #[serde(rename = "artistId")]
        artist_id: String,
    },
    Ignore,
    Reset,
}

fn field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 512)
}

fn artist(v: &Value) -> Option<Value> {
    let id = field(v, "id").filter(|s| valid_id(s))?;
    Some(
        json!({"id":id,"name":field(v,"name")?,"type":field(v,"type"),"country":field(v,"country"),
        "beginArea":field(&v["begin-area"],"name").or_else(|| field(&v["begin_area"],"name")),
        "area":field(&v["area"],"name"),"disambiguation":field(v,"disambiguation"),
        "begin":field(&v["life-span"],"begin"),"end":field(&v["life-span"],"end"),
        "sourceUrl":format!("https://musicbrainz.org/artist/{id}")}),
    )
}

fn profile(v: &Value, id: &str) -> ApiResult<Value> {
    let mut profile = artist(v)
        .filter(|p| p["id"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(id)))
        .ok_or(ApiError::Provider(
            "MusicBrainz returned a different artist.",
        ))?;
    let mut relationships = vec![];
    let mut links = vec![];
    for rel in v["relations"].as_array().into_iter().flatten() {
        let Some(kind) = field(rel, "type") else {
            continue;
        };
        if let Some(other) = artist(&rel["artist"])
            && relationships.len() < 100
        {
            relationships.push(json!({"type":kind,"artist":other,"direction":field(rel,"direction"),
                "begin":field(rel,"begin"),"end":field(rel,"end"),
                "attributes":rel["attributes"].as_array().into_iter().flatten().filter_map(Value::as_str).take(16).collect::<Vec<_>>()}));
        }
        if links.len() < 20
            && let Some(raw) = field(&rel["url"], "resource")
            && let Ok(url) = reqwest::Url::parse(raw)
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some()
        {
            links.push(json!({"type":kind,"url":url.as_str()}));
        }
    }
    profile["relationships"] = json!(relationships);
    profile["links"] = json!(links);
    Ok(profile)
}

#[derive(sqlx::FromRow)]
struct LocalPerson {
    name: String,
    mbid: Option<String>,
}

impl Enrichment {
    async fn credit(&self, person: &str) -> ApiResult<LocalPerson> {
        if !valid_key(person) {
            return Err(ApiError::NotFound("person"));
        }
        sqlx::query_as(
            "SELECT name,mbid FROM contributors WHERE person=? ORDER BY track_id LIMIT 1",
        )
        .bind(person)
        .fetch_optional(&self.db)
        .await?
        .ok_or(ApiError::NotFound("person"))
    }

    pub(crate) async fn person(&self, id: &str, admin: bool) -> ApiResult<Value> {
        let c = self.credit(id).await?;
        let stored = sqlx::query_scalar::<_, Json<Value>>(
            "SELECT json_object('status',status,'profile',json(profile),'candidates',json(candidates),'updatedAt',updated)
             FROM person_matches WHERE person=?",
        )
        .bind(id)
        .fetch_optional(&self.db)
        .await?;
        let mut v = stored.map_or_else(
            || json!({"status":"local","profile":null,"candidates":[],"updatedAt":null}),
            |j| j.0,
        );
        v["id"] = json!(id);
        v["name"] = json!(c.name);
        v["musicBrainzId"] = json!(c.mbid);
        if admin {
            v["enabled"] = json!(self.settings().await?.music_brainz);
        } else if let Some(obj) = v.as_object_mut() {
            obj.remove("candidates");
        }
        Ok(v)
    }

    async fn lookup_person(&self, id: &str) -> ApiResult<Value> {
        if !valid_id(id) {
            return Err(ApiError::BadRequest(
                "Enter a MusicBrainz artist ID.".into(),
            ));
        }
        let artist = self
            .sources
            .music
            .json::<Value>(
                &format!("/artist/{id}"),
                &[("fmt", "json"), ("inc", "artist-rels+url-rels")],
            )
            .await?
            .ok_or(ApiError::NotFound("MusicBrainz artist"))?;
        profile(&artist, id)
    }

    pub(crate) async fn decide_person(&self, person: &str, action: Decision) -> ApiResult<Value> {
        let c = self.credit(person).await?;
        let _lock = self.person_locks[usize::from(person.as_bytes()[0]) % self.person_locks.len()]
            .lock()
            .await;
        if matches!(action, Decision::Reset) {
            sqlx::query("DELETE FROM person_matches WHERE person=?")
                .bind(person)
                .execute(&self.db)
                .await?;
            return self.person(person, true).await;
        }
        if !matches!(action, Decision::Ignore) && !self.settings().await?.music_brainz {
            return Err(ApiError::BadRequest(
                "Enable MusicBrainz in Folders & scans first.".into(),
            ));
        }
        let mut candidates = vec![];
        let mut matched = None;
        let status = match action {
            Decision::Select { artist_id } => {
                matched = Some(self.lookup_person(&artist_id.to_ascii_lowercase()).await?);
                "selected"
            }
            Decision::Lookup => {
                if let Some(id) = &c.mbid {
                    matched = Some(self.lookup_person(id).await?);
                    "tagged"
                } else {
                    let query = format!("artist:\"{}\"", super::musicbrainz::phrase(&c.name));
                    if let Some(v) = self
                        .sources
                        .music
                        .json::<Value>(
                            "/artist",
                            &[("query", query.as_str()), ("fmt", "json"), ("limit", "10")],
                        )
                        .await?
                    {
                        candidates = v["artists"]
                            .as_array()
                            .ok_or(ApiError::Provider("Invalid MusicBrainz search results."))?
                            .iter()
                            .filter_map(artist)
                            .take(10)
                            .collect();
                    }
                    if candidates.is_empty() {
                        "missing"
                    } else {
                        "review"
                    }
                }
            }
            Decision::Ignore => "ignored",
            Decision::Reset => unreachable!(),
        };
        // A rescan during an external request mustn't publish an orphaned decision.
        if status != "ignored" && !self.settings().await?.music_brainz {
            return Err(ApiError::Conflict("MusicBrainz was disabled.".into()));
        }
        let saved = sqlx::query(
            "INSERT OR REPLACE INTO person_matches(person,status,candidates,profile,updated)
             SELECT ?1,?2,?3,?4,?5 WHERE EXISTS(SELECT 1 FROM contributors WHERE person=?1)",
        )
        .bind(person)
        .bind(status)
        .bind(Json(candidates))
        .bind(matched.map(Json))
        .bind(now())
        .execute(&self.db)
        .await?;
        if saved.rows_affected() == 0 {
            return Err(ApiError::Conflict("The credit changed.".into()));
        }
        self.person(person, true).await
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

impl Enrichment {
    /// A preview only. Never change a person match or persist a guess.
    pub(crate) async fn lookup_origin(&self, input: OriginLookup) -> ApiResult<Value> {
        if !input.online || !self.settings().await?.music_brainz {
            return Err(ApiError::BadRequest(
                "Enable MusicBrainz and allow online place lookup first.".into(),
            ));
        }
        let (name, id): (String, Option<String>) = sqlx::query_as(
            "SELECT a.name,coalesce(m.profile->>'$.id',nullif(a.musicbrainz_id,''),
            (SELECT mbid FROM contributors WHERE person=h.person AND mbid IS NOT NULL LIMIT 1))
            FROM artists a LEFT JOIN discovery_hints h ON h.artist_id=a.id
            LEFT JOIN person_matches m ON m.person=h.person
            WHERE a.id=? AND coalesce(m.status,'')!='ignored'
            AND EXISTS(SELECT 1 FROM listening_tracks t WHERE t.artist_id=a.id AND t.id NOT IN (SELECT id FROM discovery_exclusions))")
            .bind(input.artist_id).fetch_optional(&self.db).await?.ok_or(ApiError::NotFound("artist"))?;
        let mut candidates = vec![];
        let mut selected = None;
        let mut place = input.place;
        if place.is_none() {
            if let Some(mbid) = input.music_brainz_id.or(id) {
                let profile = self.lookup_person(&mbid.to_ascii_lowercase()).await?;
                place = field(&profile, "beginArea").map(str::to_owned);
                selected = Some(profile);
            } else {
                let query = format!("artist:\"{}\"", super::musicbrainz::phrase(&name));
                if let Some(v) = self
                    .sources
                    .music
                    .json::<Value>(
                        "/artist",
                        &[("query", &query), ("fmt", "json"), ("limit", "10")],
                    )
                    .await?
                {
                    candidates = v["artists"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(artist)
                        .take(10)
                        .collect();
                }
            }
        }
        let mut places = vec![];
        if let Some(area) = place {
            let q = area.trim();
            if !(2..=128).contains(&q.chars().count()) || q.chars().any(char::is_control) {
                return Err(ApiError::BadRequest(
                    "Enter a place name of 2–128 characters.".into(),
                ));
            }
            if !self.settings().await?.music_brainz {
                return Err(ApiError::Conflict("MusicBrainz was disabled.".into()));
            }
            if let Some(data) = self
                .sources
                .places
                .json::<Value>("/search", &[("name", q), ("count", "8")])
                .await?
            {
                for p in data["results"].as_array().into_iter().flatten().take(8) {
                    if let (Some(name), Some(lat), Some(lon)) = (
                        field(p, "name"),
                        p["latitude"].as_f64(),
                        p["longitude"].as_f64(),
                    ) && (-90.0..=90.0).contains(&lat)
                        && (-180.0..=180.0).contains(&lon)
                    {
                        places.push(json!({"name":name,"latitude":lat,"longitude":lon,"admin1":field(p,"admin1"),"country":field(p,"country")}));
                    }
                }
            }
        }
        Ok(json!({"candidates":candidates,"selected":selected,"places":places}))
    }
}

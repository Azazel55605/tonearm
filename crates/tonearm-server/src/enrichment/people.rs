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

pub(super) fn field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 512)
}

pub(super) fn artist(v: &Value) -> Option<Value> {
    let id = field(v, "id").filter(|s| valid_id(s))?;
    let area = v.get("begin-area").or_else(|| v.get("begin_area"));
    Some(
        json!({"id":id,"name":field(v,"name")?,"type":field(v,"type"),"country":field(v,"country"),
        "beginArea":area.and_then(|a|field(a,"name")),
        "beginAreaId":area.and_then(|a|field(a,"id")).filter(|id|valid_id(id)),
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

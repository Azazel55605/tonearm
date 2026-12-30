use super::{
    ApiError, ApiResult, AppState, DbJson, Deserialize, Principal, Programme, ServerItems, Source,
    SqliteConnection, Value, access, detail, invalid, json, now_ms, owned,
};
use tonearm_listening::{Scope, execute_in, request};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    name: String,
    time_zone: String,
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    requests: bool,
    artwork_id: Option<i64>,
    programmes: Vec<Programme>,
    #[serde(default)]
    refresh: bool,
}

fn validate(input: &mut Input) -> ApiResult<()> {
    input.name = input.name.trim().to_owned();
    if !(1..=100).contains(&input.name.chars().count())
        || !(1..=24).contains(&input.programmes.len())
    {
        return Err(invalid("Enter a name and choose 1–24 programmes."));
    }
    if input.time_zone.len() > 80 || jiff::tz::TimeZone::get(&input.time_zone).is_err() {
        return Err(invalid("Choose an IANA time zone."));
    }
    let mut starts = std::collections::BTreeSet::new();
    for show in &mut input.programmes {
        show.name = show.name.trim().to_owned();
        if !(1..=100).contains(&show.name.chars().count())
            || !(0..1440).contains(&show.minute)
            || show.days.is_empty()
            || show
                .days
                .iter()
                .any(|d| !(1..=7).contains(d) || !starts.insert((*d, show.minute)))
        {
            return Err(invalid(
                "Give each programme a name and a unique start time on each selected day.",
            ));
        }
        show.days.sort_unstable();
        match &show.source {
            Source::Tracks { track_ids } if !(1..=500).contains(&track_ids.len()) => {
                return Err(invalid("Choose 1–500 tracks per programme."));
            }
            Source::Playlist { id }
            | Source::Mix { id }
            | Source::Recipe { id }
            | Source::Station { id }
                if id.is_empty()
                    || id.len() > 128
                    || !id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')) =>
            {
                return Err(invalid("Invalid programme source."));
            }
            _ => {}
        }
    }
    Ok(())
}

async fn resolve(
    db: &mut SqliteConnection,
    p: &Principal,
    source: &Source,
    now: i64,
) -> ApiResult<Vec<i64>> {
    let scope = Scope::Server(p.user_id);
    let catalog = ServerItems(p.role, p.user_id);
    let (path, kind) = match source {
        Source::Tracks { track_ids } => return Ok(track_ids.clone()),
        Source::Playlist { id } => {
            return Ok(sqlx::query_scalar(
                "SELECT e.track_id FROM playlist_entries e
                 JOIN playlist_access a ON a.playlist_id=e.playlist_id
                 WHERE e.playlist_id=? AND a.user_id=? AND e.track_id IS NOT NULL
                 ORDER BY e.position LIMIT 501",
            )
            .bind(id)
            .bind(p.user_id)
            .fetch_all(db)
            .await?);
        }
        Source::Mix { id } => (format!("mixes/{id}"), "tracks"),
        Source::Recipe { id } => (format!("discovery/recipes/{id}"), "entries"),
        Source::Station { id } => (format!("radio/stations/{id}"), "tracks"),
    };
    let mut selection = execute_in(db, scope, &catalog, request("GET", &path, None)?, now)
        .await?
        .unwrap_or_default();
    if selection["available"] == false {
        return Err(invalid("A programme source is unavailable."));
    }
    let draw = match source {
        Source::Recipe { .. } => Some(("discovery/preview", json!({"recipe":selection["recipe"]}))),
        Source::Station { .. } => Some(("radio/next", json!({"station":selection["station"]}))),
        _ => None,
    };
    if let Some((path, body)) = draw {
        selection = execute_in(db, scope, &catalog, request("POST", path, Some(body))?, now)
            .await?
            .unwrap_or_default();
    }
    Ok(selection[kind]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("track").unwrap_or(row)["id"].as_i64())
        .collect())
}

// The row identity travels only between these two transactions. An ID on
// its own can be re-used if a rescan finishes during a large draw.
type Draw = Vec<(i64, String, i64)>;

fn changed() -> ApiError {
    ApiError::Conflict("Another player changed this station. Reload before saving.".into())
}

async fn prepare(
    s: &AppState,
    p: &Principal,
    id: Option<&str>,
    input: &Input,
) -> ApiResult<Option<Vec<Draw>>> {
    // Ranking a large collection can take a while. Keep the SQLite writer
    // available for other listeners and the scanner for this entire pass.
    let mut db = s.db.begin().await?;
    if let Some(id) = id {
        let old = owned(&mut db, p.user_id, id).await?;
        if old.revision != input.revision {
            return Err(changed());
        }
        let unchanged = old.zone == input.time_zone
            && old.schedule.len() == input.programmes.len()
            && old
                .schedule
                .iter()
                .zip(&input.programmes)
                .all(|(a, b)| a.days == b.days && a.minute == b.minute && a.source == b.source);
        if unchanged && !input.refresh {
            return Ok(None);
        }
    }
    let now = now_ms();
    let mut total = 0;
    let mut draws = Vec::new();
    for show in &input.programmes {
        let ids = resolve(&mut db, p, &show.source, now).await?;
        total += ids.len();
        if !(1..=500).contains(&ids.len()) || total > 2500 {
            return Err(invalid(
                "Choose 1–500 playable tracks per programme and at most 2,500 per station.",
            ));
        }
        let draw: Draw = sqlx::query_as(
            "SELECT t.id,t.key,t.duration_ms FROM json_each(?) j
             JOIN listening_tracks t ON t.id=j.value
             WHERE t.duration_ms BETWEEN 1000 AND 86400000
               AND t.id NOT IN (SELECT id FROM discovery_exclusions) ORDER BY j.key",
        )
        .bind(DbJson(&ids))
        .fetch_all(&mut *db)
        .await?;
        if draw.len() != ids.len() {
            return Err(invalid(
                "Choose indexed tracks with known lengths from folders included in discovery.",
            ));
        }
        draws.push(draw);
    }
    db.commit().await?;
    Ok(Some(draws))
}

async fn publish(db: &mut SqliteConnection, id: &str, draws: &[Draw]) -> ApiResult<()> {
    for statement in [
        "DELETE FROM broadcast_tracks WHERE station=?",
        "DELETE FROM broadcast_requests WHERE station=?",
    ] {
        sqlx::query(statement).bind(id).execute(&mut *db).await?;
    }
    for (index, draw) in draws.iter().enumerate() {
        let inserted=sqlx::query(
            "INSERT INTO broadcast_tracks(station,programme,position,track_id,track_key,duration_ms)
             SELECT ?,?,j.key,t.id,t.key,t.duration_ms FROM json_each(?) j
             JOIN listening_tracks t ON t.id=(j.value->>0)
             WHERE t.key=(j.value->>1) AND t.duration_ms=(j.value->>2)
               AND t.id NOT IN (SELECT id FROM discovery_exclusions)",
        )
        .bind(id)
        .bind(i64::try_from(index).unwrap_or_default())
        .bind(DbJson(draw))
        .execute(&mut *db)
        .await?;
        if usize::try_from(inserted.rows_affected()).ok() != Some(draw.len()) {
            return Err(ApiError::Conflict(
                "The library changed while preparing this station. Try again.".into(),
            ));
        }
    }
    Ok(())
}

pub(super) async fn save(
    s: &AppState,
    p: &Principal,
    id: Option<String>,
    data: Value,
) -> ApiResult<Value> {
    access(p)?;
    let mut input: Input =
        serde_json::from_value(data).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    validate(&mut input)?;
    let draws = prepare(s, p, id.as_deref(), &input).await?;
    let mut db = s.db.begin_with("BEGIN IMMEDIATE").await?;
    let now = now_ms();
    if let Some(art) = input.artwork_id
        && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM albums WHERE artwork_id=?)")
            .bind(art)
            .fetch_one(&mut *db)
            .await?
    {
        return Err(invalid("Choose artwork from a server album."));
    }
    let id = if let Some(id) = id {
        let update=sqlx::query(
            "UPDATE broadcasts SET name=?,zone=?,artwork_id=?,requests=?,schedule=?,revision=revision+1,
             published_ms=coalesce(?,published_ms) WHERE id=? AND owner=? AND revision=?",
        )
        .bind(input.name)
        .bind(input.time_zone)
        .bind(input.artwork_id)
        .bind(input.requests)
        .bind(DbJson(&input.programmes))
        .bind(draws.as_ref().map(|_|now))
        .bind(&id)
        .bind(p.user_id)
        .bind(input.revision)
        .execute(&mut *db).await?;
        if update.rows_affected() != 1 {
            return Err(changed());
        }
        if !input.requests {
            sqlx::query("DELETE FROM broadcast_requests WHERE station=? AND at_ms>?")
                .bind(&id)
                .bind(now)
                .execute(&mut *db)
                .await?;
        }
        id
    } else {
        sqlx::query_scalar::<_,String>(
            "INSERT INTO broadcasts(owner,name,zone,artwork_id,requests,schedule,revision,published_ms)
             SELECT ?1,?2,?3,?4,?5,?6,1,?7 WHERE (SELECT count(*) FROM broadcasts WHERE owner=?1)<20 RETURNING id",
        )
        .bind(p.user_id)
        .bind(input.name)
        .bind(input.time_zone)
        .bind(input.artwork_id)
        .bind(input.requests)
        .bind(DbJson(&input.programmes))
        .bind(now)
        .fetch_optional(&mut *db).await?.ok_or_else(||invalid("You can publish up to 20 stations."))?
    };
    if let Some(draws) = draws {
        publish(&mut db, &id, &draws).await?;
    }
    let current = owned(&mut db, p.user_id, &id).await?;
    let view = detail(&mut db, &current, p.user_id).await?;
    db.commit().await?;
    Ok(view)
}

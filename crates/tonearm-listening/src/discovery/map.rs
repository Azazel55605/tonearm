use super::{Deserialize, Error, Json, Scope, SqliteConnection, Value, invalid, json};

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Map {
    q: String,
    offset: u32,
    limit: Option<u16>,
    unknown_only: bool,
    artist_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Correction {
    artist_id: i64,
    artist: String,
    // Required so that a malformed edit cannot silently erase a pin.
    origin: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    label: String,
    latitude: f64,
    longitude: f64,
    source: String,
}
impl Pin {
    fn valid(&self) -> bool {
        [&self.label, &self.source].into_iter().all(|v| {
            !v.trim().is_empty() && v.chars().count() <= 192 && !v.chars().any(char::is_control)
        }) && (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
    }
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    scope: Scope,
    c: Correction,
) -> Result<(), Error> {
    let id = scope
        .private(c.artist_id)
        .ok_or(Error::NotFound("artist"))?;
    let key: String = sqlx::query_scalar(
        "SELECT key FROM listening_artists WHERE id=? AND name=? COLLATE BINARY",
    )
    .bind(id)
    .bind(c.artist)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::NotFound("artist"))?;
    if c.origin.is_null() {
        sqlx::query("DELETE FROM artist_origins WHERE artist_key=?")
            .bind(key)
            .execute(db)
            .await?;
    } else {
        let v: Pin = serde_json::from_value(c.origin)?;
        if !v.valid() {
            return Err(invalid(
                "Enter a place, source and valid latitude and longitude.",
            ));
        }
        sqlx::query("INSERT INTO artist_origins VALUES(?,?,?,?,?) ON CONFLICT(artist_key) DO UPDATE SET
          label=excluded.label,latitude=excluded.latitude,longitude=excluded.longitude,source=excluded.source")
            .bind(key).bind(v.label.trim()).bind(v.latitude).bind(v.longitude).bind(v.source.trim()).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn page(db: &mut SqliteConnection, scope: Scope, m: Map) -> Result<Value, Error> {
    let sign = scope.public(1);
    let artist = m
        .artist_id
        .map(|id| scope.private(id).ok_or(Error::NotFound("artist")))
        .transpose()?;
    let limit = m.limit.unwrap_or(200);
    if !(1..=500).contains(&limit) || m.q.len() > 256 {
        return Err(invalid("Use a shorter query and request 1–500 artists."));
    }
    let mut result: Json<Value> = sqlx::query_scalar(
      "WITH eligible AS (
           SELECT t.artist_id, min(t.id) AS track, count(*) AS tracks, max(t.artwork_id) AS art
           FROM discovery_tracks t
           WHERE t.duration_ms>0 AND t.id NOT IN (SELECT id FROM discovery_exclusions)
            AND (?1 IS NULL OR t.artist_id=?1)
           GROUP BY t.artist_id
       ), matched AS MATERIALIZED (
           SELECT a.id,a.name,t.track,t.tracks,t.art,o.latitude,o.longitude,o.label,o.source
           FROM eligible t JOIN listening_artists a ON a.id=t.artist_id
           LEFT JOIN artist_origins o ON o.artist_key=a.key
           WHERE (?2='' OR instr(lower(a.name),lower(?2)) OR instr(lower(o.label),lower(?2)))
           AND (NOT ?3 OR o.label IS NULL)
       ), page AS (SELECT * FROM matched ORDER BY name COLLATE NOCASE,id LIMIT ?4 OFFSET ?5)
       SELECT json_object('total',(SELECT count(*) FROM matched),
         'unknown',(SELECT count(*) FROM matched WHERE label IS NULL),
         'items',json_group_array(json_object(
             'artistId',p.id*?6,'artist',p.name,'trackCount',p.tracks,'trackId',p.track*?6,
             'artworkId',p.art*?6,'personId',h.person,'beginArea',h.begin_area,'areaHint',h.area,'countryHint',h.country,
             'origin',CASE WHEN p.label IS NOT NULL THEN json_object('label',p.label,
                 'latitude',p.latitude,'longitude',p.longitude,'source',p.source) END)
             ORDER BY p.name COLLATE NOCASE,p.id))
       FROM page p LEFT JOIN (
           SELECT * FROM discovery_hints WHERE artist_id IN (SELECT id FROM page)
       ) h ON h.artist_id=p.id")
       .bind(artist).bind(m.q.trim()).bind(m.unknown_only).bind(limit).bind(m.offset).bind(sign)
       .fetch_one(&mut *db).await?;
    if let Some(id) = artist {
        let ids: Vec<i64> = sqlx::query_scalar(
           "SELECT id*? FROM discovery_tracks WHERE artist_id=? AND duration_ms>0
           AND id NOT IN (SELECT id FROM discovery_exclusions) ORDER BY album_id,disc,number,id LIMIT 500"
        )
           .bind(sign).bind(id).fetch_all(db).await?;
        result.0["trackIds"] = json!(ids);
    }
    Ok(result.0)
}

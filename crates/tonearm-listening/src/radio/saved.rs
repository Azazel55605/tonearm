use super::{Seed, Station, seeds};
use crate::{Error, Scope, invalid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    name: String,
    station: Station,
}

type Row = (String, String, sqlx::types::Json<Station>, String, i64, i64);

/// Keys never leave the database. A rescan can give the same number to an
/// unrelated file. Match the file path and CUE offset before offering Play.
pub(crate) async fn key(
    db: &mut SqliteConnection,
    scope: Scope,
    seed: &Seed,
) -> Result<Option<String>, Error> {
    let (query, id) = match seed {
        Seed::Artist { id } => ("SELECT key FROM listening_artists WHERE id=?", id),
        Seed::Album { id } => ("SELECT key FROM listening_albums WHERE id=?", id),
        Seed::Track { id } => ("SELECT key FROM listening_tracks WHERE id=?", id),
        Seed::Folder { root_id, .. } => match scope {
            Scope::Server(_) => ("SELECT path FROM library_roots WHERE id=?", root_id),
            Scope::Device => ("SELECT locator FROM roots WHERE id=?", root_id),
        },
        Seed::Playlist { id } => {
            let query = match scope {
                Scope::Device => "SELECT id FROM playlists WHERE id=? AND user_id=?",
                Scope::Server(_) => {
                    "SELECT playlist_id FROM playlist_access WHERE playlist_id=? AND user_id=?"
                }
            };
            return Ok(sqlx::query_scalar(query)
                .bind(id)
                .bind(scope.owner())
                .fetch_optional(db)
                .await?);
        }
    };
    Ok(sqlx::query_scalar(query)
        .bind(scope.private(*id))
        .fetch_optional(db)
        .await?)
}

// Resolve a retired id only on mismatch. The normal case is a primary-key
// lookup. In particular, two cues from the same file have different keys.
pub(crate) async fn resolve(
    db: &mut SqliteConnection,
    scope: Scope,
    seed: &mut Seed,
    identity: &str,
) -> Result<bool, Error> {
    if key(db, scope, seed).await?.as_deref() != Some(identity) {
        let (sql, id) = match seed {
            Seed::Track { id } => ("SELECT id FROM listening_tracks WHERE key=? LIMIT 1", id),
            Seed::Artist { id } => ("SELECT id FROM listening_artists WHERE key=? LIMIT 1", id),
            Seed::Album { id } => ("SELECT id FROM listening_albums WHERE key=? LIMIT 1", id),
            Seed::Folder { root_id, .. } => match scope {
                Scope::Device => ("SELECT id FROM roots WHERE locator=?", root_id),
                Scope::Server(_) => ("SELECT id FROM library_roots WHERE path=?", root_id),
            },
            Seed::Playlist { .. } => return Ok(false),
        };
        let Some(relinked) = sqlx::query_scalar(sql)
            .bind(identity)
            .fetch_optional(&mut *db)
            .await?
        else {
            return Ok(false);
        };
        *id = scope.public(relinked);
    }
    if matches!(seed, Seed::Folder { .. } | Seed::Playlist { .. }) {
        let mut query =
            sqlx::QueryBuilder::new("SELECT EXISTS(SELECT 1 FROM listening_tracks t WHERE ");
        super::match_seed(&mut query, scope, seed);
        return Ok(query.push(")").build_query_scalar().fetch_one(db).await?);
    }
    Ok(true)
}

async fn object(
    db: &mut SqliteConnection,
    scope: Scope,
    (id, name, mut station, identity, created, updated): Row,
) -> Result<Value, Error> {
    let available = resolve(db, scope, &mut station.seed, &identity).await?;
    Ok(
        json!({"id":id,"name":name,"station":station.0,"available":available,"createdAt":created,"updatedAt":updated}),
    )
}
pub(crate) async fn list(db: &mut SqliteConnection, scope: Scope) -> Result<Value, Error> {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT id,name,station,seed_key,created_at,updated_at FROM radio_stations
         WHERE user_id=? ORDER BY updated_at DESC,id",
    )
    .bind(scope.owner())
    .fetch_all(&mut *db)
    .await?;
    let mut list = Vec::with_capacity(rows.len());
    for row in rows {
        list.push(object(db, scope, row).await?);
    }
    Ok(Value::Array(list))
}
pub(crate) async fn get(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<Value, Error> {
    let row = sqlx::query_as::<_,Row>(
        "SELECT id,name,station,seed_key,created_at,updated_at FROM radio_stations WHERE id=? AND user_id=?"
    )
        .bind(id).bind(scope.owner()).fetch_optional(&mut *db).await?.ok_or(Error::NotFound("station"))?;
    object(db, scope, row).await
}
pub(crate) async fn save(
    db: &mut SqliteConnection,
    scope: Scope,
    update: Option<String>,
    input: Input,
    now: i64,
) -> Result<Value, Error> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(invalid("Enter a station name of 1–200 characters."));
    }
    let station = input.station;
    seeds(db, scope, &station).await?;
    let identity = key(db, scope, &station.seed)
        .await?
        .ok_or(Error::NotFound("radio source"))?;
    let id = if let Some(id) = update {
        sqlx::query(
            "UPDATE radio_stations SET name=?,station=?,seed_key=?,updated_at=max(updated_at+1,?)
             WHERE id=? AND user_id=?",
        )
        .bind(name)
        .bind(sqlx::types::Json(station))
        .bind(identity)
        .bind(now)
        .bind(&id)
        .bind(scope.owner())
        .execute(&mut *db)
        .await?;
        id
    } else {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM radio_stations WHERE user_id=?")
            .bind(scope.owner())
            .fetch_one(&mut *db)
            .await?;
        if count >= 200 {
            return Err(invalid("You can have at most 200 stations."));
        }
        sqlx::query_scalar(
            "INSERT INTO radio_stations(user_id,name,station,seed_key,created_at,updated_at)
             VALUES(?,?,?,?,?,?) RETURNING id",
        )
        .bind(scope.owner())
        .bind(name)
        .bind(sqlx::types::Json(station))
        .bind(identity)
        .bind(now)
        .bind(now)
        .fetch_one(&mut *db)
        .await?
    };
    get(db, scope, &id).await
}
pub(crate) async fn delete(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<(), Error> {
    if sqlx::query("DELETE FROM radio_stations WHERE id=? AND user_id=?")
        .bind(id)
        .bind(scope.owner())
        .execute(db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(Error::NotFound("station"));
    }
    Ok(())
}

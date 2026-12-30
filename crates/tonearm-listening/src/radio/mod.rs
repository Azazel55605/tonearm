//! Personal radio stations from the local library. A batch is read in a single
//! transaction so playlist permissions and the tracks shown always agree.
mod rank;
pub(crate) mod saved;
#[cfg(test)]
mod tests;
pub use saved::Input as SavedInput;
pub const SCHEMA: &str = include_str!("schema.sql");

use crate::{Catalog, Error, Scope, invalid, values};
use futures_util::TryStreamExt;
pub use rank::Song;
use rank::{Candidate, Selector};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection, SqlitePool};
use tonearm_core::radio::{Library, Next, Seed, Station};

fn validate(scope: Scope, station: &Station) -> Result<(), Error> {
    if !station.valid() || (scope == Scope::Device) != (station.library == Library::Device) {
        return Err(invalid(
            "Choose a seed in this library and a discovery level from 0 to 100.",
        ));
    }
    Ok(())
}

pub(crate) fn match_seed(q: &mut QueryBuilder<sqlx::Sqlite>, scope: Scope, seed: &Seed) {
    match seed {
        Seed::Track { id } => {
            q.push("t.id=").push_bind(scope.private(*id));
        }
        Seed::Album { id } => {
            q.push("t.album_id=").push_bind(scope.private(*id));
        }
        Seed::Artist { id } => {
            q.push("(t.artist_id=")
                .push_bind(scope.private(*id))
                .push(" OR t.album_artist_id=")
                .push_bind(scope.private(*id))
                .push(")");
        }
        Seed::Playlist { id } => {
            q.push("t.id IN (SELECT e.track_id FROM playlist_entries e JOIN ");
            match scope {
                Scope::Device => q.push("playlists p ON p.id=e.playlist_id"),
                Scope::Server(_) => q.push("playlist_access p ON p.playlist_id=e.playlist_id"),
            };
            q.push(" WHERE p.user_id=")
                .push_bind(scope.owner())
                .push(" AND e.playlist_id=")
                .push_bind(id.clone())
                .push(")");
        }
        Seed::Folder { root_id, path } => {
            // Compare complete path segments. A literal '%' in a name is not a wildcard.
            match scope {
                Scope::Device => {
                    q.push("t.id IN (SELECT t.id FROM tracks t JOIN files f ON f.id=t.file WHERE f.root=")
                        .push_bind(scope.private(*root_id));
                    if !path.is_empty() {
                        q.push(" AND (f.dir=")
                            .push_bind(path.clone())
                            .push(" OR instr(f.dir,")
                            .push_bind(format!("{path}/"))
                            .push(")=1)");
                    }
                }
                Scope::Server(_) => {
                    q.push("t.id IN (SELECT t.id FROM tracks t JOIN files f ON f.id=t.file_id JOIN library_roots r ON r.id=f.root_id WHERE f.root_id=")
                        .push_bind(scope.private(*root_id));
                    if !path.is_empty() {
                        q.push(" AND instr(f.dir,rtrim(r.path,'/')||'/'||")
                            .push_bind(format!("{path}/"))
                            .push(")=1");
                    }
                }
            }
            q.push(")");
        }
    }
}

async fn seeds(
    db: &mut SqliteConnection,
    scope: Scope,
    station: &Station,
) -> Result<Vec<Song>, Error> {
    validate(scope, station)?;
    let mut q = QueryBuilder::new(
        "SELECT t.id,t.artist_id,t.album_id,t.album_artist_id,t.genre,t.composer,t.year FROM listening_tracks t WHERE ",
    );
    match_seed(&mut q, scope, &station.seed);
    q.push(" ORDER BY random() LIMIT 512");
    let mut rows = q.build_query_as::<Song>().fetch_all(db).await?;
    if rows.is_empty() {
        return Err(Error::NotFound("radio source"));
    }
    for t in &mut rows {
        t.id = scope.public(t.id);
    }
    Ok(rows)
}

async fn select(
    db: &mut SqliteConnection,
    scope: Scope,
    next: &Next,
    now: i64,
) -> Result<Vec<i64>, Error> {
    if !next.valid() {
        return Err(invalid("Invalid radio request."));
    }
    let seed = seeds(db, scope, &next.station).await?;
    let mut picker = Selector::new(next, &seed, now);
    let mut rows = sqlx::query_as::<_, Candidate>(
        "WITH counts AS (
          SELECT track_id, sum(counted) AS plays,
              sum(counted=1 AND started_at>=?2) AS plays90,
              sum(counted=0 AND started_at>=?2) AS skips,
              max(CASE WHEN counted=1 THEN started_at END) AS last_played
          FROM plays WHERE user_id=?1 AND track_id IS NOT NULL GROUP BY track_id
        ), fav AS (SELECT kind,item_id FROM favourites WHERE user_id=?1 AND item_id IS NOT NULL)
        SELECT t.id,t.artist_id,t.album_artist_id,t.album_id,t.genre,t.composer,t.year,
            (t.id IN (SELECT item_id FROM fav WHERE kind='track')
              OR t.album_id IN (SELECT item_id FROM fav WHERE kind='album')
              OR t.artist_id IN (SELECT item_id FROM fav WHERE kind='artist')) AS favourite,
            coalesce(c.plays,0) AS plays, coalesce(c.plays90,0) AS plays90,
            coalesce(c.skips,0) AS skips,c.last_played
        FROM listening_tracks t LEFT JOIN counts c ON c.track_id=t.id WHERE t.id NOT IN (SELECT id FROM discovery_exclusions)",
    )
    .bind(scope.owner())
    .bind(now - 90 * crate::DAY_MS)
    .fetch(db);
    while let Some(mut c) = rows.try_next().await? {
        c.song.id = scope.public(c.song.id);
        picker.consider(&c);
    }
    Ok(picker.finish())
}

/// Select a batch for a receiver without loading artwork or writing history.
///
/// # Errors
/// Returns an error for an invalid seed, a revoked playlist or a storage failure.
pub async fn ids(pool: &SqlitePool, scope: Scope, next: &Next) -> Result<Vec<i64>, Error> {
    let mut tx = pool.begin().await?;
    let ids = select(&mut tx, scope, next, crate::now_ms()).await?;
    tx.commit().await?;
    Ok(ids)
}

pub(crate) async fn batch<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    next: &Next,
    now: i64,
) -> Result<Value, Error> {
    let ids = select(db, scope, next, now)
        .await?
        .into_iter()
        .filter_map(|id| scope.private(id))
        .collect::<Vec<_>>();
    let mut items = values(catalog.tracks(db, &ids).await?)?;
    let tracks = ids
        .iter()
        .filter_map(|id| items.remove(id))
        .collect::<Vec<_>>();
    Ok(json!({"tracks":tracks}))
}

/// Offline selection uses the same similarity, variety and recent queue rules.
#[must_use]
pub fn offline(next: &Next, songs: Vec<(Song, bool)>) -> Vec<i64> {
    let anchors = songs
        .iter()
        .filter(|(_, seed)| *seed)
        .take(512)
        .map(|(s, _)| s.clone())
        .collect::<Vec<_>>();
    if anchors.is_empty() || !next.valid() {
        return Vec::new();
    }
    let mut picker = Selector::new(next, &anchors, crate::now_ms());
    for (song, _) in songs {
        picker.consider(&Candidate {
            song,
            ..Candidate::default()
        });
    }
    picker.finish()
}

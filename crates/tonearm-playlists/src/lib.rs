//! Transactional playlists for the server and the on-device SQLite catalog.
//! Each index supplies a `playlist_tracks` view and its existing track DTOs.
mod model;
mod route;

use std::collections::{HashMap, HashSet};
use std::future::Future;

use sqlx::{SqliteConnection, SqlitePool};

pub use model::{AddResult, Create, Edit, Entries, Entry, Order, Playlist, Reply, Summary, Tracks};
pub use route::{Change, Request, Route};

const LIMIT: usize = 10_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("That playlist doesn't exist.")]
    NotFound,
    #[error("You cannot make that change to this playlist.")]
    Forbidden,
    #[error("This playlist changed on another device. Open it again to see the changes.")]
    Conflict,
    #[error("Some of these tracks are no longer in the library.")]
    MissingTracks,
    #[error("A playlist can hold at most 10,000 tracks.")]
    Limit,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("That playlist request isn't allowed.")]
    Route,
    #[error("Invalid playlist data: {0}")]
    Body(#[from] serde_json::Error),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Clone, Copy, Debug)]
pub enum Scope {
    Server(i64),
    Device,
}

impl Scope {
    fn owner(self) -> i64 {
        match self {
            Self::Server(user) => user,
            Self::Device => 0,
        }
    }

    fn public_id(self, id: i64) -> i64 {
        match self {
            Self::Server(_) => id,
            Self::Device => -id,
        }
    }

    fn track_key(self, id: i64) -> Result<i64, Error> {
        match self {
            Self::Server(_) if id > 0 => Ok(id),
            Self::Device if id < 0 => id.checked_neg().ok_or(Error::MissingTracks),
            _ => Err(Error::MissingTracks),
        }
    }
}

/// Read the same track objects (and apply the same path permissions) as library browsing.
pub trait Catalog: Sync {
    type Track: Send;
    fn tracks(
        &self,
        db: &mut SqliteConnection,
        playlist: &str,
    ) -> impl Future<Output = Result<HashMap<i64, Self::Track>, sqlx::Error>> + Send;
}

impl Summary {
    fn public_ids(mut self, scope: Scope) -> Self {
        for id in &mut self.artwork_ids {
            *id = scope.public_id(*id);
        }
        self
    }
}

/// Execute a request against the caller's visible playlists. Edits take the write lock before
/// reading the version or membership. The returned detail uses the same snapshot.
///
/// # Errors
/// Returns a validation, not-found, conflict or storage error.
pub async fn execute<C: Catalog>(
    pool: &SqlitePool,
    scope: Scope,
    catalog: &C,
    request: Request<'_>,
) -> Result<Reply<C::Track>, Error> {
    let owner = scope.owner();
    let mut tx = if matches!(request, Request::List | Request::Get(_)) {
        pool.begin().await?
    } else {
        pool.begin_with("BEGIN IMMEDIATE").await?
    };
    let reply = match request {
        Request::List => {
            let rows: Vec<Summary> = sqlx::query_as(match scope {
                Scope::Device => {
                    "SELECT * FROM playlist_summaries WHERE user_id=? ORDER BY updated_at DESC,id"
                }
                Scope::Server(_) => {
                    "SELECT * FROM visible_playlists WHERE viewer_id=? ORDER BY updated_at DESC,id"
                }
            })
            .bind(owner)
            .fetch_all(&mut *tx)
            .await?;
            Reply::List(rows.into_iter().map(|s| s.public_ids(scope)).collect())
        }
        Request::Get(id) => Reply::Playlist(detail(&mut tx, scope, catalog, id).await?),
        Request::Create(new) => {
            let name = valid_name(&new.name)?;
            valid_description(&new.description)?;
            let version = next_version(&mut tx, owner).await?;
            let id = sqlx::query_scalar!(
                r#"INSERT INTO playlists(user_id,name,description,created_at,updated_at)
                   VALUES(?,?,?,?,?) RETURNING id AS "id!""#,
                owner,
                name,
                new.description,
                version,
                version
            )
            .fetch_one(&mut *tx)
            .await?;
            append(&mut tx, scope, &id, new.track_ids, version).await?;
            record_version(&mut tx, &id, owner, "create").await?;
            Reply::Playlist(detail(&mut tx, scope, catalog, &id).await?)
        }
        Request::Change(id, change) => change_playlist(&mut tx, scope, catalog, id, change).await?,
    };
    tx.commit().await?;
    Ok(reply)
}

async fn change_playlist<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    id: &str,
    change: Change,
) -> Result<Reply<C::Track>, Error> {
    // Permission and version are read under the same write lock as the mutation.
    // Use the real owner for version allocation, even for an editor's changes.
    let (owner, old, role): (i64, i64, String) = sqlx::query_as(match scope {
        Scope::Device => {
            "SELECT user_id, updated_at, 'owner' FROM playlists WHERE id=? AND user_id=?"
        }
        Scope::Server(_) => {
            "SELECT p.user_id,p.updated_at,a.role FROM playlists p JOIN playlist_access a
            ON a.playlist_id=p.id WHERE p.id=? AND a.user_id=?"
        }
    })
    .bind(id)
    .bind(scope.owner())
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::NotFound)?;
    if role != "owner" && (role != "editor" || matches!(change, Change::Delete)) {
        return Err(Error::Forbidden);
    }
    let (operation, expected) = match &change {
        Change::Add(v) => ("add", v.expected_updated_at),
        Change::Remove(v) => ("remove", v.expected_updated_at),
        Change::Reorder(v) => ("reorder", v.expected_updated_at),
        Change::Edit(v) => ("edit", v.expected_updated_at),
        Change::Delete => ("delete", None),
    };
    if expected.is_some_and(|v| old != v) {
        return Err(Error::Conflict);
    }
    let version = next_version(db, owner).await?;
    let mut counts = None;
    let changed = match change {
        Change::Edit(edit) => {
            let name = edit.name.as_deref().map(valid_name).transpose()?;
            if let Some(text) = &edit.description {
                valid_description(text)?;
            }
            let result = sqlx::query!(
                "UPDATE playlists SET name=coalesce(?1,name), description=coalesce(?2,description)
                 WHERE id=?3 AND (name IS NOT coalesce(?1,name) OR description IS NOT coalesce(?2,description))",
                name, edit.description, id
            )
            .execute(&mut *db)
            .await?;
            result.rows_affected() > 0
        }
        Change::Add(tracks) => {
            let requested = tracks.track_ids.len() as u64;
            let added = append(db, scope, id, tracks.track_ids, version).await?;
            counts = Some((added, requested - added));
            added > 0
        }
        Change::Remove(entries) => {
            let ids = serde_json::to_string(&entries.entry_ids)?;
            let result = sqlx::query!(
                "DELETE FROM playlist_entries WHERE playlist_id=? AND id IN (SELECT value FROM json_each(?))",
                id, ids
            )
            .execute(&mut *db)
            .await?;
            result.rows_affected() > 0
        }
        Change::Reorder(order) => reorder(db, id, old, order).await?,
        Change::Delete => {
            sqlx::query!("DELETE FROM playlists WHERE id=? AND user_id=?", id, owner)
                .execute(&mut *db)
                .await?;
            return Ok(Reply::Deleted);
        }
    };
    if changed {
        sqlx::query!("UPDATE playlists SET updated_at=? WHERE id=?", version, id)
            .execute(&mut *db)
            .await?;
        record_version(db, id, scope.owner(), operation).await?;
    }
    let playlist = detail(db, scope, catalog, id).await?;
    Ok(match counts {
        Some((added, skipped)) => Reply::Added(AddResult {
            playlist,
            added,
            skipped,
        }),
        None => Reply::Playlist(playlist),
    })
}

fn valid_name(name: &str) -> Result<&str, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(Error::Invalid(
            "A playlist name must be between 1 and 200 characters.",
        ));
    }
    Ok(name)
}

fn valid_description(text: &str) -> Result<(), Error> {
    if text.chars().count() > 1000 {
        return Err(Error::Invalid(
            "A playlist description can have at most 1,000 characters.",
        ));
    }
    Ok(())
}

/// Capture the order and metadata in the same transaction as the mutation.
/// Archived file references are shared across versions and follow confirmed moves.
///
/// # Errors
/// Returns any SQLite failure so the entire edit can be rolled back.
pub async fn record_version(
    db: &mut SqliteConnection,
    id: &str,
    author: i64,
    operation: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO playlist_archive SELECT * FROM archive_entries WHERE playlist_id=?",
    )
    .bind(id)
    .execute(&mut *db)
    .await?;
    sqlx::query("INSERT INTO playlist_versions
        SELECT id,updated_at,(SELECT name FROM personal_authors WHERE id=?),?,name,description,entries
        FROM playlist_snapshot WHERE id=?").bind(author).bind(operation).bind(id).execute(db).await?;
    Ok(())
}

/// Allocate a monotonically increasing timestamp under the write lock.
///
/// # Errors
/// Returns any SQLite failure.
pub async fn next_version(db: &mut SqliteConnection, owner: i64) -> sqlx::Result<i64> {
    // Back-to-back edits in one millisecond still have distinct versions and sort in edit order.
    sqlx::query_scalar(
        "SELECT max(coalesce(max(updated_at)+1,0), CAST(unixepoch('subsec')*1000 AS INTEGER))
         FROM playlists WHERE user_id=?",
    )
    .bind(owner)
    .fetch_one(db)
    .await
}

async fn append(
    db: &mut SqliteConnection,
    scope: Scope,
    id: &str,
    requested: Vec<i64>,
    now: i64,
) -> Result<u64, Error> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for public in requested {
        let key = scope.track_key(public)?;
        if seen.insert(key) {
            ids.push(key);
        }
    }
    if ids.is_empty() {
        return Ok(0);
    }
    if ids.len() > LIMIT {
        return Err(Error::Limit);
    }
    let json = serde_json::to_string(&ids)?;
    let found: i64 =
        sqlx::query_scalar("SELECT count(*) FROM json_each(?) j JOIN tracks t ON t.id=j.value")
            .bind(&json)
            .fetch_one(&mut *db)
            .await?;
    if usize::try_from(found).ok() != Some(ids.len()) {
        return Err(Error::MissingTracks);
    }
    // One bound JSON array covers the full playlist without hitting SQLite's parameter limit.
    let added = sqlx::query!(
        "INSERT INTO playlist_entries(playlist_id,position,track_id,last_track_id,file_path,start_ms,added_at)
         SELECT ?, (SELECT coalesce(max(position)+1,0) FROM playlist_entries WHERE playlist_id=?) + j.key,
                t.id,t.id,t.file_path,t.start_ms,? FROM json_each(?) j JOIN playlist_tracks t ON t.id=j.value
         WHERE true ON CONFLICT(playlist_id,track_id) DO NOTHING",
        id,id,now,json
    ).execute(&mut *db).await?.rows_affected();
    if added > 0 {
        let total: i64 =
            sqlx::query_scalar("SELECT count(*) FROM playlist_entries WHERE playlist_id=?")
                .bind(id)
                .fetch_one(db)
                .await?;
        if usize::try_from(total).unwrap_or(usize::MAX) > LIMIT {
            return Err(Error::Limit);
        }
    }
    Ok(added)
}

async fn reorder(
    db: &mut SqliteConnection,
    id: &str,
    version: i64,
    order: Order,
) -> Result<bool, Error> {
    if order.expected_updated_at.is_some_and(|v| v != version) {
        return Err(Error::Conflict);
    }
    let current: Vec<String> =
        sqlx::query_scalar("SELECT id FROM playlist_entries WHERE playlist_id=? ORDER BY position")
            .bind(id)
            .fetch_all(&mut *db)
            .await?;
    if order.entry_ids == current {
        return Ok(false);
    }
    let requested: HashSet<_> = order.entry_ids.iter().collect();
    if current.len() != order.entry_ids.len()
        || requested.len() != current.len()
        || !current.iter().all(|e| requested.contains(e))
    {
        return Err(Error::Conflict);
    }
    let json = serde_json::to_string(&order.entry_ids)?;
    sqlx::query!(
        "WITH requested AS MATERIALIZED (SELECT value AS id, key AS pos FROM json_each(?))
         UPDATE playlist_entries SET position=r.pos FROM requested r
         WHERE playlist_id=? AND playlist_entries.id=r.id",
        json,
        id
    )
    .execute(db)
    .await?;
    Ok(true)
}

async fn detail<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    id: &str,
) -> Result<Playlist<C::Track>, Error> {
    let summary: Summary = sqlx::query_as(match scope {
        Scope::Device => "SELECT * FROM playlist_summaries WHERE user_id=? AND id=?",
        Scope::Server(_) => "SELECT * FROM visible_playlists WHERE viewer_id=? AND id=?",
    })
    .bind(scope.owner())
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::NotFound)?;
    let refs: Vec<(String, Option<i64>, i64)> = sqlx::query_as("SELECT id,track_id,last_track_id FROM playlist_entries WHERE playlist_id=? ORDER BY position")
        .bind(id).fetch_all(&mut *db).await?;
    let mut tracks = catalog.tracks(db, id).await?;
    let entries = refs
        .into_iter()
        .map(|(entry_id, live, last)| Entry {
            entry_id,
            track_id: scope.public_id(live.unwrap_or(last)),
            track: live.and_then(|key| tracks.remove(&key)),
        })
        .collect();
    Ok(Playlist {
        summary: summary.public_ids(scope),
        entries,
    })
}

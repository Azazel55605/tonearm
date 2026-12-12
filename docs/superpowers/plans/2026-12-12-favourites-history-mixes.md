# Favourites, History and Mixes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Favourites (tracks, albums, artists), listening history with stats, ready-made mixes and
rule-based smart playlists, for server music (per user) and device music (per device), with a new
You tab on phones and a You section in the desktop sidebar.

**Architecture:** A new crate, `tonearm-listening`, holds the tables, queries, play counting, mix
definitions and the rule-to-SQL translation. Like `tonearm-playlists`, the server runs it on its
database per user and the app runs it on the device catalog. Each index provides three views
(`listening_tracks`, `listening_albums`, `listening_artists`), so the same SQL works on both
schemas. A pure `count::Counter` turns playback observations into plays. The app feeds it from
engine events and direct casting, and the server feeds it from its own receivers. The UI talks to
both libraries with the same paths, over `api_send` (server) or `local_send` (device).

**Tech Stack:** Rust 2024, sqlx 0.9 (SQLite), axum + utoipa, Tauri 2, React 19 + TypeScript 6,
Vitest + Testing Library, the Tonearm design system.

**Spec:** `docs/superpowers/specs/2026-12-12-favourites-history-mixes-design.md`

## Global Constraints

- Everything follows the library picker: server music stays on the server, device music stays in
  the device catalog, and nothing mixes the two.
- A play counts after half the track or 4 minutes of actual playback, whichever comes first.
  Tracks shorter than 30 s count once they finish and are never skips.
- A skip is a track left before 30 s of play without having counted.
- Pause history is per device. A server-receiver queue started from a device with history paused
  records nothing until it's replaced.
- Offline: plays of server music wait in `pending-plays.json` (at most 5,000, oldest dropped).
  Server favourites are read-only from a saved copy, with the hint "Needs the server".
- Smart playlists: 1–20 rules, a name of 1–200 characters, a limit of 1–10,000 or none, and at
  most 200 per user.
- Mixes leave out tracks skipped 3+ times in the last 90 days with no counted play in that time.
  "Random" uses a seed that changes once a day.
- Device ids are negative in every API object, as everywhere else in the app.
- UI rules (CLAUDE.md): token colours and sizes only, no raw hex. The accent only for focus,
  selection and the one primary action. Icon-only buttons need a `label`. Copy in sentence case.
- Rust: `clippy::pedantic` with `-D warnings`; no `unsafe`.
- Never edit `ui/packages/design/src/generated/`.
- Never commit the user's uncommitted hunks in `docs/testing/bugs-improvements.md` or
  `docs/testing/manual-checklist.md`. To add lines there, use the patch method in Task 16.
- Every commit ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Small refinements to the spec's API (decided while planning)

- `POST favourites/check` is replaced by `GET favourites/ids`, which returns every favourite id
  per kind, so the UI loads one small object and marks any list without extra requests.
- `GET favourites?kind=` returns `{"items":[{"addedAt":…,"item":…}]}` for every kind.
- `GET mixes/{id}` (not `/tracks`) returns the mix summary and its tracks, so a mix page can load
  on its own.
- Mix ids contain no `:`: `on-repeat`, `most-played`, `rediscover`, `recently-added`,
  `never-played`, `favourites`, `artist-<id>`, `smart-<id>`.
- The crate uses runtime-checked queries (`sqlx::query`, `QueryBuilder`), because the same SQL
  runs on two schemas and the rule queries are built dynamically. The crate's own tests run every
  query, so `.sqlx/` doesn't change.

## File map

**New crate `crates/tonearm-listening/`**
- `Cargo.toml`
- `src/lib.rs`: `Scope`, `Error`, `Catalog`, `Request`, `execute`, `SCHEMA`
- `src/schema.sql`: `favourites`, `plays`, `smart_playlists`
- `src/model.rs`: `Kind`, `Period`, `NewPlay`, `SmartInput`
- `src/count.rs`: `Counter`, `Entry`, `Observation`, `Finished`
- `src/favourites.rs`, `src/plays.rs`, `src/stats.rs`
- `src/rules.rs`: rule model, validation, SQL
- `src/mixes.rs`: ready-made mixes and summaries
- `src/smart.rs`: smart playlist CRUD and preview
- `src/route.rs`: method + path (+ query) → `Request`
- `src/testing.rs` and `src/test_index.sql` (tests only)

**Server**
- `crates/tonearm-server/migrations/20261212000000_listening.sql`
- `crates/tonearm-server/src/api/listening.rs`, plus edits to `api/mod.rs` and `api/library.rs`
- `crates/tonearm-server/src/api/casting.rs`: recording for server receivers
- `crates/tonearm-cast/src/session.rs`: `Control.pause_history`
- `crates/tonearm-server/tests/listening/requests.rs` and `tests/api.rs`

**App (Rust)**
- `apps/tonearm-app/src-tauri/src/device/listening.sql` and `device/listening.rs`, plus edits to
  `device/mod.rs`
- `apps/tonearm-app/src-tauri/src/history.rs`: recording, pending plays, Pause history
- Edits to `lib.rs` and `casting.rs`

**Design system**
- `ui/packages/design/src/listening/rules.ts`, `ui/packages/design/src/listening/rules.test.ts`
- `ui/packages/design/src/components/Favourite.tsx`, `ShortcutTile.tsx`, `RankedList.tsx`,
  `SmartRuleEditor.tsx`, `listening.test.tsx`
- Edits to `Library.tsx` (TrackRow), `Player.tsx` (PlayerBar), `NowPlayingView.tsx`,
  `styles/components.css`, `index.ts`, `gallery/main.tsx`

**App (TypeScript)**
- `apps/tonearm-app/src/listening.ts` and `listening.test.ts`
- `apps/tonearm-app/src/You.tsx` and `youUi.test.tsx`
- Edits to `bridge.ts`, `useCastPlayer.ts`, `ItemMenu.tsx`, `screens.tsx`, `TonearmApp.tsx`,
  `SoundSettings.tsx` (Pause history), `app.css`

**Docs:** `docs/PLAN.md` and `docs/testing/manual-checklist.md` (patch method).

---

### Task 1: Crate skeleton, schema and the test index

**Files:**
- Create: `crates/tonearm-listening/Cargo.toml`, `src/lib.rs`, `src/model.rs`, `src/schema.sql`,
  `src/testing.rs`, `src/test_index.sql`
- Modify: `Cargo.toml` (workspace dependencies)

**Interfaces:**
- Produces:
  - `Scope::{Server(i64), Device}`, with crate-private `owner()`, `public(id)` and
    `private(id) -> Option<i64>`.
  - `Error::{NotFound(&'static str), Invalid(String), Route, Body, Database}`.
  - `trait Catalog { type Track; type Album; type Artist; async fn tracks/albums/artists(&self, db, ids: &[i64]) -> sqlx::Result<HashMap<i64, T>> }`.
  - `Kind::{Track, Album, Artist}` (serde lowercase), `Period::{Week, Month, Year, All}`,
    `NewPlay`, `SmartInput`.
  - `pub const SCHEMA: &str`, `pub const DAY_MS: i64`.
  - Tests only: `testing::{db, TestCatalog, Track as TestTrack, add, play}`.

- [ ] **Step 1: Register the crate in the workspace**

In the root `Cargo.toml`, add a line under `tonearm-playlists = { path = "crates/tonearm-playlists" }`:

```toml
tonearm-listening = { path = "crates/tonearm-listening" }
```

The `members = ["crates/*", …]` glob already picks the crate up.

- [ ] **Step 2: Write `crates/tonearm-listening/Cargo.toml`**

```toml
[package]
name = "tonearm-listening"
description = "Favourites, listening history, stats and mixes shared by the Tonearm server and device library."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
repository.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
serde.workspace = true
serde_json.workspace = true
sqlx = { workspace = true, features = ["json"] }
thiserror.workspace = true

[dev-dependencies]
tokio.workspace = true

[lints]
workspace = true
```

- [ ] **Step 3: Write `src/schema.sql`**

These are the tables every index gets. The device catalog runs this file on every upgrade, so
everything uses `IF NOT EXISTS`. The server's migration repeats the tables with a foreign key to
`users` (Task 9).

```sql
-- Favourites, plays and smart playlists. `user_id` is the server account, or 0 on a device.
-- Items are identified by a key that survives rescans (see each index's listening views);
-- `item_id`/`track_id` are NULL while the item is missing from the library.
CREATE TABLE IF NOT EXISTS favourites (
    user_id  INTEGER NOT NULL,
    kind     TEXT NOT NULL CHECK (kind IN ('track','album','artist')),
    item_id  INTEGER,
    item_key TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, item_key)
) STRICT;
CREATE INDEX IF NOT EXISTS favourites_item ON favourites (kind, item_id);

CREATE TABLE IF NOT EXISTS plays (
    id         TEXT PRIMARY KEY NOT NULL,
    user_id    INTEGER NOT NULL,
    track_id   INTEGER,
    track_key  TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    played_ms  INTEGER NOT NULL,
    counted    INTEGER NOT NULL CHECK (counted IN (0,1)),
    title      TEXT NOT NULL,
    artist     TEXT NOT NULL,
    album      TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS plays_user_time ON plays (user_id, started_at DESC);
CREATE INDEX IF NOT EXISTS plays_track ON plays (user_id, track_id, counted);
CREATE INDEX IF NOT EXISTS plays_missing ON plays (track_key) WHERE track_id IS NULL;

CREATE TABLE IF NOT EXISTS smart_playlists (
    id         TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    user_id    INTEGER NOT NULL,
    name       TEXT NOT NULL,
    rules      TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS smart_playlists_user ON smart_playlists (user_id, updated_at DESC);
```

- [ ] **Step 4: Write `src/test_index.sql`**

This is a small stand-in for a library index with the same three views and relink triggers the
server and device provide. It's used only by this crate's tests.

```sql
CREATE TABLE artists (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE albums (
    id INTEGER PRIMARY KEY, title TEXT NOT NULL, artist_id INTEGER NOT NULL REFERENCES artists(id),
    release_key TEXT NOT NULL DEFAULT '', artwork_id INTEGER
);
CREATE TABLE tracks (
    id INTEGER PRIMARY KEY, title TEXT NOT NULL,
    artist_id INTEGER NOT NULL REFERENCES artists(id), album_id INTEGER NOT NULL REFERENCES albums(id),
    disc INTEGER, number INTEGER, genre TEXT, year INTEGER, composer TEXT,
    codec TEXT NOT NULL DEFAULT 'flac', sample_rate INTEGER, bit_depth INTEGER,
    lossless INTEGER NOT NULL DEFAULT 1, duration_ms INTEGER NOT NULL, added_at INTEGER NOT NULL,
    file_path TEXT NOT NULL, start_ms INTEGER NOT NULL DEFAULT 0
);

CREATE VIEW listening_tracks AS
SELECT t.id, json_array(t.file_path, t.start_ms) AS key, t.title,
       t.artist_id, ar.name AS artist, al.artist_id AS album_artist_id, aa.name AS album_artist,
       t.album_id, al.title AS album, t.disc, t.number, t.genre, t.year, t.composer, t.codec,
       t.sample_rate, t.bit_depth, t.lossless, t.duration_ms, t.added_at, al.artwork_id
FROM tracks t JOIN artists ar ON ar.id=t.artist_id JOIN albums al ON al.id=t.album_id
JOIN artists aa ON aa.id=al.artist_id;
CREATE VIEW listening_albums AS
SELECT al.id, json_array(lower(aa.name), lower(al.title), al.release_key) AS key, al.artwork_id
FROM albums al JOIN artists aa ON aa.id=al.artist_id;
CREATE VIEW listening_artists AS SELECT id, lower(name) AS key, name FROM artists;

CREATE TRIGGER listening_track_added AFTER INSERT ON tracks BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='track' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
    UPDATE plays SET track_id=NEW.id WHERE track_id IS NULL
        AND track_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
END;
CREATE TRIGGER listening_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='track' AND item_id=OLD.id;
    UPDATE plays SET track_id=NULL WHERE track_id=OLD.id;
END;
CREATE TRIGGER listening_album_added AFTER INSERT ON albums BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='album' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_albums WHERE id=NEW.id);
END;
CREATE TRIGGER listening_album_removed AFTER DELETE ON albums BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='album' AND item_id=OLD.id;
END;
CREATE TRIGGER listening_artist_added AFTER INSERT ON artists BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='artist' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_artists WHERE id=NEW.id);
END;
CREATE TRIGGER listening_artist_removed AFTER DELETE ON artists BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='artist' AND item_id=OLD.id;
END;
```

- [ ] **Step 5: Write `src/model.rs`**

```rust
use serde::{Deserialize, Serialize};

use crate::{DAY_MS, Error};

/// What can be a favourite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Track,
    Album,
    Artist,
}

impl Kind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Artist => "artist",
        }
    }

    /// The index view with this kind's keys.
    pub(crate) fn view(self) -> &'static str {
        match self {
            Self::Track => "listening_tracks",
            Self::Album => "listening_albums",
            Self::Artist => "listening_artists",
        }
    }

    /// # Errors
    /// Rejects anything but `track`, `album` and `artist`.
    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "track" => Ok(Self::Track),
            "album" => Ok(Self::Album),
            "artist" => Ok(Self::Artist),
            _ => Err(Error::Route),
        }
    }
}

/// A stats period, counted back from now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Week,
    Month,
    Year,
    All,
}

impl Period {
    /// # Errors
    /// Rejects unknown periods.
    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "week" => Ok(Self::Week),
            "month" => Ok(Self::Month),
            "year" => Ok(Self::Year),
            "all" => Ok(Self::All),
            _ => Err(Error::Route),
        }
    }

    #[must_use]
    pub fn since(self, now_ms: i64) -> i64 {
        match self {
            Self::Week => now_ms - 7 * DAY_MS,
            Self::Month => now_ms - 30 * DAY_MS,
            Self::Year => now_ms - 365 * DAY_MS,
            Self::All => i64::MIN,
        }
    }
}

/// A play an app or receiver reports. `id` is made by the reporter, so a batch sent twice
/// records each play once. The text is used when the track isn't in the library.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPlay {
    pub id: String,
    pub track_id: i64,
    pub started_at: i64,
    pub played_ms: i64,
    pub counted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NewPlays {
    pub plays: Vec<NewPlay>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SmartInput {
    pub name: String,
    pub rules: crate::rules::SmartRules,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Preview {
    pub rules: crate::rules::SmartRules,
}
```

- [ ] **Step 6: Write `src/lib.rs` (first version)**

The `count`, `favourites`, `plays`, `stats`, `rules`, `mixes`, `smart` and `route` modules are
added by later tasks. For now `lib.rs` declares only what exists.

```rust
//! Favourites, listening history, stats, mixes and smart playlists for the Tonearm
//! server (one set per user) and the device library (one set, `user_id` 0).
//!
//! The same SQL runs on two library schemas. Each index provides the views
//! `listening_tracks`, `listening_albums` and `listening_artists` and the relink
//! triggers; see `test_index.sql` for the expected columns. Queries are checked at run
//! time because rule queries are built dynamically, and this crate's tests run all of them.
mod model;
#[cfg(test)]
mod testing;

use std::collections::HashMap;
use std::future::Future;

use sqlx::SqliteConnection;

pub use model::{Kind, NewPlay, NewPlays, Period, Preview, SmartInput};

/// The tables each index adds to its schema.
pub const SCHEMA: &str = include_str!("schema.sql");
pub const DAY_MS: i64 = 86_400_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("That {0} doesn't exist.")]
    NotFound(&'static str),
    #[error("{0}")]
    Invalid(String),
    #[error("That request isn't allowed.")]
    Route,
    #[error("Invalid request: {0}")]
    Body(#[from] serde_json::Error),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

pub(crate) fn invalid(message: &str) -> Error {
    Error::Invalid(message.to_owned())
}

/// Whose data a request reads or changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Server(i64),
    Device,
}

impl Scope {
    pub(crate) fn owner(self) -> i64 {
        match self {
            Self::Server(user) => user,
            Self::Device => 0,
        }
    }

    /// The id the API uses: device ids are negative everywhere in the app.
    pub(crate) fn public(self, id: i64) -> i64 {
        match self {
            Self::Server(_) => id,
            Self::Device => -id,
        }
    }

    /// The database id for an API id, or `None` for the other library's id.
    pub(crate) fn private(self, id: i64) -> Option<i64> {
        match self {
            Self::Server(_) if id > 0 => Some(id),
            Self::Device if id < 0 => id.checked_neg(),
            _ => None,
        }
    }
}

/// Reads library objects as the index's own API returns them. Ids are database ids;
/// ids that no longer exist are left out of the map.
pub trait Catalog: Sync {
    type Track: serde::Serialize + Send;
    type Album: serde::Serialize + Send;
    type Artist: serde::Serialize + Send;
    fn tracks(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> impl Future<Output = sqlx::Result<HashMap<i64, Self::Track>>> + Send;
    fn albums(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> impl Future<Output = sqlx::Result<HashMap<i64, Self::Album>>> + Send;
    fn artists(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> impl Future<Output = sqlx::Result<HashMap<i64, Self::Artist>>> + Send;
}

/// Serialises catalog objects, so the modules can work with one value type.
pub(crate) fn values<T: serde::Serialize>(
    items: HashMap<i64, T>,
) -> Result<HashMap<i64, serde_json::Value>, Error> {
    items
        .into_iter()
        .map(|(id, item)| Ok((id, serde_json::to_value(item)?)))
        .collect()
}

/// Ids as the JSON text `json_each` reads.
pub(crate) fn id_list(ids: &[i64]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())
}
```

- [ ] **Step 7: Write `src/testing.rs`**

```rust
//! A small library for tests: the crate schema plus `test_index.sql`, and a catalog
//! that returns `{id, title}` / `{id, name}` objects with public ids.
use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::{SqliteConnection, SqlitePool};

use crate::{Catalog, SCHEMA, id_list};

pub(crate) async fn db() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(SCHEMA).execute(&pool).await.unwrap();
    sqlx::raw_sql(include_str!("test_index.sql"))
        .execute(&pool)
        .await
        .unwrap();
    pool
}

/// The server-style catalog (positive ids) used by most tests.
pub(crate) struct TestCatalog;

async fn rows(db: &mut SqliteConnection, sql: &str, ids: &[i64]) -> sqlx::Result<Vec<(i64, String)>> {
    sqlx::query_as(sql).bind(id_list(ids)).fetch_all(db).await
}

impl Catalog for TestCatalog {
    type Track = Value;
    type Album = Value;
    type Artist = Value;
    async fn tracks(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
        let rows = rows(db, "SELECT id,title FROM tracks WHERE id IN (SELECT value FROM json_each(?))", ids).await?;
        Ok(rows.into_iter().map(|(id, t)| (id, json!({"id": id, "title": t}))).collect())
    }
    async fn albums(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
        let rows = rows(db, "SELECT id,title FROM albums WHERE id IN (SELECT value FROM json_each(?))", ids).await?;
        Ok(rows.into_iter().map(|(id, t)| (id, json!({"id": id, "title": t}))).collect())
    }
    async fn artists(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
        let rows = rows(db, "SELECT id,name FROM artists WHERE id IN (SELECT value FROM json_each(?))", ids).await?;
        Ok(rows.into_iter().map(|(id, n)| (id, json!({"id": id, "name": n}))).collect())
    }
}

/// A track to add. Artists and albums are created by name as needed.
#[derive(Clone)]
pub(crate) struct Track {
    pub id: i64,
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub album_artist: &'static str,
    pub genre: Option<&'static str>,
    pub year: Option<i64>,
    pub codec: &'static str,
    pub sample_rate: i64,
    pub bit_depth: Option<i64>,
    pub lossless: bool,
    pub duration_ms: i64,
    pub added_at: i64,
}

impl Track {
    pub(crate) fn new(id: i64, title: &'static str) -> Self {
        Self {
            id,
            title,
            artist: "Artist",
            album: "Album",
            album_artist: "Artist",
            genre: None,
            year: None,
            codec: "flac",
            sample_rate: 44_100,
            bit_depth: Some(16),
            lossless: true,
            duration_ms: 200_000,
            added_at: 0,
        }
    }
}

async fn artist(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query("INSERT OR IGNORE INTO artists(name) VALUES(?)").bind(name).execute(pool).await.unwrap();
    sqlx::query_scalar("SELECT id FROM artists WHERE name=?").bind(name).fetch_one(pool).await.unwrap()
}

pub(crate) async fn add(pool: &SqlitePool, t: &Track) {
    let artist_id = artist(pool, t.artist).await;
    let album_artist = artist(pool, t.album_artist).await;
    sqlx::query("INSERT INTO albums(title,artist_id,artwork_id) SELECT ?,?,? WHERE NOT EXISTS (SELECT 1 FROM albums WHERE title=? AND artist_id=?)")
        .bind(t.album).bind(album_artist).bind(album_artist * 100).bind(t.album).bind(album_artist)
        .execute(pool).await.unwrap();
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE title=? AND artist_id=?")
        .bind(t.album).bind(album_artist).fetch_one(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO tracks(id,title,artist_id,album_id,number,genre,year,codec,sample_rate,bit_depth,lossless,duration_ms,added_at,file_path)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(t.id).bind(t.title).bind(artist_id).bind(album_id).bind(t.id).bind(t.genre).bind(t.year)
    .bind(t.codec).bind(t.sample_rate).bind(t.bit_depth).bind(t.lossless).bind(t.duration_ms)
    .bind(t.added_at).bind(format!("/music/{}.flac", t.title))
    .execute(pool).await.unwrap();
}

/// Records counted plays (or skips when `counted` is false) of a track at the given times.
pub(crate) async fn play(pool: &SqlitePool, user: i64, track: i64, at: &[i64], counted: bool) {
    for (n, started) in at.iter().enumerate() {
        sqlx::query(
            "INSERT INTO plays(id,user_id,track_id,track_key,started_at,played_ms,counted,title,artist,album)
             SELECT ?,?,id,key,?,?,?,title,artist,album FROM listening_tracks WHERE id=?",
        )
        .bind(format!("p{user}-{track}-{n}-{started}-{counted}"))
        .bind(user).bind(started).bind(if counted { 120_000 } else { 5_000 }).bind(counted).bind(track)
        .execute(pool).await.unwrap();
    }
}
```

- [ ] **Step 8: Add a schema smoke test to `lib.rs`, and run it**

Append to `src/lib.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schema_and_views_load_and_relink_by_key() {
        let pool = testing::db().await;
        testing::add(&pool, &testing::Track::new(1, "One")).await;
        let key: String = sqlx::query_scalar("SELECT key FROM listening_tracks WHERE id=1")
            .fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO favourites VALUES(0,'track',1,?,5)").bind(&key)
            .execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM tracks WHERE id=1").execute(&pool).await.unwrap();
        let gone: Option<i64> = sqlx::query_scalar("SELECT item_id FROM favourites").fetch_one(&pool).await.unwrap();
        assert_eq!(gone, None);
        testing::add(&pool, &testing::Track::new(7, "One")).await;
        let back: Option<i64> = sqlx::query_scalar("SELECT item_id FROM favourites").fetch_one(&pool).await.unwrap();
        assert_eq!(back, Some(7), "the same file under a new id is the same favourite");
    }

    #[test]
    fn scopes_map_public_ids() {
        assert_eq!(Scope::Device.public(5), -5);
        assert_eq!(Scope::Device.private(-5), Some(5));
        assert_eq!(Scope::Device.private(5), None);
        assert_eq!(Scope::Server(1).private(-5), None);
        assert_eq!(Scope::Server(1).private(5), Some(5));
    }
}
```

Run: `cargo test -p tonearm-listening`
Expected: 2 passed. If `sqlx::raw_sql` is missing, run `cargo doc -p sqlx --open` and use the
crate's raw-SQL executor (`sqlx::raw_sql` exists in sqlx ≥ 0.8).

- [ ] **Step 9: Clippy, format, commit**

Run: `cargo fmt --all && cargo clippy -p tonearm-listening --all-targets -- -D warnings`
Expected: no warnings. The test helpers may trip `clippy::missing_panics_doc` or
`unwrap_used`; add `#![allow(clippy::unwrap_used)]` at the top of `testing.rs` if the workspace
denies it.

```bash
git add Cargo.toml Cargo.lock crates/tonearm-listening
git commit -m "feat(listening): crate skeleton, schema and test index

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Play counting

**Files:**
- Create: `crates/tonearm-listening/src/count.rs`
- Modify: `crates/tonearm-listening/src/lib.rs` (add `pub mod count;`)

**Interfaces:**
- Produces:
  - `count::Entry { key: u64, track_id: i64, duration_ms: u64 }`
  - `count::Observation { entry: Option<Entry>, playing: bool, position_ms: u64, at_ms: i64 }`
  - `count::Finished { track_id: i64, started_at: i64, played_ms: u64, counted: bool }`
  - `count::Counter::default()`, `Counter::observe(&mut self, o: Observation) -> Vec<Finished>`
  - `count::entry_key(parts: impl Hash) -> u64`
- Rules: a counted play is emitted once, as soon as it counts. A skip is emitted when the track is
  left. Leaving between 30 s and the threshold emits nothing.

- [ ] **Step 1: Write the failing tests in `src/count.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn at(key: u64, dur: u64, pos: u64, t: i64, playing: bool) -> Observation {
        Observation {
            entry: Some(Entry { key, track_id: key as i64, duration_ms: dur }),
            playing,
            position_ms: pos,
            at_ms: t,
        }
    }

    /// Plays from 0 in 1 s steps up to `until` ms, starting at wall time `t0`.
    fn run(c: &mut Counter, key: u64, dur: u64, until: u64, t0: i64) -> Vec<Finished> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos <= until {
            out.extend(c.observe(at(key, dur, pos, t0 + pos as i64, true)));
            pos += 1000;
        }
        out
    }

    #[test]
    fn counts_at_half_or_four_minutes() {
        let mut c = Counter::default();
        let out = run(&mut c, 1, 200_000, 99_000, 0);
        assert!(out.is_empty());
        let out = c.observe(at(1, 200_000, 100_000, 100_000, true));
        assert_eq!(out, vec![Finished { track_id: 1, started_at: 0, played_ms: 100_000, counted: true }]);
        // A long track counts at 4 minutes.
        let mut c = Counter::default();
        let out = run(&mut c, 2, 3_600_000, 240_000, 0);
        assert_eq!(out.len(), 1);
        assert!(out[0].counted);
        assert_eq!(out[0].played_ms, 240_000);
    }

    #[test]
    fn pauses_and_seeks_dont_add_time() {
        let mut c = Counter::default();
        run(&mut c, 1, 200_000, 50_000, 0);
        // Paused for a minute: position stays, wall time moves.
        assert!(c.observe(at(1, 200_000, 50_000, 60_000, false)).is_empty());
        assert!(c.observe(at(1, 200_000, 50_000, 110_000, false)).is_empty());
        // A seek far ahead adds nothing.
        assert!(c.observe(at(1, 200_000, 150_000, 111_000, true)).is_empty());
        // 50 s more of real play reaches the 100 s threshold.
        let mut out = Vec::new();
        for s in 1..=50 {
            out.extend(c.observe(at(1, 200_000, 150_000 + s * 1000, 111_000 + (s * 1000) as i64, true)));
        }
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].played_ms, 100_000);
    }

    #[test]
    fn early_changes_are_skips_and_middle_changes_are_nothing() {
        let mut c = Counter::default();
        run(&mut c, 1, 200_000, 10_000, 0);
        let out = c.observe(at(2, 200_000, 0, 11_000, true));
        assert_eq!(out, vec![Finished { track_id: 1, started_at: 0, played_ms: 10_000, counted: false }]);
        run(&mut c, 2, 200_000, 60_000, 11_000);
        let out = c.observe(Observation { entry: None, playing: false, position_ms: 0, at_ms: 80_000 });
        assert!(out.is_empty(), "60 s of a 200 s track is neither a play nor a skip");
    }

    #[test]
    fn short_tracks_count_when_finished_and_never_skip() {
        let mut c = Counter::default();
        let out = run(&mut c, 1, 20_000, 19_000, 0);
        assert_eq!(out.len(), 1);
        assert!(out[0].counted);
        let mut c = Counter::default();
        run(&mut c, 3, 20_000, 5_000, 0);
        assert!(c.observe(at(4, 20_000, 0, 6_000, true)).is_empty());
    }

    #[test]
    fn repeat_one_starts_a_new_play() {
        let mut c = Counter::default();
        let first = run(&mut c, 1, 60_000, 59_000, 0);
        assert_eq!(first.len(), 1);
        // Same entry, back to the start: a new play that counts again.
        let mut again = Vec::new();
        for s in 0..=30 {
            again.extend(c.observe(at(1, 60_000, s * 1000, 60_000 + (s * 1000) as i64, true)));
        }
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].started_at, 60_000);
    }

    #[test]
    fn resuming_mid_track_dates_the_play_back() {
        let mut c = Counter::default();
        let out = c.observe(at(1, 200_000, 30_000, 1_000_000, true));
        assert!(out.is_empty());
        let mut out = Vec::new();
        for s in 1..=100 {
            out.extend(c.observe(at(1, 200_000, 30_000 + s * 1000, 1_000_000 + (s * 1000) as i64, true)));
        }
        assert_eq!(out[0].started_at, 970_000);
    }
}
```

- [ ] **Step 2: Run the tests to make sure they fail**

Add `pub mod count;` to `lib.rs`.

Run: `cargo test -p tonearm-listening count`
Expected: FAIL to compile ("cannot find type `Counter`").

- [ ] **Step 3: Implement `src/count.rs`** (above the tests)

```rust
//! Turns playback observations into plays and skips. Hosts feed it from engine events
//! or cast snapshots; it only needs which queue entry is playing, where, and when.
use std::hash::{DefaultHasher, Hash, Hasher};

/// One queue entry. `key` changes when another entry starts, even for the same track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: u64,
    pub track_id: i64,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    /// `None` when nothing is loaded or playback stopped.
    pub entry: Option<Entry>,
    pub playing: bool,
    pub position_ms: u64,
    /// Wall-clock time of the observation, ms since the epoch.
    pub at_ms: i64,
}

/// A counted play, or a skip (`counted: false`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
    pub track_id: i64,
    pub started_at: i64,
    pub played_ms: u64,
    pub counted: bool,
}

/// A stable key for a queue entry from parts such as session, index and track.
#[must_use]
pub fn entry_key(parts: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

const SKIP_BEFORE_MS: u64 = 30_000;
const FULL_COUNT_MS: u64 = 240_000;
/// Position moves further than the wall clock by more than this: a seek.
const SEEK_SLACK_MS: u64 = 1_500;

fn threshold(duration_ms: u64) -> u64 {
    if duration_ms < SKIP_BEFORE_MS {
        duration_ms.saturating_sub(1_000).max(1)
    } else {
        (duration_ms / 2).min(FULL_COUNT_MS)
    }
}

#[derive(Debug)]
struct Current {
    entry: Entry,
    started_at: i64,
    played_ms: u64,
    last_position: u64,
    last_at: i64,
    playing: bool,
    counted: bool,
}

#[derive(Debug, Default)]
pub struct Counter {
    current: Option<Current>,
}

impl Counter {
    /// Feeds one observation and returns what finished or counted because of it.
    pub fn observe(&mut self, o: Observation) -> Vec<Finished> {
        let mut out = Vec::new();
        let same = matches!((&self.current, o.entry), (Some(c), Some(e)) if c.entry.key == e.key);
        let restarted = same
            && self.current.as_ref().is_some_and(|c| {
                o.position_ms < 3_000 && o.position_ms + 5_000 < c.last_position
            });
        if !same || restarted {
            if let Some(done) = self.current.take() {
                out.extend(leave(&done));
            }
            if let Some(entry) = o.entry {
                self.current = Some(Current {
                    entry,
                    started_at: o.at_ms - i64::try_from(o.position_ms).unwrap_or(0),
                    played_ms: 0,
                    last_position: o.position_ms,
                    last_at: o.at_ms,
                    playing: o.playing,
                    counted: false,
                });
            }
            return out;
        }
        let Some(c) = self.current.as_mut() else {
            return out;
        };
        if c.playing && o.position_ms >= c.last_position {
            let moved = o.position_ms - c.last_position;
            let wall = u64::try_from(o.at_ms - c.last_at).unwrap_or(0);
            if moved <= wall + SEEK_SLACK_MS {
                c.played_ms += moved;
            }
        }
        c.last_position = o.position_ms;
        c.last_at = o.at_ms;
        c.playing = o.playing;
        if !c.counted && c.played_ms >= threshold(c.entry.duration_ms) {
            c.counted = true;
            out.push(Finished {
                track_id: c.entry.track_id,
                started_at: c.started_at,
                played_ms: c.played_ms,
                counted: true,
            });
        }
        out
    }
}

fn leave(c: &Current) -> Option<Finished> {
    let skipped = !c.counted
        && c.entry.duration_ms >= SKIP_BEFORE_MS
        && c.played_ms < SKIP_BEFORE_MS;
    skipped.then_some(Finished {
        track_id: c.entry.track_id,
        started_at: c.started_at,
        played_ms: c.played_ms,
        counted: false,
    })
}
```

- [ ] **Step 4: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-listening count`
Expected: 6 passed. In `early_changes_are_skips…`, the first observation is at position 0, so
10 one-second steps give `played_ms` 10,000.

- [ ] **Step 5: Clippy and commit**

Run: `cargo clippy -p tonearm-listening --all-targets -- -D warnings` (the casts in the tests may
need `#[allow(clippy::cast_possible_wrap)]` on the test module).

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): count plays and skips from playback observations

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Favourites

**Files:**
- Create: `crates/tonearm-listening/src/favourites.rs`
- Modify: `crates/tonearm-listening/src/lib.rs` (`mod favourites;`)

**Interfaces:**
- Consumes: `Scope`, `Catalog`, `Kind`, `values`, `id_list` (Task 1).
- Produces (crate-private, used by `execute` in Task 8):
  - `favourites::ids(db, scope) -> Result<Value>`: `{"tracks":[…],"albums":[…],"artists":[…]}`
    with public ids.
  - `favourites::list(db, scope, catalog, kind) -> Result<Value>`:
    `{"items":[{"addedAt":n,"item":obj}]}`, newest first.
  - `favourites::set(db, scope, kind, public_id, on: bool, now_ms) -> Result<()>`: `NotFound`
    for an unknown or other-library id.
  - `favourites::catalog_items(db, catalog, kind, ids) -> Result<HashMap<i64, Value>>`, also used
    by stats.

- [ ] **Step 1: Write the failing tests at the bottom of `src/favourites.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestCatalog, Track};

    #[tokio::test]
    async fn favourites_are_per_user_newest_first_and_survive_rescans() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        testing::add(&pool, &Track::new(2, "Two")).await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        set(&mut db, me, Kind::Track, 1, true, 10).await.unwrap();
        set(&mut db, me, Kind::Track, 2, true, 20).await.unwrap();
        set(&mut db, me, Kind::Track, 2, true, 30).await.unwrap(); // again: keeps the first date
        set(&mut db, Scope::Server(2), Kind::Track, 1, true, 40).await.unwrap();
        let list = list(&mut db, me, &TestCatalog, Kind::Track).await.unwrap();
        assert_eq!(list["items"][0]["item"]["title"], "Two");
        assert_eq!(list["items"][0]["addedAt"], 20);
        assert_eq!(list["items"][1]["item"]["title"], "One");
        assert_eq!(ids(&mut db, me).await.unwrap()["tracks"], serde_json::json!([2, 1]));

        set(&mut db, me, Kind::Track, 2, false, 50).await.unwrap();
        assert_eq!(ids(&mut db, me).await.unwrap()["tracks"], serde_json::json!([1]));
        assert_eq!(ids(&mut db, Scope::Server(2)).await.unwrap()["tracks"], serde_json::json!([1]));

        // Album and artist favourites use their own keys.
        set(&mut db, me, Kind::Album, 1, true, 60).await.unwrap();
        set(&mut db, me, Kind::Artist, 1, true, 70).await.unwrap();
        let all = ids(&mut db, me).await.unwrap();
        assert_eq!(all["albums"], serde_json::json!([1]));
        assert_eq!(all["artists"], serde_json::json!([1]));
    }

    #[tokio::test]
    async fn unknown_and_other_library_ids_are_not_found() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        let mut db = pool.acquire().await.unwrap();
        assert!(matches!(set(&mut db, Scope::Server(1), Kind::Track, 9, true, 1).await, Err(Error::NotFound("track"))));
        assert!(matches!(set(&mut db, Scope::Server(1), Kind::Track, -1, true, 1).await, Err(Error::NotFound("track"))));
        // Device scope: public ids are negative.
        set(&mut db, Scope::Device, Kind::Track, -1, true, 1).await.unwrap();
        assert_eq!(ids(&mut db, Scope::Device).await.unwrap()["tracks"], serde_json::json!([-1]));
    }
}
```

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p tonearm-listening favourites`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src/favourites.rs`**

```rust
use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::{Catalog, Error, Kind, Scope, values};

/// Library objects of one kind by database id.
pub(crate) async fn catalog_items<C: Catalog>(
    db: &mut SqliteConnection,
    catalog: &C,
    kind: Kind,
    ids: &[i64],
) -> Result<HashMap<i64, Value>, Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    match kind {
        Kind::Track => values(catalog.tracks(db, ids).await?),
        Kind::Album => values(catalog.albums(db, ids).await?),
        Kind::Artist => values(catalog.artists(db, ids).await?),
    }
}

pub(crate) async fn ids(db: &mut SqliteConnection, scope: Scope) -> Result<Value, Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT kind,item_id FROM favourites WHERE user_id=? AND item_id IS NOT NULL
         ORDER BY added_at DESC, item_key",
    )
    .bind(scope.owner())
    .fetch_all(db)
    .await?;
    let mut out = json!({"tracks": [], "albums": [], "artists": []});
    for (kind, id) in rows {
        let key = match kind.as_str() {
            "track" => "tracks",
            "album" => "albums",
            _ => "artists",
        };
        if let Some(list) = out[key].as_array_mut() {
            list.push(scope.public(id).into());
        }
    }
    Ok(out)
}

pub(crate) async fn list<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    kind: Kind,
) -> Result<Value, Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT item_id,added_at FROM favourites WHERE user_id=? AND kind=? AND item_id IS NOT NULL
         ORDER BY added_at DESC, item_key",
    )
    .bind(scope.owner())
    .bind(kind.as_str())
    .fetch_all(&mut *db)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let items = catalog_items(db, catalog, kind, &ids).await?;
    let items: Vec<Value> = rows
        .into_iter()
        .filter_map(|(id, added)| items.get(&id).map(|item| json!({"addedAt": added, "item": item})))
        .collect();
    Ok(json!({ "items": items }))
}

pub(crate) async fn set(
    db: &mut SqliteConnection,
    scope: Scope,
    kind: Kind,
    public_id: i64,
    on: bool,
    now_ms: i64,
) -> Result<(), Error> {
    let not_found = Error::NotFound(kind.as_str());
    let id = scope.private(public_id).ok_or(not_found)?;
    if !on {
        sqlx::query("DELETE FROM favourites WHERE user_id=? AND kind=? AND item_id=?")
            .bind(scope.owner())
            .bind(kind.as_str())
            .bind(id)
            .execute(db)
            .await?;
        return Ok(());
    }
    // `kind.view()` is one of three fixed names, never user input.
    let key: Option<String> =
        sqlx::query_scalar(&format!("SELECT key FROM {} WHERE id=?", kind.view()))
            .bind(id)
            .fetch_optional(&mut *db)
            .await?;
    let key = key.ok_or(Error::NotFound(kind.as_str()))?;
    sqlx::query(
        "INSERT INTO favourites(user_id,kind,item_id,item_key,added_at) VALUES(?,?,?,?,?)
         ON CONFLICT(user_id,kind,item_key) DO UPDATE SET item_id=excluded.item_id",
    )
    .bind(scope.owner())
    .bind(kind.as_str())
    .bind(id)
    .bind(key)
    .bind(now_ms)
    .execute(db)
    .await?;
    Ok(())
}
```

`Error::NotFound` takes `&'static str`, and `kind.as_str()` returns one. `not_found` is moved by
`ok_or`, so the second `ok_or` builds a new value.

- [ ] **Step 4: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-listening favourites`
Expected: 2 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): favourite tracks, albums and artists

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 4: Plays and history

**Files:**
- Create: `crates/tonearm-listening/src/plays.rs`
- Modify: `crates/tonearm-listening/src/lib.rs` (`mod plays;`)

**Interfaces:**
- Consumes: `NewPlay`, `Scope`, `Catalog`, `favourites::catalog_items`.
- Produces (crate-private):
  - `plays::record(db, scope, plays: Vec<NewPlay>, now_ms) -> Result<u64>`: the number newly
    recorded. At most 5,000 per batch.
  - `plays::list(db, scope, catalog, before: Option<i64>, limit: Option<i64>) -> Result<Value>`:
    `{"plays":[Play…],"next":n|null}`. Counted plays only, newest first. `Play` is
    `{id, trackId|null, track|null, startedAt, playedMs, title, artist, album}`.
  - `plays::remove(db, scope, id) -> Result<()>` (`NotFound("play")`), and
    `plays::clear(db, scope) -> Result<()>`.

- [ ] **Step 1: Write the failing tests in `src/plays.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestCatalog, Track};

    fn new(id: &str, track: i64, at: i64, counted: bool) -> NewPlay {
        NewPlay {
            id: id.into(),
            track_id: track,
            started_at: at,
            played_ms: 120_000,
            counted,
            title: Some("Sent title".into()),
            artist: Some("Sent artist".into()),
            album: Some("Sent album".into()),
        }
    }

    #[tokio::test]
    async fn records_once_lists_counted_newest_first_and_pages() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let batch = vec![new("a", 1, 1_000, true), new("b", 1, 2_000, false), new("c", 1, 3_000, true)];
        assert_eq!(record(&mut db, me, batch.clone(), 10_000).await.unwrap(), 3);
        assert_eq!(record(&mut db, me, batch, 10_000).await.unwrap(), 0, "a batch sent twice");
        let page = list(&mut db, me, &TestCatalog, None, Some(1)).await.unwrap();
        assert_eq!(page["plays"][0]["id"], "c");
        assert_eq!(page["plays"][0]["title"], "One", "library text wins over sent text");
        assert_eq!(page["plays"][0]["track"]["title"], "One");
        assert_eq!(page["next"], 3_000);
        let rest = list(&mut db, me, &TestCatalog, Some(3_000), Some(1)).await.unwrap();
        assert_eq!(rest["plays"][0]["id"], "a", "skips aren't listed");
        let end = list(&mut db, me, &TestCatalog, Some(1_000), Some(1)).await.unwrap();
        assert_eq!(end["plays"], serde_json::json!([]));
        assert_eq!(end["next"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn missing_tracks_keep_the_sent_text_and_bad_plays_are_refused() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        record(&mut db, me, vec![new("gone", 99, 1_000, true)], 10_000).await.unwrap();
        let page = list(&mut db, me, &TestCatalog, None, None).await.unwrap();
        assert_eq!(page["plays"][0]["trackId"], serde_json::Value::Null);
        assert_eq!(page["plays"][0]["track"], serde_json::Value::Null);
        assert_eq!(page["plays"][0]["artist"], "Sent artist");
        let future = record(&mut db, me, vec![new("f", 99, 400_000, true)], 10_000).await;
        assert!(matches!(future, Err(Error::Invalid(m)) if m == "A play can't start in the future."));
        let bad = record(&mut db, me, vec![new("no spaces", 99, 1, true)], 10_000).await;
        assert!(matches!(bad, Err(Error::Invalid(_))));
        let many = (0..5_001).map(|n| new(&format!("m{n}"), 99, 1, true)).collect();
        assert!(matches!(record(&mut db, me, many, 10_000).await, Err(Error::Invalid(_))));
    }

    #[tokio::test]
    async fn remove_and_clear_only_touch_the_owner() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        record(&mut db, Scope::Server(1), vec![new("a", 1, 1, true), new("b", 1, 2, true)], 10).await.unwrap();
        record(&mut db, Scope::Server(2), vec![new("x", 1, 1, true)], 10).await.unwrap();
        assert!(matches!(remove(&mut db, Scope::Server(2), "a").await, Err(Error::NotFound("play"))));
        remove(&mut db, Scope::Server(1), "a").await.unwrap();
        clear(&mut db, Scope::Server(1)).await.unwrap();
        let mine = list(&mut db, Scope::Server(1), &TestCatalog, None, None).await.unwrap();
        assert_eq!(mine["plays"], serde_json::json!([]));
        let theirs = list(&mut db, Scope::Server(2), &TestCatalog, None, None).await.unwrap();
        assert_eq!(theirs["plays"][0]["id"], "x");
    }
}
```

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p tonearm-listening plays`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src/plays.rs`**

```rust
use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::favourites::catalog_items;
use crate::{Catalog, Error, Kind, NewPlay, Scope, invalid};

pub(crate) const BATCH_LIMIT: usize = 5_000;
const FUTURE_SLACK_MS: i64 = 5 * 60_000;

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub(crate) async fn record(
    db: &mut SqliteConnection,
    scope: Scope,
    plays: Vec<NewPlay>,
    now_ms: i64,
) -> Result<u64, Error> {
    if plays.len() > BATCH_LIMIT {
        return Err(invalid("Send at most 5,000 plays at a time."));
    }
    for p in &plays {
        if !valid_id(&p.id) {
            return Err(invalid("Each play needs an id of letters, digits and dashes."));
        }
        if p.started_at > now_ms + FUTURE_SLACK_MS {
            return Err(invalid("A play can't start in the future."));
        }
        if p.played_ms < 0 {
            return Err(invalid("A play can't last less than nothing."));
        }
    }
    let mut recorded = 0;
    for p in plays {
        let track = scope.private(p.track_id);
        let known: Option<(i64, String, String, String, String)> = match track {
            Some(id) => sqlx::query_as(
                "SELECT id,key,title,artist,album FROM listening_tracks WHERE id=?",
            )
            .bind(id)
            .fetch_optional(&mut *db)
            .await?,
            None => None,
        };
        let (track_id, key, title, artist, album) = match known {
            Some((id, key, title, artist, album)) => (Some(id), key, title, artist, album),
            None => (
                None,
                String::new(),
                p.title.unwrap_or_else(|| "Unknown track".into()),
                p.artist.unwrap_or_else(|| "Unknown artist".into()),
                p.album.unwrap_or_else(|| "Unknown album".into()),
            ),
        };
        let done = sqlx::query(
            "INSERT OR IGNORE INTO plays(id,user_id,track_id,track_key,started_at,played_ms,counted,title,artist,album)
             VALUES(?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(&p.id)
        .bind(scope.owner())
        .bind(track_id)
        .bind(key)
        .bind(p.started_at)
        .bind(p.played_ms)
        .bind(p.counted)
        .bind(title)
        .bind(artist)
        .bind(album)
        .execute(&mut *db)
        .await?;
        recorded += done.rows_affected();
    }
    Ok(recorded)
}

type PlayRow = (String, Option<i64>, i64, i64, String, String, String);

pub(crate) async fn list<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    before: Option<i64>,
    limit: Option<i64>,
) -> Result<Value, Error> {
    let limit = limit.unwrap_or(100).clamp(1, 200);
    let rows: Vec<PlayRow> = sqlx::query_as(
        "SELECT id,track_id,started_at,played_ms,title,artist,album FROM plays
         WHERE user_id=? AND counted=1 AND started_at<? ORDER BY started_at DESC, id LIMIT ?",
    )
    .bind(scope.owner())
    .bind(before.unwrap_or(i64::MAX))
    .bind(limit)
    .fetch_all(&mut *db)
    .await?;
    let ids: Vec<i64> = rows.iter().filter_map(|r| r.1).collect();
    let tracks = catalog_items(db, catalog, Kind::Track, &ids).await?;
    let next = (rows.len() == usize::try_from(limit).unwrap_or(0))
        .then(|| rows.last().map(|r| r.2))
        .flatten();
    let plays: Vec<Value> = rows
        .into_iter()
        .map(|(id, track_id, started_at, played_ms, title, artist, album)| {
            let track = track_id.and_then(|t| tracks.get(&t).cloned());
            json!({
                "id": id,
                "trackId": track_id.filter(|_| track.is_some()).map(|t| scope.public(t)),
                "track": track,
                "startedAt": started_at,
                "playedMs": played_ms,
                "title": title,
                "artist": artist,
                "album": album,
            })
        })
        .collect();
    Ok(json!({ "plays": plays, "next": next }))
}

pub(crate) async fn remove(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<(), Error> {
    let done = sqlx::query("DELETE FROM plays WHERE id=? AND user_id=?")
        .bind(id)
        .bind(scope.owner())
        .execute(db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound("play"));
    }
    Ok(())
}

pub(crate) async fn clear(db: &mut SqliteConnection, scope: Scope) -> Result<(), Error> {
    sqlx::query("DELETE FROM plays WHERE user_id=?")
        .bind(scope.owner())
        .execute(db)
        .await?;
    Ok(())
}
```

- [ ] **Step 4: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-listening plays`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): record plays and list history

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Stats

**Files:**
- Create: `crates/tonearm-listening/src/stats.rs`
- Modify: `crates/tonearm-listening/src/lib.rs` (`mod stats;`)

**Interfaces:**
- Produces: `stats::stats(db, scope, catalog, period, now_ms) -> Result<Value>`:
  `{period, listenedMs, plays, artists:[{artist,plays}], albums:[{album,plays}], tracks:[{track,plays}]}`,
  10 of each. Only tracks still in the library rank; the totals include every counted play.

- [ ] **Step 1: Write the failing test in `src/stats.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY_MS;
    use crate::testing::{self, TestCatalog, Track};

    #[tokio::test]
    async fn ranks_within_the_period() {
        let pool = testing::db().await;
        let mut a = Track::new(1, "A1");
        a.artist = "Ann";
        a.album_artist = "Ann";
        a.album = "First";
        testing::add(&pool, &a).await;
        let mut b = Track::new(2, "B1");
        b.artist = "Bob";
        b.album_artist = "Bob";
        b.album = "Second";
        testing::add(&pool, &b).await;
        let now = 400 * DAY_MS;
        testing::play(&pool, 1, 1, &[now - DAY_MS, now - 2 * DAY_MS], true).await;
        testing::play(&pool, 1, 2, &[now - DAY_MS, now - 20 * DAY_MS, now - 21 * DAY_MS], true).await;
        testing::play(&pool, 1, 2, &[now - DAY_MS], false).await; // a skip: not counted
        let mut db = pool.acquire().await.unwrap();
        let week = stats(&mut db, Scope::Server(1), &TestCatalog, Period::Week, now).await.unwrap();
        assert_eq!(week["plays"], 3);
        assert_eq!(week["listenedMs"], 360_000);
        assert_eq!(week["tracks"][0]["track"]["title"], "A1");
        assert_eq!(week["tracks"][0]["plays"], 2);
        assert_eq!(week["artists"][0]["artist"]["name"], "Ann");
        let month = stats(&mut db, Scope::Server(1), &TestCatalog, Period::Month, now).await.unwrap();
        assert_eq!(month["tracks"][0]["track"]["title"], "B1");
        assert_eq!(month["albums"][0]["album"]["title"], "Second");
        assert_eq!(month["period"], "month");
        let other = stats(&mut db, Scope::Server(2), &TestCatalog, Period::All, now).await.unwrap();
        assert_eq!(other["plays"], 0);
    }
}
```

- [ ] **Step 2: Run it to make sure it fails**

Run: `cargo test -p tonearm-listening stats`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src/stats.rs`**

```rust
use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::favourites::catalog_items;
use crate::{Catalog, Error, Kind, Period, Scope};

const TOP: i64 = 10;

/// `group` is a fixed column of `listening_tracks`, never user input.
async fn top<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    kind: Kind,
    group: &str,
    since: i64,
) -> Result<Vec<Value>, Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(&format!(
        "SELECT t.{group}, count(*) AS n FROM plays p JOIN listening_tracks t ON t.id=p.track_id
         WHERE p.user_id=? AND p.counted=1 AND p.started_at>=?
         GROUP BY t.{group} ORDER BY n DESC, max(p.started_at) DESC LIMIT ?"
    ))
    .bind(scope.owner())
    .bind(since)
    .bind(TOP)
    .fetch_all(&mut *db)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let items = catalog_items(db, catalog, kind, &ids).await?;
    let field = kind.as_str();
    Ok(rows
        .into_iter()
        .filter_map(|(id, n)| items.get(&id).map(|item| json!({ field: item, "plays": n })))
        .collect())
}

pub(crate) async fn stats<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    period: Period,
    now_ms: i64,
) -> Result<Value, Error> {
    let since = period.since(now_ms);
    let (listened, plays): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(played_ms),0), count(*) FROM plays
         WHERE user_id=? AND counted=1 AND started_at>=?",
    )
    .bind(scope.owner())
    .bind(since)
    .fetch_one(&mut *db)
    .await?;
    let artists = top(db, scope, catalog, Kind::Artist, "artist_id", since).await?;
    let albums = top(db, scope, catalog, Kind::Album, "album_id", since).await?;
    let tracks = top(db, scope, catalog, Kind::Track, "id", since).await?;
    Ok(json!({
        "period": period,
        "listenedMs": listened,
        "plays": plays,
        "artists": artists,
        "albums": albums,
        "tracks": tracks,
    }))
}
```

- [ ] **Step 4: Run the test to make sure it passes**

Run: `cargo test -p tonearm-listening stats`
Expected: 1 passed. `testing::play` records 120,000 ms per counted play, so 3 plays in the week
give 360,000.

- [ ] **Step 5: Commit**

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): stats for a week, month, year or all time

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Smart playlist rules

**Files:**
- Create: `crates/tonearm-listening/src/rules.rs`
- Modify: `crates/tonearm-listening/src/lib.rs` (`pub mod rules;` and re-exports)

**Interfaces:**
- Produces:
  - Public serde types (camelCase JSON):
    - `Field::{Artist, AlbumArtist, Album, Title, Genre, Composer, Year, Codec, SampleRate, BitDepth, Lossless, Favourite, PlayCount, LastPlayed, Skips, DateAdded}`
    - `Op::{Is, IsNot, Contains, NotContains, Before, After, Between, AtLeast, AtMost, InTheLast, NotInTheLast}`
    - `Match::{All, Any}`
    - `Sort::{Random, MostPlayed, LeastPlayed, RecentlyPlayed, RecentlyAdded, Title, Artist, Album, Year}`
    - `Rule { field, op, value: serde_json::Value }`
    - `SmartRules { r#match, rules, sort, limit: Option<u32> }`
  - Crate-private: `rules::validate(&SmartRules) -> Result<Vec<Cond>>`,
    `rules::push_base(qb, owner, now)` (it ends right after `WHERE `),
    `rules::push_conds(qb, conds, m, now)`, `rules::push_order(qb, Sort, seed)`,
    `rules::daily_seed(now) -> i64`, `type Row = (i64, i64, Option<i64>)` (id, duration,
    artwork), and `rules::tracks(db, owner, &SmartRules, now) -> Result<Vec<Row>>`.
- Messages (exact, they're shown in the editor):
  - "Add at least one rule."
  - "A smart playlist can have at most 20 rules."
  - "Enter a limit between 1 and 10,000 tracks."
  - "Enter some text to match."
  - "Choose a codec."
  - "Enter a year between 1000 and 2999."
  - "Choose a sample rate."
  - "Choose a bit depth."
  - "Choose Yes or No."
  - "Enter a number between 0 and 100,000."
  - "Enter a number of days, weeks or months."
  - "That rule isn't supported." (a field/operator pair the editor never offers)

- [ ] **Step 1: Write the failing tests in `src/rules.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Track};
    use serde_json::json;

    fn rules(m: &str, list: serde_json::Value, sort: &str, limit: Option<u32>) -> SmartRules {
        serde_json::from_value(json!({"match": m, "rules": list, "sort": sort, "limit": limit})).unwrap()
    }

    async fn titles(pool: &sqlx::SqlitePool, r: &SmartRules, now: i64) -> Vec<String> {
        let mut db = pool.acquire().await.unwrap();
        let rows = tracks(&mut db, 1, r, now).await.unwrap();
        let mut out = Vec::new();
        for (id, _, _) in rows {
            out.push(sqlx::query_scalar("SELECT title FROM tracks WHERE id=?").bind(id).fetch_one(&mut *db).await.unwrap());
        }
        out
    }

    async fn library() -> sqlx::SqlitePool {
        let pool = testing::db().await;
        let mut jazz = Track::new(1, "Blue");
        jazz.genre = Some("Jazz");
        jazz.year = Some(1959);
        jazz.artist = "Miles";
        jazz.album_artist = "Miles";
        jazz.sample_rate = 96_000;
        jazz.bit_depth = Some(24);
        jazz.added_at = 10 * crate::DAY_MS;
        testing::add(&pool, &jazz).await;
        let mut rock = Track::new(2, "Loud");
        rock.genre = Some("Rock");
        rock.year = Some(1991);
        rock.codec = "mp3";
        rock.lossless = false;
        rock.bit_depth = None;
        rock.added_at = 95 * crate::DAY_MS;
        testing::add(&pool, &rock).await;
        let mut free = Track::new(3, "Free jazz");
        free.genre = Some("jazz fusion");
        free.year = Some(1975);
        free.added_at = 99 * crate::DAY_MS;
        testing::add(&pool, &free).await;
        pool
    }

    const NOW: i64 = 100 * crate::DAY_MS;

    #[tokio::test]
    async fn text_rules_ignore_case_and_any_or_all_combine() {
        let pool = library().await;
        let is = rules("all", json!([{"field":"genre","op":"is","value":"jazz"}]), "title", None);
        assert_eq!(titles(&pool, &is, NOW).await, ["Blue"]);
        let contains = rules("all", json!([{"field":"genre","op":"contains","value":"JAZZ"}]), "title", None);
        assert_eq!(titles(&pool, &contains, NOW).await, ["Blue", "Free jazz"]);
        let not = rules("all", json!([{"field":"genre","op":"notContains","value":"jazz"}]), "title", None);
        assert_eq!(titles(&pool, &not, NOW).await, ["Loud"]);
        let any = rules("any", json!([
            {"field":"year","op":"before","value":1960},
            {"field":"codec","op":"is","value":"MP3"}
        ]), "title", None);
        assert_eq!(titles(&pool, &any, NOW).await, ["Blue", "Loud"]);
        let all = rules("all", json!([
            {"field":"lossless","op":"is","value":true},
            {"field":"year","op":"between","value":[1970, 1960]}
        ]), "title", None);
        assert_eq!(titles(&pool, &all, NOW).await, Vec::<String>::new());
        let between = rules("all", json!([{"field":"year","op":"between","value":[1950, 1980]}]), "year", Some(1));
        assert_eq!(titles(&pool, &between, NOW).await, ["Blue"]);
    }

    #[tokio::test]
    async fn format_and_listening_rules() {
        let pool = library().await;
        let hires = rules("all", json!([
            {"field":"sampleRate","op":"atLeast","value":88200},
            {"field":"bitDepth","op":"is","value":24}
        ]), "title", None);
        assert_eq!(titles(&pool, &hires, NOW).await, ["Blue"]);
        testing::play(&pool, 1, 2, &[NOW - crate::DAY_MS, NOW - 2 * crate::DAY_MS], true).await;
        testing::play(&pool, 1, 3, &[NOW - 40 * crate::DAY_MS], true).await;
        testing::play(&pool, 1, 1, &[NOW - crate::DAY_MS; 1], false).await;
        sqlx::query("INSERT INTO favourites SELECT 1,'track',id,key,1 FROM listening_tracks WHERE id=3")
            .execute(&pool).await.unwrap();
        let played = rules("all", json!([{"field":"playCount","op":"atLeast","value":1}]), "mostPlayed", None);
        assert_eq!(titles(&pool, &played, NOW).await, ["Loud", "Free jazz"]);
        let recent = rules("all", json!([{"field":"lastPlayed","op":"inTheLast","value":{"amount":1,"unit":"weeks"}}]), "title", None);
        assert_eq!(titles(&pool, &recent, NOW).await, ["Loud"]);
        let stale = rules("all", json!([{"field":"lastPlayed","op":"notInTheLast","value":{"amount":1,"unit":"months"}}]), "title", None);
        assert_eq!(titles(&pool, &stale, NOW).await, ["Blue", "Free jazz"], "never played counts as not recent");
        let fav = rules("all", json!([{"field":"favourite","op":"is","value":true}]), "title", None);
        assert_eq!(titles(&pool, &fav, NOW).await, ["Free jazz"]);
        let skipped = rules("all", json!([{"field":"skips","op":"atLeast","value":1}]), "title", None);
        assert_eq!(titles(&pool, &skipped, NOW).await, ["Blue"]);
        let added = rules("all", json!([{"field":"dateAdded","op":"inTheLast","value":{"amount":7,"unit":"days"}}]), "recentlyAdded", None);
        assert_eq!(titles(&pool, &added, NOW).await, ["Free jazz", "Loud"]);
    }

    #[test]
    fn validation_messages() {
        let check = |list: serde_json::Value, limit: Option<u32>| match validate(&rules("all", list, "random", limit)) {
            Err(crate::Error::Invalid(m)) => m,
            other => panic!("expected an error, got {other:?}"),
        };
        assert_eq!(check(json!([]), None), "Add at least one rule.");
        let many: Vec<_> = (0..21).map(|_| json!({"field":"title","op":"contains","value":"a"})).collect();
        assert_eq!(check(json!(many), None), "A smart playlist can have at most 20 rules.");
        assert_eq!(check(json!([{"field":"title","op":"is","value":"a"}]), Some(0)), "Enter a limit between 1 and 10,000 tracks.");
        assert_eq!(check(json!([{"field":"title","op":"is","value":"  "}]), None), "Enter some text to match.");
        assert_eq!(check(json!([{"field":"year","op":"is","value":99}]), None), "Enter a year between 1000 and 2999.");
        assert_eq!(check(json!([{"field":"bitDepth","op":"is","value":20}]), None), "Choose a bit depth.");
        assert_eq!(check(json!([{"field":"lossless","op":"is","value":"yes"}]), None), "Choose Yes or No.");
        assert_eq!(check(json!([{"field":"playCount","op":"atLeast","value":-1}]), None), "Enter a number between 0 and 100,000.");
        assert_eq!(check(json!([{"field":"lastPlayed","op":"inTheLast","value":{"amount":0,"unit":"days"}}]), None), "Enter a number of days, weeks or months.");
        assert_eq!(check(json!([{"field":"title","op":"before","value":"a"}]), None), "That rule isn't supported.");
    }

    #[test]
    fn the_daily_seed_changes_once_a_day() {
        assert_eq!(daily_seed(5), daily_seed(crate::DAY_MS - 1));
        assert_ne!(daily_seed(5), daily_seed(crate::DAY_MS + 5));
    }
}
```

- [ ] **Step 2: Run them to make sure they fail**

Add `pub mod rules;` to `lib.rs`, plus
`pub use rules::{Field, Match, Op, Rule, SmartRules, Sort};`.

Run: `cargo test -p tonearm-listening rules`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src/rules.rs`**

```rust
//! Smart playlist rules: the JSON model, validation with the editor's messages, and
//! translation to SQL. Values are always bound; fields map to fixed column expressions.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

use crate::{DAY_MS, Error, invalid};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Artist,
    AlbumArtist,
    Album,
    Title,
    Genre,
    Composer,
    Year,
    Codec,
    SampleRate,
    BitDepth,
    Lossless,
    Favourite,
    PlayCount,
    LastPlayed,
    Skips,
    DateAdded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Is,
    IsNot,
    Contains,
    NotContains,
    Before,
    After,
    Between,
    AtLeast,
    AtMost,
    InTheLast,
    NotInTheLast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Match {
    All,
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    Random,
    MostPlayed,
    LeastPlayed,
    RecentlyPlayed,
    RecentlyAdded,
    Title,
    Artist,
    Album,
    Year,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub field: Field,
    pub op: Op,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartRules {
    pub r#match: Match,
    pub rules: Vec<Rule>,
    pub sort: Sort,
    pub limit: Option<u32>,
}

pub(crate) const MAX_RULES: usize = 20;
pub(crate) const MAX_TRACKS: u32 = 10_000;

/// A checked rule, ready to become SQL.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cond {
    Text { col: &'static str, op: Op, text: String },
    Num { col: &'static str, op: Op, a: i64, b: i64 },
    Bool { col: &'static str, on: bool },
    Since { col: &'static str, within: bool, ago_ms: i64 },
}

fn column(field: Field) -> &'static str {
    match field {
        Field::Artist => "t.artist",
        Field::AlbumArtist => "t.album_artist",
        Field::Album => "t.album",
        Field::Title => "t.title",
        Field::Genre => "t.genre",
        Field::Composer => "t.composer",
        Field::Year => "t.year",
        Field::Codec => "t.codec",
        Field::SampleRate => "t.sample_rate",
        Field::BitDepth => "t.bit_depth",
        Field::Lossless => "coalesce(t.lossless,0)",
        Field::Favourite => "(t.id IN (SELECT item_id FROM fav))",
        Field::PlayCount => "coalesce(s.plays,0)",
        Field::LastPlayed => "s.last_played",
        Field::Skips => "coalesce(s.skips,0)",
        Field::DateAdded => "t.added_at",
    }
}

fn int(v: &Value, range: std::ops::RangeInclusive<i64>, message: &str) -> Result<i64, Error> {
    v.as_i64().filter(|n| range.contains(n)).ok_or_else(|| invalid(message))
}

const YEAR: &str = "Enter a year between 1000 and 2999.";
const COUNT: &str = "Enter a number between 0 and 100,000.";
const AGO: &str = "Enter a number of days, weeks or months.";

fn ago(v: &Value) -> Result<i64, Error> {
    let amount = v.get("amount").and_then(Value::as_i64).filter(|n| (1..=1000).contains(n));
    let unit = match v.get("unit").and_then(Value::as_str) {
        Some("days") => Some(DAY_MS),
        Some("weeks") => Some(7 * DAY_MS),
        Some("months") => Some(30 * DAY_MS),
        _ => None,
    };
    match (amount, unit) {
        (Some(a), Some(u)) => Ok(a * u),
        _ => Err(invalid(AGO)),
    }
}

fn check(rule: &Rule) -> Result<Cond, Error> {
    use Field as F;
    use Op as O;
    let col = column(rule.field);
    let unsupported = || invalid("That rule isn't supported.");
    let v = &rule.value;
    Ok(match (rule.field, rule.op) {
        (F::Artist | F::AlbumArtist | F::Album | F::Title | F::Genre | F::Composer,
         O::Is | O::IsNot | O::Contains | O::NotContains) => {
            let text = v.as_str().map(str::trim).filter(|t| !t.is_empty() && t.len() <= 200)
                .ok_or_else(|| invalid("Enter some text to match."))?;
            Cond::Text { col, op: rule.op, text: text.to_owned() }
        }
        (F::Codec, O::Is | O::IsNot) => {
            let text = v.as_str().map(str::trim).filter(|t| !t.is_empty())
                .ok_or_else(|| invalid("Choose a codec."))?;
            Cond::Text { col, op: rule.op, text: text.to_owned() }
        }
        (F::Year, O::Is | O::IsNot | O::Before | O::After) => {
            Cond::Num { col, op: rule.op, a: int(v, 1000..=2999, YEAR)?, b: 0 }
        }
        (F::Year, O::Between) => {
            let pair = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| invalid(YEAR))?;
            let (a, b) = (int(&pair[0], 1000..=2999, YEAR)?, int(&pair[1], 1000..=2999, YEAR)?);
            Cond::Num { col, op: O::Between, a: a.min(b), b: a.max(b) }
        }
        (F::SampleRate, O::Is | O::AtLeast | O::AtMost) => {
            Cond::Num { col, op: rule.op, a: int(v, 1..=1_000_000, "Choose a sample rate.")?, b: 0 }
        }
        (F::BitDepth, O::Is | O::AtLeast | O::AtMost) => {
            let bits = v.as_i64().filter(|b| matches!(b, 16 | 24 | 32))
                .ok_or_else(|| invalid("Choose a bit depth."))?;
            Cond::Num { col, op: rule.op, a: bits, b: 0 }
        }
        (F::Lossless | F::Favourite, O::Is) => {
            Cond::Bool { col, on: v.as_bool().ok_or_else(|| invalid("Choose Yes or No."))? }
        }
        (F::PlayCount, O::Is | O::AtLeast | O::AtMost) | (F::Skips, O::AtLeast | O::AtMost) => {
            Cond::Num { col, op: rule.op, a: int(v, 0..=100_000, COUNT)?, b: 0 }
        }
        (F::LastPlayed | F::DateAdded, O::InTheLast | O::NotInTheLast) => {
            Cond::Since { col, within: rule.op == O::InTheLast, ago_ms: ago(v)? }
        }
        _ => return Err(unsupported()),
    })
}

/// # Errors
/// Returns the first problem as the message the editor shows.
pub(crate) fn validate(r: &SmartRules) -> Result<Vec<Cond>, Error> {
    if r.rules.is_empty() {
        return Err(invalid("Add at least one rule."));
    }
    if r.rules.len() > MAX_RULES {
        return Err(invalid("A smart playlist can have at most 20 rules."));
    }
    if r.limit.is_some_and(|l| l == 0 || l > MAX_TRACKS) {
        return Err(invalid("Enter a limit between 1 and 10,000 tracks."));
    }
    r.rules.iter().map(check).collect()
}

/// Starts `WITH s0 … SELECT t.id, t.duration_ms, t.artwork_id FROM listening_tracks t … WHERE `.
/// `s` has per-track `plays`, `plays30`, `plays90`, `last_played` and `skips` (90 days);
/// `fav` lists favourite track ids.
pub(crate) fn push_base(qb: &mut QueryBuilder<'_, Sqlite>, owner: i64, now: i64) {
    qb.push("WITH s0 AS (SELECT track_id, sum(counted) AS plays, sum(CASE WHEN counted=1 AND started_at>=");
    qb.push_bind(now - 30 * DAY_MS);
    qb.push(" THEN 1 ELSE 0 END) AS plays30, sum(CASE WHEN counted=1 AND started_at>=");
    qb.push_bind(now - 90 * DAY_MS);
    qb.push(" THEN 1 ELSE 0 END) AS plays90, max(CASE WHEN counted=1 THEN started_at END) AS last_played,");
    qb.push(" sum(CASE WHEN counted=0 AND started_at>=");
    qb.push_bind(now - 90 * DAY_MS);
    qb.push(" THEN 1 ELSE 0 END) AS skips FROM plays WHERE user_id=");
    qb.push_bind(owner);
    qb.push(" AND track_id IS NOT NULL GROUP BY track_id), fav AS (SELECT item_id FROM favourites WHERE user_id=");
    qb.push_bind(owner);
    qb.push(" AND kind='track' AND item_id IS NOT NULL)");
    qb.push(" SELECT t.id, t.duration_ms, t.artwork_id FROM listening_tracks t LEFT JOIN s0 s ON s.track_id=t.id WHERE ");
}

fn push_cond(qb: &mut QueryBuilder<'_, Sqlite>, c: &Cond, now: i64) {
    match c {
        Cond::Text { col, op, text } => {
            let lowered = format!("lower(coalesce({col},''))");
            match op {
                Op::Contains | Op::NotContains => {
                    qb.push(format!("instr({lowered}, lower("));
                    qb.push_bind(text.clone());
                    qb.push(if *op == Op::Contains { ")) > 0" } else { ")) = 0" });
                }
                _ => {
                    qb.push(format!("{lowered} {} lower(", if *op == Op::Is { "=" } else { "<>" }));
                    qb.push_bind(text.clone());
                    qb.push(")");
                }
            }
        }
        Cond::Num { col, op, a, b } => {
            match op {
                Op::IsNot => qb.push(format!("coalesce({col},-1) <> ")),
                Op::Before => qb.push(format!("{col} < ")),
                Op::After => qb.push(format!("{col} > ")),
                Op::AtLeast => qb.push(format!("{col} >= ")),
                Op::AtMost => qb.push(format!("{col} <= ")),
                Op::Between => qb.push(format!("{col} BETWEEN ")),
                _ => qb.push(format!("{col} = ")),
            };
            qb.push_bind(*a);
            if *op == Op::Between {
                qb.push(" AND ");
                qb.push_bind(*b);
            }
        }
        Cond::Bool { col, on } => {
            qb.push(format!("{col} = "));
            qb.push_bind(i64::from(*on));
        }
        Cond::Since { col, within, ago_ms } => {
            if *within {
                qb.push(format!("{col} >= "));
            } else {
                qb.push(format!("({col} IS NULL OR {col} < "));
            }
            qb.push_bind(now - ago_ms);
            if !within {
                qb.push(")");
            }
        }
    }
}

pub(crate) fn push_conds(qb: &mut QueryBuilder<'_, Sqlite>, conds: &[Cond], m: Match, now: i64) {
    qb.push("(");
    for (i, c) in conds.iter().enumerate() {
        if i > 0 {
            qb.push(if m == Match::All { " AND " } else { " OR " });
        }
        qb.push("(");
        push_cond(qb, c, now);
        qb.push(")");
    }
    qb.push(")");
}

/// A pseudo-random order that is stable for a day (SQLite has no XOR: a^b = (a|b)-(a&b)).
pub(crate) fn push_random(qb: &mut QueryBuilder<'_, Sqlite>, seed: i64) {
    qb.push("((((t.id | ");
    qb.push_bind(seed);
    qb.push(") - (t.id & ");
    qb.push_bind(seed);
    qb.push(")) * 2654435761) % 4294967296)");
}

pub(crate) const TIE_BREAK: &str =
    ", t.album_artist COLLATE NOCASE, t.album COLLATE NOCASE, t.disc, t.number, t.id";

pub(crate) fn push_order(qb: &mut QueryBuilder<'_, Sqlite>, sort: Sort, seed: i64) {
    qb.push(" ORDER BY ");
    match sort {
        Sort::Random => push_random(qb, seed),
        Sort::MostPlayed => {
            qb.push("coalesce(s.plays,0) DESC");
        }
        Sort::LeastPlayed => {
            qb.push("coalesce(s.plays,0) ASC");
        }
        Sort::RecentlyPlayed => {
            qb.push("s.last_played IS NULL, s.last_played DESC");
        }
        Sort::RecentlyAdded => {
            qb.push("t.added_at DESC");
        }
        Sort::Title => {
            qb.push("t.title COLLATE NOCASE");
        }
        Sort::Artist => {
            qb.push("t.artist COLLATE NOCASE");
        }
        Sort::Album => {
            qb.push("t.album COLLATE NOCASE");
        }
        Sort::Year => {
            qb.push("t.year IS NULL, t.year");
        }
    }
    qb.push(TIE_BREAK);
}

#[must_use]
pub(crate) fn daily_seed(now: i64) -> i64 {
    (now.div_euclid(DAY_MS).wrapping_mul(2_654_435_761)).rem_euclid(4_294_967_296)
}

/// A track in a list: id, duration and album artwork id.
pub(crate) type Row = (i64, i64, Option<i64>);

pub(crate) async fn tracks(
    db: &mut SqliteConnection,
    owner: i64,
    r: &SmartRules,
    now: i64,
) -> Result<Vec<Row>, Error> {
    let conds = validate(r)?;
    let mut qb = QueryBuilder::new("");
    push_base(&mut qb, owner, now);
    push_conds(&mut qb, &conds, r.r#match, now);
    push_order(&mut qb, r.sort, daily_seed(now));
    qb.push(" LIMIT ");
    qb.push_bind(i64::from(r.limit.unwrap_or(MAX_TRACKS)));
    Ok(qb.build_query_as::<Row>().fetch_all(db).await?)
}
```

`push_order` with `Sort::Title` and the other plain columns gives e.g.
`ORDER BY t.title COLLATE NOCASE, t.album_artist …`. Year sorting in the test `between … "year"`
with limit 1 returns the oldest match, "Blue" (1959).

- [ ] **Step 4: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-listening rules`
Expected: 4 passed. Check these if they fail:
- `format_and_listening_rules` plays track 2 twice, track 3 once (40 days ago) and skips track 1
  once.
- "Most played" orders Loud (2) before Free jazz (1). Blue has 0 counted plays, so the
  `playCount ≥ 1` rule leaves it out.
- `dateAdded in the last 7 days` with NOW = day 100 matches day 95 and day 99, newest first.

- [ ] **Step 5: Commit**

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): smart playlist rules and their SQL

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 7: Smart playlists and ready-made mixes

**Files:**
- Create: `crates/tonearm-listening/src/smart.rs`, `crates/tonearm-listening/src/mixes.rs`
- Modify: `crates/tonearm-listening/src/lib.rs` (`mod smart; mod mixes;`)

**Interfaces:**
- Consumes: `rules::{validate, tracks, push_base, push_random, daily_seed, TIE_BREAK, Row}`,
  `favourites::catalog_items`, `SmartInput`.
- Produces (crate-private):
  - `smart::get(db, scope, id) -> Value`: `{id, name, rules, updatedAt}`.
  - `smart::create(db, scope, SmartInput, now) -> Value` and `smart::update(db, scope, id, SmartInput, now) -> Value`.
  - `smart::delete(db, scope, id)` and `smart::preview(db, scope, &SmartRules, now) -> Value`
    (`{trackCount, durationMs}`).
  - `mixes::list(db, scope, now) -> Vec<Value>`: `MixSummary {id, kind: "mix"|"smart", name, description, trackCount, durationMs, artworkIds}`.
  - `mixes::open(db, scope, catalog, id, now) -> Value`: `{mix: MixSummary, tracks: [Track]}`.
- Errors: `NotFound("smart playlist")`, `NotFound("mix")`, and the messages
  "Enter a name for this smart playlist." and "You can have at most 200 smart playlists."

- [ ] **Step 1: Write the failing tests**

At the bottom of `src/smart.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Track};
    use serde_json::json;

    fn input(name: &str) -> SmartInput {
        serde_json::from_value(json!({
            "name": name,
            "rules": {"match":"all","rules":[{"field":"title","op":"contains","value":"o"}],"sort":"title","limit":null}
        })).unwrap()
    }

    #[tokio::test]
    async fn create_edit_preview_and_delete() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        testing::add(&pool, &Track::new(2, "Two")).await;
        testing::add(&pool, &Track::new(3, "Three")).await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        assert!(matches!(create(&mut db, me, input("  "), 1).await, Err(Error::Invalid(m)) if m == "Enter a name for this smart playlist."));
        let made = create(&mut db, me, input("  With o  "), 1).await.unwrap();
        assert_eq!(made["name"], "With o");
        let id = made["id"].as_str().unwrap().to_owned();
        let preview = preview(&mut db, me, &input("x").rules, 1).await.unwrap();
        assert_eq!(preview, json!({"trackCount": 2, "durationMs": 400_000}));
        let edited = update(&mut db, me, &id, input("Renamed"), 2).await.unwrap();
        assert_eq!(edited["name"], "Renamed");
        assert_eq!(edited["updatedAt"], 2);
        assert!(matches!(get(&mut db, Scope::Server(2), &id).await, Err(Error::NotFound("smart playlist"))));
        delete(&mut db, me, &id).await.unwrap();
        assert!(matches!(delete(&mut db, me, &id).await, Err(Error::NotFound("smart playlist"))));
    }

    #[tokio::test]
    async fn at_most_200() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        for n in 0..200 {
            sqlx::query("INSERT INTO smart_playlists(user_id,name,rules,created_at,updated_at) VALUES(1,?,'{}',0,0)")
                .bind(format!("s{n}")).execute(&mut *db).await.unwrap();
        }
        let full = create(&mut db, Scope::Server(1), input("One more"), 1).await;
        assert!(matches!(full, Err(Error::Invalid(m)) if m == "You can have at most 200 smart playlists."));
    }
}
```

At the bottom of `src/mixes.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestCatalog, Track};
    use crate::{DAY_MS, Kind, favourites};

    const NOW: i64 = 400 * DAY_MS;
    const TITLES: [&str; 9] = ["", "A", "B", "C", "D", "E", "Old", "Skipped", "New"];

    async fn library() -> sqlx::SqlitePool {
        let pool = testing::db().await;
        for id in 1..=8_i64 {
            let mut t = Track::new(id, TITLES[usize::try_from(id).unwrap()]);
            t.added_at = if id <= 2 { NOW - 10 * DAY_MS } else { 0 };
            if id == 8 {
                t.artist = "Solo";
                t.album_artist = "Solo";
                t.album = "Alone";
            }
            testing::add(&pool, &t).await;
        }
        for id in 1..=5 {
            testing::play(&pool, 1, id, &[NOW - DAY_MS, NOW - 2 * DAY_MS], true).await;
        }
        let old: Vec<i64> = (200..205).map(|d| NOW - d * DAY_MS).collect();
        testing::play(&pool, 1, 6, &old, true).await;
        testing::play(&pool, 1, 7, &[NOW - DAY_MS, NOW - 2 * DAY_MS, NOW - 3 * DAY_MS], false).await;
        pool
    }

    fn ids(list: &[Value]) -> Vec<String> {
        list.iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect()
    }

    #[tokio::test]
    async fn mixes_appear_when_they_have_enough_tracks() {
        let pool = library().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let all = list(&mut db, me, NOW).await.unwrap();
        // Most played needs 5 tracks with 3+ plays; Favourites needs a favourite.
        // Never played leaves out "Skipped" (3 recent skips, no recent play).
        assert_eq!(ids(&all), ["on-repeat", "rediscover", "recently-added", "never-played"]);
        assert_eq!(all[0]["trackCount"], 5);
        assert_eq!(all[0]["kind"], "mix");
        assert_eq!(all[0]["name"], "On repeat");
        let never = open(&mut db, me, &TestCatalog, "never-played", NOW).await.unwrap();
        assert_eq!(never["tracks"], serde_json::json!([{"id": 8, "title": "New"}]));

        favourites::set(&mut db, me, Kind::Track, 8, true, NOW).await.unwrap();
        favourites::set(&mut db, me, Kind::Artist, 2, true, NOW).await.unwrap();
        let all = list(&mut db, me, NOW).await.unwrap();
        assert_eq!(ids(&all)[4..], ["favourites", "artist-2"]);
        assert_eq!(all[5]["name"], "Solo mix");
        let solo = open(&mut db, me, &TestCatalog, "artist-2", NOW).await.unwrap();
        assert_eq!(solo["mix"]["description"], "Solo, favourites and most played first");
        assert_eq!(solo["tracks"][0]["title"], "New");
        assert!(matches!(open(&mut db, me, &TestCatalog, "nope", NOW).await, Err(Error::NotFound("mix"))));
    }

    #[tokio::test]
    async fn random_mixes_keep_their_order_for_a_day() {
        let pool = library().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        for id in 1..=5 {
            favourites::set(&mut db, me, Kind::Track, id, true, NOW).await.unwrap();
        }
        let a = open(&mut db, me, &TestCatalog, "favourites", NOW).await.unwrap();
        let b = open(&mut db, me, &TestCatalog, "favourites", NOW + 1_000).await.unwrap();
        assert_eq!(a, b);
        assert_eq!(a["tracks"].as_array().unwrap().len(), 5);
        // Some later day orders them differently.
        let mut changed = false;
        for day in 1..=10 {
            let c = open(&mut db, me, &TestCatalog, "favourites", NOW + day * DAY_MS).await.unwrap();
            changed |= c["tracks"] != a["tracks"];
        }
        assert!(changed, "the order changes from day to day");
    }

    #[tokio::test]
    async fn smart_playlists_are_listed_after_mixes_even_when_empty() {
        let pool = library().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let made = crate::smart::create(&mut db, me, serde_json::from_value(serde_json::json!({
            "name": "Nothing",
            "rules": {"match":"all","rules":[{"field":"genre","op":"is","value":"Polka"}],"sort":"random","limit":null}
        })).unwrap(), NOW).await.unwrap();
        let all = list(&mut db, me, NOW).await.unwrap();
        let last = all.last().unwrap();
        assert_eq!(last["id"], format!("smart-{}", made["id"].as_str().unwrap()));
        assert_eq!(last["kind"], "smart");
        assert_eq!(last["trackCount"], 0);
    }
}
```

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p tonearm-listening smart mixes`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src/smart.rs`**

```rust
use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::rules::{self, Row, SmartRules};
use crate::{Error, Scope, SmartInput, invalid};

pub(crate) const MAX_SMART: i64 = 200;

fn valid_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(invalid("Enter a name for this smart playlist."));
    }
    Ok(name.to_owned())
}

type SmartRow = (String, String, String, i64);

async fn row(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<SmartRow, Error> {
    sqlx::query_as("SELECT id,name,rules,updated_at FROM smart_playlists WHERE id=? AND user_id=?")
        .bind(id)
        .bind(scope.owner())
        .fetch_optional(db)
        .await?
        .ok_or(Error::NotFound("smart playlist"))
}

fn to_json((id, name, rules, updated_at): SmartRow) -> Result<Value, Error> {
    Ok(json!({
        "id": id,
        "name": name,
        "rules": serde_json::from_str::<Value>(&rules)?,
        "updatedAt": updated_at,
    }))
}

pub(crate) async fn get(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<Value, Error> {
    to_json(row(db, scope, id).await?)
}

/// The stored rules and name of one smart playlist, for its track list.
pub(crate) async fn stored(
    db: &mut SqliteConnection,
    scope: Scope,
    id: &str,
) -> Result<(String, SmartRules), Error> {
    let (_, name, rules, _) = row(db, scope, id).await?;
    Ok((name, serde_json::from_str(&rules)?))
}

pub(crate) async fn create(
    db: &mut SqliteConnection,
    scope: Scope,
    input: SmartInput,
    now: i64,
) -> Result<Value, Error> {
    let name = valid_name(&input.name)?;
    rules::validate(&input.rules)?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM smart_playlists WHERE user_id=?")
        .bind(scope.owner())
        .fetch_one(&mut *db)
        .await?;
    if count >= MAX_SMART {
        return Err(invalid("You can have at most 200 smart playlists."));
    }
    let id: String = sqlx::query_scalar(
        "INSERT INTO smart_playlists(user_id,name,rules,created_at,updated_at) VALUES(?,?,?,?,?) RETURNING id",
    )
    .bind(scope.owner())
    .bind(name)
    .bind(serde_json::to_string(&input.rules)?)
    .bind(now)
    .bind(now)
    .fetch_one(&mut *db)
    .await?;
    get(db, scope, &id).await
}

pub(crate) async fn update(
    db: &mut SqliteConnection,
    scope: Scope,
    id: &str,
    input: SmartInput,
    now: i64,
) -> Result<Value, Error> {
    let name = valid_name(&input.name)?;
    rules::validate(&input.rules)?;
    row(db, scope, id).await?;
    sqlx::query("UPDATE smart_playlists SET name=?, rules=?, updated_at=? WHERE id=? AND user_id=?")
        .bind(name)
        .bind(serde_json::to_string(&input.rules)?)
        .bind(now)
        .bind(id)
        .bind(scope.owner())
        .execute(&mut *db)
        .await?;
    get(db, scope, id).await
}

pub(crate) async fn delete(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<(), Error> {
    let done = sqlx::query("DELETE FROM smart_playlists WHERE id=? AND user_id=?")
        .bind(id)
        .bind(scope.owner())
        .execute(db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound("smart playlist"));
    }
    Ok(())
}

pub(crate) async fn preview(
    db: &mut SqliteConnection,
    scope: Scope,
    r: &SmartRules,
    now: i64,
) -> Result<Value, Error> {
    let rows: Vec<Row> = rules::tracks(db, scope.owner(), r, now).await?;
    Ok(json!({
        "trackCount": rows.len(),
        "durationMs": rows.iter().map(|r| r.1).sum::<i64>(),
    }))
}
```

- [ ] **Step 4: Implement `src/mixes.rs`**

```rust
//! Ready-made mixes, per favourite artist, and the summaries the You tab shows.
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection};

use crate::favourites::catalog_items;
use crate::rules::{self, Row, TIE_BREAK, daily_seed, push_base, push_random};
use crate::{Catalog, DAY_MS, Error, Kind, Scope, smart};

/// Tracks skipped 3+ times in 90 days without a counted play in that time are left out.
const NOT_SKIPPED: &str = "NOT (coalesce(s.skips,0) >= 3 AND coalesce(s.plays90,0) = 0)";

#[derive(Clone, Copy)]
enum Order {
    Plays30,
    Plays,
    Random,
    Added,
    Artist,
}

struct Def {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    filter: &'static str,
    added_within_days: Option<i64>,
    order: Order,
    limit: i64,
    /// Hidden below this many tracks.
    min: usize,
}

const MIXES: [Def; 6] = [
    Def { id: "on-repeat", name: "On repeat", description: "Your most played tracks of the last 30 days",
          filter: "coalesce(s.plays30,0) >= 2", added_within_days: None, order: Order::Plays30, limit: 50, min: 5 },
    Def { id: "most-played", name: "Most played", description: "Your most played tracks of all time",
          filter: "coalesce(s.plays,0) >= 3", added_within_days: None, order: Order::Plays, limit: 100, min: 5 },
    Def { id: "rediscover", name: "Rediscover", description: "Played a lot, but not in the last 3 months",
          filter: "coalesce(s.plays,0) >= 5 AND coalesce(s.plays90,0) = 0", added_within_days: None, order: Order::Random, limit: 50, min: 1 },
    Def { id: "recently-added", name: "Recently added", description: "New in the library in the last 60 days",
          filter: "", added_within_days: Some(60), order: Order::Added, limit: 100, min: 1 },
    Def { id: "never-played", name: "Never played", description: "Music you haven't played yet",
          filter: "coalesce(s.plays,0) = 0", added_within_days: None, order: Order::Random, limit: 100, min: 1 },
    Def { id: "favourites", name: "Favourites shuffle", description: "Your favourite tracks, shuffled",
          filter: "t.id IN (SELECT item_id FROM fav)", added_within_days: None, order: Order::Random, limit: 200, min: 1 },
];

const ARTIST: Def = Def {
    id: "artist", name: "", description: "", filter: "", added_within_days: None,
    order: Order::Artist, limit: 50, min: 1,
};
const ARTIST_MIXES: i64 = 8;

async fn rows(
    db: &mut SqliteConnection,
    owner: i64,
    def: &Def,
    artist: Option<i64>,
    now: i64,
) -> Result<Vec<Row>, Error> {
    let mut qb = QueryBuilder::new("");
    push_base(&mut qb, owner, now);
    qb.push(NOT_SKIPPED);
    if !def.filter.is_empty() {
        qb.push(" AND ");
        qb.push(def.filter);
    }
    if let Some(days) = def.added_within_days {
        qb.push(" AND t.added_at >= ");
        qb.push_bind(now - days * DAY_MS);
    }
    if let Some(a) = artist {
        qb.push(" AND (t.artist_id = ");
        qb.push_bind(a);
        qb.push(" OR t.album_artist_id = ");
        qb.push_bind(a);
        qb.push(")");
    }
    qb.push(" ORDER BY ");
    match def.order {
        Order::Plays30 => {
            qb.push("s.plays30 DESC, s.last_played DESC");
        }
        Order::Plays => {
            qb.push("s.plays DESC, s.last_played DESC");
        }
        Order::Random => push_random(&mut qb, daily_seed(now)),
        Order::Added => {
            qb.push("t.added_at DESC");
        }
        Order::Artist => {
            qb.push("(t.id IN (SELECT item_id FROM fav)) DESC, coalesce(s.plays,0) DESC, ");
            push_random(&mut qb, daily_seed(now));
        }
    }
    qb.push(TIE_BREAK);
    qb.push(" LIMIT ");
    qb.push_bind(def.limit);
    Ok(qb.build_query_as::<Row>().fetch_all(db).await?)
}

/// Favourite artists with a mix, most played first.
async fn favourite_artists(db: &mut SqliteConnection, owner: i64) -> Result<Vec<(i64, String)>, Error> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.name FROM favourites f JOIN listening_artists a ON a.id=f.item_id
         WHERE f.user_id=? AND f.kind='artist'
         ORDER BY (SELECT count(*) FROM plays p JOIN listening_tracks t ON t.id=p.track_id
                   WHERE p.user_id=f.user_id AND p.counted=1
                     AND (t.artist_id=a.id OR t.album_artist_id=a.id)) DESC,
                  f.added_at DESC
         LIMIT ?",
    )
    .bind(owner)
    .bind(ARTIST_MIXES)
    .fetch_all(db)
    .await?)
}

fn summary(scope: Scope, id: &str, kind: &str, name: &str, description: &str, rows: &[Row]) -> Value {
    let mut art: Vec<i64> = Vec::new();
    for (_, _, a) in rows {
        if let Some(a) = a
            && !art.contains(a)
        {
            art.push(*a);
            if art.len() == 4 {
                break;
            }
        }
    }
    json!({
        "id": id,
        "kind": kind,
        "name": name,
        "description": description,
        "trackCount": rows.len(),
        "durationMs": rows.iter().map(|r| r.1).sum::<i64>(),
        "artworkIds": art.into_iter().map(|a| scope.public(a)).collect::<Vec<_>>(),
    })
}

fn artist_texts(name: &str) -> (String, String) {
    (format!("{name} mix"), format!("{name}, favourites and most played first"))
}

pub(crate) async fn list(db: &mut SqliteConnection, scope: Scope, now: i64) -> Result<Vec<Value>, Error> {
    let owner = scope.owner();
    let mut out = Vec::new();
    for def in &MIXES {
        let found = rows(db, owner, def, None, now).await?;
        if found.len() >= def.min {
            out.push(summary(scope, def.id, "mix", def.name, def.description, &found));
        }
    }
    for (artist, name) in favourite_artists(db, owner).await? {
        let found = rows(db, owner, &ARTIST, Some(artist), now).await?;
        if !found.is_empty() {
            let (title, description) = artist_texts(&name);
            out.push(summary(scope, &format!("artist-{artist}"), "mix", &title, &description, &found));
        }
    }
    let smart: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id,name,rules FROM smart_playlists WHERE user_id=? ORDER BY updated_at DESC, id",
    )
    .bind(owner)
    .fetch_all(&mut *db)
    .await?;
    for (id, name, stored) in smart {
        let found = match serde_json::from_str(&stored) {
            Ok(r) => rules::tracks(db, owner, &r, now).await.unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        out.push(summary(scope, &format!("smart-{id}"), "smart", &name, "Smart playlist", &found));
    }
    Ok(out)
}

pub(crate) async fn open<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    id: &str,
    now: i64,
) -> Result<Value, Error> {
    let owner = scope.owner();
    let (mix, found) = if let Some(def) = MIXES.iter().find(|d| d.id == id) {
        let found = rows(db, owner, def, None, now).await?;
        (summary(scope, def.id, "mix", def.name, def.description, &found), found)
    } else if let Some(artist) = id.strip_prefix("artist-").and_then(|a| a.parse::<i64>().ok()) {
        let name: String = sqlx::query_scalar("SELECT name FROM listening_artists WHERE id=?")
            .bind(artist)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::NotFound("mix"))?;
        let found = rows(db, owner, &ARTIST, Some(artist), now).await?;
        let (title, description) = artist_texts(&name);
        (summary(scope, id, "mix", &title, &description, &found), found)
    } else if let Some(smart_id) = id.strip_prefix("smart-") {
        let (name, r) = smart::stored(db, scope, smart_id).await?;
        let found = rules::tracks(db, owner, &r, now).await?;
        (summary(scope, id, "smart", &name, "Smart playlist", &found), found)
    } else {
        return Err(Error::NotFound("mix"));
    };
    let ids: Vec<i64> = found.iter().map(|r| r.0).collect();
    let items = catalog_items(db, catalog, Kind::Track, &ids).await?;
    let tracks: Vec<Value> = ids.iter().filter_map(|id| items.get(id).cloned()).collect();
    Ok(json!({ "mix": mix, "tracks": tracks }))
}
```

- [ ] **Step 5: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-listening smart mixes`
Expected: 5 passed. Things to check if they fail:
- In `testing::add`, the artist "Artist" gets id 1 and "Solo" id 2, so the artist mix id is
  `artist-2`.
- The skipped track (id 7) has `skips` 3 and `plays90` 0, so it's left out of "Never played".
- Track 6's five plays are 200+ days old, so "Rediscover" has 1 track and shows (min 1). "Most
  played" has only track 6 with 3+ plays, so it's hidden (min 5).

- [ ] **Step 6: Commit**

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): ready-made mixes and smart playlists

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 8: Requests, routing and `execute`

**Files:**
- Create: `crates/tonearm-listening/src/route.rs`
- Modify: `crates/tonearm-listening/src/lib.rs`

**Interfaces:**
- Produces (public):
  - `Request` enum (below), `Request::writes(&self) -> bool`.
  - `route::request(method, path_with_query, body: Option<Value>) -> Result<Request, Error>`,
    re-exported as `tonearm_listening::request`.
  - `execute(pool, scope, catalog, Request, now_ms) -> Result<Option<Value>, Error>`: `None` means
    204 No Content.
  - `record_plays(pool, scope, Vec<NewPlay>, now_ms) -> Result<u64, Error>`, for server receivers.
  - `now_ms() -> i64`.
- Paths (relative to `/api/v1` on the server; the device bridge sends the same paths):
  - `GET favourites/ids`, `GET favourites?kind=`, `PUT|DELETE favourites/{kind}/{id}`
  - `POST plays`, `GET plays?before=&limit=`, `DELETE plays/{id}`, `DELETE plays`
  - `GET stats?period=`
  - `GET mixes`, `GET mixes/{id}`
  - `POST smart-playlists`, `POST smart-playlists/preview`,
    `GET|PUT|DELETE smart-playlists/{id}`

- [ ] **Step 1: Write the failing tests**

Append to the `tests` module in `src/lib.rs`:

```rust
    use serde_json::json;

    async fn run(pool: &sqlx::SqlitePool, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<Option<serde_json::Value>, Error> {
        let req = request(method, path, body)?;
        execute(pool, Scope::Server(1), &testing::TestCatalog, req, 100 * DAY_MS).await
    }

    #[tokio::test]
    async fn requests_route_to_every_feature() {
        let pool = testing::db().await;
        testing::add(&pool, &testing::Track::new(1, "One")).await;
        assert_eq!(run(&pool, "PUT", "favourites/track/1", None).await.unwrap(), None);
        assert_eq!(run(&pool, "GET", "favourites/ids", None).await.unwrap().unwrap()["tracks"], json!([1]));
        let list = run(&pool, "GET", "favourites?kind=track", None).await.unwrap().unwrap();
        assert_eq!(list["items"][0]["item"]["title"], "One");
        let plays = json!({"plays":[{"id":"x1","trackId":1,"startedAt":5,"playedMs":100000,"counted":true}]});
        assert_eq!(run(&pool, "POST", "plays", Some(plays)).await.unwrap().unwrap(), json!({"recorded": 1}));
        let page = run(&pool, "GET", "plays?limit=5", None).await.unwrap().unwrap();
        assert_eq!(page["plays"][0]["id"], "x1");
        assert_eq!(run(&pool, "GET", "stats?period=all", None).await.unwrap().unwrap()["plays"], 1);
        let made = run(&pool, "POST", "smart-playlists", Some(json!({"name":"S","rules":{"match":"any","rules":[{"field":"favourite","op":"is","value":true}],"sort":"title","limit":10}}))).await.unwrap().unwrap();
        let id = made["id"].as_str().unwrap().to_owned();
        let preview = run(&pool, "POST", "smart-playlists/preview", Some(json!({"rules": made["rules"]}))).await.unwrap().unwrap();
        assert_eq!(preview["trackCount"], 1);
        let mixes = run(&pool, "GET", "mixes", None).await.unwrap().unwrap();
        assert!(mixes.as_array().unwrap().iter().any(|m| m["id"] == format!("smart-{id}")));
        let opened = run(&pool, "GET", &format!("mixes/smart-{id}"), None).await.unwrap().unwrap();
        assert_eq!(opened["tracks"][0]["title"], "One");
        assert_eq!(run(&pool, "DELETE", &format!("smart-playlists/{id}"), None).await.unwrap(), None);
        assert_eq!(run(&pool, "DELETE", "plays/x1", None).await.unwrap(), None);
        assert_eq!(run(&pool, "DELETE", "plays", None).await.unwrap(), None);
        assert_eq!(run(&pool, "DELETE", "favourites/track/1", None).await.unwrap(), None);
    }

    #[test]
    fn bad_routes_are_refused() {
        for (method, path) in [
            ("GET", "favourites?kind=song"),
            ("GET", "favourites"),
            ("PUT", "favourites/track/x"),
            ("GET", "plays?limit=many"),
            ("GET", "stats?period=decade"),
            ("GET", "mixes/../x"),
            ("PATCH", "plays"),
            ("GET", "playlists"),
        ] {
            assert!(matches!(request(method, path, None), Err(Error::Route)), "{method} {path}");
        }
        assert!(matches!(request("POST", "plays", Some(json!({"plays": 3}))), Err(Error::Body(_))));
    }
```

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p tonearm-listening requests bad_routes`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src/route.rs`**

```rust
use serde_json::Value;

use crate::{Error, Kind, NewPlays, Period, Preview, Request};

fn segment_ok(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(k, v)| (k == name).then_some(v))
}

fn number(query: &str, name: &str) -> Result<Option<i64>, Error> {
    param(query, name)
        .map(|v| v.parse().map_err(|_| Error::Route))
        .transpose()
}

/// Parses a request the way both the server routes and the device bridge receive it.
///
/// # Errors
/// [`Error::Route`] for unknown paths, methods or parameters; [`Error::Body`] for a
/// malformed body.
pub fn request(method: &str, path: &str, body: Option<Value>) -> Result<Request, Error> {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let segments: Vec<&str> = path.split('/').collect();
    if !segments.iter().all(|s| segment_ok(s)) {
        return Err(Error::Route);
    }
    let body = body.unwrap_or(Value::Null);
    let id = |s: &str| s.to_owned();
    Ok(match (method, segments.as_slice()) {
        ("GET", ["favourites", "ids"]) => Request::FavouriteIds,
        ("GET", ["favourites"]) => {
            Request::Favourites(Kind::parse(param(query, "kind").ok_or(Error::Route)?)?)
        }
        ("PUT" | "DELETE", ["favourites", kind, item]) => Request::Favourite {
            kind: Kind::parse(kind)?,
            id: item.parse().map_err(|_| Error::Route)?,
            on: method == "PUT",
        },
        ("POST", ["plays"]) => Request::RecordPlays(serde_json::from_value::<NewPlays>(body)?.plays),
        ("GET", ["plays"]) => Request::Plays {
            before: number(query, "before")?,
            limit: number(query, "limit")?,
        },
        ("DELETE", ["plays"]) => Request::ClearPlays,
        ("DELETE", ["plays", play]) => Request::RemovePlay(id(play)),
        ("GET", ["stats"]) => Request::Stats(Period::parse(param(query, "period").unwrap_or("week"))?),
        ("GET", ["mixes"]) => Request::Mixes,
        ("GET", ["mixes", mix]) => Request::Mix(id(mix)),
        ("POST", ["smart-playlists", "preview"]) => {
            Request::Preview(serde_json::from_value::<Preview>(body)?.rules)
        }
        ("POST", ["smart-playlists"]) => Request::CreateSmart(serde_json::from_value(body)?),
        ("GET", ["smart-playlists", s]) => Request::Smart(id(s)),
        ("PUT", ["smart-playlists", s]) => Request::UpdateSmart(id(s), serde_json::from_value(body)?),
        ("DELETE", ["smart-playlists", s]) => Request::DeleteSmart(id(s)),
        _ => return Err(Error::Route),
    })
}
```

`"mixes/../x"` fails `segment_ok` (`..` has dots), and `"GET favourites"` without `kind` fails
`param`.

- [ ] **Step 4: Add `Request`, `execute`, `record_plays` and `now_ms` to `src/lib.rs`**

Add these modules: `mod favourites; mod mixes; mod plays; mod route; mod smart; mod stats;`, and
`pub use route::request;`. Then:

```rust
use serde_json::{Value, json};
use sqlx::SqlitePool;

/// One listening request, from an API route or the device bridge.
#[derive(Debug)]
pub enum Request {
    FavouriteIds,
    Favourites(Kind),
    Favourite { kind: Kind, id: i64, on: bool },
    RecordPlays(Vec<NewPlay>),
    Plays { before: Option<i64>, limit: Option<i64> },
    RemovePlay(String),
    ClearPlays,
    Stats(Period),
    Mixes,
    Mix(String),
    Smart(String),
    CreateSmart(SmartInput),
    UpdateSmart(String, SmartInput),
    DeleteSmart(String),
    Preview(rules::SmartRules),
}

impl Request {
    /// Changes something, so it needs a write transaction (and on the server, `stream` scope).
    #[must_use]
    pub fn writes(&self) -> bool {
        matches!(
            self,
            Self::Favourite { .. }
                | Self::RecordPlays(_)
                | Self::RemovePlay(_)
                | Self::ClearPlays
                | Self::CreateSmart(_)
                | Self::UpdateSmart(..)
                | Self::DeleteSmart(_)
        )
    }
}

#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

/// Runs one request in one transaction. `Ok(None)` is a success without a body.
///
/// # Errors
/// Validation, not-found and storage errors.
pub async fn execute<C: Catalog>(
    pool: &SqlitePool,
    scope: Scope,
    catalog: &C,
    request: Request,
    now: i64,
) -> Result<Option<Value>, Error> {
    let mut tx = if request.writes() {
        pool.begin_with("BEGIN IMMEDIATE").await?
    } else {
        pool.begin().await?
    };
    let db = &mut *tx;
    let reply = match request {
        Request::FavouriteIds => Some(favourites::ids(db, scope).await?),
        Request::Favourites(kind) => Some(favourites::list(db, scope, catalog, kind).await?),
        Request::Favourite { kind, id, on } => {
            favourites::set(db, scope, kind, id, on, now).await?;
            None
        }
        Request::RecordPlays(p) => Some(json!({ "recorded": plays::record(db, scope, p, now).await? })),
        Request::Plays { before, limit } => Some(plays::list(db, scope, catalog, before, limit).await?),
        Request::RemovePlay(id) => {
            plays::remove(db, scope, &id).await?;
            None
        }
        Request::ClearPlays => {
            plays::clear(db, scope).await?;
            None
        }
        Request::Stats(period) => Some(stats::stats(db, scope, catalog, period, now).await?),
        Request::Mixes => Some(Value::Array(mixes::list(db, scope, now).await?)),
        Request::Mix(id) => Some(mixes::open(db, scope, catalog, &id, now).await?),
        Request::Smart(id) => Some(smart::get(db, scope, &id).await?),
        Request::CreateSmart(input) => Some(smart::create(db, scope, input, now).await?),
        Request::UpdateSmart(id, input) => Some(smart::update(db, scope, &id, input, now).await?),
        Request::DeleteSmart(id) => {
            smart::delete(db, scope, &id).await?;
            None
        }
        Request::Preview(r) => Some(smart::preview(db, scope, &r, now).await?),
    };
    tx.commit().await?;
    Ok(reply)
}

/// Records plays without a catalog, for hosts that count plays themselves.
///
/// # Errors
/// Validation and storage errors.
pub async fn record_plays(
    pool: &SqlitePool,
    scope: Scope,
    plays: Vec<NewPlay>,
    now: i64,
) -> Result<u64, Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let n = plays::record(&mut tx, scope, plays, now).await?;
    tx.commit().await?;
    Ok(n)
}
```

`SmartInput` derives `Debug` (Task 1), and `Request` derives `Debug` too, so `SmartRules` and
`NewPlay` need `Debug`. They have it.

- [ ] **Step 5: Run the whole crate's tests**

Run: `cargo test -p tonearm-listening`
Expected: all pass (about 23 tests).

- [ ] **Step 6: Clippy, format, commit**

Run: `cargo fmt --all && cargo clippy -p tonearm-listening --all-targets -- -D warnings`
Expected: clean. Likely pedantic fixes:
- `#[allow(clippy::too_many_lines)]` on `execute`, or split it.
- `cast_possible_wrap` / `cast_sign_loss` in `count.rs`: use `try_from`.
- `missing_errors_doc` on public functions: add `# Errors` sections.

```bash
git add crates/tonearm-listening
git commit -m "feat(listening): one request router for server and device

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 9: Server migration and API

**Files:**
- Create: `crates/tonearm-server/migrations/20261212000000_listening.sql`
- Create: `crates/tonearm-server/src/api/listening.rs`
- Create: `crates/tonearm-server/tests/listening/requests.rs`
- Modify: `crates/tonearm-server/Cargo.toml`, `src/api/mod.rs`, `src/api/library.rs`, `tests/api.rs`

**Interfaces:**
- Consumes: `tonearm_listening::{request, execute, now_ms, Catalog, Error, Request, Scope}`.
- Produces: the HTTP endpoints listed in Task 8 under `/api/v1`. They need the `read` scope, and
  `read` + `stream` for changes. Bodies are the crate's JSON; 204 when there's no body; 201 for
  `POST smart-playlists`.

- [ ] **Step 1: Write the migration**

`crates/tonearm-server/migrations/20261212000000_listening.sql`:

```sql
-- Favourites, plays and smart playlists per account (see the tonearm-listening crate).
CREATE TABLE favourites (
    user_id  INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind     TEXT NOT NULL CHECK (kind IN ('track','album','artist')),
    item_id  INTEGER,
    item_key TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, item_key)
) STRICT;
CREATE INDEX favourites_item ON favourites (kind, item_id);

CREATE TABLE plays (
    id         TEXT PRIMARY KEY NOT NULL,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    track_id   INTEGER,
    track_key  TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    played_ms  INTEGER NOT NULL,
    counted    INTEGER NOT NULL CHECK (counted IN (0,1)),
    title      TEXT NOT NULL,
    artist     TEXT NOT NULL,
    album      TEXT NOT NULL
) STRICT;
CREATE INDEX plays_user_time ON plays (user_id, started_at DESC);
CREATE INDEX plays_track ON plays (user_id, track_id, counted);
CREATE INDEX plays_missing ON plays (track_key) WHERE track_id IS NULL;

CREATE TABLE smart_playlists (
    id         TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    rules      TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX smart_playlists_user ON smart_playlists (user_id, updated_at DESC);

-- What the listening crate reads. Keys survive rescans: file + CUE offset for tracks,
-- album artist + title + release for albums, the name for artists. Times are ms.
CREATE VIEW listening_tracks AS
SELECT t.id, json_array(pt.file_path, pt.start_ms) AS key, t.title,
       t.artist_id, ar.name AS artist, al.artist_id AS album_artist_id, aa.name AS album_artist,
       t.album_id, al.title AS album, t.disc_number AS disc, t.track_number AS number,
       t.genre, t.year, t.composer, t.codec, t.sample_rate, t.bit_depth, t.lossless,
       t.duration_ms, t.created_at * 1000 AS added_at, al.artwork_id
FROM tracks t
JOIN playlist_tracks pt ON pt.id = t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id;

CREATE VIEW listening_albums AS
SELECT al.id, json_array(lower(aa.name), lower(al.title), al.release_key) AS key, al.artwork_id
FROM albums al JOIN artists aa ON aa.id = al.artist_id;

CREATE VIEW listening_artists AS SELECT id, lower(name) AS key, name FROM artists;

CREATE TRIGGER listening_track_added AFTER INSERT ON tracks BEGIN
    UPDATE favourites SET item_id = NEW.id WHERE kind = 'track' AND item_id IS NULL
        AND item_key = (SELECT key FROM listening_tracks WHERE id = NEW.id);
    UPDATE plays SET track_id = NEW.id WHERE track_id IS NULL
        AND track_key = (SELECT key FROM listening_tracks WHERE id = NEW.id);
END;
CREATE TRIGGER listening_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE favourites SET item_id = NULL WHERE kind = 'track' AND item_id = OLD.id;
    UPDATE plays SET track_id = NULL WHERE track_id = OLD.id;
END;
CREATE TRIGGER listening_album_added AFTER INSERT ON albums BEGIN
    UPDATE favourites SET item_id = NEW.id WHERE kind = 'album' AND item_id IS NULL
        AND item_key = (SELECT key FROM listening_albums WHERE id = NEW.id);
END;
CREATE TRIGGER listening_album_removed AFTER DELETE ON albums BEGIN
    UPDATE favourites SET item_id = NULL WHERE kind = 'album' AND item_id = OLD.id;
END;
CREATE TRIGGER listening_artist_added AFTER INSERT ON artists BEGIN
    UPDATE favourites SET item_id = NEW.id WHERE kind = 'artist' AND item_id IS NULL
        AND item_key = (SELECT key FROM listening_artists WHERE id = NEW.id);
END;
CREATE TRIGGER listening_artist_removed AFTER DELETE ON artists BEGIN
    UPDATE favourites SET item_id = NULL WHERE kind = 'artist' AND item_id = OLD.id;
END;
```

Check the server's `tracks` column names against `20261207000000_initial.sql`: `disc_number`,
`track_number`, `created_at` (seconds, hence `* 1000`), `sample_rate`, `bit_depth`, `lossless`.

- [ ] **Step 2: Write the failing API test**

Create `crates/tonearm-server/tests/listening/requests.rs`:

```rust
use super::*;

async fn login(s: &Server, path: &str, name: &str) -> String {
    let reply = s
        .call("POST", path, None, Some(json!({"username":name,"password":"listening fixture"})), &[])
        .await;
    reply.json()["token"].as_str().unwrap().into()
}

async fn api(s: &Server, token: &str, method: &str, path: &str, body: Option<Value>, status: StatusCode) -> Value {
    let res = s.call(method, &format!("/api/v1/{path}"), Some(token), body, &[]).await;
    assert_eq!(res.status, status, "{method} {path}: {}", String::from_utf8_lossy(&res.body));
    if status == StatusCode::NO_CONTENT { Value::Null } else { res.json() }
}

fn now() -> i64 {
    i64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()).unwrap()
}

#[tokio::test]
async fn favourites_plays_stats_and_mixes_are_per_account() {
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    s.call("POST", "/api/v1/users", Some(&admin),
        Some(json!({"username":"listener","password":"listening fixture","role":"user"})), &[]).await;
    let listener = login(&s, "/api/v1/auth/login", "listener").await;
    for n in 1..=3_u32 {
        testing::write_wav(&s.music.join(format!("{n}.wav")), &tags(&format!("Song {n}"), "Artist", "Album", n),
            44_100, 16, 44_100 * n, None);
    }
    s.call("POST", "/api/v1/library/roots", Some(&admin), Some(json!({"path": s.music})), &[]).await;
    s.scan(&admin).await;
    let songs = s.get("/api/v1/tracks/random?limit=3", &admin).await.json();
    let id = |n: u32| -> i64 {
        songs.as_array().unwrap().iter().find(|t| t["title"] == format!("Song {n}")).unwrap()["id"].as_i64().unwrap()
    };

    assert_eq!(s.call("GET", "/api/v1/favourites/ids", None, None, &[]).await.status, StatusCode::UNAUTHORIZED);
    api(&s, &admin, "PUT", &format!("favourites/track/{}", id(1)), None, StatusCode::NO_CONTENT).await;
    api(&s, &admin, "PUT", "favourites/track/999999", None, StatusCode::NOT_FOUND).await;
    api(&s, &admin, "PUT", "favourites/song/1", None, StatusCode::BAD_REQUEST).await;
    assert_eq!(api(&s, &admin, "GET", "favourites/ids", None, StatusCode::OK).await["tracks"], json!([id(1)]));
    assert_eq!(api(&s, &listener, "GET", "favourites/ids", None, StatusCode::OK).await["tracks"], json!([]));
    let favs = api(&s, &admin, "GET", "favourites?kind=track", None, StatusCode::OK).await;
    assert_eq!(favs["items"][0]["item"]["title"], "Song 1");

    let t = now();
    let batch = json!({"plays":[
        {"id":"play-1","trackId":id(2),"startedAt":t - 60_000,"playedMs":100_000,"counted":true},
        {"id":"play-2","trackId":-5,"startedAt":t - 50_000,"playedMs":100_000,"counted":true,
         "title":"Phone song","artist":"Someone","album":"Elsewhere"}
    ]});
    assert_eq!(api(&s, &admin, "POST", "plays", Some(batch.clone()), StatusCode::OK).await["recorded"], 2);
    assert_eq!(api(&s, &admin, "POST", "plays", Some(batch), StatusCode::OK).await["recorded"], 0);
    let page = api(&s, &admin, "GET", "plays?limit=10", None, StatusCode::OK).await;
    assert_eq!(page["plays"][0]["title"], "Phone song");
    assert_eq!(page["plays"][0]["trackId"], Value::Null);
    assert_eq!(page["plays"][1]["track"]["title"], "Song 2");
    let later = json!({"plays":[{"id":"later","trackId":id(2),"startedAt":t + 3_600_000,"playedMs":1,"counted":true}]});
    api(&s, &admin, "POST", "plays", Some(later), StatusCode::UNPROCESSABLE_ENTITY).await;
    let stats = api(&s, &admin, "GET", "stats?period=week", None, StatusCode::OK).await;
    assert_eq!(stats["plays"], 2);
    assert_eq!(stats["tracks"][0]["track"]["title"], "Song 2");
    api(&s, &admin, "GET", "stats?period=decade", None, StatusCode::BAD_REQUEST).await;

    let rules = json!({"match":"all","rules":[{"field":"favourite","op":"is","value":true}],"sort":"title","limit":null});
    let empty = api(&s, &admin, "POST", "smart-playlists", Some(json!({"name":" ","rules":rules})), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(empty["error"]["message"], "Enter a name for this smart playlist.");
    let smart = api(&s, &admin, "POST", "smart-playlists", Some(json!({"name":"Hearts","rules":rules})), StatusCode::CREATED).await;
    let sid = smart["id"].as_str().unwrap().to_owned();
    let preview = api(&s, &admin, "POST", "smart-playlists/preview", Some(json!({"rules":rules})), StatusCode::OK).await;
    assert_eq!(preview["trackCount"], 1);
    api(&s, &listener, "GET", &format!("smart-playlists/{sid}"), None, StatusCode::NOT_FOUND).await;
    let mixes = api(&s, &admin, "GET", "mixes", None, StatusCode::OK).await;
    let mix_ids: Vec<String> = mixes.as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect();
    assert!(mix_ids.contains(&"favourites".to_owned()));
    assert!(mix_ids.contains(&format!("smart-{sid}")));
    let mix = api(&s, &admin, "GET", &format!("mixes/smart-{sid}"), None, StatusCode::OK).await;
    assert_eq!(mix["tracks"][0]["title"], "Song 1");
    assert_eq!(mix["mix"]["kind"], "smart");

    // A read-only token can browse but can't change anything or send plays.
    let token = api(&s, &admin, "POST", "auth/tokens", Some(json!({"name":"Browse","scopes":["read"]})), StatusCode::CREATED).await;
    let secret = token["secret"].as_str().unwrap();
    api(&s, secret, "GET", "favourites/ids", None, StatusCode::OK).await;
    api(&s, secret, "PUT", &format!("favourites/track/{}", id(2)), None, StatusCode::FORBIDDEN).await;
    api(&s, secret, "POST", "plays", Some(json!({"plays":[]})), StatusCode::FORBIDDEN).await;

    api(&s, &admin, "DELETE", "plays/play-1", None, StatusCode::NO_CONTENT).await;
    api(&s, &admin, "DELETE", "plays", None, StatusCode::NO_CONTENT).await;
    assert_eq!(api(&s, &admin, "GET", "plays", None, StatusCode::OK).await["plays"], json!([]));
    api(&s, &admin, "DELETE", &format!("smart-playlists/{sid}"), None, StatusCode::NO_CONTENT).await;
}
```

If the server answers 403 to a missing scope with another status, use what `p.require` returns
for the playlists API (see `tests/playlists/requests.rs`).

In `tests/api.rs`, next to the playlists module, add:

```rust
#[path = "listening/requests.rs"]
mod listening;
```

- [ ] **Step 3: Run it to make sure it fails**

Run: `cargo test -p tonearm-server --test api listening`
Expected: FAIL (404 for `/api/v1/favourites/ids`).

- [ ] **Step 4: Add the dependency and expose the library rows**

In `crates/tonearm-server/Cargo.toml`, under `[dependencies]`:

```toml
tonearm-listening.workspace = true
```

In `src/api/library.rs`, make the row structs reachable from the new module:
`struct ArtistRow` → `pub(crate) struct ArtistRow` and `struct AlbumRow` →
`pub(crate) struct AlbumRow`. Their `From` impls are already there.

- [ ] **Step 5: Write `src/api/listening.rs`**

```rust
//! Favourites, listening history, stats and mixes of the authenticated account.
use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use sqlx::SqliteConnection;
use tonearm_listening::{Catalog, Error, Scope as ListeningScope, execute, now_ms, request};

use super::dto::{Album, Artist, Track};
use super::library::{AlbumRow, ArtistRow, TrackRow, track_dto};
use crate::AppState;
use crate::auth::{Principal, Role, Scope};
use crate::error::{ApiError, ApiResult, ErrorBody};

/// Library objects as the library endpoints return them.
pub(crate) struct ServerItems(pub(crate) Role);

fn list(ids: &[i64]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())
}

impl Catalog for ServerItems {
    type Track = Track;
    type Album = Album;
    type Artist = Artist;
    async fn tracks(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Track>> {
        let rows: Vec<TrackRow> = sqlx::query_as(
            "SELECT * FROM track_details WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(list(ids))
        .fetch_all(db)
        .await?;
        Ok(rows
            .into_iter()
            .map(|t| (t.id, track_dto(t, self.0 == Role::Admin)))
            .collect())
    }
    async fn albums(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Album>> {
        let rows: Vec<AlbumRow> = sqlx::query_as(
            "SELECT * FROM album_summaries WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(list(ids))
        .fetch_all(db)
        .await?;
        Ok(rows.into_iter().map(Album::from).map(|a| (a.id, a)).collect())
    }
    async fn artists(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Artist>> {
        let rows: Vec<ArtistRow> = sqlx::query_as(
            "SELECT * FROM artist_summaries WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(list(ids))
        .fetch_all(db)
        .await?;
        Ok(rows.into_iter().map(Artist::from).map(|a| (a.id, a)).collect())
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        match e {
            Error::NotFound(what) => Self::NotFound(what),
            Error::Invalid(message) => Self::Unprocessable(message),
            Error::Route | Error::Body(_) => Self::BadRequest(e.to_string()),
            Error::Database(e) => e.into(),
        }
    }
}

type Input = Result<Json<Value>, JsonRejection>;

fn body(b: Input) -> ApiResult<Option<Value>> {
    b.map(|Json(v)| Some(v)).map_err(|e| ApiError::BadRequest(e.body_text()))
}

fn with_query(path: &str, q: &HashMap<String, String>) -> String {
    if q.is_empty() {
        return path.to_owned();
    }
    let pairs: Vec<String> = q.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{path}?{}", pairs.join("&"))
}

/// Parses with the shared router (the device bridge uses the same one), checks scopes, runs.
async fn call(s: &AppState, p: &Principal, method: &str, path: &str, body: Option<Value>) -> ApiResult<Response> {
    let req = request(method, path, body)?;
    p.require(Scope::Read)?;
    if req.writes() {
        // Changing personal data or reporting plays needs a playback-capable token, as for playlists.
        p.require(Scope::Stream)?;
    }
    let reply = execute(&s.db, ListeningScope::Server(p.user_id), &ServerItems(p.role), req, now_ms()).await?;
    Ok(match reply {
        Some(v) => Json(v).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// Every favourite id, per kind.
#[utoipa::path(get, path="/favourites/ids", tag="listening",
    responses((status=200, description="`{tracks, albums, artists}` id lists, newest first")),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn favourite_ids(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "GET", "favourites/ids", None).await
}

/// Favourites of one kind (`track`, `album` or `artist`), newest first.
#[utoipa::path(get, path="/favourites", tag="listening", params(("kind"=String, Query)),
    responses((status=200, description="`{items: [{addedAt, item}]}`"), (status=400, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn favourites(State(s): State<AppState>, p: Principal, Query(q): Query<HashMap<String, String>>) -> ApiResult<Response> {
    call(&s, &p, "GET", &with_query("favourites", &q), None).await
}

/// Adds a favourite.
#[utoipa::path(put, path="/favourites/{kind}/{id}", tag="listening", params(("kind"=String, Path), ("id"=i64, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn favourite_add(State(s): State<AppState>, p: Principal, Path((kind, id)): Path<(String, String)>) -> ApiResult<Response> {
    call(&s, &p, "PUT", &format!("favourites/{kind}/{id}"), None).await
}

/// Removes a favourite.
#[utoipa::path(delete, path="/favourites/{kind}/{id}", tag="listening", params(("kind"=String, Path), ("id"=i64, Path)),
    responses((status=204)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn favourite_remove(State(s): State<AppState>, p: Principal, Path((kind, id)): Path<(String, String)>) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("favourites/{kind}/{id}"), None).await
}

/// Records plays: a batch of at most 5,000, each once by its id.
#[utoipa::path(post, path="/plays", tag="listening",
    responses((status=200, description="`{recorded}`"), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn plays_record(State(s): State<AppState>, p: Principal, b: Input) -> ApiResult<Response> {
    call(&s, &p, "POST", "plays", body(b)?).await
}

/// Counted plays, newest first, in pages.
#[utoipa::path(get, path="/plays", tag="listening", params(("before"=Option<i64>, Query), ("limit"=Option<i64>, Query)),
    responses((status=200, description="`{plays, next}`")), security(("bearer"=["read"]),("cookie"=[])))]
pub async fn plays_list(State(s): State<AppState>, p: Principal, Query(q): Query<HashMap<String, String>>) -> ApiResult<Response> {
    call(&s, &p, "GET", &with_query("plays", &q), None).await
}

/// Clears the whole history.
#[utoipa::path(delete, path="/plays", tag="listening", responses((status=204)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn plays_clear(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "DELETE", "plays", None).await
}

/// Removes one play.
#[utoipa::path(delete, path="/plays/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn play_remove(State(s): State<AppState>, p: Principal, Path(id): Path<String>) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("plays/{id}"), None).await
}

/// Totals and top 10 artists, albums and tracks for a period.
#[utoipa::path(get, path="/stats", tag="listening", params(("period"=String, Query)),
    responses((status=200, description="`{period, listenedMs, plays, artists, albums, tracks}`")),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn stats(State(s): State<AppState>, p: Principal, Query(q): Query<HashMap<String, String>>) -> ApiResult<Response> {
    call(&s, &p, "GET", &with_query("stats", &q), None).await
}

/// Ready-made mixes that have tracks, then smart playlists.
#[utoipa::path(get, path="/mixes", tag="listening", responses((status=200, description="Mix summaries")),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn mixes(State(s): State<AppState>, p: Principal) -> ApiResult<Response> {
    call(&s, &p, "GET", "mixes", None).await
}

/// One mix or smart playlist with its tracks.
#[utoipa::path(get, path="/mixes/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="`{mix, tracks}`"), (status=404, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn mix(State(s): State<AppState>, p: Principal, Path(id): Path<String>) -> ApiResult<Response> {
    call(&s, &p, "GET", &format!("mixes/{id}"), None).await
}

/// Creates a smart playlist.
#[utoipa::path(post, path="/smart-playlists", tag="listening",
    responses((status=201, description="The smart playlist"), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn smart_create(State(s): State<AppState>, p: Principal, b: Input) -> ApiResult<Response> {
    let reply = call(&s, &p, "POST", "smart-playlists", body(b)?).await?;
    Ok((StatusCode::CREATED, reply).into_response())
}

/// Counts what a set of rules matches, for the editor.
#[utoipa::path(post, path="/smart-playlists/preview", tag="listening",
    responses((status=200, description="`{trackCount, durationMs}`"), (status=422, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn smart_preview(State(s): State<AppState>, p: Principal, b: Input) -> ApiResult<Response> {
    call(&s, &p, "POST", "smart-playlists/preview", body(b)?).await
}

/// One smart playlist's name and rules.
#[utoipa::path(get, path="/smart-playlists/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="The smart playlist"), (status=404, body=ErrorBody)),
    security(("bearer"=["read"]),("cookie"=[])))]
pub async fn smart_get(State(s): State<AppState>, p: Principal, Path(id): Path<String>) -> ApiResult<Response> {
    call(&s, &p, "GET", &format!("smart-playlists/{id}"), None).await
}

/// Replaces a smart playlist's name and rules.
#[utoipa::path(put, path="/smart-playlists/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=200, description="The smart playlist"), (status=404, body=ErrorBody), (status=422, body=ErrorBody)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn smart_update(State(s): State<AppState>, p: Principal, Path(id): Path<String>, b: Input) -> ApiResult<Response> {
    call(&s, &p, "PUT", &format!("smart-playlists/{id}"), body(b)?).await
}

/// Deletes a smart playlist.
#[utoipa::path(delete, path="/smart-playlists/{id}", tag="listening", params(("id"=String, Path)),
    responses((status=204), (status=404, body=ErrorBody)), security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn smart_delete(State(s): State<AppState>, p: Principal, Path(id): Path<String>) -> ApiResult<Response> {
    call(&s, &p, "DELETE", &format!("smart-playlists/{id}"), None).await
}
```

`call` parses the route before checking scopes, so a malformed path answers 400 even for a
read-only token. Preview only reads, so it needs `read` alone.

- [ ] **Step 6: Register the routes and the tag**

In `src/api/mod.rs`:
- Add `pub mod listening;` next to `pub mod playlists;`.
- Add the tag
  `(name = "listening", description = "Favourites, listening history, stats and mixes"),` after
  the playlists tag.
- After the playlist routes, add:

```rust
        .routes(routes!(listening::favourite_ids))
        .routes(routes!(listening::favourites))
        .routes(routes!(listening::favourite_add, listening::favourite_remove))
        .routes(routes!(listening::plays_list, listening::plays_record, listening::plays_clear))
        .routes(routes!(listening::play_remove))
        .routes(routes!(listening::stats))
        .routes(routes!(listening::mixes))
        .routes(routes!(listening::mix))
        .routes(routes!(listening::smart_create))
        .routes(routes!(listening::smart_preview))
        .routes(routes!(listening::smart_get, listening::smart_update, listening::smart_delete))
```

- [ ] **Step 7: Run the test to make sure it passes**

Run: `cargo test -p tonearm-server --test api listening`
Expected: PASS. If `"Song 2"` isn't the first stats track, look at `played_ms`: the plays are
recorded directly, so both count, and track ids `-5` don't exist on the server, so they keep
their text and don't rank.

- [ ] **Step 8: Full server checks and commit**

Run: `cargo clippy -p tonearm-server --all-targets -- -D warnings && cargo test -p tonearm-server`
Expected: clean and green. The existing playlist and library tests are unaffected, since the
migration only adds tables, views and triggers.

```bash
git add crates/tonearm-server Cargo.lock
git commit -m "feat(server): favourites, history, stats and mixes API

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 10: Server receivers record plays

**Files:**
- Modify: `crates/tonearm-cast/src/session.rs` (`Control.pause_history`)
- Modify: every `Control { … }` literal: `apps/tonearm-app/src-tauri/src/casting.rs`,
  `casting_tests.rs`, `crates/tonearm-server/tests/casting/hosted.rs` and any other hit of
  `grep -rn "Control {" crates apps --include=*.rs`
- Modify: `crates/tonearm-server/src/api/casting.rs`, `crates/tonearm-server/src/lib.rs`

**Interfaces:**
- Consumes: `tonearm_listening::count::{Counter, Entry, Observation, entry_key}`,
  `record_plays`, `NewPlay`, `now_ms`.
- Produces:
  - `Control { session_id, revision, command, pause_history: bool }`. JSON `pauseHistory`, default
    false, left out when false.
  - `api::casting::snapshot_observation(&Snapshot, duration_ms: Option<u64>, at_ms) -> Observation`
    (pub, so the app can reuse its logic).
  - `api::casting::record_plays(db, Weak<Casting>)`, spawned by `AppState::start`.

- [ ] **Step 1: Write the failing tests**

In `crates/tonearm-cast/src/session.rs`'s test module (create `#[cfg(test)] mod control_tests`
at the bottom if there's none):

```rust
#[cfg(test)]
mod control_tests {
    use super::*;

    #[test]
    fn pause_history_is_optional_and_only_sent_when_set() {
        let c: Control = serde_json::from_value(serde_json::json!({"sessionId":null,"revision":null,"command":{"type":"play"}})).unwrap();
        assert!(!c.pause_history);
        assert!(serde_json::to_value(&c).unwrap().get("pauseHistory").is_none());
        let c: Control = serde_json::from_value(serde_json::json!({"command":{"type":"play"},"pauseHistory":true})).unwrap();
        assert!(c.pause_history);
    }
}
```

At the bottom of `crates/tonearm-server/src/api/casting.rs`:

```rust
#[cfg(test)]
mod listening_tests {
    use super::*;
    use tonearm_cast::{Snapshot, State};

    fn snap(index: usize, state: State, position_ms: u64) -> Snapshot {
        Snapshot {
            session_id: "s1".into(),
            queue: vec![10, 11],
            index,
            state,
            position_ms,
            ..Snapshot::default()
        }
    }

    #[test]
    fn snapshots_become_observations() {
        let o = snapshot_observation(&snap(1, State::Playing, 5_000), Some(200_000), 9);
        let e = o.entry.unwrap();
        assert_eq!((e.track_id, e.duration_ms, o.playing, o.position_ms, o.at_ms), (11, 200_000, true, 5_000, 9));
        assert_ne!(e.key, snapshot_observation(&snap(0, State::Playing, 0), Some(1), 9).entry.unwrap().key);
        assert!(snapshot_observation(&snap(1, State::Stopped, 0), Some(1), 9).entry.is_none());
        assert!(snapshot_observation(&snap(1, State::Playing, 0), None, 9).entry.is_none(), "unknown duration: not counted");
        assert!(!snapshot_observation(&snap(1, State::Paused, 0), Some(1), 9).playing);
    }
}
```

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p tonearm-cast control_tests; cargo test -p tonearm-server --lib listening_tests`
Expected: FAIL to compile (no `pause_history`, no `snapshot_observation`).

- [ ] **Step 3: Add the field to `Control`**

In `crates/tonearm-cast/src/session.rs`, extend `Control`:

```rust
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    pub session_id: Option<String>,
    pub revision: Option<u64>,
    pub command: Command,
    /// The device sending this has listening history paused: a queue this command loads
    /// isn't recorded on the server.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pause_history: bool,
}
```

`session_id` and `revision` were already accepted as missing (they're `Option`s). Then add
`pause_history: false,` to every `Control { … }` literal the compiler reports
(`cargo check --workspace --all-targets`).

- [ ] **Step 4: Record plays for the user who loaded the queue**

In `crates/tonearm-server/Cargo.toml` nothing changes (Task 9 added `tonearm-listening`).

In `src/api/casting.rs`:

1. Imports:

```rust
use tonearm_listening::count::{Counter, Entry, Observation, entry_key};
use tonearm_listening::{NewPlay, Scope as ListeningScope};
```

2. Add a field to `Casting`:

```rust
    /// Who loaded each receiver's queue, and their play counter.
    listeners: Mutex<HashMap<i64, Listener>>,
```

and the type above it:

```rust
/// Plays on a server receiver count for the user who loaded its queue, unless that
/// device had history paused.
#[derive(Debug, Default)]
struct Listener {
    user: i64,
    record: bool,
    counter: Counter,
    durations: HashMap<i64, u64>,
}
```

3. In `control`, note the load before the command is moved, and set the listener after it
succeeds:

```rust
    let loads = matches!(c.command, tonearm_cast::Command::Load { .. });
    let record = !c.pause_history;
    let _registry = s.casting.registry.read().await;
    let device = saved(&s, id).await?;
    let snapshot = host(&s, id, &device)?
        .control(c)
        .await
        .map_err(ApiError::Conflict)?;
    if loads {
        s.casting
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, Listener { user: p.user_id, record, ..Listener::default() });
    }
    Ok(Json(snapshot))
```

4. Add the observation helper and the loop:

```rust
/// What the play counter needs from a receiver snapshot. A track with an unknown
/// duration isn't counted.
#[must_use]
pub fn snapshot_observation(s: &tonearm_cast::Snapshot, duration_ms: Option<u64>, at_ms: i64) -> Observation {
    let playing_track = s
        .queue
        .get(s.index)
        .copied()
        .filter(|_| s.state != tonearm_cast::State::Stopped);
    Observation {
        entry: playing_track.zip(duration_ms).map(|(track_id, duration_ms)| Entry {
            key: entry_key((&s.session_id, s.index, track_id)),
            track_id,
            duration_ms,
        }),
        playing: s.state == tonearm_cast::State::Playing,
        position_ms: s.position_ms,
        at_ms,
    }
}

fn play_id() -> String {
    let mut bytes = [0_u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Extremely unlikely; fall back to the time so the play is still recorded.
        return format!("t{}", now_ms());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Casting {
    /// Feeds each recorded receiver's snapshot to its counter; returns new plays per user.
    async fn observe(&self, db: &sqlx::SqlitePool) -> Vec<(i64, Vec<NewPlay>)> {
        let now = now_ms();
        let snapshots: Vec<(i64, tonearm_cast::Snapshot)> = {
            let hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
            let listeners = self.listeners.lock().unwrap_or_else(PoisonError::into_inner);
            listeners
                .iter()
                .filter(|(_, l)| l.record)
                .filter_map(|(id, _)| hosts.get(id).map(|(_, h)| (*id, h.snapshot())))
                .collect()
        };
        let mut lengths = HashMap::new();
        for (_, s) in &snapshots {
            if let Some(&track) = s.queue.get(s.index)
                && let Ok(Some(ms)) = sqlx::query_scalar::<_, i64>("SELECT duration_ms FROM tracks WHERE id=?")
                    .bind(track)
                    .fetch_optional(db)
                    .await
            {
                lengths.insert(track, u64::try_from(ms).unwrap_or(0));
            }
        }
        let mut out = Vec::new();
        let mut listeners = self.listeners.lock().unwrap_or_else(PoisonError::into_inner);
        for (id, s) in snapshots {
            let Some(l) = listeners.get_mut(&id) else { continue };
            l.durations.extend(lengths.iter().map(|(k, v)| (*k, *v)));
            let duration = s.queue.get(s.index).and_then(|t| l.durations.get(t).copied());
            let plays: Vec<NewPlay> = l
                .counter
                .observe(snapshot_observation(&s, duration, now))
                .into_iter()
                .map(|f| NewPlay {
                    id: play_id(),
                    track_id: f.track_id,
                    started_at: f.started_at,
                    played_ms: i64::try_from(f.played_ms).unwrap_or(i64::MAX),
                    counted: f.counted,
                    title: None,
                    artist: None,
                    album: None,
                })
                .collect();
            if !plays.is_empty() {
                out.push((l.user, plays));
            }
        }
        out
    }
}

/// Once a second, records plays on server receivers. Ends when the casting state is dropped.
pub async fn record_plays(db: sqlx::SqlitePool, casting: std::sync::Weak<Casting>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tick.tick().await;
        let Some(casting) = casting.upgrade() else { return };
        for (user, plays) in casting.observe(&db).await {
            if let Err(e) =
                tonearm_listening::record_plays(&db, ListeningScope::Server(user), plays, now_ms()).await
            {
                tracing::warn!("couldn't record receiver plays: {e}");
            }
        }
    }
}
```

`now_ms()` here is the existing function in `casting.rs`. If `tonearm_cast::State` or `Snapshot`
are imported differently in this file, adjust the paths. The duration lookups happen before
`listeners` is locked, so no `std::sync::Mutex` guard is held across an `.await`.

5. In `crates/tonearm-server/src/lib.rs`, in `AppState::start` after `state.seed().await?;`:

```rust
        tokio::spawn(api::casting::record_plays(
            state.db.clone(),
            Arc::downgrade(&state.casting),
        ));
```

- [ ] **Step 5: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-cast control_tests && cargo test -p tonearm-server`
Expected: PASS, including the existing casting tests (they now set `pause_history: false`).

- [ ] **Step 6: Clippy and commit**

Run: `cargo clippy --workspace --all-targets -- -D warnings`

```bash
git add crates apps/tonearm-app/src-tauri/src/casting.rs apps/tonearm-app/src-tauri/src/casting_tests.rs
git commit -m "feat(server): record plays on server receivers for whoever loaded the queue

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 11: Device library

**Files:**
- Create: `apps/tonearm-app/src-tauri/src/device/listening.sql`, `device/listening.rs`
- Modify: `apps/tonearm-app/src-tauri/Cargo.toml`, `device/mod.rs`, `device/playlists.rs`,
  `device/tests.rs`

**Interfaces:**
- Consumes: `tonearm_listening::{SCHEMA, request, execute, now_ms, Catalog, Scope}`.
- Produces:
  - `Library::listening_request(&self, method, path, body) -> Result<Value>`: `Value::Null` for
    "no content".
  - `local_get` and `local_send` route `favourites`, `plays`, `stats`, `mixes` and
    `smart-playlists` paths to it.
  - The catalog's `user_version` becomes 5.

- [ ] **Step 1: Write the failing test**

Append to `apps/tonearm-app/src-tauri/src/device/tests.rs`:

```rust
#[tokio::test]
async fn device_listening_uses_negative_ids_and_survives_reattachment() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("catalog");
    let root = dir.path().join("Music");
    fs::create_dir(&root).unwrap();
    write_wav(&root.join("Song.wav"), &FixtureTags::default(), 48_000, 16, 48_000, None);
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let song = lib.get("tracks/random").unwrap()[0].clone();
    let id = song["id"].as_i64().unwrap();
    assert!(id < 0);

    let put = lib.listening_request("PUT", &format!("favourites/track/{id}"), None).await.unwrap();
    assert_eq!(put, Value::Null);
    let ids = || async { lib.listening_request("GET", "favourites/ids", None).await.unwrap()["tracks"].clone() };
    assert_eq!(ids().await, json!([id]));
    let list = lib.listening_request("GET", "favourites?kind=track", None).await.unwrap();
    assert_eq!(list["items"][0]["item"], song);
    let plays = json!({"plays":[{"id":"d1","trackId":id,"startedAt":1,"playedMs":24_000,"counted":true}]});
    lib.listening_request("POST", "plays", Some(plays)).await.unwrap();
    let page = lib.listening_request("GET", "plays", None).await.unwrap();
    assert_eq!(page["plays"][0]["trackId"], id);
    let mixes = lib.listening_request("GET", "mixes", None).await.unwrap();
    assert!(mixes.as_array().unwrap().iter().any(|m| m["id"] == "favourites"));
    let rules = json!({"rules":{"match":"all","rules":[{"field":"sampleRate","op":"is","value":48_000}],"sort":"title","limit":null}});
    let preview = lib.listening_request("POST", "smart-playlists/preview", Some(rules)).await.unwrap();
    assert_eq!(preview["trackCount"], 1);

    // Removing the folder hides the favourite; adding it back finds it by its file.
    lib.remove(-root_id).unwrap();
    assert_eq!(ids().await, json!([]));
    lib.index_fixture(&root);
    let again = lib.get("tracks/random").unwrap()[0]["id"].as_i64().unwrap();
    assert_eq!(ids().await, json!([again]));
    let page = lib.listening_request("GET", "plays", None).await.unwrap();
    assert_eq!(page["plays"][0]["trackId"], again);
}
```

The existing helper `before_playlists` drops `playlist_tracks`, which `listening_tracks` reads.
Recreating it restores the view, because SQLite resolves view names when a query runs. The
existing upgrade tests reset `user_version` to 1 or 3, so the listening step runs again; that's
why `SCHEMA` and `listening.sql` use `IF NOT EXISTS`.

- [ ] **Step 2: Run it to make sure it fails**

Run: `cargo test -p tonearm-app device_listening`
Expected: FAIL to compile (`listening_request` doesn't exist). Use the app's package name from
`apps/tonearm-app/src-tauri/Cargo.toml` if it isn't `tonearm-app`.

- [ ] **Step 3: Write `device/listening.sql`**

```sql
-- The views and triggers the listening crate expects (see crates/tonearm-listening).
-- Format fields live in each track's metadata JSON; `added` is ms already.
CREATE VIEW IF NOT EXISTS listening_tracks AS
SELECT t.id, json_array(pt.file_path, pt.start_ms) AS key, t.title,
       t.artist AS artist_id, p.name AS artist, a.artist AS album_artist_id, aa.name AS album_artist,
       t.album AS album_id, a.title AS album,
       t.metadata->>'$.discNumber' AS disc, t.metadata->>'$.trackNumber' AS number,
       t.metadata->>'$.genre' AS genre, t.metadata->>'$.year' AS year,
       t.metadata->>'$.composer' AS composer, t.metadata->>'$.format.codec' AS codec,
       t.metadata->>'$.format.sampleRate' AS sample_rate, t.metadata->>'$.format.bitDepth' AS bit_depth,
       t.metadata->>'$.format.lossless' AS lossless, t.metadata->>'$.durationMs' AS duration_ms,
       a.added AS added_at, a.cover AS artwork_id
FROM tracks t
JOIN playlist_tracks pt ON pt.id=t.id
JOIN artists p ON p.id=t.artist
JOIN albums a ON a.id=t.album
JOIN artists aa ON aa.id=a.artist;

CREATE VIEW IF NOT EXISTS listening_albums AS
SELECT a.id, json_array(lower(aa.name), lower(a.title), a.release_key) AS key, a.cover AS artwork_id
FROM albums a JOIN artists aa ON aa.id=a.artist;

CREATE VIEW IF NOT EXISTS listening_artists AS SELECT id, lower(name) AS key, name FROM artists;

CREATE TRIGGER IF NOT EXISTS listening_track_added AFTER INSERT ON tracks BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='track' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
    UPDATE plays SET track_id=NEW.id WHERE track_id IS NULL
        AND track_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS listening_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='track' AND item_id=OLD.id;
    UPDATE plays SET track_id=NULL WHERE track_id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS listening_album_added AFTER INSERT ON albums BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='album' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_albums WHERE id=NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS listening_album_removed AFTER DELETE ON albums BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='album' AND item_id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS listening_artist_added AFTER INSERT ON artists BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='artist' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_artists WHERE id=NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS listening_artist_removed AFTER DELETE ON artists BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='artist' AND item_id=OLD.id;
END;
```

- [ ] **Step 4: Migrate to version 5**

In `apps/tonearm-app/src-tauri/Cargo.toml`, add `tonearm-listening.workspace = true` under
`tonearm-playlists.workspace = true`.

In `device/mod.rs`, `Library::open`:
- Change the accepted versions `2..=4 => {}` to `2..=5 => {}`.
- Replace the `if version < 4 { … }` block with:

```rust
        if version < 4 {
            migration.execute_batch(include_str!("playlists.sql"))?;
        }
        if version < 5 {
            migration.execute_batch(tonearm_listening::SCHEMA)?;
            migration.execute_batch(include_str!("listening.sql"))?;
            migration.pragma_update(None, "user_version", 5)?;
        }
```

Also add `mod listening;` next to `mod playlists;`.

- [ ] **Step 5: Share the async pool and add `listening_request`**

In `device/playlists.rs`, move the pool set-up into a method both features use:

```rust
impl Library {
    /// The async pool for playlists and listening data, opened on first use.
    pub(super) async fn async_pool(&self) -> Result<&sqlx::SqlitePool> {
        // Both readers see the same WAL database. The scanner can publish batches while
        // a playlist is open; its SQLite transaction also performs any relinking.
        Ok(self
            .playlist_pool
            .get_or_try_init(|| async {
                SqlitePoolOptions::new()
                    .max_connections(2)
                    .connect_with(
                        SqliteConnectOptions::new()
                            .filename(self.directory.join("library.sqlite3"))
                            .foreign_keys(true)
                            .busy_timeout(Duration::from_secs(10)),
                    )
                    .await
            })
            .await?)
    }

    pub(super) async fn playlist_request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let request = Route::parse(method, path)?.request(body)?;
        let pool = self.async_pool().await?;
        Ok(serde_json::to_value(
            tonearm_playlists::execute(pool, Scope::Device, &DeviceTracks, request).await?,
        )?)
    }
}
```

Create `device/listening.rs`:

```rust
//! Favourites, history, stats and mixes for device music, through the shared crate.
use std::collections::HashMap;

use serde_json::Value;
use sqlx::SqliteConnection;
use sqlx::types::Json;
use tonearm_listening::{Catalog, Scope};

use super::{Library, Result};

/// The same JSON objects the device library routes return.
struct DeviceItems;

async fn rows(db: &mut SqliteConnection, view: &str, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
    // `view` is one of three fixed names.
    let rows: Vec<(i64, Json<Value>)> =
        sqlx::query_as(&format!("SELECT id,data FROM {view} WHERE id IN (SELECT value FROM json_each(?))"))
            .bind(serde_json::to_string(ids).unwrap_or_else(|_| "[]".into()))
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().map(|(id, Json(v))| (id, v)).collect())
}

impl Catalog for DeviceItems {
    type Track = Value;
    type Album = Value;
    type Artist = Value;
    async fn tracks(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
        rows(db, "track_rows", ids).await
    }
    async fn albums(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
        rows(db, "album_rows", ids).await
    }
    async fn artists(&self, db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<HashMap<i64, Value>> {
        rows(db, "artist_rows", ids).await
    }
}

/// Paths the listening crate answers, on the server and here.
pub(crate) fn is_listening_path(path: &str) -> bool {
    let head = path.split(['/', '?']).next().unwrap_or_default();
    matches!(head, "favourites" | "plays" | "stats" | "mixes" | "smart-playlists")
}

impl Library {
    pub(crate) async fn listening_request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let request = tonearm_listening::request(method, path, body)?;
        let pool = self.async_pool().await?;
        let reply = tonearm_listening::execute(
            pool,
            Scope::Device,
            &DeviceItems,
            request,
            tonearm_listening::now_ms(),
        )
        .await?;
        Ok(reply.unwrap_or(Value::Null))
    }
}
```

- [ ] **Step 6: Route the Tauri commands**

In `device/mod.rs`, replace `local_get` and `local_send`:

```rust
#[tauri::command]
pub(super) async fn local_get(app: tauri::AppHandle, path: String) -> Reply<Value> {
    if path == "playlists" || path.starts_with("playlists/") || listening::is_listening_path(&path) {
        return local_send(app, "GET".into(), path, None).await;
    }
    blocking(app, move |s| s.device.get(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub(super) async fn local_send(
    app: tauri::AppHandle,
    method: String,
    path: String,
    body: Option<Value>,
) -> Reply<Value> {
    use tauri::Manager;
    let lib = app.state::<AppState>().device.clone();
    let reply = if listening::is_listening_path(&path) {
        lib.listening_request(&method, &path, body).await
    } else {
        lib.playlist_request(&method, &path, body).await
    };
    reply.map_err(|e| e.to_string())
}
```

- [ ] **Step 7: Run the device tests**

Run: `cargo test -p tonearm-app device`
Expected: all pass, including the new test and the upgrade tests.

- [ ] **Step 8: Commit**

```bash
git add apps/tonearm-app/src-tauri Cargo.lock
git commit -m "feat(app): favourites, history and mixes for device music

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 12: Recording plays in the app

**Files:**
- Create: `apps/tonearm-app/src-tauri/src/history.rs`
- Modify: `apps/tonearm-app/src-tauri/Cargo.toml` (`uuid` with `v4`), `src/lib.rs`, `src/casting.rs`

**Interfaces:**
- Consumes: `count::{Counter, Entry, Observation, Finished, entry_key}`, `NewPlay`,
  `PlayerEvent`, `tonearm_cast::Snapshot`.
- Produces:
  - `history::History::load(dir) -> History`, with `paused()`, `set_paused(bool)`,
    `remember(Vec<Remembered>)`, `engine_event(&PlayerEvent) -> Vec<NewPlay>`,
    `cast_snapshot(&Snapshot) -> Vec<NewPlay>`, `queue_server(Vec<NewPlay>)`,
    `begin_send() -> Option<Vec<NewPlay>>`, `end_send(sent: usize, ok: bool)`.
  - Tauri commands: `history_get() -> {paused}`, `history_set_paused(paused)`,
    `history_remember(tracks: [{id, title, artist, album, durationMs}])`.
  - Files: `history.json` (`{paused}`) and `pending-plays.json` in the config folder.

- [ ] **Step 1: Write the failing tests**

At the bottom of `src-tauri/src/history.rs` (create the file with only this module first, plus
`mod history;` in `lib.rs`):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::PlayerEvent;

    fn song(id: i64, duration_ms: u64) -> Remembered {
        Remembered { id, title: format!("Song {id}"), artist: "Artist".into(), album: "Album".into(), duration_ms }
    }

    fn play_through(h: &History, id: i64, until_ms: u64) -> Vec<NewPlay> {
        let mut out = h.engine_event_at(&PlayerEvent::Track { index: 0, id: id.to_string() }, 1_000_000);
        out.extend(h.engine_event_at(&PlayerEvent::State { state: "playing" }, 1_000_000));
        let mut ms = 0;
        while ms <= until_ms {
            out.extend(h.engine_event_at(&PlayerEvent::Position { ms }, 1_000_000 + i64::try_from(ms).unwrap()));
            ms += 1_000;
        }
        out
    }

    #[test]
    fn engine_events_become_plays_with_their_text() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        h.remember(vec![song(-3, 60_000)]);
        let plays = play_through(&h, -3, 30_000);
        assert_eq!(plays.len(), 1);
        assert!(plays[0].counted);
        assert_eq!(plays[0].track_id, -3);
        assert_eq!(plays[0].title.as_deref(), Some("Song -3"));
        assert!(!plays[0].id.is_empty());
    }

    #[test]
    fn paused_history_records_nothing_and_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        h.set_paused(true).unwrap();
        h.remember(vec![song(4, 60_000)]);
        assert!(play_through(&h, 4, 40_000).is_empty());
        assert!(History::load(dir.path()).paused());
    }

    #[test]
    fn unknown_lengths_count_after_four_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        assert!(play_through(&h, 9, 239_000).is_empty());
        let h = History::load(dir.path());
        assert_eq!(play_through(&h, 9, 240_000).len(), 1);
    }

    #[test]
    fn pending_server_plays_are_capped_kept_and_sent_once() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::load(dir.path());
        let play = |n: usize| NewPlay { id: format!("p{n}"), track_id: 1, started_at: 1, played_ms: 1, counted: true, title: None, artist: None, album: None };
        h.queue_server((0..PENDING_LIMIT + 2).map(play).collect());
        let h = History::load(dir.path());
        let batch = h.begin_send().unwrap();
        assert_eq!(batch.len(), PENDING_LIMIT);
        assert_eq!(batch[0].id, "p2", "the oldest are dropped");
        assert!(h.begin_send().is_none(), "one send at a time");
        h.queue_server(vec![play(99_999)]);
        h.end_send(batch.len(), true);
        let left = History::load(dir.path()).begin_send().unwrap();
        assert_eq!(left.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["p99999"]);
    }
}
```

`play_through` calls `engine_event_at`, a test-friendly variant that takes the wall time.
`engine_event` calls it with `tonearm_listening::now_ms()`.

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p tonearm-app history`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `src-tauri/src/history.rs`** (above the tests)

```rust
//! Listening history on this device: counts what the engine and direct casting play,
//! keeps server plays until the server takes them, and honours Pause history.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tonearm_listening::NewPlay;
use tonearm_listening::count::{Counter, Entry, Finished, Observation, entry_key};

use crate::playback::PlayerEvent;

pub const PENDING_LIMIT: usize = 5_000;
/// A track whose length the UI never sent counts after 4 minutes; left within 30 s, it's a skip.
const UNKNOWN_LENGTH: u64 = u64::MAX;
const TEXT_LIMIT: usize = 20_000;

/// What the UI tells us about queued tracks, so plays have text and lengths offline.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remembered {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Settings {
    paused: bool,
}

#[derive(Debug, Default)]
struct EngineState {
    key: u64,
    track: Option<i64>,
    playing: bool,
    position_ms: u64,
    counter: Counter,
}

pub struct History {
    dir: PathBuf,
    paused: AtomicBool,
    texts: Mutex<HashMap<i64, Remembered>>,
    engine: Mutex<EngineState>,
    cast: Mutex<Counter>,
    pending: Mutex<Vec<NewPlay>>,
    sending: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

impl History {
    pub fn load(dir: &Path) -> Self {
        let settings: Settings = read(&dir.join("history.json"));
        Self {
            dir: dir.to_owned(),
            paused: AtomicBool::new(settings.paused),
            texts: Mutex::default(),
            engine: Mutex::default(),
            cast: Mutex::default(),
            pending: Mutex::new(read(&dir.join("pending-plays.json"))),
            sending: AtomicBool::new(false),
        }
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), String> {
        crate::save_json(&self.dir.join("history.json"), &Settings { paused })?;
        self.paused.store(paused, Ordering::Relaxed);
        Ok(())
    }

    pub fn remember(&self, tracks: Vec<Remembered>) {
        let mut texts = lock(&self.texts);
        if texts.len() > TEXT_LIMIT {
            texts.clear();
        }
        for t in tracks {
            texts.insert(t.id, t);
        }
    }

    fn duration(&self, id: i64) -> u64 {
        lock(&self.texts).get(&id).map_or(UNKNOWN_LENGTH, |t| t.duration_ms.max(1))
    }

    pub fn engine_event(&self, e: &PlayerEvent) -> Vec<NewPlay> {
        self.engine_event_at(e, tonearm_listening::now_ms())
    }

    pub(crate) fn engine_event_at(&self, e: &PlayerEvent, at_ms: i64) -> Vec<NewPlay> {
        let finished = {
            let mut s = lock(&self.engine);
            match e {
                PlayerEvent::Track { id, .. } => {
                    s.key = s.key.wrapping_add(1);
                    s.track = id.parse().ok();
                    s.position_ms = 0;
                }
                PlayerEvent::State { state } => {
                    s.playing = *state == "playing";
                    if *state == "stopped" {
                        s.track = None;
                    }
                }
                PlayerEvent::Position { ms } => s.position_ms = *ms,
                PlayerEvent::QueueEnded => s.track = None,
                _ => return Vec::new(),
            }
            let entry = s.track.map(|track_id| Entry {
                key: s.key,
                track_id,
                duration_ms: self.duration(track_id),
            });
            let o = Observation { entry, playing: s.playing, position_ms: s.position_ms, at_ms };
            s.counter.observe(o)
        };
        self.plays(finished)
    }

    /// Direct casting: the app's own receiver session.
    pub fn cast_snapshot(&self, s: &tonearm_cast::Snapshot) -> Vec<NewPlay> {
        let track = s.queue.get(s.index).copied().filter(|_| s.state != tonearm_cast::State::Stopped);
        let o = Observation {
            entry: track.map(|track_id| Entry {
                key: entry_key((&s.session_id, s.index, track_id)),
                track_id,
                duration_ms: self.duration(track_id),
            }),
            playing: s.state == tonearm_cast::State::Playing,
            position_ms: s.position_ms,
            at_ms: tonearm_listening::now_ms(),
        };
        let finished = lock(&self.cast).observe(o);
        self.plays(finished)
    }

    fn plays(&self, finished: Vec<Finished>) -> Vec<NewPlay> {
        if self.paused() {
            return Vec::new();
        }
        let texts = lock(&self.texts);
        finished
            .into_iter()
            .map(|f| {
                let text = texts.get(&f.track_id);
                NewPlay {
                    id: uuid::Uuid::new_v4().to_string(),
                    track_id: f.track_id,
                    started_at: f.started_at,
                    played_ms: i64::try_from(f.played_ms).unwrap_or(i64::MAX),
                    counted: f.counted,
                    title: text.map(|t| t.title.clone()),
                    artist: text.map(|t| t.artist.clone()),
                    album: text.map(|t| t.album.clone()),
                }
            })
            .collect()
    }

    fn save_pending(&self, pending: &[NewPlay]) {
        if let Err(e) = crate::save_json(&self.dir.join("pending-plays.json"), &pending) {
            eprintln!("couldn't save pending plays: {e}");
        }
    }

    /// Keeps server plays until the server has them; the oldest go past the limit.
    pub fn queue_server(&self, plays: Vec<NewPlay>) {
        let mut pending = lock(&self.pending);
        pending.extend(plays);
        let over = pending.len().saturating_sub(PENDING_LIMIT);
        pending.drain(..over);
        self.save_pending(&pending);
    }

    /// The plays to send now, unless a send is already running or there's nothing to send.
    pub fn begin_send(&self) -> Option<Vec<NewPlay>> {
        if self.sending.swap(true, Ordering::AcqRel) {
            return None;
        }
        let pending = lock(&self.pending);
        if pending.is_empty() {
            self.sending.store(false, Ordering::Release);
            return None;
        }
        Some(pending.clone())
    }

    /// After a send: on success, forgets the first `sent` plays (later ones were added meanwhile).
    pub fn end_send(&self, sent: usize, ok: bool) {
        if ok {
            let mut pending = lock(&self.pending);
            let n = sent.min(pending.len());
            pending.drain(..n);
            self.save_pending(&pending);
        }
        self.sending.store(false, Ordering::Release);
    }
}
```

If `save_json` is private to `lib.rs`, make it `pub(crate)`. Replace `eprintln!` with the logging
macro the app uses elsewhere (`grep -rn "log::\|tracing::" src | head`).

Note on `end_send`: `queue_server` may have dropped old plays while a send was running. Then the
first `sent` items aren't exactly the sent batch. That only happens past 5,000 waiting plays,
where dropping the oldest is the rule anyway.

- [ ] **Step 4: Run the tests to make sure they pass**

Run: `cargo test -p tonearm-app history`
Expected: 4 passed. In `pending_server_plays…`, `queue_server` drops `p0` and `p1`. Then
`begin_send` returns the 5,000 kept plays and `end_send` removes those, leaving `p99999`.

- [ ] **Step 5: Wire recording into the app**

In `apps/tonearm-app/src-tauri/Cargo.toml`, under `[dependencies]`:

```toml
uuid = { workspace = true, features = ["v4"] }
```

In `src/lib.rs`:

1. `mod history;` with the other modules, and a field in `AppState`:

```rust
    history: history::History,
```

   In `setup`, in the `app.manage(AppState { … })` literal, before `config_dir,`:

```rust
        history: history::History::load(&config_dir),
```

2. The dispatch helpers (near `blocking`):

```rust
/// Sends server plays now, or keeps them until the server is reachable.
fn flush_plays(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let Some(batch) = s.history.begin_send() else { return };
        let body = serde_json::json!({ "plays": batch });
        let ok = s.server.send("POST", "plays", Some(&body)).is_ok();
        s.history.end_send(batch.len(), ok);
    });
}

/// Records plays: device music in the catalog, server music on the server.
fn record_plays(app: &tauri::AppHandle, plays: Vec<tonearm_listening::NewPlay>) {
    if plays.is_empty() {
        return;
    }
    let (device, server): (Vec<_>, Vec<_>) = plays.into_iter().partition(|p| p.track_id < 0);
    let s = app.state::<AppState>();
    if !device.is_empty() {
        let lib = s.device.clone();
        tauri::async_runtime::spawn(async move {
            let body = serde_json::json!({ "plays": device });
            if let Err(e) = lib.listening_request("POST", "plays", Some(body)).await {
                eprintln!("couldn't record device plays: {e}");
            }
        });
    }
    if !server.is_empty() {
        s.history.queue_server(server);
        flush_plays(app);
    }
}
```

   Check `Server::send`'s signature (`grep -n "pub fn send" src/server.rs`) and pass the body the
   way `api_send` does.

3. In `start_playback`, feed every event before it's emitted:

```rust
    playback::Playback::start(output, move |e| {
        if let Some(s) = handle.try_state::<AppState>() {
            let plays = s.history.engine_event(&e);
            record_plays(&handle, plays);
        }
        #[cfg(target_os = "android")]
        android::event(&e);
        // … unchanged …
```

4. Commands, registered in `generate_handler![…]`:

```rust
#[tauri::command]
fn history_get(state: tauri::State<'_, AppState>) -> serde_json::Value {
    serde_json::json!({ "paused": state.history.paused() })
}

#[tauri::command]
fn history_set_paused(state: tauri::State<'_, AppState>, paused: bool) -> Result<(), String> {
    state.history.set_paused(paused)
}

#[tauri::command]
fn history_remember(state: tauri::State<'_, AppState>, tracks: Vec<history::Remembered>) {
    state.history.remember(tracks);
}
```

5. Send waiting plays when the server becomes reachable. In `server_connect`, after a successful
   connect:

```rust
    let info = blocking(app.clone(), move |s| {
        s.server.connect(&url, &username, &password, check_certificate)
    })
    .await?;
    flush_plays(&app);
    Ok(info)
```

   At the end of `setup`, after `app.manage(…)`, add `flush_plays(app.handle());`. The app also
   reconnects on start through `server_status`/its own logic; flushing on every new play covers
   the rest.

In `src/casting.rs`:

1. Shared receivers: in `cast_shared`, before `blocking(…)`:

```rust
    let mut control = control;
    control.pause_history = app.state::<AppState>().history.paused();
```

   Import `tauri::Manager` if it isn't in scope.

2. Direct casting: a loop that watches the app's own receiver session.

```rust
/// Once a second, counts plays on this app's direct receiver.
pub(super) async fn record_direct(app: tauri::AppHandle) {
    use tauri::Manager;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        tick.tick().await;
        let s = app.state::<AppState>();
        let snapshot = s.direct.0.lock().await.as_ref().map(|i| i.host.snapshot());
        if let Some(snapshot) = snapshot {
            let plays = s.history.cast_snapshot(&snapshot);
            crate::record_plays(&app, plays);
        }
    }
}
```

   Make `record_plays` in `lib.rs` `pub(crate)`. Start the loop in `setup`, after
   `app.manage(…)`: `tauri::async_runtime::spawn(casting::record_direct(app.handle().clone()));`.

- [ ] **Step 6: Build and run all app Rust tests**

Run: `cargo test -p tonearm-app && cargo clippy -p tonearm-app --all-targets -- -D warnings`
Expected: green. On Linux, also check that the Android build still compiles if a target is
installed: `cargo check -p tonearm-app --target aarch64-linux-android`. Skip it if the toolchain
isn't there.

- [ ] **Step 7: Commit**

```bash
git add apps/tonearm-app/src-tauri Cargo.lock
git commit -m "feat(app): record plays from the engine and direct casting, with Pause history

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 13: Design system: hearts, tiles, ranked lists and the rule editor

**Files:**
- Create: `ui/packages/design/src/listening/rules.ts`, `ui/packages/design/src/listening/rules.test.ts`
- Create: `ui/packages/design/src/components/Favourite.tsx`, `ShortcutTile.tsx`,
  `RankedList.tsx`, `SmartRuleEditor.tsx`, `listening.test.tsx`
- Modify: `components/Library.tsx` (TrackRow), `components/Player.tsx` (PlayerBar),
  `components/NowPlayingView.tsx`, `styles/components.css`, `src/index.ts`, `gallery/main.tsx`,
  `gallery/gallery.css`

**Interfaces:**
- Produces (exported from `@tonearm/design`):
  - Types: `RuleField`, `RuleOp`, `Rule`, `RuleSort`, `SmartRules`, `Ago`, `MatchCount`.
  - Constants: `RULE_FIELDS`, `RULE_SORTS`, `MAX_RULES`.
  - Functions: `emptyRules()`, `defaultRule()`, `changeField(rule, field)`,
    `changeOp(rule, op)`, `ruleError(rule)`, `rulesError(rules)`, `valueKind(field, op)`,
    `opsFor(field)`, `listeningLength(ms)`, `trackCount(n)`.
  - `FavouriteState { on: boolean; onToggle: () => void; disabled?: boolean; hint?: string }` and
    `FavouriteButton`.
  - A `favourite?: FavouriteState` prop on `TrackRow`, `PlayerBar`, `NowPlayingView` and
    `MobileNowPlaying`.
  - `ShortcutTile`, `ShortcutRow`, `ScrollRow`, `RankedList` (`RankedItem`), `SmartRuleEditor`.
- Copy (exact): "Add to favourites", "Remove from favourites", "Match", "all", "any",
  "of these rules", "Add rule", "Sort", "Limit", "Leave empty for no limit.", "Remove rule 2".

- [ ] **Step 1: Write the failing rule-model tests**

`ui/packages/design/src/listening/rules.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import {
  changeField,
  changeOp,
  defaultRule,
  emptyRules,
  listeningLength,
  ruleError,
  rulesError,
  trackCount,
  valueKind,
} from "./rules";

describe("smart playlist rules", () => {
  it("start with one title rule and match the server's messages", () => {
    const r = emptyRules();
    expect(r).toEqual({ match: "all", rules: [defaultRule()], sort: "random", limit: null });
    expect(ruleError(defaultRule())).toBe("Enter some text to match.");
    expect(ruleError({ field: "year", op: "is", value: 99 })).toBe("Enter a year between 1000 and 2999.");
    expect(ruleError({ field: "year", op: "between", value: [1960, 1970] })).toBeNull();
    expect(ruleError({ field: "bitDepth", op: "is", value: 20 })).toBe("Choose a bit depth.");
    expect(ruleError({ field: "codec", op: "is", value: "" })).toBe("Choose a codec.");
    expect(ruleError({ field: "playCount", op: "atLeast", value: 1.5 })).toBe("Enter a number between 0 and 100,000.");
    expect(ruleError({ field: "lastPlayed", op: "inTheLast", value: { amount: 0, unit: "days" } })).toBe(
      "Enter a number of days, weeks or months.",
    );
    expect(rulesError({ ...r, rules: [] })).toBe("Add at least one rule.");
    expect(rulesError({ ...r, limit: 0 })).toBe("Enter a limit between 1 and 10,000 tracks.");
    expect(rulesError({ ...r, rules: Array.from({ length: 21 }, defaultRule) })).toBe(
      "A smart playlist can have at most 20 rules.",
    );
  });

  it("reset the operator and value when the field changes", () => {
    expect(changeField(defaultRule(), "favourite")).toEqual({ field: "favourite", op: "is", value: true });
    expect(changeField(defaultRule(), "lastPlayed")).toEqual({
      field: "lastPlayed",
      op: "inTheLast",
      value: { amount: 30, unit: "days" },
    });
    expect(valueKind("year", "between")).toBe("years");
  });

  it("keep a year when switching to and from between", () => {
    const y = { field: "year" as const, op: "is" as const, value: 1975 };
    expect(changeOp(y, "between")).toEqual({ field: "year", op: "between", value: [1975, 1975] });
    expect(changeOp({ field: "year", op: "between", value: [1960, 1970] }, "before")).toEqual({
      field: "year",
      op: "before",
      value: 1960,
    });
  });

  it("describe counts and lengths", () => {
    expect(trackCount(1)).toBe("1 track");
    expect(trackCount(1214)).toBe("1,214 tracks");
    expect(listeningLength(54_120_000)).toBe("15 h 2 min");
    expect(listeningLength(42 * 60_000)).toBe("42 min");
  });
});
```

- [ ] **Step 2: Run it to make sure it fails**

Run: `cd ui/packages/design && pnpm exec vitest run src/listening`
Expected: FAIL ("Failed to resolve import ./rules").

- [ ] **Step 3: Implement `ui/packages/design/src/listening/rules.ts`**

```ts
/**
 * Smart playlist rules, mirroring the `tonearm-listening` crate's JSON and messages, so
 * the editor can explain a problem before asking the server.
 */
export type RuleField =
  | "artist"
  | "albumArtist"
  | "album"
  | "title"
  | "genre"
  | "composer"
  | "year"
  | "codec"
  | "sampleRate"
  | "bitDepth"
  | "lossless"
  | "favourite"
  | "playCount"
  | "lastPlayed"
  | "skips"
  | "dateAdded";

export type RuleOp =
  | "is"
  | "isNot"
  | "contains"
  | "notContains"
  | "before"
  | "after"
  | "between"
  | "atLeast"
  | "atMost"
  | "inTheLast"
  | "notInTheLast";

export interface Ago {
  amount: number;
  unit: "days" | "weeks" | "months";
}

export type RuleValue = string | number | boolean | [number, number] | Ago;

export interface Rule {
  field: RuleField;
  op: RuleOp;
  value: RuleValue;
}

export type RuleSort =
  | "random"
  | "mostPlayed"
  | "leastPlayed"
  | "recentlyPlayed"
  | "recentlyAdded"
  | "title"
  | "artist"
  | "album"
  | "year";

export interface SmartRules {
  match: "all" | "any";
  rules: Rule[];
  sort: RuleSort;
  limit: number | null;
}

/** What a set of rules matches, from the server's preview. */
export interface MatchCount {
  trackCount: number;
  durationMs: number;
}

export type ValueKind = "text" | "year" | "years" | "choice" | "bool" | "count" | "ago";

export const MAX_RULES = 20;

const TEXT: RuleField[] = ["artist", "albumArtist", "album", "title", "genre", "composer"];

export const RULE_FIELDS: { value: RuleField; label: string }[] = [
  { value: "artist", label: "Artist" },
  { value: "albumArtist", label: "Album artist" },
  { value: "album", label: "Album" },
  { value: "title", label: "Title" },
  { value: "genre", label: "Genre" },
  { value: "composer", label: "Composer" },
  { value: "year", label: "Year" },
  { value: "codec", label: "Codec" },
  { value: "sampleRate", label: "Sample rate" },
  { value: "bitDepth", label: "Bit depth" },
  { value: "lossless", label: "Lossless" },
  { value: "favourite", label: "Favourite" },
  { value: "playCount", label: "Play count" },
  { value: "lastPlayed", label: "Last played" },
  { value: "skips", label: "Skips" },
  { value: "dateAdded", label: "Date added" },
];

const OP_LABEL: Record<RuleOp, string> = {
  is: "is",
  isNot: "is not",
  contains: "contains",
  notContains: "doesn't contain",
  before: "before",
  after: "after",
  between: "between",
  atLeast: "at least",
  atMost: "at most",
  inTheLast: "in the last",
  notInTheLast: "not in the last",
};

export const RULE_SORTS: { value: RuleSort; label: string }[] = [
  { value: "random", label: "Random" },
  { value: "mostPlayed", label: "Most played" },
  { value: "leastPlayed", label: "Least played" },
  { value: "recentlyPlayed", label: "Recently played" },
  { value: "recentlyAdded", label: "Recently added" },
  { value: "title", label: "Title" },
  { value: "artist", label: "Artist" },
  { value: "album", label: "Album" },
  { value: "year", label: "Year" },
];

export function opsFor(field: RuleField): { value: RuleOp; label: string }[] {
  const ops: RuleOp[] = TEXT.includes(field)
    ? ["contains", "notContains", "is", "isNot"]
    : field === "year"
      ? ["is", "isNot", "before", "after", "between"]
      : field === "codec"
        ? ["is", "isNot"]
        : field === "sampleRate" || field === "bitDepth" || field === "playCount"
          ? ["is", "atLeast", "atMost"]
          : field === "skips"
            ? ["atLeast", "atMost"]
            : field === "lastPlayed" || field === "dateAdded"
              ? ["inTheLast", "notInTheLast"]
              : ["is"];
  return ops.map((value) => ({ value, label: OP_LABEL[value] }));
}

export function valueKind(field: RuleField, op: RuleOp): ValueKind {
  if (TEXT.includes(field)) return "text";
  if (field === "year") return op === "between" ? "years" : "year";
  if (field === "codec" || field === "sampleRate" || field === "bitDepth") return "choice";
  if (field === "lossless" || field === "favourite") return "bool";
  if (field === "playCount" || field === "skips") return "count";
  return "ago";
}

function defaultValue(field: RuleField, op: RuleOp): RuleValue {
  switch (valueKind(field, op)) {
    case "text":
      return "";
    case "year":
      return 2000;
    case "years":
      return [1990, 1999];
    case "choice":
      return field === "codec" ? "flac" : field === "bitDepth" ? 24 : 96_000;
    case "bool":
      return true;
    case "count":
      return field === "skips" ? 3 : 5;
    case "ago":
      return { amount: 30, unit: "days" };
  }
}

export const defaultRule = (): Rule => ({ field: "title", op: "contains", value: "" });

export const emptyRules = (): SmartRules => ({
  match: "all",
  rules: [defaultRule()],
  sort: "random",
  limit: null,
});

export function changeField(rule: Rule, field: RuleField): Rule {
  if (field === rule.field) return rule;
  const op = opsFor(field)[0]?.value ?? "is";
  return { field, op, value: defaultValue(field, op) };
}

export function changeOp(rule: Rule, op: RuleOp): Rule {
  const before = valueKind(rule.field, rule.op);
  const after = valueKind(rule.field, op);
  if (before === after) return { ...rule, op };
  if (before === "year" && after === "years" && typeof rule.value === "number")
    return { ...rule, op, value: [rule.value, rule.value] };
  if (before === "years" && after === "year" && Array.isArray(rule.value))
    return { ...rule, op, value: rule.value[0] };
  return { ...rule, op, value: defaultValue(rule.field, op) };
}

const isInt = (v: unknown, min: number, max: number): v is number =>
  typeof v === "number" && Number.isInteger(v) && v >= min && v <= max;

const YEAR = "Enter a year between 1000 and 2999.";

/** The server's message for a rule that can't be saved, or null. */
export function ruleError(rule: Rule): string | null {
  const v = rule.value;
  switch (valueKind(rule.field, rule.op)) {
    case "text":
      return typeof v === "string" && v.trim() && v.trim().length <= 200 ? null : "Enter some text to match.";
    case "year":
      return isInt(v, 1000, 2999) ? null : YEAR;
    case "years":
      return Array.isArray(v) && isInt(v[0], 1000, 2999) && isInt(v[1], 1000, 2999) ? null : YEAR;
    case "choice":
      if (rule.field === "codec") return typeof v === "string" && v.trim() ? null : "Choose a codec.";
      if (rule.field === "bitDepth") return v === 16 || v === 24 || v === 32 ? null : "Choose a bit depth.";
      return isInt(v, 1, 1_000_000) ? null : "Choose a sample rate.";
    case "bool":
      return typeof v === "boolean" ? null : "Choose Yes or No.";
    case "count":
      return isInt(v, 0, 100_000) ? null : "Enter a number between 0 and 100,000.";
    case "ago": {
      const a = v as Partial<Ago>;
      return typeof v === "object" &&
        !Array.isArray(v) &&
        isInt(a.amount, 1, 1000) &&
        ["days", "weeks", "months"].includes(a.unit ?? "")
        ? null
        : "Enter a number of days, weeks or months.";
    }
  }
}

/** Problems with the rule set as a whole, or null. Per-rule messages come from `ruleError`. */
export function rulesError(r: SmartRules): string | null {
  if (!r.rules.length) return "Add at least one rule.";
  if (r.rules.length > MAX_RULES) return "A smart playlist can have at most 20 rules.";
  if (r.limit !== null && !isInt(r.limit, 1, 10_000)) return "Enter a limit between 1 and 10,000 tracks.";
  return null;
}

export const trackCount = (n: number) => (n === 1 ? "1 track" : `${n.toLocaleString("en")} tracks`);

/** "15 h 2 min", or "42 min" under an hour. */
export function listeningLength(ms: number): string {
  const minutes = Math.round(ms / 60_000);
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h} h ${m} min` : `${m} min`;
}
```

- [ ] **Step 4: Run it to make sure it passes**

Run: `pnpm exec vitest run src/listening`
Expected: 4 passed.

- [ ] **Step 5: Write the failing component tests**

`ui/packages/design/src/components/listening.test.tsx`:

```tsx
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { FavouriteButton } from "./Favourite";
import { TrackRow, TrackList } from "./Library";
import { RankedList } from "./RankedList";
import { ShortcutTile } from "./ShortcutTile";
import { SmartRuleEditor } from "./SmartRuleEditor";
import { emptyRules, type SmartRules } from "../listening/rules";

afterEach(cleanup);

describe("favourites", () => {
  it("say what pressing does and show the state", () => {
    const toggle = vi.fn();
    const { rerender } = render(<FavouriteButton on={false} onToggle={toggle} />);
    fireEvent.click(screen.getByRole("button", { name: "Add to favourites" }));
    expect(toggle).toHaveBeenCalled();
    rerender(<FavouriteButton on onToggle={toggle} />);
    expect(screen.getByRole("button", { name: "Remove from favourites" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("explain why they're disabled", () => {
    render(<FavouriteButton on={false} onToggle={() => {}} disabled hint="Needs the server" />);
    const b = screen.getByRole("button", { name: "Add to favourites" });
    expect(b).toHaveProperty("disabled", true);
    expect(b.getAttribute("title")).toBe("Needs the server");
  });

  it("sit in track rows", () => {
    const toggle = vi.fn();
    render(
      <TrackList label="Tracks">
        <TrackRow title="Blue" durationSec={60} favourite={{ on: true, onToggle: toggle }} />
      </TrackList>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove from favourites" }));
    expect(toggle).toHaveBeenCalled();
  });
});

describe("You tab parts", () => {
  it("shortcut tiles open their page", () => {
    const open = vi.fn();
    render(<ShortcutTile icon={null} title="History" meta="2 h ago" onOpen={open} />);
    fireEvent.click(screen.getByRole("button", { name: /History/ }));
    expect(open).toHaveBeenCalled();
  });

  it("ranked lists show rank and count", () => {
    render(
      <RankedList
        label="Top tracks"
        items={[
          { key: "a", title: "Blue", subtitle: "Miles", count: "12 plays" },
          { key: "b", title: "Loud", count: "3 plays" },
        ]}
      />,
    );
    const items = screen.getAllByRole("listitem");
    expect(items[0]?.textContent).toContain("1");
    expect(items[0]?.textContent).toContain("12 plays");
    expect(items[1]?.textContent).toContain("Loud");
  });
});

function Editor({ onRules }: { onRules?: (r: SmartRules) => void }) {
  const [rules, setRules] = useState(emptyRules());
  const [name, setName] = useState("");
  return (
    <SmartRuleEditor
      name={name}
      onName={setName}
      rules={rules}
      onRules={(r) => {
        setRules(r);
        onRules?.(r);
      }}
      codecs={["flac", "mp3"]}
      sampleRates={[44_100, 96_000]}
      count={{ trackCount: 214, durationMs: 54_120_000 }}
    />
  );
}

describe("smart playlist editor", () => {
  it("edits rules and shows problems and the live count", () => {
    const seen = vi.fn();
    render(<Editor onRules={seen} />);
    expect(screen.getByText("214 tracks · 15 h 2 min")).toBeTruthy();
    expect(screen.getByText("Enter some text to match.")).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Value for rule 1" }), { target: { value: "jazz" } });
    expect(screen.queryByText("Enter some text to match.")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    expect(screen.getByRole("button", { name: "Remove rule 2" })).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "any" }));
    expect(seen.mock.lastCall?.[0].match).toBe("any");
    fireEvent.change(screen.getByRole("spinbutton", { name: "Limit" }), { target: { value: "50" } });
    expect(seen.mock.lastCall?.[0].limit).toBe(50);
    fireEvent.change(screen.getByRole("spinbutton", { name: "Limit" }), { target: { value: "" } });
    expect(seen.mock.lastCall?.[0].limit).toBeNull();
  });
});
```

- [ ] **Step 6: Run it to make sure it fails**

Run: `pnpm exec vitest run src/components/listening.test.tsx`
Expected: FAIL (missing modules).

- [ ] **Step 7: Write `components/Favourite.tsx`**

```tsx
import { Heart } from "lucide-react";
import { IconButton } from "./Button";
import { cx } from "../cx";

export interface FavouriteState {
  on: boolean;
  onToggle: () => void;
  /** Offline server music can't be changed. */
  disabled?: boolean | undefined;
  /** Why it's disabled, shown as a tooltip. */
  hint?: string | undefined;
}

export function FavouriteButton({
  on,
  onToggle,
  disabled,
  hint,
  size = "md",
  className,
}: FavouriteState & { size?: "sm" | "md"; className?: string | undefined }) {
  return (
    <IconButton
      className={cx("ta-favourite", className)}
      size={size}
      label={on ? "Remove from favourites" : "Add to favourites"}
      pressed={on}
      disabled={disabled}
      title={disabled ? hint : undefined}
      icon={<Heart size={size === "sm" ? 16 : 20} fill={on ? "currentColor" : "none"} aria-hidden />}
      onClick={onToggle}
    />
  );
}
```

Check where `cx` lives (`grep -rn "export function cx\|export const cx" src`) and fix the import
path. Check that `IconButton` sets `aria-pressed` from `pressed`; if it doesn't, pass
`aria-pressed={on}` too.

- [ ] **Step 8: Add the heart to `TrackRow`, `PlayerBar` and Now Playing**

In `components/Library.tsx`:
- Import `FavouriteButton, type FavouriteState` from `./Favourite`.
- Add `favourite?: FavouriteState | undefined;` to `TrackRowProps` (documented as "A heart; on
  phones it shows only when on"), and destructure it.
- Render it between the hit button and `trailing`:

```tsx
      {favourite && (
        <FavouriteButton size="sm" className="ta-track-row__favourite" {...favourite} />
      )}
      {trailing && <span className="ta-track-row__trailing">{trailing}</span>}
```

In `components/Player.tsx`, add `favourite?: FavouriteState | undefined;` to `PlayerBarProps`.
At the start of `<div className="ta-player-bar__end">`, add:

```tsx
        {props.favourite && <FavouriteButton {...props.favourite} />}
```

In `components/NowPlayingView.tsx`:
- Add `favourite?: FavouriteState | undefined;` to `interface Shared`.
- Change `Titles` to take it:

```tsx
function Titles({
  track,
  size,
  favourite,
}: {
  track: NowPlayingTrack;
  size: "lg" | "md";
  favourite?: FavouriteState | undefined;
}) {
  return (
    <div className="ta-np-titles" data-size={size}>
      <div className="ta-np-titles__row">
        <h1 className="ta-display">{track.title}</h1>
        {favourite && <FavouriteButton {...favourite} />}
      </div>
      <p className="ta-np-titles__artist">
        {track.artist} · {track.album}
      </p>
    </div>
  );
}
```

  Then pass `favourite={props.favourite}` at both `<Titles …>` call sites. At the second site the
  props object may be named `s`; pass `s.favourite` there.

- [ ] **Step 9: Write `ShortcutTile.tsx`, `RankedList.tsx` and `SmartRuleEditor.tsx`**

`components/ShortcutTile.tsx`:

```tsx
import type { ReactNode } from "react";

/** A large button to a personal page: Favourites, History, Stats. */
export function ShortcutTile({
  icon,
  title,
  meta,
  onOpen,
}: {
  icon: ReactNode;
  title: string;
  /** One short line, e.g. "128 tracks" or "2 h ago". */
  meta?: string | undefined;
  onOpen: () => void;
}) {
  return (
    <button type="button" className="ta-shortcut" onClick={onOpen}>
      <span className="ta-shortcut__icon" aria-hidden="true">
        {icon}
      </span>
      <span className="ta-shortcut__title">{title}</span>
      {meta && <span className="ta-shortcut__meta ta-secondary">{meta}</span>}
    </button>
  );
}

export function ShortcutRow({ children, label }: { children: ReactNode; label: string }) {
  return (
    <nav className="ta-shortcuts" aria-label={label}>
      {children}
    </nav>
  );
}

/** A row of cards that scrolls sideways, e.g. mixes. Children are `AlbumCard`s. */
export function ScrollRow({ children, label }: { children: ReactNode; label: string }) {
  return (
    <div className="ta-scroll-row" role="list" aria-label={label}>
      {children}
    </div>
  );
}
```

`components/RankedList.tsx`:

```tsx
import type { ReactNode } from "react";

export interface RankedItem {
  key: string;
  title: string;
  subtitle?: string | undefined;
  /** E.g. "12 plays". */
  count: string;
  art?: ReactNode;
  onOpen?: (() => void) | undefined;
}

/** A numbered top list, e.g. top artists in Stats. */
export function RankedList({ label, items }: { label: string; items: RankedItem[] }) {
  return (
    <ol className="ta-ranked" aria-label={label}>
      {items.map((item, i) => {
        const body = (
          <>
            <span className="ta-ranked__rank ta-data" aria-hidden="true">
              {i + 1}
            </span>
            {item.art}
            <span className="ta-ranked__text">
              <span className="ta-ranked__title">{item.title}</span>
              {item.subtitle && <span className="ta-secondary">{item.subtitle}</span>}
            </span>
            <span className="ta-ranked__count ta-data ta-secondary">{item.count}</span>
          </>
        );
        return (
          <li key={item.key} className="ta-ranked__item">
            {item.onOpen ? (
              <button type="button" className="ta-ranked__hit" onClick={item.onOpen}>
                {body}
              </button>
            ) : (
              <span className="ta-ranked__hit">{body}</span>
            )}
          </li>
        );
      })}
    </ol>
  );
}
```

`components/SmartRuleEditor.tsx`:

```tsx
import { Plus, X } from "lucide-react";
import { Button, IconButton } from "./Button";
import { SelectField, TextField } from "./Form";
import { Segmented } from "./Segmented";
import {
  MAX_RULES,
  RULE_FIELDS,
  RULE_SORTS,
  changeField,
  changeOp,
  defaultRule,
  listeningLength,
  opsFor,
  ruleError,
  rulesError,
  trackCount,
  valueKind,
  type Ago,
  type MatchCount,
  type Rule,
  type RuleField,
  type RuleOp,
  type RuleSort,
  type SmartRules,
} from "../listening/rules";

export interface SmartRuleEditorProps {
  name: string;
  onName: (name: string) => void;
  nameError?: string | null | undefined;
  rules: SmartRules;
  onRules: (rules: SmartRules) => void;
  /** Codecs and sample rates in this library, for the choice fields. */
  codecs: string[];
  sampleRates: number[];
  /** The live match line; null while it loads or the rules have a problem. */
  count: MatchCount | null;
}

const num = (s: string) => (s.trim() === "" ? Number.NaN : Number(s));

function ValueInput({
  rule,
  n,
  codecs,
  sampleRates,
  onChange,
}: {
  rule: Rule;
  n: number;
  codecs: string[];
  sampleRates: number[];
  onChange: (r: Rule) => void;
}) {
  const label = `Value for rule ${n}`;
  const set = (value: Rule["value"]) => onChange({ ...rule, value });
  const v = rule.value;
  switch (valueKind(rule.field, rule.op)) {
    case "text":
      return <TextField label={label} hideLabel value={typeof v === "string" ? v : ""} onChange={(e) => set(e.target.value)} />;
    case "year":
    case "count":
      return (
        <TextField label={label} hideLabel type="number" inputMode="numeric"
          value={typeof v === "number" && !Number.isNaN(v) ? String(v) : ""}
          onChange={(e) => set(num(e.target.value))} />
      );
    case "years": {
      const [a, b] = Array.isArray(v) ? v : [Number.NaN, Number.NaN];
      return (
        <span className="ta-smart-rule__pair">
          <TextField label={`From year, rule ${n}`} hideLabel type="number" inputMode="numeric"
            value={Number.isNaN(a) ? "" : String(a)} onChange={(e) => set([num(e.target.value), b])} />
          <span className="ta-secondary">and</span>
          <TextField label={`To year, rule ${n}`} hideLabel type="number" inputMode="numeric"
            value={Number.isNaN(b) ? "" : String(b)} onChange={(e) => set([a, num(e.target.value)])} />
        </span>
      );
    }
    case "choice": {
      const options =
        rule.field === "codec"
          ? codecs.map((c) => ({ value: c, label: c.toUpperCase() }))
          : rule.field === "bitDepth"
            ? [16, 24, 32].map((b) => ({ value: String(b), label: `${b}-bit` }))
            : sampleRates.map((r) => ({ value: String(r), label: `${(r / 1000).toLocaleString("en")} kHz` }));
      return (
        <SelectField label={label} hideLabel options={options} value={String(v)}
          onChange={(e) => set(rule.field === "codec" ? e.target.value : Number(e.target.value))} />
      );
    }
    case "bool":
      return (
        <SelectField label={label} hideLabel value={v === false ? "no" : "yes"}
          options={[{ value: "yes", label: "Yes" }, { value: "no", label: "No" }]}
          onChange={(e) => set(e.target.value === "yes")} />
      );
    case "ago": {
      const a = (typeof v === "object" && !Array.isArray(v) ? v : { amount: 30, unit: "days" }) as Ago;
      return (
        <span className="ta-smart-rule__pair">
          <TextField label={label} hideLabel type="number" inputMode="numeric"
            value={Number.isNaN(a.amount) ? "" : String(a.amount)}
            onChange={(e) => set({ ...a, amount: num(e.target.value) })} />
          <SelectField label={`Unit for rule ${n}`} hideLabel value={a.unit}
            options={[{ value: "days", label: "days" }, { value: "weeks", label: "weeks" }, { value: "months", label: "months" }]}
            onChange={(e) => set({ ...a, unit: e.target.value as Ago["unit"] })} />
        </span>
      );
    }
  }
}

/** Name, rules, sort and limit of a smart playlist. The dialog or sheet around it saves. */
export function SmartRuleEditor(props: SmartRuleEditorProps) {
  const { rules, onRules } = props;
  const setRule = (i: number, r: Rule) =>
    onRules({ ...rules, rules: rules.rules.map((x, j) => (j === i ? r : x)) });
  const overall = rulesError(rules);
  return (
    <div className="ta-smart-editor">
      <TextField label="Name" value={props.name} error={props.nameError} onChange={(e) => props.onName(e.target.value)} />
      <div className="ta-smart-editor__match">
        <span>Match</span>
        <Segmented
          label="Match"
          options={[{ value: "all", label: "all" }, { value: "any", label: "any" }]}
          value={rules.match}
          onChange={(m) => onRules({ ...rules, match: m })}
        />
        <span>of these rules</span>
      </div>
      <ol className="ta-smart-editor__rules">
        {rules.rules.map((rule, i) => {
          const n = i + 1;
          const problem = ruleError(rule);
          return (
            <li key={i} className="ta-smart-rule">
              <div className="ta-smart-rule__row">
                <SelectField label={`Field for rule ${n}`} hideLabel options={RULE_FIELDS} value={rule.field}
                  onChange={(e) => setRule(i, changeField(rule, e.target.value as RuleField))} />
                <SelectField label={`Comparison for rule ${n}`} hideLabel options={opsFor(rule.field)} value={rule.op}
                  onChange={(e) => setRule(i, changeOp(rule, e.target.value as RuleOp))} />
                <ValueInput rule={rule} n={n} codecs={props.codecs} sampleRates={props.sampleRates} onChange={(r) => setRule(i, r)} />
                <IconButton size="sm" label={`Remove rule ${n}`} icon={<X size={16} />}
                  disabled={rules.rules.length === 1}
                  onClick={() => onRules({ ...rules, rules: rules.rules.filter((_, j) => j !== i) })} />
              </div>
              {problem && <p className="ta-field__error">{problem}</p>}
            </li>
          );
        })}
      </ol>
      <Button variant="ghost" icon={<Plus size={16} />} disabled={rules.rules.length >= MAX_RULES}
        onClick={() => onRules({ ...rules, rules: [...rules.rules, defaultRule()] })}>
        Add rule
      </Button>
      <div className="ta-smart-editor__options">
        <SelectField label="Sort" options={RULE_SORTS} value={rules.sort}
          onChange={(e) => onRules({ ...rules, sort: e.target.value as RuleSort })} />
        <TextField label="Limit" type="number" inputMode="numeric" min={1} max={10_000}
          hint="Leave empty for no limit." placeholder="No limit"
          value={rules.limit === null ? "" : String(rules.limit)}
          error={overall?.startsWith("Enter a limit") ? overall : null}
          onChange={(e) => onRules({ ...rules, limit: e.target.value.trim() === "" ? null : num(e.target.value) })} />
      </div>
      <p className="ta-smart-editor__count ta-data" role="status">
        {props.count ? `${trackCount(props.count.trackCount)} · ${listeningLength(props.count.durationMs)}` : " "}
      </p>
    </div>
  );
}
```

Check that `TextField` forwards `inputMode`, `min`, `max` and `placeholder`. It spreads `rest`
onto the `<input>`, so it should. Check that `Segmented` takes `options` as `{value, label}[]` and
calls `onChange` with the value. Run prettier afterwards (Step 12); the long JSX lines above get
reformatted.

- [ ] **Step 10: Styles**

Append to `ui/packages/design/src/styles/components.css`, inside the same `@layer` block the
other components use (check the file's top for the layer name):

```css
/* Favourites -------------------------------------------------------------- */
.ta-favourite[aria-pressed="true"] {
  color: var(--ta-color-accent-default);
}
.ta-track-row__favourite {
  opacity: 0;
  transition: opacity var(--ta-motion-duration-fast) var(--ta-motion-ease-standard);
}
.ta-track-row:hover .ta-track-row__favourite,
.ta-track-row:focus-within .ta-track-row__favourite,
.ta-track-row__favourite[aria-pressed="true"] {
  opacity: 1;
}
@media (hover: none) {
  /* Phones: the heart shows only when it's on; the item menu adds and removes. */
  .ta-track-row__favourite:not([aria-pressed="true"]) {
    display: none;
  }
}
.ta-np-titles__row {
  display: flex;
  align-items: center;
  gap: var(--ta-space-2);
}

/* You tab ------------------------------------------------------------------ */
.ta-shortcuts {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--ta-space-3);
}
.ta-shortcut {
  display: grid;
  gap: var(--ta-space-1);
  justify-items: start;
  padding: var(--ta-space-4);
  border: 1px solid var(--ta-color-line-hairline);
  border-radius: var(--ta-radius-lg);
  background: var(--ta-color-base-well);
  color: var(--ta-color-text-primary);
  text-align: start;
  min-block-size: var(--ta-layout-touch-target);
  cursor: pointer;
}
.ta-shortcut:hover {
  border-color: var(--ta-color-line-strong);
}
.ta-shortcut:focus-visible {
  outline: 2px solid var(--ta-color-accent-default);
  outline-offset: 2px;
}
.ta-shortcut__icon {
  color: var(--ta-color-text-secondary);
}
.ta-shortcut__title {
  font-weight: var(--ta-font-weight-medium);
}
.ta-shortcut__meta {
  font-size: var(--ta-font-size-small);
}
.ta-scroll-row {
  display: grid;
  grid-auto-flow: column;
  grid-auto-columns: minmax(9rem, 11rem);
  gap: var(--ta-space-4);
  overflow-x: auto;
  scroll-snap-type: x proximity;
  padding-block-end: var(--ta-space-2);
}
.ta-scroll-row > * {
  scroll-snap-align: start;
}

/* Ranked lists -------------------------------------------------------------- */
.ta-ranked {
  display: grid;
  gap: var(--ta-space-1);
  margin: 0;
  padding: 0;
  list-style: none;
}
.ta-ranked__hit {
  display: grid;
  grid-template-columns: 2ch auto minmax(0, 1fr) auto;
  align-items: center;
  gap: var(--ta-space-3);
  inline-size: 100%;
  padding: var(--ta-space-2) var(--ta-space-3);
  border: 0;
  border-radius: var(--ta-radius-md);
  background: none;
  color: inherit;
  text-align: start;
}
button.ta-ranked__hit {
  cursor: pointer;
}
button.ta-ranked__hit:hover {
  background: var(--ta-color-base-well);
}
.ta-ranked__rank {
  color: var(--ta-color-text-tertiary);
}
.ta-ranked__text {
  display: grid;
  min-inline-size: 0;
}
.ta-ranked__title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* Smart playlist editor ------------------------------------------------------ */
.ta-smart-editor {
  display: grid;
  gap: var(--ta-space-4);
}
.ta-smart-editor__match {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--ta-space-2);
}
.ta-smart-editor__rules {
  display: grid;
  gap: var(--ta-space-3);
  margin: 0;
  padding: 0;
  list-style: none;
}
.ta-smart-rule__row {
  display: grid;
  grid-template-columns: minmax(8rem, 1fr) minmax(7rem, 1fr) minmax(10rem, 2fr) auto;
  align-items: center;
  gap: var(--ta-space-2);
}
.ta-smart-rule__pair {
  display: flex;
  align-items: center;
  gap: var(--ta-space-2);
}
.ta-smart-editor__options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--ta-space-3);
}
.ta-smart-editor__count {
  margin: 0;
  color: var(--ta-color-text-secondary);
  min-block-size: 1lh;
}
@container (max-width: 34rem) {
  .ta-smart-rule__row {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
  }
  .ta-smart-rule__row > :nth-child(3) {
    grid-column: 1 / -1;
    grid-row: 2;
  }
}
```

Check the motion token names (`grep -n "motion" src/generated/tokens.css | head`) and use the real
ones. Use `var(--ta-radius-md)` only if it exists. If the editor has no container ancestor, use
`@media (max-width: 34rem)` instead of `@container`.

- [ ] **Step 11: Export and add a gallery section**

Append to `ui/packages/design/src/index.ts`:

```ts
export * from "./listening/rules";
export * from "./components/Favourite";
export * from "./components/ShortcutTile";
export * from "./components/RankedList";
export * from "./components/SmartRuleEditor";
```

In `gallery/main.tsx`, import `FavouriteButton`, `ShortcutTile`, `ShortcutRow`, `ScrollRow`,
`RankedList`, `SmartRuleEditor`, `emptyRules` and `type SmartRules` from `../src`, and lucide's
`Heart`, `History`, `ChartNoAxesColumn`. Add this component:

```tsx
/** The You tab's parts with local state. */
function YouDemo() {
  const [fav, setFav] = useState(true);
  const [name, setName] = useState("Late-night jazz");
  const [rules, setRules] = useState<SmartRules>(() => ({
    ...emptyRules(),
    rules: [
      { field: "genre", op: "contains", value: "jazz" },
      { field: "lastPlayed", op: "notInTheLast", value: { amount: 3, unit: "months" } },
    ],
  }));
  return (
    <div className="g-you">
      <ShortcutRow label="Your music">
        <ShortcutTile icon={<Heart size={20} />} title="Favourites" meta="128 tracks" onOpen={() => {}} />
        <ShortcutTile icon={<History size={20} />} title="History" meta="2 h ago" onOpen={() => {}} />
        <ShortcutTile icon={<ChartNoAxesColumn size={20} />} title="Stats" meta="6 h 12 min this week" onOpen={() => {}} />
      </ShortcutRow>
      <ScrollRow label="Mixes">
        {["On repeat", "Rediscover", "Recently added", "Never played", "Late-night jazz"].map((t, i) => (
          <AlbumCard key={t} title={t} artist={`${20 + i * 7} tracks`} badge={i === 4 ? "Smart" : "Mix"} onOpen={() => {}} />
        ))}
      </ScrollRow>
      <TrackList label="Favourite tracks">
        <TrackRow title="Blue in green" artist="Miles Davis" durationSec={337} favourite={{ on: fav, onToggle: () => setFav(!fav) }} />
        <TrackRow title="So what" artist="Miles Davis" durationSec={562} favourite={{ on: false, onToggle: () => {} }} />
      </TrackList>
      <RankedList
        label="Top artists"
        items={[
          { key: "1", title: "Miles Davis", count: "42 plays" },
          { key: "2", title: "Bill Evans", count: "31 plays" },
          { key: "3", title: "Nina Simone", count: "18 plays" },
        ]}
      />
      <Glass className="g-you__editor">
        <SmartRuleEditor name={name} onName={setName} rules={rules} onRules={setRules}
          codecs={["flac", "alac", "mp3"]} sampleRates={[44_100, 48_000, 96_000, 192_000]}
          count={{ trackCount: 214, durationMs: 54_120_000 }} />
      </Glass>
      <FavouriteButton on={false} onToggle={() => {}} disabled hint="Needs the server" />
    </div>
  );
}
```

Render it in a new section before the Sound section:

```tsx
          <section className="g-section" aria-labelledby="you">
            <h2 id="you" className="ta-title">
              You
            </h2>
            <p className="ta-secondary">
              Favourites, history, stats, mixes and the smart playlist editor.
            </p>
            <YouDemo />
          </section>
```

Append to `gallery/gallery.css`:

```css
.g-you {
  display: grid;
  gap: var(--ta-space-6);
  max-inline-size: 56rem;
}
.g-you__editor {
  padding: var(--ta-space-5);
  container-type: inline-size;
}
```

Use the gallery's existing imports for `AlbumCard`, `TrackList`, `TrackRow` and `Glass`; add
the missing ones. If `ChartNoAxesColumn` isn't in the installed lucide version, use `BarChart3`.

- [ ] **Step 12: Tests, lint, look at it, commit**

Run: `cd ../../.. && pnpm exec prettier --write ui/packages/design/src ui/packages/design/gallery && pnpm lint && pnpm --filter @tonearm/design typecheck && pnpm --filter @tonearm/design test`
Expected: all green, and the new tests pass. A dialog's content counts as hidden in jsdom, so
pass `hidden: true` to `getByRole` if a test looks inside one (none here).

Look at the gallery: start `pnpm --filter @tonearm/design dev --port 5199 --strictPort` in the
background. Open `http://localhost:5199/#you` with Playwright at 1440×1000 and at 390×844.
Check:
- hearts appear on row hover and stay when on;
- the three tiles fit a phone width;
- the mixes row scrolls sideways;
- rule rows wrap on a phone.

Stop the server afterwards, and delete `.playwright-mcp/` if it was created.

```bash
git add ui/packages/design
git commit -m "feat(design): hearts, shortcut tiles, ranked lists and the smart playlist editor

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 14: App data layer (`listening.ts`)

**Files:**
- Create: `apps/tonearm-app/src/listening.ts`, `apps/tonearm-app/src/listening.test.ts`
- Modify: `apps/tonearm-app/src/bridge.ts` (the `history` commands; remember queued tracks),
  `apps/tonearm-app/src/useCastPlayer.ts`

**Interfaces:**
- Consumes: the endpoints from Task 8 and the Tauri commands from Task 12.
- Produces:
  - Types: `FavouriteKind`, `FavouriteIds`, `Favourite<T>`, `Play`, `PlaysPage`, `Period`,
    `Stats`, `MixSummary`, `Mix`, `SmartPlaylist`.
  - `makeListeningApi(send: Send)` returns `{ ids, favourites, setFavourite, plays,
    removePlay, clearPlays, stats, mixes, mix, smart, createSmart, updateSmart, deleteSmart,
    preview }`.
  - `FavouriteStore`: `subscribe`, `ids(scope)`, `isOn(kind, id)`, `canChange(id)`,
    `toggle(kind, id)`, `refresh(scope)`, `setOnline(online)`.
  - `FavouriteProvider`, `useFavouriteStore()`, and the hooks `useFavourite(kind, id)` (returns a
    `FavouriteState` or `undefined`) and `useListeningApi(scope)`.
  - `history = { get, setPaused, remember }` in `bridge.ts`.
  - `dayLabel(ms, now)`, `groupByDay(plays, now)`, `timeOfDay(ms)` and `ago(ms, now)` in
    `listening.ts`.

- [ ] **Step 1: Write the failing tests**

`apps/tonearm-app/src/listening.test.ts`:

```ts
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { FavouriteStore, makeListeningApi, groupByDay, dayLabel, ago } = await import("./listening");

const memory = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};

const ids = (tracks: number[]) => ({ tracks, albums: [], artists: [] });

describe("favourites", () => {
  it("change at once and revert when the request fails", async () => {
    let fail = false;
    const send = vi.fn((method: string, path: string) => {
      if (path === "favourites/ids") return Promise.resolve(ids([1]));
      return fail ? Promise.reject(new Error("Can't reach the server")) : Promise.resolve(null);
    });
    const problems: string[] = [];
    const store = new FavouriteStore(
      { server: makeListeningApi(send as never), device: makeListeningApi(vi.fn() as never) },
      memory(),
      "k",
      (m) => problems.push(m),
    );
    await store.refresh("server");
    expect(store.isOn("track", 1)).toBe(true);
    const done = store.toggle("track", 2);
    expect(store.isOn("track", 2)).toBe(true);
    await done;
    expect(send).toHaveBeenCalledWith("PUT", "favourites/track/2", undefined);
    fail = true;
    await store.toggle("track", 1);
    expect(store.isOn("track", 1)).toBe(true);
    expect(problems).toEqual(["Couldn't remove from favourites: Can't reach the server"]);
  });

  it("send device ids to the device and keep a server copy for offline", async () => {
    const device = vi.fn((_m: string, path: string) => Promise.resolve(path === "favourites/ids" ? ids([-4]) : null));
    const storage = memory();
    const online = new FavouriteStore(
      { server: makeListeningApi((() => Promise.resolve(ids([7]))) as never), device: makeListeningApi(device as never) },
      storage,
      "k",
    );
    await online.refresh("server");
    await online.refresh("device");
    await online.toggle("track", -4);
    expect(device).toHaveBeenCalledWith("DELETE", "favourites/track/-4", undefined);

    const offline = new FavouriteStore({ server: null, device: makeListeningApi(device as never) }, storage, "k");
    expect(offline.isOn("track", 7)).toBe(true);
    expect(offline.canChange(7)).toBe(false);
    expect(offline.canChange(-4)).toBe(true);
  });
});

describe("history days", () => {
  const now = new Date(2026, 11, 12, 15, 0).getTime();
  it("name days plainly", () => {
    expect(dayLabel(new Date(2026, 11, 12, 9).getTime(), now)).toBe("Today");
    expect(dayLabel(new Date(2026, 11, 11, 23).getTime(), now)).toBe("Yesterday");
    expect(dayLabel(new Date(2026, 11, 7, 9).getTime(), now)).toBe("Mon 7 Dec");
    expect(dayLabel(new Date(2025, 11, 7, 9).getTime(), now)).toBe("Sun 7 Dec 2025");
  });

  it("group plays newest first", () => {
    const play = (id: string, d: Date) => ({ id, startedAt: d.getTime() }) as never;
    const groups = groupByDay(
      [play("a", new Date(2026, 11, 12, 9)), play("b", new Date(2026, 11, 12, 8)), play("c", new Date(2026, 11, 10, 8))],
      now,
    );
    expect(groups.map((g) => [g.label, g.plays.length])).toEqual([
      ["Today", 2],
      ["Thu 10 Dec", 1],
    ]);
  });

  it("say how long ago", () => {
    expect(ago(now - 30_000, now)).toBe("Just now");
    expect(ago(now - 5 * 60_000, now)).toBe("5 min ago");
    expect(ago(now - 2 * 3_600_000, now)).toBe("2 h ago");
    expect(ago(now - 3 * 86_400_000, now)).toBe("3 days ago");
  });
});
```

- [ ] **Step 2: Run it to make sure it fails**

Run: `cd apps/tonearm-app && pnpm exec vitest run src/listening.test.ts`
Expected: FAIL (cannot resolve `./listening`).

- [ ] **Step 3: Implement `apps/tonearm-app/src/listening.ts`**

```ts
/** Favourites, history, stats and mixes: one API for both libraries, and the favourites store. */
import { createContext, useContext, useMemo, useSyncExternalStore } from "react";
import type { FavouriteState, SmartRules } from "@tonearm/design";
import { deviceSend, errorText, onDevice, server, type Album, type Artist, type Track } from "./bridge";
import type { PlaylistScope, Send } from "./playlists";

export type FavouriteKind = "track" | "album" | "artist";
export interface FavouriteIds {
  tracks: number[];
  albums: number[];
  artists: number[];
}
export interface Favourite<T> {
  addedAt: number;
  item: T;
}
export interface Play {
  id: string;
  trackId: number | null;
  startedAt: number;
  playedMs: number;
  title: string;
  artist: string;
  album: string;
  track: Track | null;
}
export interface PlaysPage {
  plays: Play[];
  next: number | null;
}
export type Period = "week" | "month" | "year" | "all";
export interface Stats {
  period: Period;
  listenedMs: number;
  plays: number;
  artists: { plays: number; artist: Artist }[];
  albums: { plays: number; album: Album }[];
  tracks: { plays: number; track: Track }[];
}
export interface MixSummary {
  id: string;
  kind: "mix" | "smart";
  name: string;
  description: string;
  trackCount: number;
  durationMs: number;
  artworkIds: number[];
}
export interface Mix {
  mix: MixSummary;
  tracks: Track[];
}
export interface SmartPlaylist {
  id: string;
  name: string;
  rules: SmartRules;
  createdAt: number;
  updatedAt: number;
}

const plural: Record<FavouriteKind, keyof FavouriteIds> = { track: "tracks", album: "albums", artist: "artists" };

export function makeListeningApi(send: Send) {
  const smartAt = (id: string) => `smart-playlists/${encodeURIComponent(id)}`;
  return {
    ids: () => send<FavouriteIds>("GET", "favourites/ids"),
    favourites: <T>(kind: FavouriteKind) => send<{ items: Favourite<T>[] }>("GET", `favourites?kind=${kind}`),
    setFavourite: (kind: FavouriteKind, id: number, on: boolean) =>
      send<null>(on ? "PUT" : "DELETE", `favourites/${kind}/${id}`, undefined),
    plays: (before?: number, limit = 100) =>
      send<PlaysPage>("GET", `plays?limit=${limit}${before === undefined ? "" : `&before=${before}`}`),
    removePlay: (id: string) => send<null>("DELETE", `plays/${encodeURIComponent(id)}`),
    clearPlays: () => send<null>("DELETE", "plays"),
    stats: (period: Period) => send<Stats>("GET", `stats?period=${period}`),
    mixes: () => send<MixSummary[]>("GET", "mixes"),
    mix: (id: string) => send<Mix>("GET", `mixes/${encodeURIComponent(id)}`),
    smart: (id: string) => send<SmartPlaylist>("GET", smartAt(id)),
    createSmart: (name: string, rules: SmartRules) => send<SmartPlaylist>("POST", "smart-playlists", { name, rules }),
    updateSmart: (id: string, name: string, rules: SmartRules) => send<SmartPlaylist>("PUT", smartAt(id), { name, rules }),
    deleteSmart: (id: string) => send<null>("DELETE", smartAt(id)),
    preview: (rules: SmartRules) =>
      send<{ trackCount: number; durationMs: number }>("POST", "smart-playlists/preview", { rules }),
  };
}
export type ListeningApi = ReturnType<typeof makeListeningApi>;

const none: FavouriteIds = { tracks: [], albums: [], artists: [] };
const scopeOf = (id: number): PlaylistScope => (onDevice(id) ? "device" : "server");

/**
 * Favourite ids of both libraries. Changes show at once and revert if the request fails.
 * Server ids are also kept on this device, so hearts show offline (and can't be changed).
 */
export class FavouriteStore {
  private sets: Record<PlaylistScope, Record<keyof FavouriteIds, Set<number>>>;
  private listeners = new Set<() => void>();
  private version = 0;

  constructor(
    private apis: { server: ListeningApi | null; device: ListeningApi },
    private storage: Pick<Storage, "getItem" | "setItem"> | null = null,
    private storageKey = "tonearm.favourites",
    private problem: (message: string) => void = () => {},
  ) {
    this.sets = { server: this.toSets(this.saved()), device: this.toSets(none) };
  }

  subscribe = (l: () => void) => {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  };
  /** Changes whenever any favourite changes, for `useSyncExternalStore`. */
  getVersion = () => this.version;

  private emit() {
    this.version += 1;
    for (const l of this.listeners) l();
  }
  private toSets(ids: FavouriteIds) {
    return { tracks: new Set(ids.tracks), albums: new Set(ids.albums), artists: new Set(ids.artists) };
  }
  private saved(): FavouriteIds {
    try {
      const raw = this.storage?.getItem(this.storageKey);
      if (raw) return { ...none, ...(JSON.parse(raw) as Partial<FavouriteIds>) };
    } catch {
      // A broken copy is treated as none.
    }
    return none;
  }
  private save() {
    const s = this.sets.server;
    try {
      this.storage?.setItem(
        this.storageKey,
        JSON.stringify({ tracks: [...s.tracks], albums: [...s.albums], artists: [...s.artists] }),
      );
    } catch {
      // Full storage: hearts still work online.
    }
  }

  ids = (scope: PlaylistScope) => this.sets[scope];
  isOn = (kind: FavouriteKind, id: number) => this.sets[scopeOf(id)][plural[kind]].has(id);
  canChange = (id: number) => scopeOf(id) === "device" || this.apis.server !== null;
  count = (scope: PlaylistScope, kind: FavouriteKind) => this.sets[scope][plural[kind]].size;

  async refresh(scope: PlaylistScope) {
    const api = scope === "server" ? this.apis.server : this.apis.device;
    if (!api) return;
    const ids = await api.ids();
    this.sets = { ...this.sets, [scope]: this.toSets(ids) };
    if (scope === "server") this.save();
    this.emit();
  }

  private set(kind: FavouriteKind, id: number, on: boolean) {
    const scope = scopeOf(id);
    const next = new Set(this.sets[scope][plural[kind]]);
    if (on) next.add(id);
    else next.delete(id);
    this.sets = { ...this.sets, [scope]: { ...this.sets[scope], [plural[kind]]: next } };
    if (scope === "server") this.save();
    this.emit();
  }

  async toggle(kind: FavouriteKind, id: number) {
    const api = scopeOf(id) === "server" ? this.apis.server : this.apis.device;
    if (!api) return;
    const on = !this.isOn(kind, id);
    this.set(kind, id, on);
    try {
      await api.setFavourite(kind, id, on);
    } catch (e) {
      this.set(kind, id, !on);
      this.problem(`Couldn't ${on ? "add to" : "remove from"} favourites: ${errorText(e)}`);
    }
  }
}

const FavouriteContext = createContext<FavouriteStore | null>(null);
export const FavouriteProvider = FavouriteContext.Provider;
export const useFavouriteStore = () => useContext(FavouriteContext);
const noop = () => () => {};

/** The heart for one item, or undefined outside a provider. */
export function useFavourite(kind: FavouriteKind, id: number | undefined): FavouriteState | undefined {
  const store = useFavouriteStore();
  useSyncExternalStore(store?.subscribe ?? noop, () => store?.getVersion() ?? 0);
  if (!store || id === undefined) return undefined;
  const can = store.canChange(id);
  return {
    on: store.isOn(kind, id),
    onToggle: () => void store.toggle(kind, id),
    disabled: !can,
    hint: can ? undefined : "Needs the server",
  };
}

/** The listening API of a library; the server one is null without a connection. */
export function useListeningApi(scope: PlaylistScope, connected: boolean): ListeningApi | null {
  return useMemo(
    () =>
      scope === "device"
        ? makeListeningApi(deviceSend as Send)
        : connected
          ? makeListeningApi(server.send as Send)
          : null,
    [scope, connected],
  );
}

const DAY = 86_400_000;
const startOfDay = (ms: number) => {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};

/** "Today", "Yesterday", "Mon 7 Dec", or "Sun 7 Dec 2025" in another year. */
export function dayLabel(ms: number, now = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / DAY);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  const d = new Date(ms);
  const label = d.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" }).replace(",", "");
  return d.getFullYear() === new Date(now).getFullYear() ? label : `${label} ${d.getFullYear()}`;
}

export function groupByDay(plays: Play[], now = Date.now()): { label: string; plays: Play[] }[] {
  const groups: { day: number; label: string; plays: Play[] }[] = [];
  for (const p of plays) {
    const day = startOfDay(p.startedAt);
    const last = groups[groups.length - 1];
    if (last?.day === day) last.plays.push(p);
    else groups.push({ day, label: dayLabel(p.startedAt, now), plays: [p] });
  }
  return groups.map(({ label, plays: list }) => ({ label, plays: list }));
}

export const timeOfDay = (ms: number) =>
  new Date(ms).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

/** "Just now", "5 min ago", "2 h ago", "3 days ago". */
export function ago(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "Just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(hours / 24);
  return days === 1 ? "1 day ago" : `${days} days ago`;
}
```

`toLocaleDateString("en-GB", …)` gives "Mon 7 Dec", the format the spec asks for. The other
dates in the app use English too, so this matches. If the test runner's ICU puts a comma after
the weekday, the `.replace(",", "")` removes it.

- [ ] **Step 4: Remember queued tracks and expose the history commands**

In `bridge.ts`, below `queueTracks`:

```ts
/** Plays of this device's queue are recorded by the app; it needs each track's text and length. */
export const history = {
  get: () => invoke<{ paused: boolean } | null>("history_get"),
  setPaused: (paused: boolean) => invoke<undefined>("history_set_paused", { paused }),
  remember: (tracks: Track[]) =>
    invoke<undefined>("history_remember", {
      tracks: tracks.map((t) => ({
        id: t.id,
        title: t.title,
        artist: t.artist.name,
        album: t.album.name,
        durationMs: Math.max(0, Math.round(t.durationMs)),
      })),
    }).catch(() => undefined),
};
```

In `player.load` and `player.insert`, call `void history.remember(tracks);` before the `invoke`.
Turn both arrow bodies into blocks:

```ts
  load: (tracks: Track[], start: number, opts: { play?: boolean; positionMs?: number; withMetadata?: boolean } = {}) => {
    void history.remember(tracks);
    return invoke<undefined>("player_load", {
      queue: queueTracks(tracks, opts.withMetadata ?? false),
      start,
      play: opts.play ?? true,
      positionMs: Math.round(opts.positionMs ?? 0),
    });
  },
  insert: (tracks: Track[], at: number, withMetadata = false) => {
    void history.remember(tracks);
    return invoke<undefined>("player_insert", { queue: queueTracks(tracks, withMetadata), at });
  },
```

In `useCastPlayer.ts`, inside `remember(tracks)`, add `void history.remember(tracks);` and import
`history` from `./bridge`.

Existing tests that assert `invoke` calls by index may now see an extra `history_remember` call.
Run `pnpm --filter tonearm-app test` and adjust those assertions to find the call by name.

- [ ] **Step 5: Run the tests**

Run: `pnpm exec vitest run src/listening.test.ts && pnpm --filter tonearm-app test`
Expected: all pass. Use the app package's real name (`grep '"name"' apps/tonearm-app/package.json`).

- [ ] **Step 6: Commit**

```bash
git add apps/tonearm-app/src
git commit -m "feat(app): favourites store, listening API and history commands

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---
### Task 15: App screens: the You tab, pages, hearts and Pause history

**Files:**
- Create: `apps/tonearm-app/src/You.tsx`, `apps/tonearm-app/src/youUi.test.tsx`
- Modify: `apps/tonearm-app/src/listening.ts` (`favouriteOf`), `screens.tsx` (hearts in track
  rows and headers), `ItemMenu.tsx` (favourite item), `TonearmApp.tsx` (screens, tab bar, sidebar,
  provider, player hearts), `SoundSettings.tsx` (Pause history), `app.css`

**Interfaces:**
- Consumes: Task 13's components and the `rules` helpers; Task 14's API, store, hooks and
  `history`; `PlaylistsScreen` and `usePlaylistStore` from `Playlists.tsx`.
- Produces: the Screen kinds `you`, `favourites`, `history`, `stats`, `mixes` and
  `mix` (`{ id: string; scope: PlaylistScope }`), plus the components `YouScreen`,
  `FavouritesScreen`, `HistoryScreen`, `StatsScreen`, `MixesScreen`, `MixScreen` and
  `SmartEditor`.

- [ ] **Step 1: Write the failing UI tests**

`apps/tonearm-app/src/youUi.test.tsx`:

```tsx
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { Track } from "./bridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { makeListeningApi } = await import("./listening");
const { HistoryScreen, StatsScreen, MixScreen, SmartEditor } = await import("./You");

afterEach(cleanup);

const ref = { id: 1, name: "Kito & Rhee" };
const track = (id: number) =>
  ({ id, title: `Track ${id}`, artist: ref, album: ref, albumArtist: ref, durationMs: 60_000, artworkId: null,
     format: { codec: "flac", sampleRate: 44_100, bitDepth: 16, lossless: true } }) as Track;
const flush = () => act(() => new Promise((r) => setTimeout(r, 0)));

describe("History", () => {
  it("groups by day, plays a row, removes and clears", async () => {
    const today = new Date();
    today.setHours(9, 30, 0, 0);
    const plays = [
      { id: "p1", trackId: 3, startedAt: today.getTime(), playedMs: 1, title: "Track 3", artist: "A", album: "B", track: track(3) },
      { id: "p2", trackId: null, startedAt: today.getTime() - 86_400_000, playedMs: 1, title: "Gone", artist: "A", album: "B", track: null },
    ];
    const send = vi.fn((method: string, path: string) =>
      Promise.resolve(method === "GET" && path.startsWith("plays") ? { plays, next: null } : null),
    );
    const onPlay = vi.fn();
    render(<HistoryScreen api={makeListeningApi(send as never)} paused={false} onResume={() => {}} onPlay={onPlay} />);
    await flush();
    expect(screen.getByRole("heading", { name: "Today" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Yesterday" })).toBeTruthy();
    expect(screen.getByText("Not in the library")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /^Track 3/ }));
    expect(onPlay).toHaveBeenCalledWith([track(3)], 0);
    fireEvent.click(screen.getByRole("button", { name: "Remove Track 3 from history" }));
    await flush();
    expect(send).toHaveBeenCalledWith("DELETE", "plays/p1", undefined);
    expect(screen.queryByRole("button", { name: /^Track 3/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Clear history…" }));
    expect(screen.getByText("Clear all listening history? Play counts, stats and mixes start again.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Clear history" }));
    await flush();
    expect(send).toHaveBeenCalledWith("DELETE", "plays", undefined);
    expect(screen.getByText("No plays yet. What you play shows up here.")).toBeTruthy();
  });

  it("says when history is paused", async () => {
    const resume = vi.fn();
    const send = vi.fn(() => Promise.resolve({ plays: [], next: null }));
    render(<HistoryScreen api={makeListeningApi(send as never)} paused onResume={resume} onPlay={() => {}} />);
    await flush();
    expect(screen.getByText("History is paused on this device")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(resume).toHaveBeenCalled();
  });
});

describe("Stats", () => {
  it("switches period and shows totals and top lists", async () => {
    const send = vi.fn((_m: string, path: string) =>
      Promise.resolve({
        period: path.endsWith("month") ? "month" : "week",
        listenedMs: 54_120_000,
        plays: 12,
        artists: [{ plays: 8, artist: { id: 1, name: "Kito & Rhee" } }],
        albums: [],
        tracks: [{ plays: 5, track: track(3) }],
      }),
    );
    render(<StatsScreen api={makeListeningApi(send as never)} onPlay={() => {}} onArtist={() => {}} onAlbum={() => {}} />);
    await flush();
    expect(send).toHaveBeenCalledWith("GET", "stats?period=week", undefined);
    expect(screen.getByText("15 h 2 min")).toBeTruthy();
    expect(within(screen.getByRole("list", { name: "Top artists" })).getByText("8 plays")).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "Month" }));
    await flush();
    expect(send).toHaveBeenCalledWith("GET", "stats?period=month", undefined);
  });
});

describe("Mix page", () => {
  it("plays, shuffles and saves as a playlist", async () => {
    const send = vi.fn(() =>
      Promise.resolve({
        mix: { id: "on-repeat", kind: "mix", name: "On repeat", description: "Your most played in the last 30 days",
               trackCount: 2, durationMs: 120_000, artworkIds: [] },
        tracks: [track(1), track(2)],
      }),
    );
    const onPlay = vi.fn();
    const onSave = vi.fn(() => Promise.resolve());
    render(<MixScreen api={makeListeningApi(send as never)} id="on-repeat" onPlay={onPlay} onSave={onSave} onEdit={() => {}} onDelete={() => {}} />);
    await flush();
    expect(screen.getByRole("heading", { name: "On repeat" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(onPlay).toHaveBeenCalledWith([track(1), track(2)], 0);
    fireEvent.click(screen.getByRole("button", { name: "Save as playlist" }));
    expect(onSave).toHaveBeenCalledWith("On repeat", [track(1), track(2)]);
    expect(screen.queryByRole("button", { name: "Edit rules…" })).toBeNull();
  });
});

describe("Smart playlist editor", () => {
  it("checks the name, previews and saves", async () => {
    vi.useFakeTimers();
    const send = vi.fn((method: string, path: string, body?: unknown) =>
      Promise.resolve(
        path === "smart-playlists/preview"
          ? { trackCount: 214, durationMs: 54_120_000 }
          : { id: "s1", name: (body as { name: string }).name, rules: (body as { rules: unknown }).rules, createdAt: 1, updatedAt: 1 },
      ),
    );
    const saved = vi.fn();
    render(<SmartEditor api={makeListeningApi(send as never)} editing={null} codecs={["flac"]} sampleRates={[44_100]} onClose={() => {}} onSaved={saved} />);
    const save = screen.getByRole("button", { name: "Save", hidden: true });
    expect(save).toHaveProperty("disabled", true);
    fireEvent.change(screen.getByRole("textbox", { name: "Value for rule 1", hidden: true }), { target: { value: "jazz" } });
    await act(() => vi.advanceTimersByTimeAsync(400));
    expect(send).toHaveBeenCalledWith("POST", "smart-playlists/preview", expect.anything());
    expect(screen.getByText("214 tracks · 15 h 2 min")).toBeTruthy();
    fireEvent.click(save);
    expect(screen.getByText("Enter a name for this smart playlist.")).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Name", hidden: true }), { target: { value: "Jazz" } });
    fireEvent.click(save);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(send).toHaveBeenCalledWith("POST", "smart-playlists", expect.objectContaining({ name: "Jazz" }));
    expect(saved).toHaveBeenCalledWith(expect.objectContaining({ id: "s1" }));
    vi.useRealTimers();
  });
});
```

The editor's Save stays enabled when only the name is missing, so pressing it can show the name
message. It's disabled while any rule has a problem. The first assertion checks that the empty
title rule disables Save.

- [ ] **Step 2: Run it to make sure it fails**

Run: `cd apps/tonearm-app && pnpm exec vitest run src/youUi.test.tsx`
Expected: FAIL (cannot resolve `./You`).

- [ ] **Step 3: Add `favouriteOf` to `listening.ts`**

```ts
/** The heart of one item, for code that renders many rows (call `useFavourites()` once above). */
export function favouriteOf(store: FavouriteStore | null, kind: FavouriteKind, id: number): FavouriteState | undefined {
  if (!store) return undefined;
  const can = store.canChange(id);
  return {
    on: store.isOn(kind, id),
    onToggle: () => void store.toggle(kind, id),
    disabled: !can,
    hint: can ? undefined : "Needs the server",
  };
}

/** The store, re-rendering when any favourite changes. */
export function useFavourites(): FavouriteStore | null {
  const store = useFavouriteStore();
  useSyncExternalStore(store?.subscribe ?? noop, () => store?.getVersion() ?? 0);
  return store;
}
```

Change `useFavourite` to use them:
`const store = useFavourites(); return id === undefined ? undefined : favouriteOf(store, kind, id);`

- [ ] **Step 4: Write `apps/tonearm-app/src/You.tsx`**

```tsx
/** The You tab and its pages: favourites, history, stats, mixes and smart playlists. */
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { ChartNoAxesColumn, Heart, History as HistoryIcon, Pencil, Play, Plus, Shuffle, Trash2 } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  Dialog,
  EmptyState,
  IconButton,
  RankedList,
  ScrollRow,
  Segmented,
  ShortcutRow,
  ShortcutTile,
  SmartRuleEditor,
  TrackList,
  TrackRow,
  emptyRules,
  listeningLength,
  ruleError,
  rulesError,
  trackCount,
  type MatchCount,
  type SmartRules,
} from "@tonearm/design";
import { artUrl, errorText, formatBadge, type Album, type Artist, type Track } from "./bridge";
import {
  ago,
  favouriteOf,
  groupByDay,
  timeOfDay,
  useFavourites,
  type FavouriteKind,
  type ListeningApi,
  type Mix,
  type MixSummary,
  type Period,
  type Play as PlayRecord,
  type SmartPlaylist,
  type Stats,
} from "./listening";
import { Head, Problem } from "./screens";
import { shuffled, useItemMenu } from "./ItemMenu";

type PlayTracks = (tracks: Track[], start: number) => void;

/** Loads once per key; `reload` runs it again. */
function useLoad<T>(load: (() => Promise<T>) | null, key: unknown[]) {
  const [state, setState] = useState<{ data: T | null; error: string | null }>({ data: null, error: null });
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!load) return;
    let live = true;
    load().then(
      (data) => live && setState({ data, error: null }),
      (e: unknown) => live && setState((s) => ({ data: s.data, error: errorText(e) })),
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...key, tick]);
  return { ...state, set: (data: T) => setState({ data, error: null }), reload: () => setTick((t) => t + 1) };
}

const playsText = (n: number) => (n === 1 ? "1 play" : `${n.toLocaleString("en")} plays`);

// You tab (phones) ------------------------------------------------------------

export function YouScreen({
  title,
  picker,
  api,
  favouriteCount,
  onFavourites,
  onHistory,
  onStats,
  onMix,
  onNewSmart,
  playlists,
}: {
  /** The user's name and server, or "This device". */
  title: string;
  picker: ReactNode;
  /** Null offline for server music: mixes are shown dimmed. */
  api: ListeningApi | null;
  favouriteCount: number;
  onFavourites: () => void;
  onHistory: () => void;
  onStats: () => void;
  onMix: (m: MixSummary) => void;
  onNewSmart: () => void;
  /** The playlist grid with New playlist. */
  playlists: ReactNode;
}) {
  const last = useLoad(api && (() => api.plays(undefined, 1)), [api]);
  const week = useLoad(api && (() => api.stats("week")), [api]);
  const lastPlay = last.data?.plays[0];
  return (
    <div className="app-you">
      <Head title={title}>{picker}</Head>
      <ShortcutRow label="Your music">
        <ShortcutTile icon={<Heart size={20} />} title="Favourites" meta={trackCount(favouriteCount)} onOpen={onFavourites} />
        <ShortcutTile icon={<HistoryIcon size={20} />} title="History" meta={lastPlay ? ago(lastPlay.startedAt) : undefined} onOpen={onHistory} />
        <ShortcutTile
          icon={<ChartNoAxesColumn size={20} />}
          title="Stats"
          meta={week.data ? `${listeningLength(week.data.listenedMs)} this week` : undefined}
          onOpen={onStats}
        />
      </ShortcutRow>
      <section aria-labelledby="you-mixes" className="app-you__section">
        <h2 id="you-mixes" className="ta-title">
          Mixes
        </h2>
        <MixRow api={api} onOpen={onMix} onNew={onNewSmart} />
      </section>
      <section aria-label="Playlists" className="app-you__section">
        {playlists}
      </section>
    </div>
  );
}

function MixCard({ mix, onOpen }: { mix: MixSummary; onOpen: () => void }) {
  return (
    <AlbumCard
      title={mix.name}
      artist={trackCount(mix.trackCount)}
      artUrl={artUrl(mix.artworkIds[0], 384)}
      badge={mix.kind === "smart" ? "Smart" : "Mix"}
      onOpen={onOpen}
    />
  );
}

function MixRow({ api, onOpen, onNew }: { api: ListeningApi | null; onOpen: (m: MixSummary) => void; onNew: () => void }) {
  const mixes = useLoad(api && (() => api.mixes()), [api]);
  if (!api) return <p className="ta-secondary">Needs the server</p>;
  if (mixes.error) return <Problem message={mixes.error} />;
  return (
    <ScrollRow label="Mixes">
      {(mixes.data ?? []).map((m) => (
        <MixCard key={m.id} mix={m} onOpen={() => onOpen(m)} />
      ))}
      <Button variant="ghost" icon={<Plus size={16} />} onClick={onNew}>
        New smart playlist
      </Button>
    </ScrollRow>
  );
}

/** Desktop: every mix and smart playlist. */
export function MixesScreen({
  api,
  picker,
  onOpen,
  onNewSmart,
}: {
  api: ListeningApi | null;
  picker: ReactNode;
  onOpen: (m: MixSummary) => void;
  onNewSmart: () => void;
}) {
  const mixes = useLoad(api && (() => api.mixes()), [api]);
  return (
    <>
      <Head title="Mixes">
        {picker}
        <Button icon={<Plus size={16} />} onClick={onNewSmart} disabled={!api}>
          New smart playlist
        </Button>
      </Head>
      {!api ? (
        <p className="ta-secondary">Needs the server</p>
      ) : mixes.error ? (
        <Problem message={mixes.error} />
      ) : mixes.data?.length === 0 ? (
        <EmptyState title="No mixes yet" description="Play some music, add favourites or make a smart playlist." />
      ) : (
        <AlbumGrid label="Mixes">
          {(mixes.data ?? []).map((m) => (
            <MixCard key={m.id} mix={m} onOpen={() => onOpen(m)} />
          ))}
        </AlbumGrid>
      )}
    </>
  );
}

// Favourites ------------------------------------------------------------------

const EMPTY: Record<FavouriteKind, string> = {
  track: "No favourite tracks yet. Select the heart on a track to add it.",
  album: "No favourite albums yet. Select the heart on an album to add it.",
  artist: "No favourite artists yet. Select the heart on an artist to add it.",
};

export function FavouritesScreen({
  api,
  picker,
  onPlay,
  onAlbum,
  onArtist,
}: {
  api: ListeningApi | null;
  picker: ReactNode;
  onPlay: PlayTracks;
  onAlbum: (a: Album) => void;
  onArtist: (a: Artist) => void;
}) {
  const [kind, setKind] = useState<FavouriteKind>("track");
  const store = useFavourites();
  const menu = useItemMenu();
  const items = useLoad(api && (() => api.favourites<Track | Album | Artist>(kind)), [api, kind, store?.getVersion()]);
  const list = (items.data?.items ?? []).map((f) => f.item);
  return (
    <>
      <Head title="Favourites">{picker}</Head>
      <Segmented
        label="Favourites"
        options={[
          { value: "track", label: "Tracks" },
          { value: "album", label: "Albums" },
          { value: "artist", label: "Artists" },
        ]}
        value={kind}
        onChange={setKind}
      />
      {items.error && <Problem message={items.error} />}
      {items.data && list.length === 0 ? (
        <p className="ta-secondary">{EMPTY[kind]}</p>
      ) : kind === "track" ? (
        <>
          <div className="app-actions">
            <Button variant="primary" icon={<Play size={16} />} onClick={() => onPlay(list as Track[], 0)}>
              Play
            </Button>
            <Button icon={<Shuffle size={16} />} onClick={() => onPlay(shuffled(list as Track[]), 0)}>
              Shuffle
            </Button>
          </div>
          <TrackList label="Favourite tracks">
            {(list as Track[]).map((t, i, all) => (
              <TrackRow
                key={t.id}
                title={t.title}
                artist={t.artist.name}
                durationSec={t.durationMs / 1000}
                format={formatBadge(t.format)}
                favourite={favouriteOf(store, "track", t.id)}
                onPlay={() => onPlay(all as Track[], i)}
                onMenu={menu ? (at) => menu.open({ kind: "track", track: t, list: all as Track[], index: i }, at) : undefined}
              />
            ))}
          </TrackList>
        </>
      ) : kind === "album" ? (
        <AlbumGrid label="Favourite albums">
          {(list as Album[]).map((a) => (
            <AlbumCard key={a.id} title={a.title} artist={a.artist.name} artUrl={artUrl(a.artwork?.id, 384)} onOpen={() => onAlbum(a)}
              onMenu={menu ? (at) => menu.open({ kind: "album", album: a }, at) : undefined} />
          ))}
        </AlbumGrid>
      ) : (
        <AlbumGrid label="Favourite artists">
          {(list as Artist[]).map((a) => (
            <AlbumCard key={a.id} title={a.name} artist="" artUrl={artUrl(a.artworkId, 384)} onOpen={() => onArtist(a)}
              onMenu={menu ? (at) => menu.open({ kind: "artist", artist: a }, at) : undefined} />
          ))}
        </AlbumGrid>
      )}
    </>
  );
}

// History ---------------------------------------------------------------------

export function HistoryScreen({
  api,
  paused,
  onResume,
  onPlay,
}: {
  api: ListeningApi | null;
  paused: boolean;
  onResume: () => void;
  onPlay: PlayTracks;
}) {
  const [plays, setPlays] = useState<PlayRecord[]>([]);
  const [next, setNext] = useState<number | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const loading = useRef(false);
  const more = (before?: number) => {
    if (!api || loading.current) return;
    loading.current = true;
    api.plays(before).then(
      (page) => {
        setPlays((p) => (before === undefined ? page.plays : [...p, ...page.plays]));
        setNext(page.next);
        loading.current = false;
      },
      (e: unknown) => {
        setError(errorText(e));
        loading.current = false;
      },
    );
  };
  useEffect(() => more(), [api]); // eslint-disable-line react-hooks/exhaustive-deps
  const remove = (p: PlayRecord) =>
    api?.removePlay(p.id).then(
      () => setPlays((all) => all.filter((x) => x.id !== p.id)),
      (e: unknown) => setError(errorText(e)),
    );
  const clear = () => {
    setConfirm(false);
    api?.clearPlays().then(
      () => {
        setPlays([]);
        setNext(null);
      },
      (e: unknown) => setError(errorText(e)),
    );
  };
  return (
    <>
      <Head title="History">
        <Button variant="ghost" icon={<Trash2 size={16} />} disabled={!api || plays.length === 0} onClick={() => setConfirm(true)}>
          Clear history…
        </Button>
      </Head>
      {paused && (
        <p className="app-you__paused">
          History is paused on this device{" "}
          <Button variant="ghost" onClick={onResume}>
            Resume
          </Button>
        </p>
      )}
      {error && <Problem message={error} />}
      {next !== undefined && plays.length === 0 && <p className="ta-secondary">No plays yet. What you play shows up here.</p>}
      {groupByDay(plays).map((g) => (
        <section key={g.label} className="app-you__day" aria-label={g.label}>
          <h2 className="ta-title">{g.label}</h2>
          <TrackList label={`Played ${g.label}`}>
            {g.plays.map((p) => (
              <TrackRow
                key={p.id}
                title={p.track?.title ?? p.title}
                artist={p.track ? `${p.track.artist.name} · ${timeOfDay(p.startedAt)}` : `Not in the library · ${timeOfDay(p.startedAt)}`}
                durationSec={(p.track?.durationMs ?? 0) / 1000}
                onPlay={p.track ? () => onPlay([p.track as Track], 0) : undefined}
                trailing={
                  <IconButton size="sm" label={`Remove ${p.track?.title ?? p.title} from history`} icon={<Trash2 size={16} />}
                    onClick={() => void remove(p)} />
                }
              />
            ))}
          </TrackList>
        </section>
      ))}
      {next != null && (
        <Button variant="ghost" onClick={() => more(next)}>
          Show older plays
        </Button>
      )}
      <Dialog
        open={confirm}
        onClose={() => setConfirm(false)}
        title="Clear history?"
        actions={
          <>
            <Button onClick={() => setConfirm(false)}>Keep history</Button>
            <Button variant="danger" onClick={clear}>
              Clear history
            </Button>
          </>
        }
      >
        <p>Clear all listening history? Play counts, stats and mixes start again.</p>
      </Dialog>
    </>
  );
}

// Stats -----------------------------------------------------------------------

const PERIODS: { value: Period; label: string }[] = [
  { value: "week", label: "Week" },
  { value: "month", label: "Month" },
  { value: "year", label: "Year" },
  { value: "all", label: "All time" },
];

export function StatsScreen({
  api,
  onPlay,
  onArtist,
  onAlbum,
}: {
  api: ListeningApi | null;
  onPlay: PlayTracks;
  onArtist: (a: Artist) => void;
  onAlbum: (a: Album) => void;
}) {
  const [period, setPeriod] = useState<Period>("week");
  const stats = useLoad<Stats>(api && (() => api.stats(period)), [api, period]);
  const s = stats.data;
  return (
    <>
      <Head title="Stats" />
      <Segmented label="Period" options={PERIODS} value={period} onChange={setPeriod} />
      {stats.error && <Problem message={stats.error} />}
      {s && (
        <>
          <dl className="app-you__totals">
            <div>
              <dt className="ta-label">Listening time</dt>
              <dd className="ta-headline">{listeningLength(s.listenedMs)}</dd>
            </div>
            <div>
              <dt className="ta-label">Plays</dt>
              <dd className="ta-headline">{s.plays.toLocaleString("en")}</dd>
            </div>
          </dl>
          <div className="app-you__tops">
            <section aria-labelledby="top-artists">
              <h2 id="top-artists" className="ta-title">Top artists</h2>
              <RankedList label="Top artists" items={s.artists.map((r) => ({
                key: `${r.artist.id}`, title: r.artist.name, count: playsText(r.plays), onOpen: () => onArtist(r.artist) }))} />
            </section>
            <section aria-labelledby="top-albums">
              <h2 id="top-albums" className="ta-title">Top albums</h2>
              <RankedList label="Top albums" items={s.albums.map((r) => ({
                key: `${r.album.id}`, title: r.album.title, subtitle: r.album.artist.name, count: playsText(r.plays), onOpen: () => onAlbum(r.album) }))} />
            </section>
            <section aria-labelledby="top-tracks">
              <h2 id="top-tracks" className="ta-title">Top tracks</h2>
              <RankedList label="Top tracks" items={s.tracks.map((r) => ({
                key: `${r.track.id}`, title: r.track.title, subtitle: r.track.artist.name, count: playsText(r.plays), onOpen: () => onPlay([r.track], 0) }))} />
            </section>
          </div>
        </>
      )}
    </>
  );
}

// Mix page --------------------------------------------------------------------

export function MixScreen({
  api,
  id,
  onPlay,
  onSave,
  onEdit,
  onDelete,
}: {
  api: ListeningApi | null;
  id: string;
  onPlay: PlayTracks;
  /** Opens the name dialog with this suggestion (the page adds today's date). */
  onSave: (name: string, tracks: Track[]) => Promise<void> | void;
  onEdit: (smartId: string) => void;
  onDelete: (smartId: string, name: string) => void;
}) {
  const mix = useLoad<Mix>(api && (() => api.mix(id)), [api, id]);
  const store = useFavourites();
  const menu = useItemMenu();
  if (!api) return <p className="ta-secondary">Needs the server</p>;
  if (mix.error) return <Problem message={mix.error} />;
  if (!mix.data) return null;
  const { mix: m, tracks } = mix.data;
  const smartId = m.kind === "smart" ? m.id.replace(/^smart-/, "") : null;
  return (
    <>
      <Head label={m.kind === "smart" ? "Smart playlist" : "Mix"} title={m.name}>
        <p className="ta-secondary">
          {m.description} · {trackCount(m.trackCount)} · {listeningLength(m.durationMs)}
        </p>
      </Head>
      <div className="app-actions">
        <Button variant="primary" icon={<Play size={16} />} disabled={!tracks.length} onClick={() => onPlay(tracks, 0)}>
          Play
        </Button>
        <Button icon={<Shuffle size={16} />} disabled={!tracks.length} onClick={() => onPlay(shuffled(tracks), 0)}>
          Shuffle
        </Button>
        <Button disabled={!tracks.length} onClick={() => void onSave(m.name, tracks)}>
          Save as playlist
        </Button>
        {smartId && (
          <>
            <Button variant="ghost" icon={<Pencil size={16} />} onClick={() => onEdit(smartId)}>
              Edit rules…
            </Button>
            <Button variant="ghost" icon={<Trash2 size={16} />} onClick={() => onDelete(smartId, m.name)}>
              Delete smart playlist…
            </Button>
          </>
        )}
      </div>
      <TrackList label={m.name}>
        {tracks.map((t, i) => (
          <TrackRow
            key={`${t.id}-${i}`}
            title={t.title}
            artist={t.artist.name}
            durationSec={t.durationMs / 1000}
            format={formatBadge(t.format)}
            favourite={favouriteOf(store, "track", t.id)}
            onPlay={() => onPlay(tracks, i)}
            onMenu={menu ? (at) => menu.open({ kind: "track", track: t, list: tracks, index: i }, at) : undefined}
          />
        ))}
      </TrackList>
    </>
  );
}

// Smart playlist editor -------------------------------------------------------

export function SmartEditor({
  api,
  editing,
  codecs,
  sampleRates,
  onClose,
  onSaved,
}: {
  api: ListeningApi;
  /** Null for a new one. */
  editing: SmartPlaylist | null;
  codecs: string[];
  sampleRates: number[];
  onClose: () => void;
  onSaved: (s: SmartPlaylist) => void;
}) {
  const [name, setName] = useState(editing?.name ?? "");
  const [nameError, setNameError] = useState<string | null>(null);
  const [rules, setRules] = useState<SmartRules>(editing?.rules ?? emptyRules());
  const [count, setCount] = useState<MatchCount | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const invalid = rulesError(rules) !== null || rules.rules.some((r) => ruleError(r) !== null);
  useEffect(() => {
    setCount(null);
    if (invalid) return;
    let live = true;
    const t = setTimeout(() => {
      api.preview(rules).then(
        (c) => live && setCount(c),
        () => {},
      );
    }, 300);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [api, rules, invalid]);
  const submit = (e?: FormEvent) => {
    e?.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return setNameError("Enter a name for this smart playlist.");
    setSaving(true);
    (editing ? api.updateSmart(editing.id, trimmed, rules) : api.createSmart(trimmed, rules)).then(onSaved, (err: unknown) => {
      setSaving(false);
      setError(errorText(err));
    });
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={editing ? "Edit smart playlist" : "New smart playlist"}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" form="app-smart-form" disabled={saving || invalid}>
            Save
          </Button>
        </>
      }
    >
      <form id="app-smart-form" onSubmit={submit}>
        <SmartRuleEditor
          name={name}
          onName={(n) => {
            setName(n);
            setNameError(null);
          }}
          nameError={nameError}
          rules={rules}
          onRules={setRules}
          codecs={codecs}
          sampleRates={sampleRates}
          count={count}
        />
        {error && <Problem message={error} />}
      </form>
    </Dialog>
  );
}
```

Checks while writing it:
- The test clicks Save with `fireEvent.click`. jsdom submits the form through `form="app-smart-form"`
  only if it supports the `form` attribute. If the click doesn't submit, give the Save button
  `onClick={() => submit()}` and `type="button"`.
- `Dialog` must support a phone sheet. Use the same component `NameDialog` uses in
  `Playlists.tsx`; it already becomes a sheet on narrow screens.
- `Button` needs a `danger` variant. If it doesn't have one, use the variant the playlist delete
  dialog uses.
- Check how `EmptyState` takes its props and how `Artist` names its artwork
  (`grep -n "interface Artist" -A8 bridge.ts`).
- If a track row prop rejects `undefined` under `exactOptionalPropertyTypes`, spread it
  conditionally.

- [ ] **Step 5: Run the UI tests**

Run: `pnpm exec vitest run src/youUi.test.tsx`
Expected: 5 passed.

- [ ] **Step 6: Hearts in rows, headers and the menu**

In `screens.tsx`:
- Export `trackRows`. Add a last parameter `favourites: FavouriteStore | null = null` and pass
  `favourite={favouriteOf(favourites, "track", t.id)}` to `TrackRow`.
- In each component that calls `trackRows`, call `const favourites = useFavourites();` and pass
  it.
- In the album page header (next to its Play/Shuffle buttons), add the heart:

```tsx
{favouriteOf(favourites, "album", album.id) && <FavouriteButton {...favouriteOf(favourites, "album", album.id)!} />}
```

  Write it as `const albumHeart = favouriteOf(favourites, "album", album.id);` then
  `{albumHeart && <FavouriteButton {...albumHeart} />}` to avoid the non-null assertion the
  linter rejects. Do the same in the artist page header with `"artist"`.

In `ItemMenu.tsx`:
- Add `toggleFavourite?: (kind: FavouriteKind, id: number) => void;` and
  `isFavourite?: (kind: FavouriteKind, id: number) => boolean | null;` to `MenuHandlers`. `null`
  means it can't be changed now.
- In `menuActions`, for `track`, `album` and `artist` items, add to the group with Add to
  playlist:

```tsx
const fav =
  item.kind === "track"
    ? (["track", item.track.id] as const)
    : item.kind === "album"
      ? (["album", item.album.id] as const)
      : item.kind === "artist"
        ? (["artist", item.artist.id] as const)
        : null;
const favOn = fav && h.isFavourite ? h.isFavourite(...fav) : undefined;
const favAction: MenuAction[] =
  fav && favOn !== undefined && h.toggleFavourite
    ? [
        {
          label: favOn ? "Remove from favourites" : "Add to favourites",
          icon: <Heart size={16} />,
          disabled: favOn === null,
          hint: favOn === null ? "Needs the server" : undefined,
          onSelect: () => h.toggleFavourite?.(...fav),
        },
      ]
    : [];
```

  Check `MenuAction`'s fields (`grep -n "interface MenuAction" -A10 ItemMenu.tsx`). If it has no
  `disabled`/`hint`, leave the action out when `favOn === null`, as for offline playlist edits.
  Add a test to `itemMenu.test.tsx`: a track menu with `isFavourite: () => false` shows "Add to
  favourites" and calls `toggleFavourite("track", id)`.

- [ ] **Step 7: Wire the screens into `TonearmApp.tsx`**

1. Provider: next to the `playlists` store (around line 1365), add:

```tsx
  const [favourites] = useState(
    () =>
      new FavouriteStore(
        { server: info ? makeListeningApi(viaServerSend) : null, device: makeListeningApi(deviceSend) },
        typeof localStorage === "undefined" ? null : localStorage,
        `tonearm.favourites.${info ? JSON.stringify([info.url, info.username]) : "device"}`,
        (message) => notices.show({ id: "favourite", message, tone: "problem" }),
      ),
  );
  useEffect(() => {
    void favourites.refresh("device").catch(() => undefined);
    if (info) void favourites.refresh("server").catch(() => undefined);
  }, [favourites, info]);
```

   Move the `viaServer` sender out of the playlist `useState` initialiser into a shared
   `const [viaServerSend] = useState<Send>(() => …)` so both stores use it. Wrap the tree in
   `<FavouriteProvider value={favourites}>` next to `<PlaylistProvider …>`.

2. Screen union: add

```ts
  | { kind: "you" }
  | { kind: "favourites" }
  | { kind: "history" }
  | { kind: "stats" }
  | { kind: "mixes" }
  | { kind: "mix"; id: string; scope: PlaylistScope }
```

3. In the component with `stack`, add the API, Pause state and the editor:

```tsx
  const listening = useListeningApi(playlistScope, Boolean(info) && status !== "offline");
  const [historyPaused, setHistoryPaused] = useState(false);
  useEffect(() => {
    void history.get().then((h) => setHistoryPaused(h?.paused ?? false));
  }, []);
  const resumeHistory = () => void history.setPaused(false).then(() => setHistoryPaused(false));
  const [smartEditing, setSmartEditing] = useState<SmartPlaylist | null | undefined>(undefined);
  const [smartDeleting, setSmartDeleting] = useState<{ id: string; name: string } | null>(null);
  const favourites = useFavourites();
  const playlistsStore = usePlaylistStore();
  const saveMix = (name: string, tracks: Track[]) => {
    const date = new Date().toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
    return playlistsStore?.create(playlistScope, `${name} ${date}`, "", tracks).then(
      (p) => notices?.show({ id: "playlist", message: `Made ${p.name} with ${trackCount(tracks.length)}` }),
      (e: unknown) => notices?.show({ id: "playlist", message: `Couldn't save the mix: ${errorText(e)}`, tone: "problem" }),
    );
  };
```

   The spec asks Save as playlist to ask for a name. If `usePlaylistActions()` exposes a
   "new playlist with these tracks" dialog (it does, for Add to playlist → New playlist), call
   that with the tracks and suggested name instead of `create` directly. Check its API with
   `grep -n "ActionsContext\|newPlaylist\|create" Playlists.tsx | head`. Adding an optional
   `suggestedName` to its `NameDialog` is a small change.

   Codecs and sample rates for the editor: collect them from the albums the library page has
   already loaded. If none are handy, use
   `["flac","alac","wav","aiff","mp3","aac","opus","vorbis","dsd"]` and
   `[44_100, 48_000, 88_200, 96_000, 176_400, 192_000]`.

4. Render the screens in the screen switch, next to `screen.kind === "playlists"`:

```tsx
    ) : screen.kind === "you" ? (
      <YouScreen
        title={info ? `${info.username} · ${new URL(info.url).host}` : "This device"}
        picker={info ? <SourcePicker value={device ? "device" : "server"} onChange={chooseSource} /> : null}
        api={listening}
        favouriteCount={favourites?.count(playlistScope, "track") ?? 0}
        onFavourites={() => push({ kind: "favourites" })}
        onHistory={() => push({ kind: "history" })}
        onStats={() => push({ kind: "stats" })}
        onMix={(m) => push({ kind: "mix", id: m.id, scope: playlistScope })}
        onNewSmart={() => setSmartEditing(null)}
        playlists={
          <PlaylistsScreen
            key={playlistScope}
            scope={playlistScope}
            editable={playlistsEditable}
            mobile
            onOpen={(playlist) => push({ kind: "playlist", scope: playlistScope, playlist })}
          />
        }
      />
    ) : screen.kind === "favourites" ? (
      <FavouritesScreen api={listening} picker={null} onPlay={menuHandlers.playTracks}
        onAlbum={menuHandlers.openAlbum} onArtist={menuHandlers.openArtist} />
    ) : screen.kind === "history" ? (
      <HistoryScreen api={listening} paused={historyPaused} onResume={resumeHistory} onPlay={menuHandlers.playTracks} />
    ) : screen.kind === "stats" ? (
      <StatsScreen api={listening} onPlay={menuHandlers.playTracks} onArtist={menuHandlers.openArtist} onAlbum={menuHandlers.openAlbum} />
    ) : screen.kind === "mixes" ? (
      <MixesScreen api={listening} picker={null} onOpen={(m) => push({ kind: "mix", id: m.id, scope: playlistScope })}
        onNewSmart={() => setSmartEditing(null)} />
    ) : screen.kind === "mix" ? (
      <MixScreen key={screen.id} api={listening} id={screen.id} onPlay={menuHandlers.playTracks} onSave={saveMix}
        onEdit={(id) => void listening?.smart(id).then(setSmartEditing)}
        onDelete={(id, name) => setSmartDeleting({ id, name })} />
```

   If `menuHandlers` is defined after this switch, move the switch below it or use the same
   functions it wraps. If the picker is shown in the page heads on desktop, pass the same
   `SourcePicker` as `picker` on the Favourites and Mixes pages.

   After the switch, render the editor and the delete confirmation:

```tsx
      {smartEditing !== undefined && listening && (
        <SmartEditor
          api={listening}
          editing={smartEditing}
          codecs={codecs}
          sampleRates={sampleRates}
          onClose={() => setSmartEditing(undefined)}
          onSaved={(s) => {
            setSmartEditing(undefined);
            push({ kind: "mix", id: `smart-${s.id}`, scope: playlistScope });
          }}
        />
      )}
      <Dialog
        open={smartDeleting !== null}
        onClose={() => setSmartDeleting(null)}
        title={smartDeleting ? `Delete ${smartDeleting.name}?` : "Delete smart playlist?"}
        actions={
          <>
            <Button onClick={() => setSmartDeleting(null)}>Keep smart playlist</Button>
            <Button
              variant="primary"
              onClick={() => {
                const d = smartDeleting;
                setSmartDeleting(null);
                if (d && listening) void listening.deleteSmart(d.id).then(back, () => undefined);
              }}
            >
              Delete
            </Button>
          </>
        }
      >
        <p>The music stays in the library.</p>
      </Dialog>
```

   `back` is the existing function that pops the stack; use the name the file uses.

5. Phone tab bar: replace the Playlists `TabItem` with

```tsx
                  <TabItem
                    icon={<UserRound size={20} />}
                    label="You"
                    active={["you", "favourites", "history", "stats", "mix", "playlists", "playlist"].includes(stack[0]?.kind ?? "")}
                    onSelect={() => root({ kind: "you" })}
                  />
```

   On phones, anything that used to `root({ kind: "playlists" })` should now root at `you`
   (grep for it).

6. Desktop sidebar: replace the single Playlists `NavItem` with a `NavSection title="You"`
   containing Favourites (`Heart`), History (`History`), Stats (`ChartNoAxesColumn`), Mixes
   (`Sparkles`) and Playlists (`ListMusic`), each `root({ kind })`. Keep the recent playlists
   under Playlists.

7. Hearts on the player:
   - `PlayerBar`: pass `favourite={useFavourite("track", p.current?.id)}`. Call the hook at the
     top of the component, not inline in JSX, using whatever names the current track there.
   - Do the same for `NowPlayingView` and `MobileNowPlaying`.

8. Menu handlers: add to `menuHandlers`:

```tsx
    toggleFavourite: (kind, id) => void favourites?.toggle(kind, id),
    isFavourite: (kind, id) => (favourites ? (favourites.canChange(id) ? favourites.isOn(kind, id) : null) : undefined) ?? undefined,
```

   Simplify that to a clear `if` chain when writing it.

- [ ] **Step 8: Pause history in Settings → Playback**

In `SoundSettings.tsx`'s Playback card, under `CrossfadeSetting`:

```tsx
      <PauseHistory />
```

with

```tsx
function PauseHistory() {
  const [paused, setPaused] = useState<boolean | null>(null);
  useEffect(() => {
    void history.get().then((h) => setPaused(h?.paused ?? false));
  }, []);
  if (paused === null) return null;
  return (
    <Checkbox
      label="Pause history"
      hint="Stops recording plays on this device. History, stats and mixes keep what they have."
      checked={paused}
      onChange={(e) => {
        const next = e.target.checked;
        setPaused(next);
        void history.setPaused(next).catch(() => setPaused(!next));
      }}
    />
  );
}
```

Check that `Checkbox` takes `hint` (`grep -n "interface CheckboxProps" -A8
ui/packages/design/src/components/Form.tsx`); if not, put the hint in a `<p className="ta-secondary">`.
Add a test to `SoundSettings.test.tsx`: the checkbox calls `history_set_paused` with `{paused: true}`.

The History page reads `historyPaused` once when it opens. Turning Pause history off in Settings
and going back to History shows the right state, because the page reloads it.

- [ ] **Step 9: Styles**

Append to `apps/tonearm-app/src/app.css` (outside layers, as app styles):

```css
.app-you {
  display: grid;
  gap: var(--ta-space-6);
}
.app-you__section {
  display: grid;
  gap: var(--ta-space-3);
}
.app-you__day {
  display: grid;
  gap: var(--ta-space-2);
  margin-block-end: var(--ta-space-5);
}
.app-you__paused {
  display: flex;
  align-items: center;
  gap: var(--ta-space-2);
  color: var(--ta-color-text-secondary);
}
.app-you__totals {
  display: flex;
  gap: var(--ta-space-8);
  margin: var(--ta-space-5) 0;
}
.app-you__totals dd {
  margin: 0;
}
.app-you__tops {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
  gap: var(--ta-space-6);
}
```

Check that `--ta-space-8` exists (`grep -n "space-8" ui/packages/design/src/generated/tokens.css`);
use the largest that does.

- [ ] **Step 10: All checks, look at it, commit**

Run: `pnpm lint && pnpm typecheck && pnpm test && pnpm build`
Expected: green.

Look at it in the browser demo build (`DemoApp.tsx` has no server; the device side needs Tauri).
If the demo can't show these pages, run the Tauri dev app (`pnpm --filter tonearm-app tauri dev`)
and check the You tab at a phone width and the sidebar section at desktop width. Check that:
- the hearts show on hover and stay when on;
- History groups by day;
- the Stats switch reloads;
- a smart playlist can be made, opened, edited and deleted;
- Pause history stops new plays from appearing.

Write down anything that can only be checked on a phone for Task 16.

```bash
git add apps/tonearm-app/src
git commit -m "feat(app): You tab with favourites, history, stats, mixes and smart playlists

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 16: Docs

**Files:**
- Modify: `docs/PLAN.md`, `docs/testing/manual-checklist.md`

- [ ] **Step 1: Mark the feature in `docs/PLAN.md`**

Find the line for favourites/history/smart playlists (`grep -n -i "favourite\|history\|smart" docs/PLAN.md`)
and mark it done the way other finished items are marked. Mention the You tab on phones.

- [ ] **Step 2: Add manual checks**

`docs/testing/manual-checklist.md` has uncommitted edits by the maintainer. Don't stage them.
Build a patch from `HEAD`, stage it with `git apply --cached`, then make the same edit in the
working file:

```bash
F=docs/testing/manual-checklist.md
S=/tmp/claude-1000/s/105480008897/scratchpad
git show HEAD:$F > $S/check-head.md
cp $S/check-head.md $S/check-new.md
# edit $S/check-new.md: append the section below
diff -u --label a/$F --label b/$F $S/check-head.md $S/check-new.md > $S/check.patch
git apply --cached $S/check.patch
# then append the same section to the working file
```

Section to append:

```markdown
## Favourites, history and mixes

- [ ] Play server music with the server unreachable (airplane mode), past half of each track.
      Reconnect: the plays appear in History with the times they started, once each.
- [ ] Load a queue on a server receiver from the app, then close the app. Plays still appear in
      History for that account.
- [ ] Turn on Pause history on one phone. Plays on that phone, including what it sends to a
      server receiver, aren't recorded; another device signed in as the same user still records.
- [ ] A heart set on the phone's Now playing screen shows in the desktop app for the same
      account after reopening the page.
- [ ] Skip a track within 30 s three times; it leaves On repeat and the other mixes for 90 days.
```

- [ ] **Step 3: Commit**

```bash
git add docs/PLAN.md
git commit -m "docs: favourites, history and mixes are implemented; add manual checks

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

(The checklist hunk is already staged by Step 2.)

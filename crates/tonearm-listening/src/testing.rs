//! A small library for tests: the crate schema plus `test_index.sql`, and a catalog
//! that returns `{id, title}` / `{id, name}` objects with public ids.
use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::{SqliteConnection, SqlitePool};

use crate::{Catalog, SCHEMA};

pub(crate) async fn db() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(crate::discovery::ORIGINS)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(crate::discovery::SCHEMA)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(crate::radio::SCHEMA)
        .execute(&pool)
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

async fn rows(
    db: &mut SqliteConnection,
    sql: &'static str,
    ids: &[i64],
) -> sqlx::Result<Vec<(i64, String)>> {
    sqlx::query_as(sql)
        .bind(sqlx::types::Json(ids))
        .fetch_all(db)
        .await
}

impl Catalog for TestCatalog {
    type Track = Value;
    type Album = Value;
    type Artist = Value;
    async fn tracks(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Value>> {
        let rows = rows(
            db,
            "SELECT id,title FROM tracks WHERE id IN (SELECT value FROM json_each(?))",
            ids,
        )
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, t)| (id, json!({"id": id, "title": t})))
            .collect())
    }
    async fn albums(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Value>> {
        let rows = rows(
            db,
            "SELECT id,title FROM albums WHERE id IN (SELECT value FROM json_each(?))",
            ids,
        )
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, t)| (id, json!({"id": id, "title": t})))
            .collect())
    }
    async fn artists(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Value>> {
        let rows = rows(
            db,
            "SELECT id,name FROM artists WHERE id IN (SELECT value FROM json_each(?))",
            ids,
        )
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, n)| (id, json!({"id": id, "name": n})))
            .collect())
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
    sqlx::query("INSERT OR IGNORE INTO artists(name) VALUES(?)")
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query_scalar("SELECT id FROM artists WHERE name=?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn add(pool: &SqlitePool, t: &Track) {
    let artist_id = artist(pool, t.artist).await;
    let album_artist = artist(pool, t.album_artist).await;
    sqlx::query("INSERT INTO albums(title,artist_id,artwork_id) SELECT ?,?,? WHERE NOT EXISTS (SELECT 1 FROM albums WHERE title=? AND artist_id=?)")
        .bind(t.album).bind(album_artist).bind(album_artist * 100).bind(t.album).bind(album_artist)
        .execute(pool).await.unwrap();
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE title=? AND artist_id=?")
        .bind(t.album)
        .bind(album_artist)
        .fetch_one(pool)
        .await
        .unwrap();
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

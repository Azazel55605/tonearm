//! Favourites, listening history, stats, mixes and smart playlists for the Tonearm
//! server (one set per user) and the device library (one set, `user_id` 0).
//!
//! The same SQL runs on two library schemas. Each index provides the views
//! `listening_tracks`, `listening_albums` and `listening_artists` and the relink
//! triggers; see `test_index.sql` for the expected columns. Queries are checked at run
//! time because rule queries are built dynamically, and this crate's tests run all of them.
pub mod count;
pub mod discovery;
mod favourites;
mod mixes;
mod model;
pub mod personal;
mod plays;
pub mod radio;
mod route;
pub mod rules;
mod smart;
mod stats;
#[cfg(test)]
mod testing;

use std::collections::HashMap;
use std::future::Future;

use serde_json::Value;
use sqlx::{SqliteConnection, SqlitePool};

pub use model::{Kind, NewPlay, NewPlays, Period, Preview, SmartInput};
pub use route::{is_listening_path, request};

/// The tables each index adds to its schema.
pub const SCHEMA: &str = include_str!("schema.sql");
pub const DAY_MS: i64 = 86_400_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This playlist changed on another device. Open it again to see the changes.")]
    Conflict,
    #[error("You cannot make that change to this playlist.")]
    Forbidden,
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

/// One listening request, from an API route or the device bridge.
#[derive(Debug)]
pub enum Request {
    Personal(personal::Action),
    Discovery(discovery::Action),
    FavouriteIds,
    Favourites(Kind),
    Favourite {
        kind: Kind,
        id: i64,
        on: bool,
    },
    RecordPlays(Vec<NewPlay>),
    Plays {
        before: Option<i64>,
        limit: Option<i64>,
    },
    RemovePlay(String),
    ClearPlays,
    Stats(Period),
    Stations,
    Station(String),
    SaveStation(Option<String>, radio::SavedInput),
    DeleteStation(String),
    RadioNext(tonearm_core::radio::Next),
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
        if let Self::Personal(a) = self {
            return a.writes();
        }
        if let Self::Discovery(a) = self {
            return a.writes();
        }
        matches!(
            self,
            Self::Favourite { .. }
                | Self::RecordPlays(_)
                | Self::RemovePlay(_)
                | Self::ClearPlays
                | Self::CreateSmart(_)
                | Self::UpdateSmart(..)
                | Self::DeleteSmart(_)
                | Self::SaveStation(..)
                | Self::DeleteStation(_)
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
    let reply = execute_in(&mut tx, scope, catalog, request, now).await?;
    tx.commit().await?;
    Ok(reply)
}

/// Resolve a selection inside the caller's transaction, for example when
/// publishing several programmes from the same library snapshot.
///
/// # Errors
/// Invalid input, missing sources or a database error.
pub async fn execute_in<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    request: Request,
    now: i64,
) -> Result<Option<Value>, Error> {
    let reply = match request {
        Request::Personal(a) => personal::run(db, scope, catalog, a, now).await?,
        Request::Discovery(action) => discovery::run(db, scope, catalog, action, now).await?,
        Request::FavouriteIds => Some(favourites::ids(db, scope).await?),
        Request::Favourites(kind) => Some(favourites::list(db, scope, catalog, kind).await?),
        Request::Favourite { kind, id, on } => {
            favourites::set(db, scope, kind, id, on, now).await?;
            None
        }
        Request::RecordPlays(p) => Some(plays::upload(db, scope, p, now).await?),
        Request::Plays { before, limit } => {
            Some(plays::list(db, scope, catalog, before, limit).await?)
        }
        Request::RemovePlay(id) => {
            plays::remove(db, scope, &id).await?;
            None
        }
        Request::ClearPlays => {
            plays::clear(db, scope).await?;
            None
        }
        Request::Stats(period) => Some(stats::stats(db, scope, catalog, period, now).await?),
        Request::Stations => Some(radio::saved::list(db, scope).await?),
        Request::Station(id) => Some(radio::saved::get(db, scope, &id).await?),
        Request::SaveStation(id, input) => {
            Some(radio::saved::save(db, scope, id, input, now).await?)
        }
        Request::DeleteStation(id) => {
            radio::saved::delete(db, scope, &id).await?;
            None
        }
        Request::RadioNext(next) => Some(radio::batch(db, scope, catalog, &next, now).await?),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schema_and_views_load_and_relink_by_key() {
        let pool = testing::db().await;
        testing::add(&pool, &testing::Track::new(1, "One")).await;
        let key: String = sqlx::query_scalar("SELECT key FROM listening_tracks WHERE id=1")
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO favourites VALUES(0,'track',1,?,5)")
            .bind(&key)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM tracks WHERE id=1")
            .execute(&pool)
            .await
            .unwrap();
        let gone: Option<i64> = sqlx::query_scalar("SELECT item_id FROM favourites")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(gone, None);
        testing::add(&pool, &testing::Track::new(7, "One")).await;
        let back: Option<i64> = sqlx::query_scalar("SELECT item_id FROM favourites")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            back,
            Some(7),
            "the same file under a new id is the same favourite"
        );
    }

    #[test]
    fn scopes_map_public_ids() {
        assert_eq!(Scope::Device.public(5), -5);
        assert_eq!(Scope::Device.private(-5), Some(5));
        assert_eq!(Scope::Device.private(5), None);
        assert_eq!(Scope::Server(1).private(-5), None);
        assert_eq!(Scope::Server(1).private(5), Some(5));
    }
    use serde_json::json;

    async fn run(
        pool: &sqlx::SqlitePool,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<Option<serde_json::Value>, Error> {
        let req = request(method, path, body)?;
        execute(
            pool,
            Scope::Server(1),
            &testing::TestCatalog,
            req,
            100 * DAY_MS,
        )
        .await
    }

    #[tokio::test]
    async fn mixed_clock_outbox_only_defers_future_plays() {
        let pool = testing::db().await;
        let batch = json!({"plays":[
            {"id":"ahead","trackId":1,"startedAt":100*DAY_MS+3_600_000,"playedMs":1000,"counted":true},
            {"id":"valid","trackId":1,"startedAt":100*DAY_MS,"playedMs":1000,"counted":true}
        ]});
        for count in [1, 0] {
            let reply = run(&pool, "POST", "plays", Some(batch.clone()))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(reply, json!({"recorded":count,"deferredIds":["ahead"]}));
        }
        let req = request("POST", "plays", Some(batch)).unwrap();
        let reply = execute(
            &pool,
            Scope::Server(1),
            &testing::TestCatalog,
            req,
            101 * DAY_MS,
        )
        .await
        .unwrap();
        assert_eq!(reply, Some(json!({"recorded":1})));
    }

    #[tokio::test]
    async fn requests_route_to_every_feature() {
        let pool = testing::db().await;
        testing::add(&pool, &testing::Track::new(1, "One")).await;
        assert_eq!(
            run(&pool, "PUT", "favourites/track/1", None).await.unwrap(),
            None
        );
        assert_eq!(
            run(&pool, "GET", "favourites/ids", None)
                .await
                .unwrap()
                .unwrap()["tracks"],
            json!([1])
        );
        let list = run(&pool, "GET", "favourites?kind=track", None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(list["items"][0]["item"]["title"], "One");
        let plays = json!({"plays":[{"id":"x1","trackId":1,"startedAt":5,"playedMs":100_000,"counted":true}]});
        assert_eq!(
            run(&pool, "POST", "plays", Some(plays))
                .await
                .unwrap()
                .unwrap(),
            json!({"recorded": 1})
        );
        let page = run(&pool, "GET", "plays?limit=5", None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(page["plays"][0]["id"], "x1");
        assert_eq!(
            run(&pool, "GET", "stats?period=all", None)
                .await
                .unwrap()
                .unwrap()["plays"],
            1
        );
        let made = run(&pool, "POST", "smart-playlists", Some(json!({"name":"S","rules":{"match":"any","rules":[{"field":"favourite","op":"is","value":true}],"sort":"title","limit":10}}))).await.unwrap().unwrap();
        let id = made["id"].as_str().unwrap().to_owned();
        let preview = run(
            &pool,
            "POST",
            "smart-playlists/preview",
            Some(json!({"rules": made["rules"]})),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(preview["trackCount"], 1);
        let mixes = run(&pool, "GET", "mixes", None).await.unwrap().unwrap();
        assert!(
            mixes
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"] == format!("smart-{id}"))
        );
        let opened = run(&pool, "GET", &format!("mixes/smart-{id}"), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(opened["tracks"][0]["title"], "One");
        assert_eq!(
            run(&pool, "DELETE", &format!("smart-playlists/{id}"), None)
                .await
                .unwrap(),
            None
        );
        assert_eq!(run(&pool, "DELETE", "plays/x1", None).await.unwrap(), None);
        assert_eq!(run(&pool, "DELETE", "plays", None).await.unwrap(), None);
        assert_eq!(
            run(&pool, "DELETE", "favourites/track/1", None)
                .await
                .unwrap(),
            None
        );
    }

    #[test]
    fn bad_routes_are_refused() {
        for (method, path) in [
            ("GET", "favourites?kind=song"),
            ("GET", "favourites"),
            ("PUT", "favourites/track/x"),
            ("GET", "plays?limit=many"),
            ("GET", "plays?limit=5&limit=10"),
            ("GET", "plays?before=4#redirect"),
            ("DELETE", "plays?limit=4"),
            ("DELETE", "smart-playlists/%2e%2e"),
            ("GET", "stats?period=decade"),
            ("GET", "mixes/../x"),
            ("PATCH", "plays"),
            ("GET", "playlists"),
        ] {
            assert!(
                matches!(request(method, path, None), Err(Error::Route)),
                "{method} {path}"
            );
        }
        assert!(matches!(
            request("POST", "plays", Some(json!({"plays": 3}))),
            Err(Error::Body(_))
        ));
    }
}

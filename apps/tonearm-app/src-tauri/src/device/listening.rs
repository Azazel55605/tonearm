//! Favourites, history, stats and mixes for device music, through the shared crate.
use std::collections::HashMap;

use serde_json::Value;
use sqlx::SqliteConnection;
use sqlx::types::Json;
use tonearm_listening::{Catalog, Scope};

use super::{Library, Result};

/// The same JSON objects the device library routes return.
struct DeviceItems;

async fn rows(
    db: &mut SqliteConnection,
    view: &'static str,
    ids: &[i64],
) -> sqlx::Result<HashMap<i64, Value>> {
    // `view` is one of three fixed names.
    let rows: Vec<(i64, Json<Value>)> = sqlx::QueryBuilder::new("SELECT id,data FROM ")
        .push(view)
        .push(" WHERE id IN (SELECT value FROM json_each(")
        .push_bind(Json(ids))
        .push("))")
        .build_query_as()
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(id, Json(v))| (id, v)).collect())
}

impl Catalog for DeviceItems {
    type Track = Value;
    type Album = Value;
    type Artist = Value;
    async fn tracks(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Value>> {
        rows(db, "track_rows", ids).await
    }
    async fn albums(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Value>> {
        rows(db, "album_rows", ids).await
    }
    async fn artists(
        &self,
        db: &mut SqliteConnection,
        ids: &[i64],
    ) -> sqlx::Result<HashMap<i64, Value>> {
        rows(db, "artist_rows", ids).await
    }
}

impl Library {
    pub(crate) async fn record_plays(&self, plays: Vec<tonearm_listening::NewPlay>) -> Result<()> {
        tonearm_listening::record_plays(
            self.async_pool().await?,
            Scope::Device,
            plays,
            tonearm_listening::now_ms(),
        )
        .await?;
        Ok(())
    }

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

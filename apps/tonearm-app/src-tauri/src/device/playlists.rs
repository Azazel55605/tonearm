use std::collections::HashMap;

use serde_json::Value;
use sqlx::SqliteConnection;
use sqlx::types::Json;
use tonearm_playlists::{Catalog, Route, Scope};

use super::{Library, Result};

struct DeviceTracks;

impl Catalog for DeviceTracks {
    type Track = Value;
    async fn tracks(
        &self,
        db: &mut SqliteConnection,
        playlist: &str,
    ) -> sqlx::Result<HashMap<i64, Value>> {
        let rows: Vec<(i64, Json<Value>)> = sqlx::query_as(
            "SELECT t.id,t.data FROM playlist_entries e JOIN track_rows t ON t.id=e.track_id WHERE e.playlist_id=?",
        ).bind(playlist).fetch_all(db).await?;
        Ok(rows
            .into_iter()
            .map(|(id, Json(track))| (id, track))
            .collect())
    }
}

impl Library {
    pub(crate) async fn playlist_request(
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

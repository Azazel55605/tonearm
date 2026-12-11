use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;
use sqlx::SqliteConnection;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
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
    pub(super) async fn playlist_request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let request = Route::parse(method, path)?.request(body)?;
        // Both readers see the same WAL database. The scanner can publish batches while
        // a playlist is open; its SQLite transaction also performs any entry relinking.
        let pool = self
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
            .await?;
        Ok(serde_json::to_value(
            tonearm_playlists::execute(pool, Scope::Device, &DeviceTracks, request).await?,
        )?)
    }
}

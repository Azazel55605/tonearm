//! One bounded background worker per server. Scans only enqueue jobs in SQLite.
//! Opening a track may bump it ahead of the backlog, never waits for decoding.
mod measure;
mod music;

use std::time::Duration;

use sqlx::SqlitePool;
use tokio::sync::mpsc;

#[derive(sqlx::FromRow)]
struct Job {
    generation: i64,
    track_id: i64,
    path: String,
    start_ms: i64,
    end_ms: Option<i64>,
    duration_ms: i64,
}

pub(crate) fn start(db: SqlitePool) -> mpsc::Sender<i64> {
    let (tx, mut requests) = mpsc::channel(16);
    let weak = tx.downgrade();
    tokio::spawn(async move {
        let mut wait = Duration::from_secs(2);
        while !requests.is_closed() && !db.is_closed() {
            let priority = tokio::select! {
                id = requests.recv() => match id { Some(id) => Some(id), None => break },
                () = tokio::time::sleep(wait) => None,
            };
            wait = match run_one(&db, priority, weak.clone()).await {
                Ok(true) => Duration::from_millis(50),
                Ok(false) if priority.is_some() => Duration::ZERO,
                Ok(false) => Duration::from_secs(5),
                Err(error) => {
                    tracing::warn!(%error, "background analysis deferred");
                    Duration::from_secs(10)
                }
            };
        }
    });
    tx
}

async fn run_one(
    db: &SqlitePool,
    priority: Option<i64>,
    cancel: mpsc::WeakSender<i64>,
) -> sqlx::Result<bool> {
    let job = sqlx::query_as::<_, Job>(
        "SELECT a.generation, a.track_id, f.path, t.start_ms, t.end_ms, t.duration_ms
         FROM track_analysis a JOIN tracks t ON t.id=a.track_id JOIN files f ON f.id=t.file_id
         WHERE a.result IS NULL AND a.generation=coalesce(
             (SELECT generation FROM track_analysis WHERE track_id=?),
             (SELECT min(generation) FROM track_analysis WHERE result IS NULL))",
    )
    .bind(priority)
    .fetch_optional(db)
    .await?;
    let Some(job) = job else { return Ok(false) };
    let id = job.track_id;
    let generation = job.generation;
    let stop = cancel.clone();
    let result =
        tokio::task::spawn_blocking(move || measure::analyse(&job, || stop.strong_count() == 0))
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                tracing::debug!(id, "no analysis available for track");
                serde_json::json!({"status":"unavailable"})
            });
    if cancel.strong_count() > 0 {
        sqlx::query("UPDATE track_analysis SET result=? WHERE generation=?")
            .bind(sqlx::types::Json(result))
            .bind(generation)
            .execute(db)
            .await?;
    }
    Ok(true)
}

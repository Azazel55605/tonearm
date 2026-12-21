//! One bounded background worker per server. Scans only enqueue jobs in SQLite.
//! Opening a track may bump it ahead of the backlog, never waits for decoding.
mod measure;
mod music;

use std::time::Duration;

use sqlx::SqlitePool;
use tokio::sync::mpsc;
use tonearm_decode::loudness::Blocks;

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
    if priority.is_none() && aggregate_one(db).await? {
        return Ok(true);
    }
    let job = sqlx::query_as::<_, Job>(
        "SELECT a.generation, a.track_id, f.path, t.start_ms, t.end_ms, t.duration_ms
         FROM track_analysis a JOIN tracks t ON t.id=a.track_id JOIN files f ON f.id=t.file_id
         WHERE a.blocks IS NULL AND a.generation=coalesce(
             (SELECT generation FROM track_analysis WHERE track_id=?),
             (SELECT min(generation) FROM track_analysis WHERE blocks IS NULL))",
    )
    .bind(priority)
    .fetch_optional(db)
    .await?;
    let Some(job) = job else { return Ok(false) };
    let id = job.track_id;
    let generation = job.generation;
    let stop = cancel.clone();
    let measurement =
        tokio::task::spawn_blocking(move || measure::analyse(&job, || stop.strong_count() == 0))
            .await
            .ok()
            .flatten();
    if cancel.strong_count() > 0 {
        let (result, blocks) = measurement.map_or_else(
            || {
                tracing::debug!(id, "no analysis available for track");
                (serde_json::json!({"status":"unavailable"}), None)
            },
            |(r, b)| (r, Some(b)),
        );
        // A JSON null distinguishes an unsupported file from a pending SQL NULL.
        sqlx::query(
            "UPDATE track_analysis SET result=CASE WHEN ? THEN ? ELSE coalesce(result,?) END,
            blocks=?,lufs=coalesce(?,lufs),peak_db=coalesce(?,peak_db) WHERE generation=?",
        )
        .bind(blocks.is_some())
        .bind(sqlx::types::Json(&result))
        .bind(sqlx::types::Json(&result))
        .bind(sqlx::types::Json(blocks))
        .bind(result["loudnessLufs"].as_f64())
        .bind(result["truePeakDb"].as_f64())
        .bind(generation)
        .execute(db)
        .await?;
    }
    Ok(true)
}

async fn aggregate_one(db: &SqlitePool) -> sqlx::Result<bool> {
    let Some((generation, album)) = sqlx::query_as::<_, (i64, i64)>(
        "SELECT generation,album_id FROM album_loudness WHERE dirty=1 ORDER BY generation LIMIT 1",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };
    // A group of unrelated singles without an album is not a release.
    let ready: bool = sqlx::query_scalar(
        "SELECT (title!='Unknown album' OR release_key!='') AND NOT EXISTS(
            SELECT 1 FROM tracks t LEFT JOIN track_analysis x ON x.track_id=t.id
            WHERE t.album_id=albums.id AND (x.blocks IS NULL OR x.blocks='null'))
         FROM albums WHERE id=?",
    )
    .bind(album)
    .fetch_optional(db)
    .await?
    .unwrap_or(false);
    let mut total = Blocks::default();
    if ready {
        use futures_util::TryStreamExt;
        let mut rows = sqlx::query_scalar::<_, sqlx::types::Json<Blocks>>(
            "SELECT x.blocks FROM tracks t JOIN track_analysis x ON t.id=x.track_id
            WHERE t.album_id=? AND x.blocks IS NOT NULL AND x.blocks!='null'",
        )
        .bind(album)
        .fetch(db);
        while let Some(row) = rows.try_next().await? {
            total.merge(row.0);
        }
    }
    sqlx::query("UPDATE album_loudness SET dirty=0,lufs=?,peak_db=? WHERE generation=?")
        .bind(total.integrated())
        .bind(total.peak_db)
        .bind(generation)
        .execute(db)
        .await?;
    Ok(true)
}

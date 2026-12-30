//! One bounded background worker per server. Scans only enqueue jobs in SQLite.
//! Opening a track may bump it ahead of the backlog, never waits for decoding.
mod bandwidth;
mod measure;
pub(crate) mod texture;

use std::time::Duration;

use sqlx::SqlitePool;
use tokio::sync::mpsc;
use tonearm_decode::loudness::Blocks;

#[derive(sqlx::FromRow)]
struct Job {
    generation: i64,
    backfill: bool,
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
        "SELECT a.generation, a.track_id, f.path, t.start_ms, t.end_ms, t.duration_ms,
                a.blocks IS NOT NULL AS backfill
         FROM track_analysis a JOIN tracks t ON t.id=a.track_id JOIN files f ON f.id=t.file_id
         WHERE (a.blocks IS NULL OR ((a.fade_version=0 OR a.profile IS NULL) AND a.blocks!='null'))
           AND a.generation=coalesce(
             (SELECT generation FROM track_analysis WHERE track_id=?),
             (SELECT min(generation) FROM track_analysis WHERE blocks IS NULL),
             (SELECT min(generation) FROM track_analysis WHERE fade_version=0 AND blocks!='null'),
             (SELECT min(generation) FROM track_analysis WHERE profile IS NULL AND blocks!='null'))",
    )
    .bind(priority)
    .fetch_optional(db)
    .await?;
    let Some(job) = job else {
        return if priority.is_none() {
            bandwidth::backfill(db, cancel).await
        } else {
            Ok(false)
        };
    };
    let id = job.track_id;
    let generation = job.generation;
    let stop = cancel.clone();
    let backfill = job.backfill;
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
        if backfill {
            // Preserve a previously published fade, waveform and album loudness.
            sqlx::query("UPDATE track_analysis SET profile=?,
              result=CASE WHEN fade_version=0 THEN json_set(result,'$.smartFade',json(?)) ELSE result END,
              fade_version=1 WHERE generation=?")
              .bind(sqlx::types::Json(&result["profile"]))
              .bind(sqlx::types::Json(&result["smartFade"])).bind(generation).execute(db).await?;
            return Ok(true);
        }
        let mut result = result;
        let profile = result
            .as_object_mut()
            .and_then(|object| object.remove("profile"))
            .unwrap_or_default();
        // A JSON null distinguishes an unsupported file from a pending SQL NULL.
        sqlx::query(
            "UPDATE track_analysis SET result=CASE WHEN ? THEN ? ELSE coalesce(result,?) END,
            blocks=?,lufs=coalesce(?,lufs),peak_db=coalesce(?,peak_db),fade_version=1,profile=? WHERE generation=?",
        )
        .bind(blocks.is_some())
        .bind(sqlx::types::Json(&result))
        .bind(sqlx::types::Json(&result))
        .bind(sqlx::types::Json(blocks))
        .bind(result["loudnessLufs"].as_f64())
        .bind(result["truePeakDb"].as_f64())
        .bind(sqlx::types::Json(profile))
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

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_library::testing::{FixtureTags, write_wav};

    #[tokio::test]
    async fn backfills_profiles_preserving_loudness_and_invalidates_changed_files_and_cue_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::open(&dir.path().join("test.db")).await.unwrap();
        let path = dir.path().join("album.wav");
        write_wav(&path, &FixtureTags::default(), 48_000, 16, 144_000, None);
        sqlx::raw_sql(
            "INSERT INTO library_roots (id,path,created_at) VALUES (1,'test',0);
             INSERT INTO artists (id,name) VALUES (1,'Artist');
             INSERT INTO albums (id,title,artist_id,folder,created_at) VALUES (1,'Album',1,'test',0);"
        ).execute(&db).await.unwrap();
        sqlx::query(
            "INSERT INTO files (id,root_id,path,kind,size,mtime,scanned_at)
            VALUES (1,1,?,'audio',1,1,1)",
        )
        .bind(path.to_string_lossy().as_ref())
        .execute(&db)
        .await
        .unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO tracks (id,file_id,album_id,artist_id,title,duration_ms,start_ms,end_ms,
                     codec,lossless,created_at,updated_at)
                VALUES (1,1,1,1,'Middle',1000,1000,2000,'wav',1,0,0);
               UPDATE track_analysis SET result='{"status":"ready","bpm":112,"waveform":[17]}',
                  blocks='{}',lufs=-19.5 WHERE track_id=1;
               UPDATE album_loudness SET dirty=0,lufs=-21.0;"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let (tx, _rx) = mpsc::channel::<i64>(1);
        assert!(run_one(&db, None, tx.downgrade()).await.unwrap());
        assert!(!run_one(&db, Some(1), tx.downgrade()).await.unwrap());
        let (generation, result, lufs, blocks, dirty): (
            i64,
            sqlx::types::Json<serde_json::Value>,
            f32,
            String,
            bool,
        ) = sqlx::query_as(
            "SELECT x.generation,x.result,x.lufs,x.blocks,a.dirty FROM track_analysis x
                JOIN album_loudness a ON a.album_id=1 WHERE x.track_id=1",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(result["smartFade"]["durationMs"], 1000);
        assert_eq!(result["waveform"][0], 17);
        assert_eq!(result["bpm"], 112);
        assert!((lufs + 19.5).abs() < 0.001);
        assert_eq!(blocks, "{}");
        assert!(!dirty);
        sqlx::query("UPDATE tracks SET end_ms=2500,duration_ms=1500 WHERE id=1")
            .execute(&db)
            .await
            .unwrap();
        assert!(run_one(&db, Some(1), tx.downgrade()).await.unwrap());
        let (next, duration):(i64,i64)=sqlx::query_as(
            "SELECT generation,result->>'$.smartFade.durationMs' FROM track_analysis WHERE track_id=1")
            .fetch_one(&db).await.unwrap();
        assert_ne!(generation, next);
        assert_eq!(duration, 1500);
        sqlx::query("UPDATE files SET mtime=2 WHERE id=1")
            .execute(&db)
            .await
            .unwrap();
        let stale:bool=sqlx::query_scalar(
            "SELECT generation=? OR result IS NOT NULL OR profile IS NOT NULL OR fade_version!=0 FROM track_analysis WHERE track_id=1")
            .bind(next).fetch_one(&db).await.unwrap();
        assert!(!stale);
        db.close().await;
    }
}

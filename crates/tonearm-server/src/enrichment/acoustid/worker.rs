use std::sync::{Arc, Weak};
use std::time::Duration;

use sqlx::FromRow;
use tokio::sync::broadcast::error::RecvError;

use super::lookup::{Input, automatic};
use super::{Enrichment, Failure, Json, Settings};
use crate::db::now;
use crate::error::ApiResult;
use crate::scanner::Scanner;

#[derive(FromRow)]
pub(super) struct Job {
    id: i64,
    token: Vec<u8>,
    pub path: String,
    pub start_ms: i64,
    pub duration_ms: i64,
    pub tagged_id: Option<String>,
    pub fingerprint: Option<String>,
    pub title: String,
    pub artist: String,
    pub missing_title: bool,
    pub recording: Option<String>,
    attempts: i64,
}

impl Enrichment {
    pub(in crate::enrichment) fn watch_recordings(self: &Arc<Self>, scanner: &Arc<Scanner>) {
        let worker = self.clone();
        let mut scans = scanner.subscribe();
        let weak = Arc::downgrade(scanner);
        tokio::spawn(async move {
            loop {
                if let Err(e) = worker.process_recordings(&weak).await {
                    tracing::warn!(error=%e, "Recording identification paused");
                }
                loop {
                    tokio::select! {
                        () = worker.recording_wake.notified() => break,
                        () = tokio::time::sleep(Duration::from_secs(30)) => break,
                        event = scans.recv() => match event {
                            Ok(p) if p.phase == "done" => break,
                            Ok(_) | Err(RecvError::Lagged(_)) => {},
                            Err(RecvError::Closed) => return,
                        }
                    }
                }
            }
        });
    }

    async fn job(&self, id: i64) -> ApiResult<Option<Job>> {
        Ok(sqlx::query_as(
            "SELECT t.id,g.token,f.path,t.start_ms,t.duration_ms,g.acoustid_id AS tagged_id,
             g.fingerprint,t.title,a.name AS artist,g.missing_title,
             COALESCE(NULLIF(t.musicbrainz_recording_id,''),tm.recording_id) AS recording,
             COALESCE(m.attempts,0) AS attempts
             FROM tracks t JOIN recording_tags g ON g.track_id=t.id JOIN files f ON f.id=t.file_id
             JOIN artists a ON a.id=t.artist_id LEFT JOIN recording_matches m ON m.track_id=t.id
             LEFT JOIN track_matches tm ON tm.track_id=t.id AND tm.album_id=t.album_id
             WHERE t.id=?",
        )
        .bind(id)
        .fetch_optional(&self.db)
        .await?)
    }

    // One decoder and one request at a time. Manual lookups take priority.
    // Walk forward by primary key instead of revisiting completed tracks.
    pub(super) async fn process_recordings(&self, weak: &Weak<Scanner>) -> ApiResult<()> {
        let mut after = 0_i64;
        loop {
            let Some(scanner) = weak.upgrade() else {
                return Ok(());
            };
            if scanner.running().await.is_some() {
                return Ok(());
            }
            drop(scanner);
            let settings = self.acoustic_settings().await?;
            if !settings.enabled || settings.resume_at > now() {
                return Ok(());
            }
            let manual: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM recording_lookups WHERE manual=1 AND retry_at<=? ORDER BY id LIMIT 1",
            )
            .bind(now())
            .fetch_optional(&self.db)
            .await?;
            let id = if let Some(id) = manual {
                id
            } else {
                let Some(id) = sqlx::query_scalar(
                    "SELECT id FROM recording_lookups WHERE manual=0 AND id>? AND retry_at<=?
                     ORDER BY id LIMIT 1",
                )
                .bind(after)
                .bind(now())
                .fetch_optional(&self.db)
                .await?
                else {
                    return Ok(());
                };
                after = id;
                id
            };
            let Some(job) = self.job(id).await? else {
                continue;
            };
            self.run_lookup(job, settings).await?;
        }
    }

    // A scan, a review or withdrawing consent during decoding invalidates
    // this exact job before anything leaves the server.
    async fn still_eligible(&self, job: &Job, revision: i64) -> ApiResult<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM recording_lookups
             WHERE id=? AND token=? AND revision=?)",
        )
        .bind(job.id)
        .bind(&job.token)
        .bind(revision)
        .fetch_one(&self.db)
        .await?)
    }

    async fn run_lookup(&self, job: Job, settings: Settings) -> ApiResult<()> {
        let keys = settings.credentials.and_then(|data| self.keys(data).ok());
        let mut source = None;
        let result = if let Some(keys) = keys {
            match Input::prepare(&job).await {
                Ok(input) => {
                    self.sources.acoustid.wait_turn().await;
                    if !self.still_eligible(&job, settings.revision).await? {
                        return Ok(());
                    }
                    source = Some(input.source());
                    input
                        .lookup(&self.sources.acoustid, &keys, job.duration_ms)
                        .await
                }
                Err(e) => Err(e),
            }
        } else {
            Err(Failure::Keys)
        };

        let mut retry_at = 0;
        let mut message = None;
        let mut disable = false;
        let mut choices = Vec::new();
        let mut selected = None;
        let status = match result {
            Ok(found) => {
                choices = found;
                selected = automatic(&job, &choices);
                if selected.is_some() {
                    "matched"
                } else if choices.is_empty() {
                    "missing"
                } else {
                    "review"
                }
            }
            Err(Failure::Keys) => {
                disable = true;
                message = Some(
                    "AcoustID needs valid application and user keys. Check both keys and enable lookup again.",
                );
                "retry"
            }
            Err(Failure::Retry(seconds)) => {
                retry_at = now() + seconds.max(60_i64 << job.attempts.clamp(0, 6));
                message =
                    Some("AcoustID is busy or unavailable. Tonearm will retry automatically.");
                "retry"
            }
            Err(Failure::Tools) => {
                message = Some(
                    "Local fingerprinting requires FFmpeg and fpcalc. Install both or use the full or NVIDIA server image.",
                );
                "failed"
            }
            Err(Failure::Audio | Failure::Rejected) => "failed",
        };
        let mut tx = self.db.begin().await?;
        // Never attach a late result to a replacement file or undo a decision.
        let saved = sqlx::query(
            "INSERT INTO recording_matches(track_id,status,source,candidates,acoustid_id,
             recording_id,title,artist,attempts,retry_at)
             SELECT id,?,?,?,?,?,?,?,?,? FROM recording_lookups WHERE id=? AND token=? AND revision=?
             ON CONFLICT(track_id) DO UPDATE SET status=excluded.status,source=excluded.source,
             candidates=excluded.candidates,acoustid_id=excluded.acoustid_id,
             recording_id=excluded.recording_id,title=excluded.title,artist=excluded.artist,
             attempts=excluded.attempts,retry_at=excluded.retry_at",
        )
        .bind(status)
        .bind(source)
        .bind(Json(&choices))
        .bind(selected.map(|c| &c.acoustid_id))
        .bind(selected.map(|c| &c.recording_id))
        .bind(selected.map(|c| &c.title))
        .bind(selected.map(|c| &c.artist))
        .bind(job.attempts + 1)
        .bind(retry_at)
        .bind(job.id)
        .bind(&job.token)
        .bind(settings.revision)
        .execute(&mut *tx)
        .await?;
        if saved.rows_affected() != 0 {
            sqlx::query(
                "UPDATE acoustid_settings SET message=?,resume_at=?,enabled=NOT ? WHERE id=1",
            )
            .bind(message)
            .bind(retry_at)
            .bind(disable)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        if selected.is_some() && saved.rows_affected() != 0 {
            self.wake.notify_one();
        }
        Ok(())
    }
}

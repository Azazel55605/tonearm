//! Durable, single-consumer library passes. No database lock is held
//! while waiting on MusicBrainz, Open-Meteo or their rate limits.
use super::{Enrichment, exact_candidate, field, label};
use crate::{
    db::now,
    error::{ApiError, ApiResult},
    scanner::Scanner,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::{sync::Arc, time::Duration};
use tokio::sync::broadcast;
use utoipa::ToSchema;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum OriginAction {
    Start,
    Stop,
    AfterScans { enabled: bool },
}

#[derive(Debug, FromRow, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OriginStatus {
    pub music_brainz: bool,
    pub after_scans: bool,
    pub generation: i64,
    pub state: String,
    pub total: i64,
    pub pending: i64,
    pub placed: i64,
    pub review: i64,
    pub failed: i64,
    pub skipped: i64,
    pub retry_at: i64,
    pub message: Option<String>,
}

#[derive(Debug, FromRow)]
struct Job {
    generation: i64,
    artist_id: i64,
    artist_key: String,
    mbid: Option<String>,
    attempts: i64,
}

struct Pin {
    label: String,
    latitude: f64,
    longitude: f64,
    source: String,
}

impl Enrichment {
    pub(crate) async fn origin_status(&self) -> ApiResult<OriginStatus> {
        Ok(sqlx::query_as(
            "SELECT e.music_brainz,r.after_scans,r.generation,r.state,r.retry_at,r.message,
                count(c.artist_key) AS total, count(*) FILTER(WHERE c.status='pending') AS pending,
                count(*) FILTER(WHERE c.status='placed') AS placed,
                count(*) FILTER(WHERE c.status='review') AS review,
                count(*) FILTER(WHERE c.status='failed') AS failed,
                count(*) FILTER(WHERE c.status IN ('skipped','removed')) AS skipped
             FROM origin_run r JOIN enrichment_settings e ON e.id=r.id
             LEFT JOIN origin_checks c ON c.generation=r.generation GROUP BY r.id",
        )
        .fetch_one(&self.db)
        .await?)
    }

    pub(crate) async fn control_origins(&self, action: OriginAction) -> ApiResult<OriginStatus> {
        match action {
            OriginAction::Start => self.queue_origins(false).await?,
            OriginAction::Stop => {
                sqlx::query("UPDATE origin_run SET state='stopped',retry_at=0,message=NULL WHERE state='running'")
                    .execute(&self.db).await?;
            }
            OriginAction::AfterScans { enabled } => {
                let changed = sqlx::query(
                    "UPDATE origin_run SET after_scans=?1,
                       state=CASE WHEN NOT ?1 AND state='running' AND from_scan THEN 'stopped' ELSE state END
                     WHERE NOT ?1 OR (SELECT music_brainz FROM enrichment_settings WHERE id=1)")
                    .bind(enabled).execute(&self.db).await?;
                if changed.rows_affected() == 0 {
                    return Err(ApiError::BadRequest(
                        "Enable MusicBrainz under Online metadata first.".into(),
                    ));
                }
            }
        }
        self.origins.wake.notify_one();
        self.origin_status().await
    }

    pub(in crate::enrichment) async fn queue_origins(&self, from_scan: bool) -> ApiResult<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let (enabled, automatic, running, generation):(bool,bool,bool,i64) = sqlx::query_as(
            "SELECT music_brainz,after_scans,state='running',generation FROM origin_run JOIN enrichment_settings USING(id)")
            .fetch_one(&mut *tx).await?;
        if from_scan && (!automatic || !enabled) {
            return Ok(());
        }
        if !enabled {
            return Err(ApiError::BadRequest(
                "Enable MusicBrainz under Online metadata first.".into(),
            ));
        }
        if running && !from_scan {
            return Err(ApiError::Conflict(
                "Artist placement is already running.".into(),
            ));
        }
        let next = generation + i64::from(!running);
        // Scans only add new or changed identities. A button press also
        // revisits previously uncertain results. Neither restores removed pins.
        let queued = sqlx::query(
            "INSERT INTO origin_checks(artist_key,artist_id,mbid,generation,status)
             SELECT a.artist_key,a.id,a.mbid,?1,'pending' FROM origin_artists a
             LEFT JOIN origin_checks c ON c.artist_key=a.artist_key
             WHERE a.artist_key NOT IN ('unknown artist','various artists','[unknown]','[no artist]')
               AND coalesce(a.mbid,'') NOT IN ('ignored','ambiguous')
               AND NOT EXISTS(SELECT 1 FROM artist_origins p WHERE p.artist_key=a.artist_key)
               AND c.status IS NOT 'removed'
               AND (NOT ?2 OR c.artist_key IS NULL OR c.mbid IS NOT a.mbid OR c.artist_id<>a.id
                    OR (c.generation<>?1 AND c.status IN ('failed','pending','skipped')))
             ON CONFLICT(artist_key) DO UPDATE SET artist_id=excluded.artist_id,mbid=excluded.mbid,
                 generation=excluded.generation,status='pending',attempts=0")
            .bind(next).bind(from_scan).execute(&mut *tx).await?;
        if !running && (!from_scan || queued.rows_affected() > 0) {
            sqlx::query(
                "UPDATE origin_run SET generation=?,from_scan=?,state=?,retry_at=0,message=NULL",
            )
            .bind(next)
            .bind(from_scan)
            .bind(if queued.rows_affected() > 0 {
                "running"
            } else {
                "done"
            })
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub(in crate::enrichment) fn watch_origins(self: &Arc<Self>, scanner: &Arc<Scanner>) {
        let mut scans = scanner.subscribe();
        let weak = Arc::downgrade(scanner);
        let service = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = service.origins.wake.notified() => {}
                    complete = async {
                        loop {
                            match scans.recv().await {
                                Ok(p) if p.phase=="done" && p.status=="completed"=>break true,
                                Err(broadcast::error::RecvError::Closed)=>break false,
                                Ok(_)|Err(broadcast::error::RecvError::Lagged(_))=>{}
                            }
                        }
                    } => {
                        if !complete {return;}
                        if let Err(e)=service.queue_origins(true).await {
                            tracing::warn!(error=%e,"could not queue artist placement after scan");
                        }
                    }
                    () = async {
                        if let Some(scanner)=weak.upgrade() {
                            if scanner.running().await.is_some(){
                                tokio::time::sleep(Duration::from_secs(2)).await;
                                return;
                            }
                        } else {return;}
                        match service.origin_step().await {
                            Ok(Some(wait)) => tokio::time::sleep(wait).await,
                            Ok(None) => std::future::pending::<()>().await,
                            Err(e) => {
                                tracing::warn!(error=%e,"artist placement paused");
                                tokio::time::sleep(Duration::from_secs(30)).await;
                            }
                        }
                    } => {}
                }
            }
        });
    }

    async fn automatic_pin(&self, name: &str, mbid: Option<&str>) -> ApiResult<Option<Pin>> {
        let candidate = if let Some(id) = mbid {
            self.origin_artist(id).await?
        } else {
            let Some(hit) = exact_candidate(&self.origin_search(name).await?, name) else {
                return Ok(None);
            };
            // Search normally includes the begin area. Some index entries
            // omit it even though the artist record has one.
            if hit["beginArea"].is_null() {
                self.origin_artist(hit["id"].as_str().unwrap_or_default())
                    .await?
            } else {
                hit
            }
        };
        let res = self.resolve_place(&candidate, false).await?;
        if !res.certain {
            return Ok(None);
        }
        let p = &res.places[0];
        let label = label(p);
        if label.chars().count() > 192 || label.chars().any(char::is_control) {
            return Ok(None);
        }
        Ok(Some(Pin {
            label,
            latitude: p["latitude"].as_f64().expect("validated place"),
            longitude: p["longitude"].as_f64().expect("validated place"),
            source: field(&candidate, "sourceUrl")
                .expect("MusicBrainz artist URL")
                .to_owned(),
        }))
    }

    // Re-check the artist, scope, decision and run generation on *both*
    // sides of the network request. Manual edits always win.
    async fn eligible(job: &Job, db: &mut sqlx::SqliteConnection) -> ApiResult<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT a.name FROM origin_artists a JOIN origin_checks c ON a.artist_key=c.artist_key
             JOIN origin_run r ON r.generation=c.generation JOIN enrichment_settings e ON e.id=r.id
             WHERE a.id=? AND c.artist_key=? AND a.mbid IS ? AND r.generation=? AND c.mbid IS a.mbid
             AND r.state='running' AND e.music_brainz AND c.status='pending'
             AND NOT EXISTS(SELECT 1 FROM artist_origins WHERE artist_key=a.artist_key)",
        )
        .bind(job.artist_id)
        .bind(&job.artist_key)
        .bind(&job.mbid)
        .bind(job.generation)
        .fetch_optional(db)
        .await?)
    }

    pub(in crate::enrichment) async fn origin_step(&self) -> ApiResult<Option<Duration>> {
        let Some((generation, retry_at)) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT generation,retry_at FROM origin_run WHERE state='running'",
        )
        .fetch_optional(&self.db)
        .await?
        else {
            return Ok(None);
        };
        if retry_at > now() {
            return Ok(Some(Duration::from_secs((retry_at - now()).unsigned_abs())));
        }
        let job: Option<Job> = sqlx::query_as(
            "SELECT generation,artist_id,artist_key,mbid,attempts FROM origin_checks
             WHERE generation=? AND status='pending' ORDER BY artist_id LIMIT 1",
        )
        .bind(generation)
        .fetch_optional(&self.db)
        .await?;
        let Some(job) = job else {
            sqlx::query("UPDATE origin_run SET state='done',message=NULL,retry_at=0 WHERE generation=? AND state='running'
              AND NOT EXISTS(SELECT 1 FROM origin_checks WHERE generation=origin_run.generation AND status='pending')")
                .bind(generation).execute(&self.db).await?;
            return Ok(None);
        };
        let before = {
            let mut db = self.db.acquire().await?;
            Self::eligible(&job, &mut db).await?
        };
        let result = if let Some(name) = &before {
            self.automatic_pin(name, job.mbid.as_deref()).await
        } else {
            Ok(None)
        };
        let mut retry = 0;
        let mut message = None;
        let (mut status, pin) = match result {
            Ok(Some(pin)) => ("placed", Some(pin)),
            Ok(None) | Err(ApiError::NotFound(_) | ApiError::BadRequest(_)) => ("review", None),
            Err(ApiError::Provider(reason)) => {
                let delay = self
                    .sources
                    .music
                    .retry_in()
                    .await
                    .max(self.sources.places.retry_in().await);
                retry = now() + i64::try_from(delay.as_secs() + 1).unwrap_or(60).max(15);
                message = Some(reason);
                (
                    if job.attempts < 2 {
                        "pending"
                    } else {
                        "failed"
                    },
                    None,
                )
            }
            Err(e) => return Err(e),
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if before.is_none() || Self::eligible(&job, &mut tx).await? != before {
            status = "skipped";
            retry = 0;
            message = None;
        } else if let Some(p) = pin {
            sqlx::query("INSERT INTO artist_origins(artist_key,label,latitude,longitude,source) VALUES(?,?,?,?,?)")
                .bind(&job.artist_key).bind(p.label).bind(p.latitude).bind(p.longitude).bind(p.source)
                .execute(&mut *tx).await?;
        }
        sqlx::query("UPDATE origin_checks SET attempts=attempts+1,status=? WHERE generation=? AND artist_key=?
          AND status='pending' AND mbid IS ? AND artist_id=?")
            .bind(status).bind(job.generation).bind(job.artist_key).bind(job.mbid).bind(job.artist_id)
            .execute(&mut *tx).await?;
        sqlx::query(
            "UPDATE origin_run SET retry_at=?,message=? WHERE generation=? AND state='running'",
        )
        .bind(retry)
        .bind(message)
        .bind(generation)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(Duration::ZERO))
    }
}

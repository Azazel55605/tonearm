//! Optional recording identification. File tags and administrator decisions
//! survive rescans of unchanged files, independently of album matching.
mod lookup;
#[cfg(test)]
mod tests;
mod worker;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, types::Json};
use utoipa::ToSchema;

use super::Enrichment;
use crate::api::providers::credentials;
use crate::error::{ApiError, ApiResult};
pub(super) use lookup::Failure;

const PURPOSE: &str = "library/acoustid/v1";
const RELINK: &str = "Enter the AcoustID keys again.";

#[derive(Serialize, Deserialize)]
struct Keys {
    app: String,
    user: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct AcoustidOptions {
    enabled: bool,
    mode: AcoustidMode,
    /// Write-only. Omit either key to keep the current value.
    application_key: Option<String>,
    user_key: Option<String>,
    #[serde(default)]
    forget_keys: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub(crate) enum AcoustidMode {
    Missing,
    Manual,
}

#[derive(FromRow)]
struct Settings {
    enabled: bool,
    mode: AcoustidMode,
    credentials: Option<Vec<u8>>,
    revision: i64,
    resume_at: i64,
    message: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AcoustidSummary {
    enabled: bool,
    mode: AcoustidMode,
    has_application_key: bool,
    has_user_key: bool,
    message: Option<String>,
    tagged: i64,
    fingerprints: i64,
    unindexed: i64,
    pending: i64,
    matched: i64,
    missing: i64,
    failed: i64,
    review_count: i64,
    review: Vec<RecordingMatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordingCandidate {
    recording_id: String,
    acoustid_id: String,
    title: String,
    artist: String,
    duration: Option<i64>,
    score: f64,
}

#[derive(Debug, Serialize, FromRow, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordingMatch {
    pub track_id: i64,
    title: String,
    artist: String,
    album: String,
    duration_ms: i64,
    tagged_id: Option<String>,
    has_fingerprint: bool,
    tagged_recording: Option<String>,
    enabled: bool,
    status: String,
    source: Option<String>,
    recording_id: Option<String>,
    #[sqlx(json)]
    candidates: Vec<RecordingCandidate>,
}

#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum RecordingDecision {
    Lookup,
    Select { recording_id: String },
    Ignore,
}

macro_rules! details {
    () => {
        "SELECT t.id AS track_id,t.title,a.name AS artist,b.title AS album,t.duration_ms,
         g.acoustid_id AS tagged_id,g.fingerprint IS NOT NULL AS has_fingerprint,
         t.musicbrainz_recording_id AS tagged_recording,s.enabled,
         CASE WHEN g.track_id IS NULL THEN 'unindexed' ELSE COALESCE(m.status,'pending') END AS status,
         m.source,m.recording_id,COALESCE(m.candidates,'[]') AS candidates
         FROM tracks t JOIN artists a ON a.id=t.artist_id JOIN albums b ON b.id=t.album_id
         LEFT JOIN recording_tags g ON g.track_id=t.id LEFT JOIN recording_matches m ON m.track_id=t.id
         CROSS JOIN acoustid_settings s"
    };
}

impl Enrichment {
    async fn acoustic_settings(&self) -> ApiResult<Settings> {
        Ok(sqlx::query_as("SELECT * FROM acoustid_settings WHERE id=1")
            .fetch_one(&self.db)
            .await?)
    }

    fn keys(&self, encrypted: Vec<u8>) -> ApiResult<Keys> {
        let key = credentials::file_key(&self.config_dir, "acoustid.key", false, RELINK)?;
        credentials::open(&key, RELINK, 0, PURPOSE, encrypted)
    }

    pub(crate) async fn configure_acoustid(&self, options: AcoustidOptions) -> ApiResult<()> {
        let old = self.acoustic_settings().await?;
        let mut encrypted = old.credentials;
        if options.forget_keys {
            encrypted = None;
        } else if options.application_key.is_some() || options.user_key.is_some() {
            let mut keys = if let Some(data) = encrypted
                .filter(|_| options.application_key.is_none() || options.user_key.is_none())
            {
                self.keys(data)?
            } else {
                Keys {
                    app: String::new(),
                    user: None,
                }
            };
            if let Some(app) = options.application_key {
                app.trim().clone_into(&mut keys.app);
            }
            if let Some(user) = options.user_key {
                keys.user = Some(user.trim().to_owned()).filter(|s| !s.is_empty());
            }
            for value in [Some(&keys.app), keys.user.as_ref()].into_iter().flatten() {
                if value.is_empty()
                    || value.len() > 256
                    || !value.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err(ApiError::BadRequest("Check the AcoustID keys.".into()));
                }
            }
            let key = credentials::file_key(&self.config_dir, "acoustid.key", true, RELINK)?;
            encrypted = Some(credentials::seal(&key, 0, PURPOSE, &keys)?);
        }
        let enabled = options.enabled && !options.forget_keys;
        if enabled && encrypted.is_none() {
            return Err(ApiError::BadRequest(
                "Add an AcoustID application key first.".into(),
            ));
        }
        let saved = sqlx::query(
            "UPDATE acoustid_settings SET enabled=?,mode=?,credentials=?,message=NULL,
            revision=revision+1 WHERE id=1 AND revision=?",
        )
        .bind(enabled)
        .bind(options.mode)
        .bind(encrypted)
        .bind(old.revision)
        .execute(&self.db)
        .await?;
        if saved.rows_affected() == 0 {
            return Err(ApiError::Conflict(
                "AcoustID settings changed. Refresh and try again.".into(),
            ));
        }
        self.recording_wake.notify_one();
        Ok(())
    }

    pub(crate) async fn acoustid_summary(&self) -> ApiResult<AcoustidSummary> {
        let settings = self.acoustic_settings().await?;
        let mut message = settings.message;
        let keys = settings.credentials.and_then(|data| {
            self.keys(data)
                .map_err(|_| message = Some(RELINK.into()))
                .ok()
        });
        let (tagged, fingerprints, unindexed): (i64, i64, i64) = sqlx::query_as(
            "SELECT count(g.acoustid_id),count(g.fingerprint),count(*)-count(g.track_id)
             FROM tracks t LEFT JOIN recording_tags g ON g.track_id=t.id",
        )
        .fetch_one(&self.db)
        .await?;
        let (matched, missing, failed, review_count): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(recording_id),count(*) FILTER(WHERE status='missing'),
             count(*) FILTER(WHERE status='failed'),count(*) FILTER(WHERE status='review')
             FROM recording_matches",
        )
        .fetch_one(&self.db)
        .await?;
        let pending = sqlx::query_scalar("SELECT count(*) FROM recording_lookups")
            .fetch_one(&self.db)
            .await?;
        let review = sqlx::query_as(concat!(
            details!(),
            " WHERE m.status='review' ORDER BY t.id LIMIT 10"
        ))
        .fetch_all(&self.db)
        .await?;
        Ok(AcoustidSummary {
            enabled: settings.enabled,
            mode: settings.mode,
            has_application_key: keys.is_some(),
            has_user_key: keys.is_some_and(|k| k.user.is_some()),
            message,
            tagged,
            fingerprints,
            unindexed,
            pending,
            matched,
            missing,
            failed,
            review_count,
            review,
        })
    }

    pub(crate) async fn recording(&self, id: i64) -> ApiResult<RecordingMatch> {
        sqlx::query_as(concat!(details!(), " WHERE t.id=?"))
            .bind(id)
            .fetch_optional(&self.db)
            .await?
            .ok_or(ApiError::NotFound("track"))
    }

    pub(crate) async fn decide_recording(
        &self,
        id: i64,
        choice: RecordingDecision,
    ) -> ApiResult<RecordingMatch> {
        let mut tx = self.db.begin().await?;
        // Invalidate a running job before reading the candidates to select.
        let changed =
            sqlx::query("UPDATE recording_tags SET token=randomblob(16) WHERE track_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        let recording: RecordingMatch = sqlx::query_as(concat!(details!(), " WHERE t.id=?"))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound("track"))?;
        if changed.rows_affected() == 0 {
            return Err(ApiError::Conflict(
                "Scan the library to read this file’s tags first.".into(),
            ));
        }
        match choice {
            RecordingDecision::Select { recording_id } => {
                let candidate = recording
                    .candidates
                    .iter()
                    .find(|c| c.recording_id == recording_id)
                    .ok_or_else(|| ApiError::BadRequest("Choose a listed recording.".into()))?;
                if recording
                    .tagged_recording
                    .as_ref()
                    .is_some_and(|id| !id.eq_ignore_ascii_case(&recording_id))
                {
                    return Err(ApiError::Conflict(
                        "The file already identifies a different recording.".into(),
                    ));
                }
                sqlx::query(
                    "UPDATE recording_matches SET status='selected',recording_id=?,acoustid_id=?,
                     artist=?,title=? WHERE track_id=?",
                )
                .bind(&candidate.recording_id)
                .bind(&candidate.acoustid_id)
                .bind(&candidate.artist)
                .bind(&candidate.title)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            RecordingDecision::Lookup | RecordingDecision::Ignore => {
                let status = if matches!(choice, RecordingDecision::Lookup) {
                    if !recording.enabled {
                        return Err(ApiError::Conflict("Enable AcoustID first.".into()));
                    }
                    "queued"
                } else {
                    "ignored"
                };
                sqlx::query(
                    "INSERT INTO recording_matches(track_id,status,manual) VALUES(?,?,1)
                     ON CONFLICT(track_id) DO UPDATE SET status=excluded.status,manual=1,
                     recording_id=NULL,acoustid_id=NULL,artist=NULL,title=NULL,candidates='[]',
                     source=NULL,attempts=0,retry_at=0",
                )
                .bind(id)
                .bind(status)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
        self.recording_wake.notify_one();
        self.wake.notify_one();
        self.recording(id).await
    }
}

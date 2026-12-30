use std::io::Cursor;
use std::sync::Weak;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection};
use utoipa::ToSchema;

use super::musicbrainz::{self, Candidate, Release, valid_id};
use super::{Enrichment, OnlineSources};
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::scanner::Scanner;

const WEEK: i64 = 7 * 86_400;
const RETRY: i64 = 900;

#[derive(Debug, FromRow, PartialEq)]
pub(super) struct Album {
    id: i64,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
    tagged: Option<String>,
    artwork_id: Option<i64>,
    release_id: Option<String>,
    group_id: Option<String>,
    status: String,
    lookup_after: i64,
    cover_after: i64,
    cover_source: Option<String>,
    candidates: String,
}

#[derive(Debug, FromRow, PartialEq)]
pub(super) struct LocalTrack {
    id: i64,
    pub title: String,
    pub duration_ms: i64,
    pub number: Option<i64>,
    pub disc: Option<i64>,
    pub recording: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlbumMatch {
    album_id: i64,
    title: String,
    artist: String,
    status: String,
    release_id: Option<String>,
    cover_source: Option<String>,
    candidates: Vec<Candidate>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum MatchAction {
    Select {
        #[serde(rename = "releaseId")]
        release_id: String,
    },
    Ignore,
    Retry,
}

impl Album {
    async fn load(conn: &mut SqliteConnection, id: i64) -> ApiResult<Self> {
        sqlx::query_as("SELECT a.id,a.title,ar.name AS artist,a.year,a.artwork_id,a.musicbrainz_release_id AS tagged,
            m.release_id,m.group_id,COALESCE(m.status,'pending') AS status,m.cover_source,
            COALESCE(m.lookup_after,0) AS lookup_after,COALESCE(m.cover_after,0) AS cover_after,
            COALESCE(m.candidates,'[]') AS candidates
            FROM albums a JOIN artists ar ON ar.id=a.artist_id LEFT JOIN album_matches m ON m.album_id=a.id WHERE a.id=?")
            .bind(id).fetch_optional(conn).await?.ok_or(ApiError::NotFound("album"))
    }

    async fn tracks(&self, conn: &mut SqliteConnection) -> ApiResult<Vec<LocalTrack>> {
        Ok(sqlx::query_as(
            "SELECT t.id,t.title,t.duration_ms,t.track_number AS number,t.disc_number AS disc,
            COALESCE(NULLIF(t.musicbrainz_recording_id,''),r.recording_id) AS recording
            FROM tracks t LEFT JOIN recording_matches r ON r.track_id=t.id WHERE t.album_id=? ORDER BY t.id",
        )
        .bind(self.id)
        .fetch_all(conn)
        .await?)
    }

    fn release(&self) -> Option<&str> {
        self.release_id
            .as_deref()
            .or(self.tagged.as_deref())
            .filter(|s| valid_id(s))
    }

    fn result(&self) -> AlbumMatch {
        AlbumMatch {
            album_id: self.id,
            title: self.title.clone(),
            artist: self.artist.clone(),
            status: self.status.clone(),
            release_id: self.release().map(str::to_owned),
            cover_source: self.cover_source.clone(),
            candidates: serde_json::from_str(&self.candidates).unwrap_or_default(),
        }
    }
}

impl Enrichment {
    async fn album(&self, id: i64) -> ApiResult<Album> {
        Album::load(&mut *self.db.acquire().await?, id).await
    }

    pub async fn details(&self, id: i64) -> ApiResult<AlbumMatch> {
        Ok(self.album(id).await?.result())
    }

    async fn available(&self) -> ApiResult<OnlineSources> {
        let mut sources = self.settings().await?;
        if sources.music_brainz && self.sources.music.cooling_down().await {
            sources.music_brainz = false;
        }
        if sources.cover_art && self.sources.art.cooling_down().await {
            sources.cover_art = false;
        }
        Ok(sources)
    }

    pub(super) fn album_lock(&self, id: i64) -> &tokio::sync::Mutex<()> {
        &self.album_locks[usize::try_from(id).unwrap_or_default() % self.album_locks.len()]
    }

    // Work in bounded pages, outside scanner and playback tasks. Do not hold
    // a database connection across a network request.
    pub(super) async fn process_queue(&self, weak: &Weak<Scanner>) -> ApiResult<()> {
        let mut after = 0;
        'pages: loop {
            let options = self.available().await?;
            if !options.music_brainz && !options.cover_art {
                return Ok(());
            }
            let ids: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM album_lookups WHERE id>? AND ((? AND metadata_at<=?) OR (? AND cover_at<=?))
                ORDER BY id LIMIT 64",
            )
            .bind(after)
            .bind(options.music_brainz)
            .bind(now())
            .bind(options.cover_art)
            .bind(now())
            .fetch_all(&self.db)
            .await?;
            if ids.is_empty() && self.priority.lock().await.is_empty() {
                return Ok(());
            }
            let mut ids = ids.into_iter();
            loop {
                // A manual selection should not wait behind the rest of the library.
                let priority = self.priority.lock().await.pop_first();
                let Some(id) = priority.or_else(|| ids.next()) else {
                    break;
                };
                let Some(scanner) = weak.upgrade() else {
                    return Ok(());
                };
                if scanner.running().await.is_some() {
                    return Ok(());
                }
                let _guard = self.album_lock(id).lock().await;
                // Rebuild the remaining page if a service is backing off.
                // The other source can keep working on tagged releases.
                if self.available().await? != options {
                    continue 'pages;
                }
                if priority.is_none() {
                    after = id;
                }
                if let Err(e) = self.process(&scanner, id, options).await
                    && !matches!(e, ApiError::NotFound(_))
                {
                    tracing::warn!(album=id,error=%e,"album lookup skipped");
                }
            }
        }
    }

    async fn process(&self, scanner: &Scanner, id: i64, options: OnlineSources) -> ApiResult<()> {
        let mut album = self.album(id).await?;
        if album.status == "ignored" {
            return Ok(());
        }
        if options.music_brainz && album.lookup_after <= now() {
            if let Err(e) = self.match_album(&album, None).await {
                if !matches!(e, ApiError::Provider(_)) {
                    return Err(e);
                }
                sqlx::query("INSERT INTO album_matches(album_id,status,lookup_after) SELECT id,'retry',? FROM albums WHERE id=?
                    ON CONFLICT(album_id) DO UPDATE SET lookup_after=excluded.lookup_after,
                    status=CASE WHEN status='pending' THEN 'retry' ELSE status END")
                    .bind(now()+RETRY).bind(id).execute(&self.db).await?;
                tracing::debug!(album = id, "MusicBrainz lookup deferred");
            }
            album = self.album(id).await?;
        }
        if options.cover_art
            && album.artwork_id.is_none()
            && album.cover_after <= now()
            && album.release().is_some()
            && self.settings().await?.cover_art
        {
            self.cover(scanner, &album).await?;
        }
        Ok(())
    }

    async fn match_album(&self, album: &Album, chosen: Option<&str>) -> ApiResult<()> {
        let tracks = album.tracks(&mut *self.db.acquire().await?).await?;
        let remote = &self.sources.music;
        let selected = chosen.is_some() || album.status == "selected";
        let tagged = album.tagged.as_deref().filter(|s| valid_id(s));
        let id = if selected {
            chosen.or(album.release())
        } else {
            tagged
        };
        let (release, candidates) = if let Some(id) = id {
            let r = musicbrainz::lookup(remote, id).await?;
            if selected && r.is_none() {
                return Err(ApiError::NotFound("MusicBrainz release"));
            }
            (r, Vec::new())
        } else {
            musicbrainz::search(remote, album, &tracks).await?
        };
        let status = match (&release, selected, candidates.is_empty()) {
            (Some(_), true, _) => "selected",
            (Some(_), false, _) => "matched",
            (None, _, false) => "review",
            (None, _, true) => "missing",
        };
        self.publish(album, &tracks, release.as_ref(), status, &candidates)
            .await
    }

    async fn publish(
        &self,
        album: &Album,
        tracks: &[LocalTrack],
        release: Option<&Release>,
        status: &str,
        candidates: &[Candidate],
    ) -> ApiResult<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        // Never attach a result to a different edition, a re-used row ID or
        // tracks which have changed while MusicBrainz was processing a query.
        if &Album::load(&mut tx, album.id).await? != album || album.tracks(&mut tx).await? != tracks
        {
            return Err(ApiError::Conflict("The album changed. Try again.".into()));
        }
        let release_id = release
            .map(|r| r.id.as_str())
            .or_else(|| album.tagged.as_deref().filter(|s| valid_id(s)));
        let group = release.and_then(Release::group);
        if album.release() != release_id && album.cover_source.is_some() {
            sqlx::query("UPDATE albums SET artwork_id=NULL WHERE id=? AND artwork_id=?")
                .bind(album.id)
                .bind(album.artwork_id)
                .execute(&mut *tx)
                .await?;
        }
        let retry = if status == "missing" {
            now() + WEEK
        } else {
            i64::MAX
        };
        let candidates =
            serde_json::to_string(candidates).map_err(|e| ApiError::Internal(e.to_string()))?;
        sqlx::query("INSERT INTO album_matches(album_id,release_id,group_id,year,genre,status,candidates,lookup_after)
            VALUES (?,?,?,?,?,?,?,?) ON CONFLICT(album_id) DO UPDATE SET
            cover_after=CASE WHEN release_id IS NOT excluded.release_id OR group_id IS NOT excluded.group_id
                THEN 0 ELSE cover_after END,
            release_id=excluded.release_id,group_id=excluded.group_id,year=excluded.year,genre=excluded.genre,
            status=excluded.status,candidates=excluded.candidates,lookup_after=excluded.lookup_after")
            .bind(album.id).bind(release_id).bind(group).bind(release.and_then(Release::year))
            .bind(release.and_then(Release::genre)).bind(status).bind(candidates).bind(retry)
            .execute(&mut *tx).await?;
        sqlx::query("DELETE FROM track_matches WHERE album_id=?")
            .bind(album.id)
            .execute(&mut *tx)
            .await?;
        if let Some(release) = release {
            for track in tracks {
                if let Some((disc, number, id)) = release.locate(track) {
                    sqlx::query("INSERT INTO track_matches(track_id,album_id,recording_id,disc_number,track_number) VALUES(?,?,?,?,?)")
                        .bind(track.id).bind(album.id).bind(id).bind(disc).bind(number).execute(&mut *tx).await?;
                }
            }
            sqlx::query("UPDATE download_revision SET revision=revision+1")
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn decide(&self, id: i64, action: MatchAction) -> ApiResult<AlbumMatch> {
        let _guard = self.album_lock(id).lock().await;
        let album = self.album(id).await?;
        if let MatchAction::Select { ref release_id } = action {
            if !self.settings().await?.music_brainz {
                return Err(ApiError::BadRequest(
                    "Enable MusicBrainz in Folders & scans first.".into(),
                ));
            }
            self.match_album(&album, Some(release_id)).await?;
            // Return the chosen metadata immediately. Cover retrieval runs
            // independently so that an archive outage cannot undo a match.
        } else {
            let mut tx = self.db.begin().await?;
            sqlx::query("DELETE FROM album_matches WHERE album_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            if matches!(action, MatchAction::Ignore) {
                sqlx::query("INSERT INTO album_matches(album_id,status) VALUES (?,'ignored')")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
        }
        if !matches!(action, MatchAction::Ignore) {
            self.priority.lock().await.insert(id);
            self.wake.notify_one();
        }
        self.details(id).await
    }
}

impl Enrichment {
    async fn archive(&self, album: &Album) -> ApiResult<Option<(Vec<u8>, String)>> {
        for (kind, mbid) in [
            ("release", album.release()),
            ("release-group", album.group_id.as_deref()),
        ] {
            let Some(id) = mbid.filter(|s| valid_id(s)) else {
                continue;
            };
            let path = format!("/{kind}/{id}/front-1200");
            if let Some(bytes) = self.sources.art.get(&path, &[], 8 * 1024 * 1024).await? {
                // Check dimensions before the shared artwork code decodes the image.
                let dimensions = image::ImageReader::new(Cursor::new(&bytes))
                    .with_guessed_format()
                    .ok()
                    .and_then(|r| r.into_dimensions().ok());
                if !matches!(dimensions, Some((1..=4096, 1..=4096))) {
                    return Err(ApiError::Provider(
                        "Cover Art Archive returned an invalid image.",
                    ));
                }
                return Ok(Some((bytes, path)));
            }
        }
        Ok(None)
    }

    async fn cover(&self, scanner: &Scanner, album: &Album) -> ApiResult<()> {
        let result = self.archive(album).await;
        let (cover, after) = match result {
            Ok(Some((bytes, path))) => {
                let source = format!("https://coverartarchive.org{path}");
                let cover = scanner.store_artwork(bytes, "file", &source).await?;
                (Some((cover, source)), i64::MAX)
            }
            Ok(None) => (None, now() + WEEK),
            Err(_) => (None, now() + RETRY),
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if &Album::load(&mut tx, album.id).await? != album {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO album_matches(album_id,cover_after) VALUES(?,?)
            ON CONFLICT(album_id) DO UPDATE SET cover_after=excluded.cover_after",
        )
        .bind(album.id)
        .bind(after)
        .execute(&mut *tx)
        .await?;
        if let Some((id, source)) = cover {
            sqlx::query("UPDATE albums SET artwork_id=? WHERE id=? AND artwork_id IS NULL")
                .bind(id)
                .bind(album.id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE album_matches SET cover_id=?,cover_source=? WHERE album_id=?")
                .bind(id)
                .bind(source)
                .bind(album.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

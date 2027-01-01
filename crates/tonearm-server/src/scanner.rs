//! Library scans as a background job.
//!
//! A scan walks every library folder, compares it with the index and then
//! re-reads only the **folders** that contain a new, changed or deleted file
//! (an album's tracks, CUE sheet and cover usually share a folder, and they
//! affect each other). Unchanged folders are not touched, so a rescan with no
//! changes writes nothing. Track ids stay the same across rescans: a track is
//! identified by its file and its start position.
//!
//! Progress is published on a broadcast channel; the API forwards it over a
//! WebSocket.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use sqlx::{Sqlite, SqlitePool, Transaction};
use tokio::sync::{Mutex, broadcast};
use tonearm_library::artwork::{self, ArtworkSource};
use tonearm_library::directory::{NewTrack, read_dir_files};
use tonearm_library::scan::{self, FileKind, FoundFile, KnownFile};
use utoipa::ToSchema;

use crate::artwork_store::ArtworkStore;
use crate::db::now;
use crate::error::ApiError;

pub(crate) mod changes;
use changes::Plan;

pub use tonearm_library::directory::{UNKNOWN_ALBUM, UNKNOWN_ARTIST};

/// Live progress of a scan.
#[derive(Debug, Clone, Default, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub job_id: i64,
    /// `running`, `completed`, `failed` or `cancelled`.
    pub status: String,
    /// `walking`, `reading`, `cleaning` or `done`.
    pub phase: String,
    pub files_found: i64,
    /// Files in folders that needed reading.
    pub files_to_read: i64,
    pub files_done: i64,
    pub added: i64,
    pub updated: i64,
    pub removed: i64,
    pub errors: i64,
    pub message: Option<String>,
}

/// Starts scans and makes sure only one runs at a time.
#[allow(missing_debug_implementations)] // holds a pool and channels
pub struct Scanner {
    db: SqlitePool,
    store: ArtworkStore,
    events: broadcast::Sender<ScanProgress>,
    pub(crate) current: Mutex<Option<i64>>,
    cancel: AtomicBool,
}

impl Scanner {
    #[must_use]
    pub fn new(db: SqlitePool, store: ArtworkStore) -> Arc<Self> {
        let (events, _) = broadcast::channel(256);
        Arc::new(Self {
            db,
            store,
            events,
            current: Mutex::new(None),
            cancel: AtomicBool::new(false),
        })
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<ScanProgress> {
        self.events.subscribe()
    }

    /// The id of the running scan, if any.
    pub async fn running(&self) -> Option<i64> {
        *self.current.lock().await
    }

    /// Marks scans left `running` by a crash or restart as failed.
    ///
    /// # Errors
    /// Returns an error if the database write fails.
    pub async fn recover(&self) -> Result<(), sqlx::Error> {
        let now = now();
        sqlx::query!(
            "UPDATE scan_jobs SET status = 'failed', finished_at = ?, message = 'The server stopped during the scan.'
             WHERE status = 'running'",
            now
        )
        .execute(&self.db)
        .await?;
        Ok(())
    }

    /// Starts a scan in the background and returns its id.
    ///
    /// # Errors
    /// Returns [`ApiError::Conflict`] if a scan is already running.
    pub async fn start(
        self: &Arc<Self>,
        full: bool,
        started_by: Option<i64>,
    ) -> Result<i64, ApiError> {
        self.start_in(full, started_by, None).await
    }

    pub(crate) async fn start_in(
        self: &Arc<Self>,
        full: bool,
        started_by: Option<i64>,
        scope: Option<(i64, String)>,
    ) -> Result<i64, ApiError> {
        let mut current = self.current.lock().await;
        if current.is_some() {
            return Err(ApiError::Conflict("A scan is already running.".into()));
        }
        let now = now();
        let id = sqlx::query_scalar!(
            "INSERT INTO scan_jobs (status, full_rescan, started_at, started_by) VALUES ('running', ?, ?, ?) RETURNING id",
            full,
            now,
            started_by
        )
        .fetch_one(&self.db)
        .await?;
        *current = Some(id);
        self.cancel.store(false, Ordering::SeqCst);
        drop(current);

        let me = Arc::clone(self);
        tokio::spawn(async move {
            let mut progress = ScanProgress {
                job_id: id,
                status: "running".into(),
                phase: "walking".into(),
                ..ScanProgress::default()
            };
            me.publish(&progress);
            let result = me.run(full, scope, &mut progress).await;
            progress.phase = "done".into();
            match result {
                Ok(()) if me.cancel.load(Ordering::SeqCst) => progress.status = "cancelled".into(),
                Ok(()) => progress.status = "completed".into(),
                Err(e) => {
                    tracing::error!(error = ?e, "scan failed");
                    progress.status = "failed".into();
                    progress.message = Some(e.to_string());
                }
            }
            if let Err(e) = me.save(&progress, true).await {
                tracing::error!(error = %e, "could not record scan result");
            }
            *me.current.lock().await = None;
            me.publish(&progress);
            tracing::info!(
                job = id,
                status = %progress.status,
                added = progress.added,
                updated = progress.updated,
                removed = progress.removed,
                errors = progress.errors,
                "scan finished"
            );
        });
        Ok(id)
    }

    /// Asks the running scan to stop after the current folder.
    pub async fn cancel(&self) -> bool {
        let running = self.current.lock().await.is_some();
        if running {
            self.cancel.store(true, Ordering::SeqCst);
        }
        running
    }

    fn publish(&self, p: &ScanProgress) {
        let _ = self.events.send(p.clone());
    }

    async fn save(&self, p: &ScanProgress, finished: bool) -> Result<(), sqlx::Error> {
        let finished_at = finished.then(now);
        let files_done = p.files_done;
        sqlx::query!(
            "UPDATE scan_jobs SET status = ?, finished_at = COALESCE(?, finished_at), files_found = ?,
             files_done = ?, added = ?, updated = ?, removed = ?, errors = ?, message = ? WHERE id = ?",
            p.status,
            finished_at,
            p.files_found,
            files_done,
            p.added,
            p.updated,
            p.removed,
            p.errors,
            p.message,
            p.job_id
        )
        .execute(&self.db)
        .await?;
        Ok(())
    }

    async fn walk_roots(
        &self,
        roots: &[RootRow],
        scope: Option<&(i64, String)>,
        full: bool,
        progress: &mut ScanProgress,
    ) -> Result<Vec<Plan>, ApiError> {
        let mut plans = Vec::new();
        for root in roots {
            if scope.is_some_and(|(id, _)| *id != root.id) {
                continue;
            }
            let base = PathBuf::from(&root.path);
            let path = scope.map_or_else(|| base.clone(), |(_, path)| base.join(path));
            let subtree = path.clone();
            let exclude: Vec<PathBuf> = sqlx::query_scalar!(
                "SELECT path FROM library_excludes WHERE root_id = ?",
                root.id
            )
            .fetch_all(&self.db)
            .await?
            .into_iter()
            .map(PathBuf::from)
            .collect();
            let (found, walk_errors, identity, lyrics) =
                tokio::task::spawn_blocking(move || changes::walk(&base, &path, &exclude))
                    .await
                    .map_err(|e| ApiError::Internal(e.to_string()))?;
            let empty = !found.iter().any(|f| f.kind == FileKind::Audio);
            if let Some(issue) = changes::availability(
                &self.db,
                root,
                scope.is_none_or(|(_, rel)| rel.is_empty()),
                identity,
                empty,
                &walk_errors,
            )
            .await?
            {
                progress.errors += 1;
                progress.message = Some(issue);
                continue;
            }
            progress.files_found += i64::try_from(found.len()).unwrap_or(0);

            let known = self
                .known_files(root.id, &subtree, full, &found, &lyrics)
                .await?;
            let changes = scan::diff(&known, found.clone());
            plans.push(Plan {
                root_id: root.id,
                found,
                changes,
                lyrics,
            });
        }

        Ok(plans)
    }

    async fn known_files(
        &self,
        root_id: i64,
        subtree: &Path,
        full: bool,
        found: &[FoundFile],
        lyrics: &HashSet<PathBuf>,
    ) -> Result<HashMap<PathBuf, KnownFile>, ApiError> {
        let mut known_rows = sqlx::query!(
            "SELECT id, path, size, mtime, mtime_ns FROM files WHERE root_id = ?",
            root_id
        )
        .fetch_all(&self.db)
        .await?;
        // On upgrade, establish a fractional baseline only for unchanged
        // legacy timestamps. Don't rehash the library or reset analysis.
        if known_rows.iter().any(|r| r.mtime_ns.is_none()) {
            let current: HashMap<_, _> =
                found.iter().map(|f| (f.path.as_path(), f.mtime)).collect();
            let mut baseline = Vec::new();
            for row in &mut known_rows {
                if row.mtime_ns.is_none()
                    && let Some(&time) = current.get(Path::new(&row.path))
                    && time / 1_000_000_000 == row.mtime
                {
                    let nanos = time % 1_000_000_000;
                    row.mtime_ns = Some(nanos);
                    baseline.push((row.id, nanos));
                }
            }
            for chunk in baseline.chunks(1000) {
                sqlx::query(
                    "UPDATE files SET mtime_ns=j.value->>1 FROM json_each(?) j
                        WHERE files.id=j.value->>0 AND mtime_ns IS NULL",
                )
                .bind(sqlx::types::Json(chunk))
                .execute(&self.db)
                .await?;
            }
        }
        // Libraries indexed before recording tags or structured credits need one
        // local re-read, even on an incremental scan.
        let unindexed: HashSet<String> = sqlx::query_scalar(
                "SELECT DISTINCT f.path FROM files f JOIN tracks t ON t.file_id=f.id
                 LEFT JOIN recording_tags g ON g.track_id=t.id LEFT JOIN track_extras x ON x.track_id=t.id
                 WHERE f.root_id=? AND (g.track_id IS NULL OR x.track_id IS NULL)",
            )
            .bind(root_id)
            .fetch_all(&self.db)
            .await?
            .into_iter()
            .collect();
        let facts = changes::facts(&self.db, root_id).await?;
        let known: HashMap<PathBuf, KnownFile> = known_rows
            .into_iter()
            .filter(|r| Path::new(&r.path).starts_with(subtree))
            .map(|r| {
                let refresh = full
                    || unindexed.contains(&r.path)
                    || (FileKind::of(Path::new(&r.path)) == Some(FileKind::Audio)
                        && facts.get(&r.path).is_none_or(|has_lyrics| {
                            *has_lyrics != lyrics.contains(&Path::new(&r.path).with_extension(""))
                        }));
                (
                    PathBuf::from(r.path),
                    KnownFile {
                        size: u64::try_from(r.size).unwrap_or(0),
                        // A full rescan treats everything as changed.
                        mtime: if refresh {
                            i64::MIN
                        } else {
                            r.mtime
                                .saturating_mul(1_000_000_000)
                                .saturating_add(r.mtime_ns.unwrap_or_default())
                        },
                    },
                )
            })
            .collect();
        Ok(known)
    }

    async fn run(
        &self,
        full: bool,
        scope: Option<(i64, String)>,
        progress: &mut ScanProgress,
    ) -> Result<(), ApiError> {
        let roots = sqlx::query_as!(
            RootRow,
            r#"SELECT id AS "id!", path FROM library_roots ORDER BY id"#
        )
        .fetch_all(&self.db)
        .await?;
        if roots.is_empty() {
            progress.message = Some("No library folders yet. Add one to scan it.".into());
        }

        // Walk every root first so the total is known before reading starts.
        let mut plans = self
            .walk_roots(&roots, scope.as_ref(), full, progress)
            .await?;
        // Cross-folder moves must be recognised even on a scoped rescan.
        // Look outside the subtree only when the file set changed.
        if scope.is_some()
            && plans
                .iter()
                .any(|p| !p.changes.added.is_empty() || !p.changes.removed.is_empty())
        {
            progress.files_found = 0;
            let mut all = self.walk_roots(&roots, None, false, progress).await?;
            for plan in &mut all {
                if let Some(partial) = plans.iter().find(|p| p.root_id == plan.root_id) {
                    plan.changes.changed.clone_from(&partial.changes.changed);
                }
            }
            plans = all;
        }
        let mut dirs_total = plan_dirs(&plans);
        if self.cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let held = changes::review(&self.db, &plans, scope.is_none(), &self.cancel).await?;
        if !held.is_empty() {
            progress.message = Some(format!("{} folders held for move review.", held.len()));
        }
        dirs_total.retain(|d| {
            !held.contains(&d.dir)
                && scope.as_ref().is_none_or(|(id, path)| {
                    *id == d.root_id
                        && roots.iter().any(|r| {
                            r.id == *id && d.dir.starts_with(Path::new(&r.path).join(path))
                        })
                })
        });
        progress.files_to_read = dirs_total
            .iter()
            .map(|d| i64::try_from(d.files.len()).unwrap_or(0))
            .sum();
        progress.phase = "reading".into();
        self.save(progress, false).await?;
        self.publish(progress);

        for work in dirs_total {
            if self.cancel.load(Ordering::SeqCst) {
                break;
            }
            let n = i64::try_from(work.files.len()).unwrap_or(0);
            match self.index_dir(&work).await {
                Ok(outcome) => {
                    progress.added += i64::try_from(work.audio_added).unwrap_or(0);
                    progress.updated += i64::try_from(work.audio_changed).unwrap_or(0);
                    progress.removed += outcome.removed_audio;
                    progress.errors += outcome.errors;
                }
                Err(e) => {
                    tracing::error!(dir = %work.dir.display(), error = ?e, "could not index folder");
                    progress.errors += 1;
                }
            }
            progress.files_done += n;
            self.publish(progress);
        }

        if !self.cancel.load(Ordering::SeqCst) {
            for Plan { root_id: root, .. } in &plans {
                if scope.as_ref().is_none_or(|(id, _)| id == root) {
                    changes::index_lyrics(&self.db, *root, &self.cancel).await?;
                }
            }
        }
        progress.phase = "cleaning".into();
        self.publish(progress);
        self.clean_up().await?;
        Ok(())
    }

    /// Removes albums, artists and artwork left without tracks, e.g. after a
    /// library folder was removed.
    ///
    /// # Errors
    /// Returns an error if the database write fails.
    pub async fn clean_up_now(&self) -> Result<(), ApiError> {
        self.clean_up().await
    }

    /// Removes albums, artists and artwork nothing refers to any more.
    async fn clean_up(&self) -> Result<(), ApiError> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query!("DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks)")
            .execute(&mut *tx)
            .await?;
        sqlx::query!(
            "DELETE FROM artists WHERE id NOT IN (SELECT DISTINCT artist_id FROM tracks)
             AND id NOT IN (SELECT DISTINCT artist_id FROM albums)"
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM folder_changes WHERE id <= (SELECT max(id) FROM folder_changes)-20000",
        )
        .execute(&mut *tx)
        .await?;
        let orphans:Vec<String> = sqlx::query_scalar(
            "DELETE FROM artwork WHERE id NOT IN (SELECT artwork_id FROM albums WHERE artwork_id IS NOT NULL)
             AND id NOT IN (SELECT artwork_id FROM local_covers)
             AND id NOT IN (SELECT artwork_id FROM folder_settings WHERE artwork_id IS NOT NULL)
             RETURNING hash"
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            for h in orphans {
                store.remove(&h);
            }
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(())
    }

    async fn index_dir(&self, work: &DirWork) -> Result<DirOutcome, ApiError> {
        // Read everything from disk before opening a transaction.
        let files = work.files.clone();
        let inspect = work.inspect.clone();
        let (read, facts) = tokio::task::spawn_blocking(move || {
            let read = read_dir_files(&files, |p| std::fs::File::open(p));
            let facts = changes::inspect(&inspect);
            (read, facts)
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;

        let now = now();
        // This transaction always indexes a changed folder. Reserve the writer
        // after inspection so a concurrent commit can't invalidate its WAL
        // snapshot before the first write (SQLITE_BUSY_SNAPSHOT).
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;

        let folder = work.dir.to_string_lossy().into_owned();
        let affected: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT t.album_id FROM files f JOIN tracks t ON t.file_id=f.id WHERE f.dir=?",
        )
        .bind(format!("{folder}/"))
        .fetch_all(&mut *tx)
        .await?;
        let mut outcome = DirOutcome {
            removed_audio: remove_files(&mut tx, work).await?,
            errors: 0,
        };

        let file_ids = index_files(&mut tx, work, &read.errors, &facts, now, &mut outcome).await?;

        // Build the folder's tracks.
        let mut kept_tracks: Vec<i64> = Vec::new();
        // Album id -> (bytes or file to read, source kind, source path).
        let mut album_art: HashMap<i64, Option<ArtChoice>> = HashMap::new();
        for t in &read.tracks {
            let Some(&file_id) = file_ids.get(&t.file) else {
                continue;
            };
            let cue_file_id = t.cue.as_ref().and_then(|c| file_ids.get(c).copied());
            let artist_id = artist_id(&mut tx, &t.artist).await?;
            let album_artist_id = artist_id_for_album(&mut tx, t, artist_id).await?;
            let album_id = album_id(&mut tx, t, file_id, album_artist_id, &folder, now).await?;
            let choice = album_art.entry(album_id).or_default();
            if choice.is_none() {
                *choice = ArtChoice::from_track(&read.images, t);
            }
            let id =
                upsert_track(&mut tx, t, file_id, cue_file_id, album_id, artist_id, now).await?;
            kept_tracks.push(id);
        }

        reconcile_albums(
            &mut tx,
            &folder,
            &file_ids,
            &kept_tracks,
            affected,
            &mut album_art,
        )
        .await?;
        tx.commit().await?;

        // Artwork: decode outside the transaction, then link.
        self.link_artwork(&folder, album_art, &mut outcome).await?;
        Ok(outcome)
    }

    async fn link_artwork(
        &self,
        folder: &str,
        album_art: HashMap<i64, Option<ArtChoice>>,
        outcome: &mut DirOutcome,
    ) -> Result<(), ApiError> {
        for (album_id, choice) in album_art {
            let Some(choice) = choice else {
                continue;
            };
            let (bytes, kind, source_path) = match choice {
                ArtChoice::File(p) => match tokio::fs::read(&p).await {
                    Ok(b) => (b, "file", p.to_string_lossy().into_owned()),
                    Err(e) => {
                        outcome.errors += 1;
                        tracing::warn!(path = %p.display(), error = %e, "could not read artwork");
                        continue;
                    }
                },
                ArtChoice::Embedded { data, track_file } => {
                    (data, "embedded", track_file.to_string_lossy().into_owned())
                }
            };
            match self.store_artwork(bytes, kind, &source_path).await {
                Ok(art_id) => {
                    let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
                    sqlx::query(
                        "INSERT INTO local_covers (album_id,artwork_id,folder) VALUES(?,?,?)
                        ON CONFLICT(album_id,folder) DO UPDATE SET artwork_id=excluded.artwork_id",
                    )
                    .bind(album_id)
                    .bind(art_id)
                    .bind(folder)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query!(
                        "UPDATE albums SET artwork_id = ? WHERE id = ?",
                        art_id,
                        album_id
                    )
                    .execute(&mut *tx)
                    .await?;
                    tx.commit().await?;
                }
                Err(e) => {
                    outcome.errors += 1;
                    tracing::warn!(path = %source_path, error = %e, "could not read artwork");
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn store_artwork(
        &self,
        bytes: Vec<u8>,
        source: &str,
        source_path: &str,
    ) -> Result<i64, ApiError> {
        let hash = ArtworkStore::hash(&bytes);
        if let Some(id) = sqlx::query_scalar!("SELECT id FROM artwork WHERE hash = ?", hash)
            .fetch_optional(&self.db)
            .await?
        {
            return Ok(id);
        }
        let store = self.store.clone();
        let h = hash.clone();
        let info = tokio::task::spawn_blocking(move || {
            let info = artwork::inspect(&bytes).map_err(|e| ApiError::BadRequest(e.to_string()))?;
            store.put(&h, &bytes)?;
            Ok::<_, ApiError>(info)
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))??;
        let (dominant, vibrant) = info
            .palette
            .map_or((None, None), |p| (Some(p.dominant), Some(p.vibrant)));
        let now = now();
        let id = sqlx::query_scalar!(
            "INSERT INTO artwork (hash, source, source_path, mime, width, height, palette_dominant, palette_vibrant, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (hash) DO UPDATE SET hash = excluded.hash RETURNING id",
            hash,
            source,
            source_path,
            info.mime,
            info.width,
            info.height,
            dominant,
            vibrant,
            now
        )
        .fetch_one(&self.db)
        .await?;
        Ok(id)
    }
}

/// Works out which folders need reading: those with a new, changed or
/// removed file.
fn plan_dirs(plans: &[Plan]) -> Vec<DirWork> {
    let mut dirs_total = Vec::new();
    for Plan {
        root_id,
        found,
        changes,
        lyrics,
    } in plans
    {
        if changes.is_empty() {
            continue;
        }
        // Group removals once. Comparing every affected folder against the
        // full list of missing paths gets expensive after a subtree moves.
        let mut by_dir = BTreeMap::<&Path, DirWork>::new();
        let new_work = |dir: &Path| DirWork {
            root_id: *root_id,
            dir: dir.to_owned(),
            ..DirWork::default()
        };
        for f in changes.added.iter().chain(&changes.changed) {
            if let Some(dir) = f.path.parent() {
                by_dir.entry(dir).or_insert_with(|| new_work(dir));
            }
        }
        for path in &changes.removed {
            if let Some(dir) = path.parent() {
                by_dir
                    .entry(dir)
                    .or_insert_with(|| new_work(dir))
                    .removed
                    .push(path.clone());
            }
        }
        let added: HashSet<&Path> = changes.added.iter().map(|f| f.path.as_path()).collect();
        let changed: HashSet<&Path> = changes.changed.iter().map(|f| f.path.as_path()).collect();
        for file in found {
            let Some(work) = file.path.parent().and_then(|d| by_dir.get_mut(d)) else {
                continue;
            };
            // Include unchanged siblings (covers and CUE sheets in particular)
            // but only inspect the audio files that are still present and new
            // or changed after a second, cross-root walk.
            work.files.push(file.clone());
            if file.kind == FileKind::Audio {
                if added.contains(file.path.as_path()) {
                    work.audio_added += 1;
                } else if changed.contains(file.path.as_path()) {
                    work.audio_changed += 1;
                } else {
                    continue;
                }
                // Reuse the directory walk instead of probing eight possible
                // sidecar filenames on a network mount for every audio file.
                let has_lyrics = lyrics.contains(&file.path.with_extension(""));
                work.inspect.push((file.path.clone(), has_lyrics));
            }
        }
        dirs_total.extend(by_dir.into_values());
    }
    dirs_total
}

struct RootRow {
    id: i64,
    path: String,
}

enum ArtChoice {
    File(PathBuf),
    Embedded { data: Vec<u8>, track_file: PathBuf },
}

impl ArtChoice {
    fn from_track(images: &[PathBuf], track: &NewTrack) -> Option<Self> {
        artwork::choose(images, &track.tags.pictures).map(|source| match source {
            ArtworkSource::File(path) => Self::File(path),
            ArtworkSource::Embedded(index) => Self::Embedded {
                data: track.tags.pictures[index].data.clone(),
                track_file: track.file.clone(),
            },
        })
    }
}

#[derive(Default)]
struct DirWork {
    root_id: i64,
    inspect: Vec<(PathBuf, bool)>,
    dir: PathBuf,
    files: Vec<FoundFile>,
    removed: Vec<PathBuf>,
    audio_added: usize,
    audio_changed: usize,
}

#[derive(Default)]
struct DirOutcome {
    removed_audio: i64,
    errors: i64,
}

async fn artist_id(tx: &mut Transaction<'_, Sqlite>, name: &str) -> Result<i64, ApiError> {
    if let Some(id) = sqlx::query_scalar!("SELECT id FROM artists WHERE name = ?", name)
        .fetch_optional(&mut **tx)
        .await?
    {
        return Ok(id);
    }
    Ok(sqlx::query_scalar!(
        r#"INSERT INTO artists (name) VALUES (?) RETURNING id AS "id!""#,
        name
    )
    .fetch_one(&mut **tx)
    .await?)
}

async fn artist_id_for_album(
    tx: &mut Transaction<'_, Sqlite>,
    t: &NewTrack,
    track_artist: i64,
) -> Result<i64, ApiError> {
    match &t.album_artist {
        Some(name) => artist_id(tx, name).await,
        None => Ok(track_artist),
    }
}

async fn album_id(
    tx: &mut Transaction<'_, Sqlite>,
    t: &NewTrack,
    file_id: i64,
    artist_id: i64,
    folder: &str,
    now: i64,
) -> Result<i64, ApiError> {
    let release_key = t.tags.musicbrainz_release_id.clone().unwrap_or_default();
    let year = t.tags.year;
    let genre = t.tags.genre.clone();
    let mbid = t.tags.musicbrainz_release_id.clone();
    if let Some(id) = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM albums WHERE artist_id=?1 AND title=?2 AND release_key=coalesce((
            SELECT a.release_key FROM tracks t JOIN albums a ON a.id=t.album_id
            WHERE ?3='' AND t.file_id=?4 AND t.start_ms=?5 AND a.artist_id=?1 AND a.title=?2 AND a.release_key LIKE 'manual:%'
        ),?3)",
    )
    .bind(artist_id)
    .bind(&t.album)
    .bind(&release_key)
    .bind(file_id)
    .bind(t.start_ms)
    .fetch_optional(&mut **tx)
    .await?
    {
        return Ok(id);
    }
    Ok(sqlx::query_scalar!(
        r#"INSERT INTO albums (title, artist_id, release_key, year, genre, musicbrainz_release_id, folder, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        t.album,
        artist_id,
        release_key,
        year,
        genre,
        mbid,
        folder,
        now
    )
    .fetch_one(&mut **tx)
    .await?)
}

async fn upsert_track(
    tx: &mut Transaction<'_, Sqlite>,
    t: &NewTrack,
    file_id: i64,
    cue_file_id: Option<i64>,
    album_id: i64,
    artist_id: i64,
    now: i64,
) -> Result<i64, ApiError> {
    let g = &t.tags;
    let a = &g.audio;
    let track_number = t.track_number.map(i64::from);
    let disc_number = g.disc_number.map(i64::from);
    let sample_rate = a.sample_rate.map(i64::from);
    let bit_depth = a.bit_depth.map(i64::from);
    let channels = a.channels.map(i64::from);
    let bitrate = a.bitrate_kbps.map(i64::from);
    let id = sqlx::query_scalar!(
        r#"INSERT INTO tracks (id, file_id, cue_file_id, album_id, artist_id, title, track_number, disc_number,
            year, genre, composer, duration_ms, start_ms, end_ms, codec, sample_rate, bit_depth, channels,
            bitrate_kbps, lossless, musicbrainz_recording_id, replaygain_track_gain, replaygain_track_peak,
            replaygain_album_gain, replaygain_album_peak, lyrics, created_at, updated_at)
         VALUES ((SELECT last_id + 1 FROM track_id_sequence), ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (file_id, start_ms) DO UPDATE SET
            cue_file_id = excluded.cue_file_id, album_id = excluded.album_id, artist_id = excluded.artist_id,
            title = excluded.title, track_number = excluded.track_number, disc_number = excluded.disc_number,
            year = excluded.year, genre = excluded.genre, composer = excluded.composer,
            duration_ms = excluded.duration_ms, end_ms = excluded.end_ms, codec = excluded.codec,
            sample_rate = excluded.sample_rate, bit_depth = excluded.bit_depth, channels = excluded.channels,
            bitrate_kbps = excluded.bitrate_kbps, lossless = excluded.lossless,
            musicbrainz_recording_id = excluded.musicbrainz_recording_id,
            replaygain_track_gain = excluded.replaygain_track_gain,
            replaygain_track_peak = excluded.replaygain_track_peak,
            replaygain_album_gain = excluded.replaygain_album_gain,
            replaygain_album_peak = excluded.replaygain_album_peak,
            lyrics = excluded.lyrics, updated_at = excluded.updated_at
         RETURNING id AS "id!""#,
        file_id,
        cue_file_id,
        album_id,
        artist_id,
        t.title,
        track_number,
        disc_number,
        g.year,
        g.genre,
        g.composer,
        t.duration_ms,
        t.start_ms,
        t.end_ms,
        a.codec,
        sample_rate,
        bit_depth,
        channels,
        bitrate,
        a.lossless,
        g.musicbrainz_recording_id,
        g.replaygain_track_gain,
        g.replaygain_track_peak,
        g.replaygain_album_gain,
        g.replaygain_album_peak,
        g.lyrics,
        now,
        now
    )
    .fetch_one(&mut **tx)
    .await?;
    let missing_title = t.tags.title.is_none();
    let incomplete = missing_title || t.artist == UNKNOWN_ARTIST || t.album == UNKNOWN_ALBUM;
    sqlx::query(
        "INSERT INTO recording_tags(track_id,acoustid_id,fingerprint,missing_title,incomplete,extra)
         VALUES(?,?,?,?,?,?) ON CONFLICT(track_id) DO UPDATE SET
         acoustid_id=excluded.acoustid_id,fingerprint=excluded.fingerprint,
         missing_title=excluded.missing_title,incomplete=excluded.incomplete,extra=excluded.extra",
    )
    .bind(id)
    .bind(&g.acoustid_id)
    .bind(&g.acoustid_fingerprint)
    .bind(missing_title)
    .bind(incomplete)
    .bind(sqlx::types::Json(&g.recording_tags))
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO track_extras(track_id,credits,pictures) VALUES(?,?,?)
        ON CONFLICT(track_id) DO UPDATE SET credits=excluded.credits,pictures=excluded.pictures",
    )
    .bind(id)
    .bind(sqlx::types::Json(&g.credits))
    .bind(sqlx::types::Json(tonearm_library::materials::pictures(
        &g.pictures,
    )))
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

async fn index_files(
    tx: &mut Transaction<'_, Sqlite>,
    work: &DirWork,
    errors: &HashMap<PathBuf, String>,
    facts: &HashMap<PathBuf, (Option<String>, bool)>,
    now: i64,
    outcome: &mut DirOutcome,
) -> Result<HashMap<PathBuf, i64>, ApiError> {
    // Upsert every file in the folder and remember its id.
    let mut file_ids: HashMap<PathBuf, i64> = HashMap::new();
    for f in &work.files {
        let Some(path) = f.path.to_str() else {
            outcome.errors += 1;
            tracing::warn!(path = %f.path.display(), "skipping a file whose name isn't valid UTF-8");
            continue;
        };
        let kind = match f.kind {
            FileKind::Audio => "audio",
            FileKind::Cue => "cue",
            FileKind::Image => "image",
            FileKind::Lyrics | FileKind::Document => continue,
        };
        let size = i64::try_from(f.size).unwrap_or(i64::MAX);
        let error = errors.get(&f.path).cloned();
        let seconds = f.mtime / 1_000_000_000;
        let nanos = f.mtime % 1_000_000_000;
        let id = sqlx::query_scalar!(
            "INSERT INTO files (root_id, path, kind, size, mtime, mtime_ns, scanned_at, error)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (path) DO UPDATE SET size = excluded.size, mtime = excluded.mtime, mtime_ns = excluded.mtime_ns,
               kind = excluded.kind, scanned_at = excluded.scanned_at, error = excluded.error
             RETURNING id",
            work.root_id,
            path,
            kind,
            size,
            seconds,
            nanos,
            now,
            error
        )
        .fetch_one(&mut **tx)
        .await?;
        if let Some((digest, lyrics)) = facts.get(&f.path) {
            sqlx::query(
                "INSERT INTO file_facts(file_id,digest,has_lrc) VALUES(?,?,?)
                 ON CONFLICT(file_id) DO UPDATE SET digest=excluded.digest,has_lrc=excluded.has_lrc,
                   lrc_stamp=NULL,lrc_text=CASE WHEN excluded.has_lrc THEN lrc_text END",
            )
            .bind(id)
            .bind(digest)
            .bind(lyrics)
            .execute(&mut **tx)
            .await?;
        }
        file_ids.insert(f.path.clone(), id);
    }
    outcome.errors += i64::try_from(errors.len()).unwrap_or(0);
    Ok(file_ids)
}

async fn reconcile_albums(
    tx: &mut Transaction<'_, Sqlite>,
    folder: &str,
    file_ids: &HashMap<PathBuf, i64>,
    kept_tracks: &[i64],
    affected: Vec<i64>,
    album_art: &mut HashMap<i64, Option<ArtChoice>>,
) -> Result<(), ApiError> {
    // Drop tracks of this folder's files that no longer exist (e.g. a CUE
    // sheet was removed, or a track was cut from it).
    let ids: Vec<i64> = file_ids.values().copied().collect();
    let existing = tracks_of_files(tx, &ids).await?;
    for id in existing {
        if !kept_tracks.contains(&id) {
            sqlx::query!("DELETE FROM tracks WHERE id = ?", id)
                .execute(&mut **tx)
                .await?;
        }
    }

    // Derive local tags from the remaining tracks in disc order, even
    // after removing the old first track. Keep enrichment separate.
    for id in affected {
        album_art.entry(id).or_default();
    }
    for (&id, choice) in album_art.iter() {
        // Remove only a cover this folder supplied. Another disc may
        // still provide art, or an online/manual selection may own it.
        if choice.is_none()
            && let Some(old) = sqlx::query_scalar::<_, i64>(
                "DELETE FROM local_covers WHERE album_id=? AND folder=? RETURNING artwork_id",
            )
            .bind(id)
            .bind(folder)
            .fetch_optional(&mut **tx)
            .await?
        {
            sqlx::query(
                "UPDATE albums SET artwork_id=(SELECT artwork_id FROM local_covers WHERE album_id=?1 ORDER BY folder LIMIT 1)
                 WHERE id=?1 AND artwork_id=?2 AND NOT EXISTS
                 (SELECT 1 FROM album_matches WHERE album_id=?1 AND cover_id=?2)"
            ).bind(id).bind(old).execute(&mut **tx).await?;
        }
        sqlx::query("UPDATE albums SET
                year=(SELECT year FROM tracks WHERE album_id=?1 AND year IS NOT NULL ORDER BY disc_number,track_number,id LIMIT 1),
                genre=(SELECT genre FROM tracks WHERE album_id=?1 AND nullif(genre,'') IS NOT NULL ORDER BY disc_number,track_number,id LIMIT 1)
                WHERE id=?1")
                .bind(id).execute(&mut **tx).await?;
    }
    Ok(())
}

async fn tracks_of_files(
    tx: &mut Transaction<'_, Sqlite>,
    file_ids: &[i64],
) -> Result<Vec<i64>, ApiError> {
    let mut out = Vec::new();
    for id in file_ids {
        let ids = sqlx::query_scalar!(
            "SELECT id FROM tracks WHERE file_id = ? OR cue_file_id = ?",
            id,
            id
        )
        .fetch_all(&mut **tx)
        .await?;
        out.extend(ids);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

async fn remove_files(tx: &mut Transaction<'_, Sqlite>, work: &DirWork) -> Result<i64, ApiError> {
    let mut count = 0;
    for p in &work.removed {
        let path = p.to_string_lossy().into_owned();
        if FileKind::of(p) == Some(FileKind::Cue) {
            // A renamed CUE sheet may still describe exactly the old cuts.
            sqlx::query("UPDATE tracks SET cue_file_id=NULL WHERE cue_file_id=(SELECT id FROM files WHERE path=?)")
                .bind(&path).execute(&mut **tx).await?;
        }
        let kind = sqlx::query_scalar!("DELETE FROM files WHERE path = ? RETURNING kind", path)
            .fetch_optional(&mut **tx)
            .await?;
        if kind.as_deref() == Some("audio") {
            count += 1;
        }
    }

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_groups_removals_and_keeps_only_affected_siblings() {
        let file = |path: &str| FoundFile {
            path: path.into(),
            kind: FileKind::of(Path::new(path)).unwrap(),
            mtime: 1,
            size: 10,
        };
        let found = vec![
            file("a/new.flac"),
            file("a/edit.flac"),
            file("a/cover.jpg"),
            file("b/keep.flac"),
        ];
        let changes = scan::Changes {
            added: vec![found[0].clone()],
            changed: vec![found[1].clone()],
            removed: std::iter::once(PathBuf::from("a/gone.flac"))
                .chain((0..1000).flat_map(|i| {
                    (0..10).map(move |j| PathBuf::from(format!("gone-{i}/{j}.flac")))
                }))
                .collect(),
            unchanged: 2,
        };
        let work = plan_dirs(&[Plan {
            root_id: 7,
            found,
            changes,
            lyrics: HashSet::from([PathBuf::from("a/edit")]),
        }]);
        assert_eq!(work.len(), 1001);
        assert_eq!(work[0].dir, Path::new("a"));
        assert_eq!(work[0].removed, [Path::new("a/gone.flac")]);
        assert_eq!(work[0].files.len(), 3);
        assert_eq!(
            work[0].inspect,
            [
                (PathBuf::from("a/new.flac"), false),
                (PathBuf::from("a/edit.flac"), true)
            ]
        );
        assert_eq!((work[0].audio_added, work[0].audio_changed), (1, 1));
        for w in &work[1..] {
            assert_eq!(w.root_id, 7);
            assert_eq!(w.files.len(), 0);
            assert_eq!(w.removed.len(), 10);
            assert!(
                w.removed
                    .iter()
                    .all(|p| p.parent() == Some(w.dir.as_path()))
            );
        }
    }
}

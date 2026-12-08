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
use tonearm_library::cue;
use tonearm_library::scan::{self, FileKind, FoundFile, KnownFile};
use tonearm_library::tags::{self, TrackTags};
use utoipa::ToSchema;

use crate::artwork_store::ArtworkStore;
use crate::db::now;
use crate::error::ApiError;

pub const UNKNOWN_ARTIST: &str = "Unknown artist";
pub const UNKNOWN_ALBUM: &str = "Unknown album";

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
    current: Mutex<Option<i64>>,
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
            let result = me.run(full, &mut progress).await;
            progress.phase = "done".into();
            match result {
                Ok(()) if me.cancel.load(Ordering::SeqCst) => progress.status = "cancelled".into(),
                Ok(()) => progress.status = "completed".into(),
                Err(e) => {
                    tracing::error!(error = %e, "scan failed");
                    progress.status = "failed".into();
                    progress.message = Some(e.to_string());
                }
            }
            if let Err(e) = me.save(&progress, true).await {
                tracing::error!(error = %e, "could not record scan result");
            }
            me.publish(&progress);
            *me.current.lock().await = None;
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
        roots: Vec<RootRow>,
        full: bool,
        progress: &mut ScanProgress,
    ) -> Result<Vec<(i64, Vec<FoundFile>, scan::Changes)>, ApiError> {
        let mut plans = Vec::new();
        for root in roots {
            let path = PathBuf::from(&root.path);
            let exclude: Vec<PathBuf> = sqlx::query_scalar!(
                "SELECT path FROM library_excludes WHERE root_id = ?",
                root.id
            )
            .fetch_all(&self.db)
            .await?
            .into_iter()
            .map(PathBuf::from)
            .collect();
            let (found, walk_errors) =
                tokio::task::spawn_blocking(move || scan::walk(&path, &exclude))
                    .await
                    .map_err(|e| ApiError::Internal(e.to_string()))?;
            if !Path::new(&root.path).is_dir() {
                progress.errors += 1;
                progress.message = Some(format!("Library folder not found: {}", root.path));
            }
            progress.errors += i64::try_from(walk_errors.len()).unwrap_or(0);
            for e in &walk_errors {
                tracing::warn!(error = %e, "could not read folder entry");
            }
            progress.files_found += i64::try_from(found.len()).unwrap_or(0);

            let known_rows = sqlx::query!(
                "SELECT path, size, mtime FROM files WHERE root_id = ?",
                root.id
            )
            .fetch_all(&self.db)
            .await?;
            let known: HashMap<PathBuf, KnownFile> = known_rows
                .into_iter()
                .map(|r| {
                    (
                        PathBuf::from(r.path),
                        KnownFile {
                            size: u64::try_from(r.size).unwrap_or(0),
                            // A full rescan treats everything as changed.
                            mtime: if full { i64::MIN } else { r.mtime },
                        },
                    )
                })
                .collect();
            let changes = scan::diff(&known, found.clone());
            plans.push((root.id, found, changes));
        }

        Ok(plans)
    }

    async fn run(&self, full: bool, progress: &mut ScanProgress) -> Result<(), ApiError> {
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
        let plans = self.walk_roots(roots, full, progress).await?;
        let dirs_total = plan_dirs(&plans);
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
                    tracing::error!(dir = %work.dir.display(), error = %e, "could not index folder");
                    progress.errors += 1;
                }
            }
            progress.files_done += n;
            self.publish(progress);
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
        let mut tx = self.db.begin().await?;
        sqlx::query!("DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks)")
            .execute(&mut *tx)
            .await?;
        sqlx::query!(
            "DELETE FROM artists WHERE id NOT IN (SELECT DISTINCT artist_id FROM tracks)
             AND id NOT IN (SELECT DISTINCT artist_id FROM albums)"
        )
        .execute(&mut *tx)
        .await?;
        let orphans = sqlx::query_scalar!(
            "DELETE FROM artwork WHERE id NOT IN (SELECT artwork_id FROM albums WHERE artwork_id IS NOT NULL)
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
        let read = tokio::task::spawn_blocking(move || read_dir_files(&files))
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let mut outcome = DirOutcome::default();
        let now = now();
        let mut tx = self.db.begin().await?;

        for p in &work.removed {
            let path = p.to_string_lossy().into_owned();
            let kind = sqlx::query_scalar!("DELETE FROM files WHERE path = ? RETURNING kind", path)
                .fetch_optional(&mut *tx)
                .await?;
            if kind.as_deref() == Some("audio") {
                outcome.removed_audio += 1;
            }
        }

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
            };
            let size = i64::try_from(f.size).unwrap_or(i64::MAX);
            let error = read.errors.get(&f.path).cloned();
            let id = sqlx::query_scalar!(
                "INSERT INTO files (root_id, path, kind, size, mtime, scanned_at, error)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (path) DO UPDATE SET size = excluded.size, mtime = excluded.mtime,
                   kind = excluded.kind, scanned_at = excluded.scanned_at, error = excluded.error
                 RETURNING id",
                work.root_id,
                path,
                kind,
                size,
                f.mtime,
                now,
                error
            )
            .fetch_one(&mut *tx)
            .await?;
            file_ids.insert(f.path.clone(), id);
        }
        outcome.errors += i64::try_from(read.errors.len()).unwrap_or(0);

        // Build the folder's tracks.
        let mut kept_tracks: Vec<i64> = Vec::new();
        // Album id -> (bytes or file to read, source kind, source path).
        let mut album_art: HashMap<i64, Option<ArtChoice>> = HashMap::new();
        let folder = work.dir.to_string_lossy().into_owned();
        for t in &read.tracks {
            let Some(&file_id) = file_ids.get(&t.file) else {
                continue;
            };
            let cue_file_id = t.cue.as_ref().and_then(|c| file_ids.get(c).copied());
            let artist_id = artist_id(&mut tx, &t.artist).await?;
            let album_artist_id = artist_id_for_album(&mut tx, t, artist_id).await?;
            let album_id = album_id(&mut tx, t, album_artist_id, &folder, now).await?;
            album_art.entry(album_id).or_insert_with(|| {
                artwork::choose(&read.images, &t.tags.pictures).map(|source| match source {
                    ArtworkSource::File(p) => ArtChoice::File(p),
                    ArtworkSource::Embedded(i) => ArtChoice::Embedded {
                        data: t.tags.pictures[i].data.clone(),
                        track_file: t.file.clone(),
                    },
                })
            });
            let id =
                upsert_track(&mut tx, t, file_id, cue_file_id, album_id, artist_id, now).await?;
            kept_tracks.push(id);
        }

        // Drop tracks of this folder's files that no longer exist (e.g. a CUE
        // sheet was removed, or a track was cut from it).
        let ids: Vec<i64> = file_ids.values().copied().collect();
        let existing = tracks_of_files(&mut tx, &ids).await?;
        for id in existing {
            if !kept_tracks.contains(&id) {
                sqlx::query!("DELETE FROM tracks WHERE id = ?", id)
                    .execute(&mut *tx)
                    .await?;
            }
        }

        tx.commit().await?;

        // Artwork: decode outside the transaction, then link.
        self.link_artwork(album_art, &mut outcome).await?;
        Ok(outcome)
    }

    async fn link_artwork(
        &self,
        album_art: HashMap<i64, Option<ArtChoice>>,
        outcome: &mut DirOutcome,
    ) -> Result<(), ApiError> {
        for (album_id, choice) in album_art {
            let Some(choice) = choice else { continue };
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
                    sqlx::query!(
                        "UPDATE albums SET artwork_id = ? WHERE id = ?",
                        art_id,
                        album_id
                    )
                    .execute(&self.db)
                    .await?;
                }
                Err(e) => {
                    outcome.errors += 1;
                    tracing::warn!(path = %source_path, error = %e, "could not read artwork");
                }
            }
        }
        Ok(())
    }

    async fn store_artwork(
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
fn plan_dirs(plans: &[(i64, Vec<FoundFile>, scan::Changes)]) -> Vec<DirWork> {
    let mut dirs_total = Vec::new();
    for (root_id, found, changes) in plans {
        let mut by_dir: BTreeMap<PathBuf, Vec<FoundFile>> = BTreeMap::new();
        for f in found {
            if let Some(d) = f.path.parent() {
                by_dir.entry(d.to_path_buf()).or_default().push(f.clone());
            }
        }
        let mut affected: HashSet<PathBuf> = HashSet::new();
        for f in changes.added.iter().chain(&changes.changed) {
            if let Some(d) = f.path.parent() {
                affected.insert(d.to_path_buf());
            }
        }
        for p in &changes.removed {
            if let Some(d) = p.parent() {
                affected.insert(d.to_path_buf());
            }
        }
        let mut affected: Vec<PathBuf> = affected.into_iter().collect();
        affected.sort();
        let added: HashSet<&PathBuf> = changes.added.iter().map(|f| &f.path).collect();
        let changed: HashSet<&PathBuf> = changes.changed.iter().map(|f| &f.path).collect();
        for dir in affected {
            let files = by_dir.remove(&dir).unwrap_or_default();
            let audio_added = files
                .iter()
                .filter(|f| f.kind == FileKind::Audio && added.contains(&f.path))
                .count();
            let audio_changed = files
                .iter()
                .filter(|f| f.kind == FileKind::Audio && changed.contains(&f.path))
                .count();
            let removed_here: Vec<PathBuf> = changes
                .removed
                .iter()
                .filter(|p| p.parent() == Some(dir.as_path()))
                .cloned()
                .collect();
            dirs_total.push(DirWork {
                root_id: *root_id,
                dir,
                files,
                removed: removed_here,
                audio_added,
                audio_changed,
            });
        }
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

struct DirWork {
    root_id: i64,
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

/// A track as found on disk, before it is stored.
#[derive(Debug)]
struct NewTrack {
    file: PathBuf,
    cue: Option<PathBuf>,
    title: String,
    artist: String,
    album: String,
    album_artist: Option<String>,
    start_ms: i64,
    end_ms: Option<i64>,
    duration_ms: i64,
    track_number: Option<u32>,
    tags: TrackTags,
}

#[derive(Default)]
struct DirRead {
    tracks: Vec<NewTrack>,
    images: Vec<PathBuf>,
    errors: HashMap<PathBuf, String>,
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn ms(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Finds the audio file a CUE sheet's `FILE` line refers to. Rips often keep a
/// sheet naming `album.wav` next to `album.flac`, so the extension may differ.
fn resolve_cue_file(dir: &Path, name: &str, audio: &[PathBuf]) -> Option<PathBuf> {
    let wanted = dir.join(name.replace('\\', "/"));
    if let Some(p) = audio.iter().find(|p| **p == wanted) {
        return Some(p.clone());
    }
    let lower = name.to_lowercase().replace('\\', "/");
    if let Some(p) = audio.iter().find(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_lowercase() == lower)
    }) {
        return Some(p.clone());
    }
    let stem = Path::new(&lower).file_stem()?.to_str()?.to_owned();
    audio
        .iter()
        .find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.to_lowercase() == stem)
        })
        .cloned()
}

/// Adds the tracks of every CUE sheet in the folder and returns the audio
/// files they split (which then aren't added as single tracks).
fn cue_tracks(
    files: &[FoundFile],
    audio: &[PathBuf],
    tags_by_file: &HashMap<PathBuf, TrackTags>,
    out: &mut DirRead,
) -> HashSet<PathBuf> {
    let mut split: HashSet<PathBuf> = HashSet::new();
    for sheet_path in files
        .iter()
        .filter(|f| f.kind == FileKind::Cue)
        .map(|f| &f.path)
    {
        let Some(dir) = sheet_path.parent() else {
            continue;
        };
        let sheet = match std::fs::read(sheet_path)
            .map_err(|e| e.to_string())
            .and_then(|b| cue::parse(&cue::decode(&b)).map_err(|e| e.to_string()))
        {
            Ok(s) => s,
            Err(e) => {
                out.errors.insert(sheet_path.clone(), e);
                continue;
            }
        };
        for range in cue::ranges(&sheet) {
            let Some(file) = resolve_cue_file(dir, &range.file, audio) else {
                continue;
            };
            let Some(file_tags) = tags_by_file.get(&file) else {
                continue;
            };
            split.insert(file.clone());
            let start_ms = ms(range.start_ms());
            let total = ms(file_tags.audio.duration_ms);
            let end_ms = range.end_ms().map(ms);
            let duration_ms = end_ms.unwrap_or(total).saturating_sub(start_ms).max(0);
            out.tracks.push(NewTrack {
                file: file.clone(),
                cue: Some(sheet_path.clone()),
                title: non_empty(range.title.as_deref())
                    .unwrap_or_else(|| format!("Track {}", range.number)),
                artist: non_empty(range.performer.as_deref())
                    .or_else(|| file_tags.artist.clone())
                    .unwrap_or_else(|| UNKNOWN_ARTIST.into()),
                album: non_empty(sheet.title.as_deref())
                    .or_else(|| file_tags.album.clone())
                    .unwrap_or_else(|| UNKNOWN_ALBUM.into()),
                album_artist: non_empty(sheet.performer.as_deref())
                    .or_else(|| file_tags.album_artist.clone()),
                start_ms,
                end_ms,
                duration_ms,
                track_number: Some(range.number),
                tags: TrackTags {
                    year: file_tags
                        .year
                        .or_else(|| sheet.date.as_deref().and_then(|d| d.get(..4)?.parse().ok())),
                    genre: file_tags.genre.clone().or_else(|| sheet.genre.clone()),
                    ..file_tags.clone()
                },
            });
        }
    }
    split
}

/// Reads tags, CUE sheets and image names for one folder. Blocking.
fn read_dir_files(files: &[FoundFile]) -> DirRead {
    let mut out = DirRead::default();
    let audio: Vec<PathBuf> = files
        .iter()
        .filter(|f| f.kind == FileKind::Audio)
        .map(|f| f.path.clone())
        .collect();
    out.images = files
        .iter()
        .filter(|f| f.kind == FileKind::Image)
        .map(|f| f.path.clone())
        .collect();

    let mut tags_by_file: HashMap<PathBuf, TrackTags> = HashMap::new();
    for p in &audio {
        match tags::read(p) {
            Ok(t) => {
                tags_by_file.insert(p.clone(), t);
            }
            Err(e) => {
                out.errors.insert(p.clone(), e.message);
            }
        }
    }

    // CUE sheets split the files they refer to.
    let split = cue_tracks(files, &audio, &tags_by_file, &mut out);

    for p in &audio {
        if split.contains(p) {
            continue;
        }
        let Some(t) = tags_by_file.remove(p) else {
            continue;
        };
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.tracks.push(NewTrack {
            file: p.clone(),
            cue: None,
            title: t.title.clone().unwrap_or(stem),
            artist: t.artist.clone().unwrap_or_else(|| UNKNOWN_ARTIST.into()),
            album: t.album.clone().unwrap_or_else(|| UNKNOWN_ALBUM.into()),
            album_artist: t.album_artist.clone(),
            start_ms: 0,
            end_ms: None,
            duration_ms: ms(t.audio.duration_ms),
            track_number: t.track_number,
            tags: t,
        });
    }
    out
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
    artist_id: i64,
    folder: &str,
    now: i64,
) -> Result<i64, ApiError> {
    let release_key = t.tags.musicbrainz_release_id.clone().unwrap_or_default();
    let year = t.tags.year;
    let genre = t.tags.genre.clone();
    let mbid = t.tags.musicbrainz_release_id.clone();
    if let Some(id) = sqlx::query_scalar!(
        "SELECT id FROM albums WHERE artist_id = ? AND title = ? AND release_key = ?",
        artist_id,
        t.album,
        release_key
    )
    .fetch_optional(&mut **tx)
    .await?
    {
        sqlx::query!(
            "UPDATE albums SET year = COALESCE(year, ?), genre = COALESCE(genre, ?) WHERE id = ?",
            year,
            genre,
            id
        )
        .execute(&mut **tx)
        .await?;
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
    Ok(sqlx::query_scalar!(
        r#"INSERT INTO tracks (file_id, cue_file_id, album_id, artist_id, title, track_number, disc_number,
            year, genre, composer, duration_ms, start_ms, end_ms, codec, sample_rate, bit_depth, channels,
            bitrate_kbps, lossless, musicbrainz_recording_id, replaygain_track_gain, replaygain_track_peak,
            replaygain_album_gain, replaygain_album_peak, lyrics, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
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
    .await?)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_cue_file_names_loosely() {
        let dir = Path::new("/m/a");
        let audio = vec![
            PathBuf::from("/m/a/Album.flac"),
            PathBuf::from("/m/a/other.flac"),
        ];
        assert_eq!(
            resolve_cue_file(dir, "Album.flac", &audio),
            Some(PathBuf::from("/m/a/Album.flac"))
        );
        assert_eq!(
            resolve_cue_file(dir, "album.FLAC", &audio),
            Some(PathBuf::from("/m/a/Album.flac"))
        );
        assert_eq!(
            resolve_cue_file(dir, "Album.wav", &audio),
            Some(PathBuf::from("/m/a/Album.flac")),
            "a sheet naming the original WAV still finds the FLAC"
        );
        assert_eq!(resolve_cue_file(dir, "missing.wav", &audio), None);
    }
}

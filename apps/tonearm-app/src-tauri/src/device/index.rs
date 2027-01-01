use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use tonearm_library::{
    artwork::{self, ArtworkSource},
    directory::{self, NewTrack},
    scan::{self, FileKind, FoundFile, KnownFile},
    tags::{self, AudioProperties, TagError, TrackTags},
};

use super::{Library, Result, covers, storage};

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX)
}

pub(super) fn clean(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("DELETE FROM albums WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE tracks.album=albums.id);
        DELETE FROM artists WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE tracks.artist=artists.id) AND NOT EXISTS (SELECT 1 FROM albums WHERE albums.artist=artists.id);
        UPDATE albums SET cover=(SELECT t.cover FROM tracks t WHERE t.album=albums.id AND t.cover IS NOT NULL ORDER BY t.id LIMIT 1)
          WHERE cover IS NOT (SELECT t.cover FROM tracks t WHERE t.album=albums.id AND t.cover IS NOT NULL ORDER BY t.id LIMIT 1);
        DELETE FROM covers WHERE id NOT IN (SELECT DISTINCT cover FROM tracks WHERE cover IS NOT NULL);")
}

impl Library {
    pub(super) fn scan(&self, id: i64, root: &str) -> Result<()> {
        let walk = storage::walk(root)?;
        let location: String =
            self.db()
                .query_row("SELECT location FROM roots WHERE id=?", [id], |row| {
                    row.get(0)
                })?;
        let dirs = self.plan(id, &walk.files)?;
        let changed = !dirs.is_empty();
        let mut last_event = None;
        let open = |p: &Path| {
            let locator = walk
                .locators
                .get(p)
                .ok_or_else(|| io::Error::other("File disappeared during scan."))?;
            storage::open(root, locator, &self.directory)
        };
        for (dir, files) in dirs {
            for batch in batches(files) {
                if !self
                    .scans
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .contains_key(&id)
                {
                    return Ok(());
                }
                let music = directory::read_dir_with_tags(&batch, open, device_tags);
                let sidecars = Sidecars::read(&batch, &music, &open);
                self.index_folder(
                    id,
                    &location,
                    &dir,
                    &walk,
                    &batch,
                    FolderRead { music, sidecars },
                )?;
                if last_event.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(1)) {
                    self.progress(id)?;
                    last_event = Some(Instant::now());
                }
            }
        }
        self.warm_grid_covers(id)?;
        let mut db = self.db();
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if changed {
            clean(&tx)?;
            tx.execute("DELETE FROM dirty_dirs WHERE root=?", [id])?;
        }
        tx.execute(
            "UPDATE roots SET scanned_at=? WHERE id=?",
            params![now_ms(), id],
        )?;
        tx.commit()?;
        if changed {
            self.catalog_revision.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }
    fn progress(&self, id: i64) -> Result<()> {
        let n: i64 = self.db().query_row(
            "SELECT count(*) FROM tracks t JOIN files f ON f.id=t.file WHERE f.root=?",
            [id],
            |r| r.get(0),
        )?;
        if let Some(found) = self
            .scans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&id)
        {
            *found = n.unsigned_abs();
        }
        self.catalog_revision.fetch_add(1, Ordering::Relaxed);
        (self.changed)();
        Ok(())
    }

    fn plan(&self, id: i64, files: &[FoundFile]) -> Result<BTreeMap<PathBuf, Vec<FoundFile>>> {
        let mut known = self
            .db()
            .prepare("SELECT rel,size,mtime FROM files WHERE root=?")?
            .query_map([id], |r| {
                Ok((
                    PathBuf::from(r.get::<_, String>(0)?),
                    KnownFile {
                        size: r.get::<_, i64>(1)?.unsigned_abs(),
                        mtime: r.get(2)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        if !cfg!(target_os = "android")
            && known
                .values()
                .any(|f| f.mtime > 0 && f.mtime < i64::from(u32::MAX))
        {
            let mut db = self.db();
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            for f in files {
                if let Some(old) = known.get_mut(&f.path)
                    && old.mtime > 0
                    && old.mtime == f.mtime / 1_000_000_000
                    && old.size == f.size
                {
                    tx.execute(
                        "UPDATE files SET mtime=? WHERE root=? AND rel=? AND mtime=?",
                        params![f.mtime, id, storage::relative(&f.path), old.mtime],
                    )?;
                    old.mtime = f.mtime;
                }
            }
            tx.commit()?;
        }
        let changes = scan::diff(&known, files.to_vec());
        let mut affected: BTreeSet<_> = changes
            .added
            .iter()
            .chain(&changes.changed)
            .map(|f| &f.path)
            .chain(&changes.removed)
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .collect();
        let mut db = self.db();
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for dir in &affected {
            tx.execute(
                "INSERT OR IGNORE INTO dirty_dirs(root,dir) VALUES(?,?)",
                params![id, storage::relative(dir)],
            )?;
        }
        for removed in changes.removed {
            tx.execute(
                "DELETE FROM files WHERE root=? AND rel=?",
                params![id, storage::relative(&removed)],
            )?;
        }
        affected.extend(
            tx.prepare("SELECT dir FROM dirty_dirs WHERE root=?")?
                .query_map([id], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        );
        // Retry unreadable files, including temporarily inaccessible Android documents,
        // without rereading every healthy track in the same flat Music folder.
        let failed = tx
            .prepare("SELECT f.rel FROM files f JOIN file_issues i ON i.file=f.id WHERE f.root=?")?
            .query_map([id], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        tx.commit()?;
        let retry_dirs: HashSet<_> = failed.iter().filter_map(|path| path.parent()).collect();
        // CUE tracks depend on their siblings. Refresh the whole group if it has a failed member.
        for cue in files.iter().filter(|f| f.kind == FileKind::Cue) {
            if let Some(dir) = cue.path.parent()
                && retry_dirs.contains(dir)
            {
                affected.insert(dir.to_owned());
            }
        }
        let mut dirs: BTreeMap<PathBuf, Vec<FoundFile>> = affected
            .iter()
            .cloned()
            .map(|dir| (dir, Vec::new()))
            .collect();
        for f in files {
            let Some(dir) = f.path.parent() else { continue };
            if affected.contains(dir)
                || (retry_dirs.contains(dir)
                    && (failed.contains(&f.path)
                        || matches!(f.kind, FileKind::Image | FileKind::Lyrics)))
            {
                dirs.entry(dir.to_owned()).or_default().push(f.clone());
            }
        }
        Ok(dirs)
    }
}

fn device_tags(path: &Path, mut file: std::fs::File) -> std::result::Result<TrackTags, TagError> {
    tags::read_file(path, &mut file).or_else(|error| playable_flac(path, file).ok_or(error))
}

/// Recover a FLAC with unreadable tags only if the playback decoder can produce audio.
fn playable_flac(path: &Path, mut file: std::fs::File) -> Option<TrackTags> {
    if !path.extension()?.eq_ignore_ascii_case("flac") {
        return None;
    }
    file.rewind().ok()?;
    let mut decoder = tonearm_engine::Decoder::open(Box::new(file), Some("flac")).ok()?;
    if !decoder.info().codec.eq_ignore_ascii_case("flac") {
        return None;
    }
    decoder.next_block().ok()??;
    let info = decoder.info();
    let format = &info.format;
    Some(TrackTags {
        audio: AudioProperties {
            codec: "FLAC".into(),
            duration_ms: info
                .total_frames
                .unwrap_or(0)
                .saturating_mul(1000)
                .checked_div(u64::from(format.sample_rate))?,
            sample_rate: Some(format.sample_rate),
            bit_depth: Some(format.bit_depth),
            channels: u8::try_from(format.channels).ok(),
            bitrate_kbps: None,
            lossless: info.lossless,
        },
        ..TrackTags::default()
    })
}

/// Keep CUE sheets together with their audio. A flat music folder can publish
/// small batches without holding all its tags and embedded pictures in memory.
fn batches(files: Vec<FoundFile>) -> Vec<Vec<FoundFile>> {
    const BATCH: usize = 32;
    if files.len() <= BATCH || files.iter().any(|f| f.kind == FileKind::Cue) {
        return vec![files];
    }
    let mut images = Vec::new();
    let mut lyrics = HashMap::<String, Vec<FoundFile>>::new();
    let mut audio = Vec::new();
    for f in files {
        match f.kind {
            FileKind::Image => images.push(f),
            FileKind::Lyrics => lyrics.entry(stem(&f.path)).or_default().push(f),
            _ => audio.push(f),
        }
    }
    let mut groups = Vec::new();
    for chunk in audio.chunks(BATCH) {
        let mut group = chunk.to_vec();
        group.extend(images.iter().cloned());
        for track in chunk {
            if let Some(sidecar) = lyrics.get(&stem(&track.path)) {
                group.extend(sidecar.iter().cloned());
            }
        }
        groups.push(group);
    }
    // Sidecars with no matching audio are still part of the incremental index.
    let used: HashSet<_> = audio.iter().map(|f| stem(&f.path)).collect();
    let mut orphan: Vec<_> = lyrics
        .into_iter()
        .filter(|(k, _)| !used.contains(k))
        .flat_map(|(_, v)| v)
        .collect();
    if groups.is_empty() {
        orphan.extend(images);
    }
    if !orphan.is_empty() {
        groups.push(orphan);
    }
    groups
}
fn stem(p: &Path) -> String {
    p.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

struct FolderRead {
    music: directory::DirRead,
    sidecars: Sidecars,
}
struct Sidecars {
    covers: HashMap<covers::Hash, Vec<u8>>,
    choices: Vec<Option<covers::Hash>>,
    lyrics: HashMap<PathBuf, (String, String)>,
}
impl Sidecars {
    fn read(
        files: &[FoundFile],
        read: &directory::DirRead,
        open: &impl Fn(&Path) -> io::Result<std::fs::File>,
    ) -> Self {
        let mut covers = HashMap::new();
        let mut folder_images = HashMap::new();
        let mut choices = Vec::new();
        let mut lyrics = HashMap::new();
        let sidecars: HashMap<_, _> = files
            .iter()
            .filter(|f| f.kind == FileKind::Lyrics)
            .map(|f| {
                (
                    f.path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase(),
                    &f.path,
                )
            })
            .collect();
        for track in &read.tracks {
            let choice = artwork::choose(&read.images, &track.tags.pictures);
            let hash = match choice {
                Some(ArtworkSource::File(path)) => {
                    *folder_images.entry(path.clone()).or_insert_with(|| {
                        let bytes = read_bytes(open, &path, 32 * 1024 * 1024).ok()?;
                        let hash: covers::Hash = Sha256::digest(&bytes).into();
                        covers.entry(hash).or_insert(bytes);
                        Some(hash)
                    })
                }
                Some(ArtworkSource::Embedded(i)) => {
                    let bytes = &track.tags.pictures[i].data;
                    let hash: covers::Hash = Sha256::digest(bytes).into();
                    covers.entry(hash).or_insert_with(|| bytes.clone());
                    Some(hash)
                }
                None => None,
            };
            choices.push(hash);
            if track
                .tags
                .lyrics
                .as_ref()
                .is_none_or(|t| t.trim().is_empty())
                && !lyrics.contains_key(&track.file)
            {
                let stem = track
                    .file
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                if let Some(path) = sidecars.get(&stem)
                    && let Ok(bytes) = read_bytes(open, path, 4 * 1024 * 1024)
                {
                    lyrics.insert(
                        track.file.clone(),
                        (
                            tonearm_library::cue::decode(&bytes),
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    );
                }
            }
        }

        Self {
            covers,
            choices,
            lyrics,
        }
    }
}

impl Library {
    fn index_folder(
        &self,
        id: i64,
        root: &str,
        dir: &Path,
        walk: &storage::Walk,
        files: &[FoundFile],
        folder: FolderRead,
    ) -> Result<()> {
        let FolderRead {
            music: read,
            sidecars,
        } = folder;
        let dir = storage::relative(dir);
        let covers = self.prepare_covers(sidecars.covers)?;
        let mut db = self.db();
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM roots WHERE id=?)", [id], |r| {
            r.get::<_, bool>(0)
        })? {
            return Ok(());
        }
        let file_ids = sync_files(&tx, id, &dir, walk, files, &read.errors)?;
        let covers = covers::store(&tx, covers)?;
        let mut kept = HashSet::new();
        for (track, choice) in read.tracks.iter().zip(sidecars.choices) {
            let (file_id, size) = file_ids[track.file.as_path()];
            let cover = choice.and_then(|k| covers.get(&k).copied());
            let lyrics = track
                .tags
                .lyrics
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| (s, "Embedded in file"))
                .or_else(|| {
                    sidecars
                        .lyrics
                        .get(&track.file)
                        .map(|(s, n)| (s.as_str(), n.as_str()))
                });
            let mut metadata = track_metadata(track, size, root);
            metadata["hasLyrics"] = json!(lyrics.is_some());
            let tid = store_track(&tx, track, file_id, cover, lyrics, &metadata)?;
            kept.insert(tid);
            tx.execute(
                "INSERT OR REPLACE INTO track_pictures(track_id,pictures) VALUES(?,?)",
                params![
                    tid,
                    json!(tonearm_library::materials::pictures(&track.tags.pictures))
                ],
            )?;
        }
        for file in files
            .iter()
            .filter(|f| f.kind == FileKind::Audio && !read.errors.contains_key(&f.path))
        {
            let (fid, _) = file_ids[file.path.as_path()];
            let old = tx
                .prepare_cached("SELECT id FROM tracks WHERE file=?")?
                .query_map([fid], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for tid in old {
                if !kept.contains(&tid) {
                    tx.execute("DELETE FROM tracks WHERE id=?", [tid])?;
                }
            }
        }
        tx.execute(
            "UPDATE albums SET cover=(SELECT t.cover FROM tracks t WHERE t.album=albums.id
                AND t.cover IS NOT NULL ORDER BY t.id LIMIT 1)
             WHERE id IN (SELECT t.album FROM tracks t JOIN files f ON f.id=t.file WHERE f.root=? AND f.dir=?)",
            params![id,dir]
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn sync_files<'a>(
    db: &Connection,
    id: i64,
    dir: &str,
    walk: &storage::Walk,
    files: &'a [FoundFile],
    errors: &HashMap<PathBuf, String>,
) -> Result<HashMap<&'a Path, (i64, u64)>> {
    let mut current = HashMap::new();
    for file in files {
        let rel = storage::relative(&file.path);
        let locator = &walk.locators[&file.path];
        let file_id=db.query_row(
            "INSERT INTO files(root,rel,dir,locator,size,mtime) VALUES(?,?,?,?,?,?)
             ON CONFLICT(root,rel) DO UPDATE SET locator=excluded.locator,size=excluded.size,mtime=excluded.mtime RETURNING id",
            params![id,rel,dir,locator,i64::try_from(file.size)?,file.mtime],|r|r.get(0)
        )?;
        if let Some(message) = errors.get(&file.path) {
            db.execute(
                "INSERT INTO file_issues(file,message) VALUES(?,?)
                 ON CONFLICT(file) DO UPDATE SET message=excluded.message",
                params![file_id, message],
            )?;
        } else {
            db.execute("DELETE FROM file_issues WHERE file=?", [file_id])?;
        }
        current.insert(file.path.as_path(), (file_id, file.size));
    }
    Ok(current)
}

fn store_track(
    db: &Connection,
    t: &NewTrack,
    file: i64,
    cover: Option<i64>,
    lyrics: Option<(&str, &str)>,
    metadata: &serde_json::Value,
) -> rusqlite::Result<i64> {
    let performer = artist(db, &t.artist)?;
    let album_artist = if let Some(name) = &t.album_artist {
        artist(db, name)?
    } else {
        performer
    };
    let release = t.tags.musicbrainz_release_id.as_deref().unwrap_or("");
    db.execute(
        "INSERT INTO albums(title,artist,release_key,added) VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
        params![t.album, album_artist, release, now_ms() / 1000],
    )?;
    let album: i64 = db.query_row(
        "SELECT id FROM albums WHERE title=? AND artist=? AND release_key=?",
        params![t.album, album_artist, release],
        |r| r.get(0),
    )?;
    db.query_row(
        "INSERT INTO tracks(file,album,artist,start,title,metadata,cover,lyrics,lyrics_source) VALUES(?,?,?,?,?,?,?,?,?)
         ON CONFLICT(file,start) DO UPDATE SET album=excluded.album,artist=excluded.artist,title=excluded.title,
         metadata=excluded.metadata,cover=excluded.cover,lyrics=excluded.lyrics,lyrics_source=excluded.lyrics_source RETURNING id",
        params![file,album,performer,t.start_ms,t.title,metadata,cover,lyrics.map(|l|l.0),lyrics.map(|l|l.1)],|r|r.get(0)
    )
}

fn artist(db: &Connection, name: &str) -> rusqlite::Result<i64> {
    db.execute(
        "INSERT INTO artists(name) VALUES(?) ON CONFLICT DO NOTHING",
        [name],
    )?;
    db.query_row("SELECT id FROM artists WHERE name=?", [name], |r| r.get(0))
}

fn read_bytes(
    open: &impl Fn(&Path) -> io::Result<std::fs::File>,
    path: &Path,
    max: u64,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::other("Sidecar exceeds size limit"));
    }
    Ok(bytes)
}

fn track_metadata(t: &NewTrack, size: u64, root: &str) -> serde_json::Value {
    let g = &t.tags;
    let a = &g.audio;
    let name = t.file.file_name().unwrap_or_default().to_string_lossy();
    let location = Path::new(root).join(&t.file).display().to_string();
    json!({"fileName":name,"path":location,"fileSize":size,
        "durationMs":t.duration_ms,"startMs":t.start_ms,"endMs":t.end_ms,"year":g.year,"genre":g.genre,"composer":g.composer,
        "trackNumber":t.track_number,"discNumber":g.disc_number,"musicbrainzRecordingId":g.musicbrainz_recording_id,
        "musicbrainzReleaseId":g.musicbrainz_release_id,
        "acoustidId":g.acoustid_id,"recordingTags":g.recording_tags,"credits":g.credits,
        "hasAcoustidFingerprint":g.acoustid_fingerprint.is_some(),
        "format":{"codec":a.codec,"sampleRate":a.sample_rate,"bitDepth":a.bit_depth,"channels":a.channels,"bitrateKbps":a.bitrate_kbps,"lossless":a.lossless},
        "replayGain":{"trackGain":g.replaygain_track_gain,"trackPeak":g.replaygain_track_peak,"albumGain":g.replaygain_album_gain,"albumPeak":g.replaygain_album_peak}})
}

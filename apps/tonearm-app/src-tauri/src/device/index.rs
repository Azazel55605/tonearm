use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use tonearm_library::{
    artwork::{self, ArtworkSource},
    directory::{self, NewTrack},
    scan::{self, FileKind, FoundFile, KnownFile},
};

use super::{Library, Result, storage};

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
        let mut errors = Vec::new();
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
                let music = directory::read_dir_files(&batch, open);
                errors.extend(music.errors.values().take(1).cloned());
                let sidecars = Sidecars::read(&batch, &music, &open);
                self.index_folder(
                    id,
                    &location,
                    &dir,
                    &walk,
                    &batch,
                    FolderRead { music, sidecars },
                )?;
                if last_event.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(250)) {
                    self.progress(id)?;
                    last_event = Some(Instant::now());
                }
            }
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        if changed {
            clean(&tx)?;
            tx.execute("DELETE FROM dirty_dirs WHERE root=?", [id])?;
        }
        tx.execute(
            "UPDATE roots SET scanned_at=? WHERE id=?",
            params![now_ms(), id],
        )?;
        tx.commit()?;
        if let Some(error) = errors.first() {
            return Err(error.clone().into());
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
        (self.changed)();
        Ok(())
    }

    fn plan(&self, id: i64, files: &[FoundFile]) -> Result<BTreeMap<PathBuf, Vec<FoundFile>>> {
        let known = self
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
        let tx = db.transaction()?;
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
        tx.commit()?;
        let mut dirs: BTreeMap<PathBuf, Vec<FoundFile>> =
            affected.into_iter().map(|dir| (dir, Vec::new())).collect();
        for f in files {
            if let Some(entries) = f.path.parent().and_then(|p| dirs.get_mut(p)) {
                entries.push(f.clone());
            }
        }
        Ok(dirs)
    }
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

struct Cover {
    hash: [u8; 32],
    bytes: Vec<u8>,
    info: artwork::ArtworkInfo,
}
type CoverKey = (PathBuf, Option<usize>);
struct FolderRead {
    music: directory::DirRead,
    sidecars: Sidecars,
}
struct Sidecars {
    covers: HashMap<CoverKey, Option<Cover>>,
    choices: Vec<Option<CoverKey>>,
    lyrics: HashMap<PathBuf, (String, String)>,
}
impl Sidecars {
    fn read(
        files: &[FoundFile],
        read: &directory::DirRead,
        open: &impl Fn(&Path) -> io::Result<std::fs::File>,
    ) -> Self {
        let mut covers = HashMap::new();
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
            let art_key = choice.map(|choice| match choice {
                ArtworkSource::File(path) => (path, None),
                ArtworkSource::Embedded(i) => (track.file.clone(), Some(i)),
            });
            if let Some((path, index)) = &art_key {
                covers.entry((path.clone(), *index)).or_insert_with(|| {
                    let bytes = if let Some(i) = index {
                        track.tags.pictures[*i].data.clone()
                    } else {
                        read_bytes(open, path, 32 * 1024 * 1024).ok()?
                    };
                    let info = artwork::inspect(&bytes).ok()?;
                    Some(Cover {
                        hash: Sha256::digest(&bytes).into(),
                        info,
                        bytes,
                    })
                });
            }
            choices.push(art_key);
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
        let mut db = self.db();
        let tx = db.transaction()?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM roots WHERE id=?)", [id], |r| {
            r.get::<_, bool>(0)
        })? {
            return Ok(());
        }
        let file_ids = sync_files(&tx, id, &dir, walk, files, &read.errors)?;
        let covers = store_covers(&tx, sidecars.covers)?;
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
            kept.insert(store_track(&tx, track, file_id, cover, lyrics, &metadata)?);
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
        // An unreadable file is retried even when its size and timestamp have not changed.
        let mtime = if errors.contains_key(&file.path) {
            i64::MIN
        } else {
            file.mtime
        };
        let file_id=db.query_row(
            "INSERT INTO files(root,rel,dir,locator,size,mtime) VALUES(?,?,?,?,?,?)
             ON CONFLICT(root,rel) DO UPDATE SET locator=excluded.locator,size=excluded.size,mtime=excluded.mtime RETURNING id",
            params![id,rel,dir,locator,i64::try_from(file.size)?,mtime],|r|r.get(0)
        )?;
        current.insert(file.path.as_path(), (file_id, file.size));
    }
    Ok(current)
}

fn store_covers(
    db: &Connection,
    covers: HashMap<CoverKey, Option<Cover>>,
) -> rusqlite::Result<HashMap<CoverKey, i64>> {
    let mut ids = HashMap::new();
    for (key, cover) in covers {
        let Some(Cover { hash, info, bytes }) = cover else {
            continue;
        };
        let (dominant, vibrant) = info
            .palette
            .map_or((None, None), |p| (Some(p.dominant), Some(p.vibrant)));
        db.execute(
            "INSERT INTO covers(hash,bytes,mime,width,height,dominant,vibrant) VALUES(?,?,?,?,?,?,?) ON CONFLICT(hash) DO NOTHING",
            params![hash,bytes,info.mime,info.width,info.height,dominant,vibrant]
        )?;
        let id = db.query_row("SELECT id FROM covers WHERE hash=?", [hash], |r| r.get(0))?;
        ids.insert(key, id);
    }
    Ok(ids)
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
        "format":{"codec":a.codec,"sampleRate":a.sample_rate,"bitDepth":a.bit_depth,"channels":a.channels,"bitrateKbps":a.bitrate_kbps,"lossless":a.lossless},
        "replayGain":{"trackGain":g.replaygain_track_gain,"trackPeak":g.replaygain_track_peak,"albumGain":g.replaygain_album_gain,"albumPeak":g.replaygain_album_peak}})
}

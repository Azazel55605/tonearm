use std::collections::HashMap;
use std::sync::PoisonError;

use rusqlite::{Connection, OptionalExtension, params};
use tonearm_library::artwork::{self, ArtworkInfo};

use super::{Library, Reply, Result, key};

pub(super) type Hash = [u8; 32];
const GRID_SIZE: u32 = 384;

pub(super) struct Cover {
    hash: Hash,
    original: Vec<u8>,
    preview: Option<(ArtworkInfo, Vec<u8>)>,
}

impl Library {
    /// Old indexes already contain originals. Warm their album-grid thumbnails from
    /// those bytes during a rescan, without reopening the user's music or folder art.
    pub(super) fn warm_grid_covers(&self, root: i64) -> Result<()> {
        let ids = self
            .db()
            .prepare(
                "SELECT DISTINCT t.cover FROM files f JOIN tracks t ON t.file=f.id
             WHERE f.root=? AND t.cover IS NOT NULL AND NOT EXISTS
                 (SELECT 1 FROM cover_thumbnails p WHERE p.cover=t.cover AND p.size=?)",
            )?
            .query_map(params![root, GRID_SIZE], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            if !self
                .scans
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains_key(&root)
            {
                break;
            }
            // A cover may have been removed since the query. A missing or unreadable
            // picture must never prevent the rest of the library from being scanned.
            let _ = self.read_cover(-id, Some(GRID_SIZE));
        }
        Ok(())
    }

    /// Do image processing before taking the catalog write lock. Tracks sharing
    /// an embedded picture have one candidate here, just like a shared folder image.
    pub(super) fn prepare_covers(&self, images: HashMap<Hash, Vec<u8>>) -> Result<Vec<Cover>> {
        let mut covers = Vec::new();
        for (hash, original) in images {
            let cached: bool = self.db().query_row(
                "SELECT EXISTS(SELECT 1 FROM covers c JOIN cover_thumbnails t ON t.cover=c.id
                               WHERE c.hash=? AND t.size=?)",
                params![hash, GRID_SIZE],
                |row| row.get(0),
            )?;
            let preview = if cached {
                None
            } else if let Ok(preview) = artwork::inspect_with_thumbnail(&original, GRID_SIZE) {
                Some(preview)
            } else {
                // An invalid picture has no bearing on the audio tracks.
                continue;
            };
            covers.push(Cover {
                hash,
                original,
                preview,
            });
        }
        Ok(covers)
    }

    pub(crate) fn artwork(&self, id: i64, size: Option<u32>) -> Reply<(Vec<u8>, Option<String>)> {
        self.read_cover(id, size).map_err(|e| e.to_string())
    }

    fn read_cover(&self, id: i64, size: Option<u32>) -> Result<(Vec<u8>, Option<String>)> {
        let id = key(id)?;
        let Some(size) = size.map(|s| s.clamp(1, 2048)) else {
            return Ok(self.db().query_row(
                "SELECT bytes,mime FROM covers WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?);
        };
        let cached = || {
            self.db()
                .query_row(
                    "SELECT jpeg FROM cover_thumbnails WHERE cover=? AND size=?",
                    params![id, size],
                    |r| r.get(0),
                )
                .optional()
        };
        let jpeg = Some("image/jpeg".to_owned());
        if let Some(bytes) = cached()? {
            return Ok((bytes, jpeg));
        }
        // Bound memory use for concurrent misses and recheck when another request finishes.
        // Hits, playback and browsing never wait on this decoder.
        let _worker = self
            .thumbnail_work
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(bytes) = cached()? {
            return Ok((bytes, jpeg));
        }
        let original: Vec<u8> =
            self.db()
                .query_row("SELECT bytes FROM covers WHERE id=?", [id], |r| r.get(0))?;
        let bytes = artwork::thumbnail(&original, size)?;
        // Only persist sizes used by the app so custom art URLs cannot grow storage without bound.
        if matches!(
            size,
            64 | 96 | 128 | 192 | 256 | GRID_SIZE | 512 | 768 | 1024 | 2048
        ) {
            self.db().execute(
                "INSERT OR IGNORE INTO cover_thumbnails(cover,size,jpeg) SELECT id,?,? FROM covers WHERE id=?",
                params![size,bytes,id],
            )?;
        }
        Ok((bytes, jpeg))
    }
}

pub(super) fn store(db: &Connection, covers: Vec<Cover>) -> Result<HashMap<Hash, i64>> {
    let mut ids = HashMap::new();
    for Cover {
        hash,
        original,
        preview,
    } in covers
    {
        let existing: Option<i64> = db
            .query_row("SELECT id FROM covers WHERE hash=?", [hash], |r| r.get(0))
            .optional()?;
        let prepared = match (existing, preview) {
            (Some(id), None) => {
                ids.insert(hash, id);
                continue;
            }
            (_, Some(prepared)) => prepared,
            // Another scan may remove the final reference after our earlier cache check.
            (None, None) => artwork::inspect_with_thumbnail(&original, GRID_SIZE)?,
        };
        let (info, jpeg) = prepared;
        let id = if let Some(id) = existing {
            id
        } else {
            let (dominant, vibrant) = info
                .palette
                .map_or((None, None), |p| (Some(p.dominant), Some(p.vibrant)));
            db.query_row(
                "INSERT INTO covers(hash,bytes,mime,width,height,dominant,vibrant)
                 VALUES(?,?,?,?,?,?,?) RETURNING id",
                params![
                    hash,
                    original,
                    info.mime,
                    info.width,
                    info.height,
                    dominant,
                    vibrant
                ],
                |r| r.get(0),
            )?
        };
        db.execute(
            "INSERT OR IGNORE INTO cover_thumbnails(cover,size,jpeg) VALUES(?,?,?)",
            params![id, GRID_SIZE, jpeg],
        )?;
        ids.insert(hash, id);
    }
    Ok(ids)
}

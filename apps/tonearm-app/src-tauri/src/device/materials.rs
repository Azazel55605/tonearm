//! Resolve only documents previously indexed beneath a user-selected root.
//! SAF locators stay native. Ordinary local reads never contact external catalogues.
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};
use tonearm_library::materials::{self, Collection, Local};

use super::{Library, Result, key, storage};

pub(super) fn collect(db: &Connection, album: i64) -> Result<Vec<Local>> {
    let title: String =
        db.query_row("SELECT title FROM albums WHERE id=?", [album], |r| r.get(0))?;
    let mut result = Collection::default();
    let mut dirs = BTreeSet::new();
    let mut sources = db.prepare(
        "SELECT DISTINCT f.root,r.locator,f.dir,f.locator,x.pictures FROM tracks t
         JOIN files f ON f.id=t.file JOIN roots r ON r.id=f.root
         LEFT JOIN track_pictures x ON x.track_id=t.id WHERE t.album=? ORDER BY f.rel",
    )?;
    let mut rows = sources.query([album])?;
    while let Some(row) = rows.next()? {
        let root: i64 = row.get(0)?;
        let base: String = row.get(1)?;
        let dir: String = row.get(2)?;
        if let Some(data) = row.get::<_, Option<String>>(4)? {
            result.embedded(
                &base,
                row.get_ref(3)?.as_str()?,
                serde_json::from_str(&data)?,
            );
        }
        let path = Path::new(&dir);
        if materials::is_disc(path)
            && let Some(parent) = path.parent()
        {
            dirs.insert((root, base.clone(), storage::relative(parent)));
        }
        dirs.insert((root, base, dir));
    }
    let mut files = db.prepare(
        "SELECT rel,locator,size,mtime,dir FROM files WHERE root=? AND
        (dir=? OR (dir>=? AND dir<?)) ORDER BY rel",
    )?;
    let mut mixed = db.prepare(
        "SELECT EXISTS(SELECT 1 FROM files f JOIN tracks t ON t.file=f.id WHERE f.root=? AND f.dir=? AND t.album<>?)"
    )?;
    for (root, base, dir) in dirs {
        if mixed.query_row(params![root, dir, album], |row| row.get::<_, bool>(0))? {
            continue;
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let until = if dir.is_empty() {
            String::from(char::MAX)
        } else {
            format!("{dir}0")
        };
        let mut rows = files.query(params![root, dir, prefix, until])?;
        while let Some(row) = rows.next()? {
            let path = Path::new(row.get_ref(0)?.as_str()?);
            if !matches!(
                tonearm_library::scan::FileKind::of(path),
                Some(tonearm_library::scan::FileKind::Image)
            ) && !materials::document(path)
            {
                continue;
            }
            let folder = row.get_ref(4)?.as_str()?;
            if folder != dir
                && !folder
                    .strip_prefix(&prefix)
                    .is_some_and(|s| !s.contains('/') && materials::art_folder(Path::new(s)))
            {
                continue;
            }
            result.file(
                &base,
                row.get_ref(1)?.as_str()?,
                path,
                &title,
                folder != dir,
                (row.get::<_, i64>(2)?.unsigned_abs(), row.get(3)?),
            );
        }
    }
    Ok(result.sorted())
}

impl Library {
    pub(crate) fn material(&self, album: i64, id: &str) -> Result<Vec<u8>> {
        let file = collect(&self.db(), key(album)?)?
            .into_iter()
            .find(|f| f.item.id == id)
            .ok_or("Album material is no longer available.")?;
        #[cfg(target_os = "android")]
        if file.picture.is_none() {
            // SAF may return a pipe. Sidecars only need a bounded sequential read.
            let source =
                crate::android::open_document(&file.locator).map_err(std::io::Error::other)?;
            return Ok(file.read(source)?);
        }
        let source = storage::open(&file.root, &file.locator, &self.directory)?;
        Ok(file.read(source)?)
    }
}

pub(super) fn person(db: &Connection, id: &str, offset: i64, limit: i64) -> Result<Value> {
    let total: i64 = db.query_row(
        "SELECT count(*) FROM contributors WHERE person=?",
        [id],
        |r| r.get(0),
    )?;
    let credit: Value = db.query_row(
        "SELECT j.value FROM contributors c JOIN tracks t ON t.id=c.track_id,
         json_each(t.metadata,'$.credits') j
         WHERE c.person=?1 AND j.value->>'$.personId'=?1 LIMIT 1",
        [id],
        |r| r.get(0),
    )?;
    let items = db.prepare(
        "SELECT t.data FROM contributors c JOIN track_rows t ON t.id=c.track_id
         WHERE c.person=? ORDER BY t.album,coalesce(t.disc,1),coalesce(t.number,1000000),t.id LIMIT ? OFFSET ?",
    )?
    .query_map(params![id,limit,offset],|r|r.get(0))?
    .collect::<rusqlite::Result<Vec<Value>>>()?;
    Ok(
        json!({"id":id,"name":credit["name"],"musicBrainzId":credit["musicBrainzId"],
        "status":"local","profile":null,"items":items,"total":total,"offset":offset,"limit":limit}),
    )
}

//! Read-only device equivalents of the library API. All external IDs are signed.
use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, Params, params};
use serde_json::{Value, json};

use tonearm_core::ambient::{Mix, Preset, SNAPSHOT_BASE, is_local};

use super::{Library, Result, key};

type Query = HashMap<String, String>;
const ORDER: &str = "coalesce(disc,1),coalesce(number,1000000),start,rel,id";
fn number(q: &Query, k: &str, default: i64) -> Result<i64> {
    Ok(q.get(k).map(|s| s.parse()).transpose()?.unwrap_or(default))
}
fn rows(db: &Connection, sql: &str, args: impl Params) -> rusqlite::Result<Vec<Value>> {
    db.prepare_cached(sql)?
        .query_map(args, |r| r.get(0))?
        .collect()
}
fn one(db: &Connection, table: &str, id: i64) -> Result<Value> {
    Ok(
        db.query_row(&format!("SELECT data FROM {table} WHERE id=?"), [id], |r| {
            r.get(0)
        })?,
    )
}
fn tracks(db: &Connection, filter: &str, args: impl Params, order: &str) -> Result<Value> {
    Ok(Value::Array(rows(
        db,
        &format!("SELECT data FROM track_rows WHERE {filter} ORDER BY {order}"),
        args,
    )?))
}

impl Library {
    /// A snapshot belongs to the queue, independent of the editable preset.
    /// Identical recipes share a row, even across restarts.
    pub(crate) fn remember_ambient(&self, preset: &Preset) -> Result<i64> {
        let json = serde_json::to_string(preset)?;
        let db = self.db();
        db.execute(
            "INSERT INTO ambient_snapshots(preset) VALUES (?) ON CONFLICT DO NOTHING",
            [&json],
        )?;
        let row: i64 = db.query_row(
            "SELECT id FROM ambient_snapshots WHERE preset=?",
            [json],
            |r| r.get(0),
        )?;
        Ok(SNAPSHOT_BASE - row)
    }

    pub(crate) fn ambient_preset(&self, id: i64) -> Result<Preset> {
        if let Some(mix) = Mix::from_local_id(id) {
            let name = Mix::presets()
                .into_iter()
                .find(|(_, sound)| *sound == mix)
                .map_or("Ambient mix", |(name, _)| name);
            return Ok(Preset {
                name: name.into(),
                mix,
            });
        }
        if !is_local(id) {
            return Err("Invalid ambient track.".into());
        }
        let json: String = self.db().query_row(
            "SELECT preset FROM ambient_snapshots WHERE id=?",
            [SNAPSHOT_BASE - id],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str::<Preset>(&json)?.checked()?)
    }

    fn chapters(&self, id: i64) -> Result<Value> {
        let (start, duration): (i64, i64) = self.db().query_row(
            "SELECT start,metadata->>'$.durationMs' FROM tracks WHERE id=?",
            [key(id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(json!(tonearm_library::chapters::read(
            self.open_file(id)?,
            start,
            duration
        )))
    }

    pub(crate) fn get(&self, path: &str) -> Result<Value> {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        if let Some(id) = path
            .strip_prefix("tracks/")
            .and_then(|s| s.parse().ok())
            .filter(|id| is_local(*id))
        {
            return Ok(crate::ambient::metadata(id, self.ambient_preset(id)?)?);
        }
        let q: Query = url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let db = self.db();
        let parts: Vec<_> = path.split('/').collect();
        match parts.as_slice() {
            ["albums", s, "materials"] => {
                let id: i64 = s.parse()?;
                let items: Vec<_> = super::materials::collect(&db, key(id)?)?
                    .into_iter()
                    .map(|f| f.item)
                    .collect();
                Ok(json!({"albumId":id,"items":items,"archiveStatus":"local","releaseId":null}))
            }
            ["people", person] if tonearm_library::materials::valid_key(person) => {
                super::materials::person(
                    &db,
                    person,
                    number(&q, "offset", 0)?.max(0),
                    number(&q, "limit", 100)?.clamp(1, 500),
                )
            }
            ["albums" | "artists"] => page(&db, path, &q),
            ["albums", s] => {
                let id = key(s.parse()?)?;
                let mut album = one(&db, "album_rows", id)?;
                album["tracks"] = tracks(&db, "album=?", [id], ORDER)?;
                Ok(album)
            }
            ["artists", s] => {
                let id = key(s.parse()?)?;
                let mut artist = one(&db, "artist_rows", id)?;
                artist["albums"] = json!(rows(
                    &db,
                    "SELECT data FROM album_rows WHERE artist=? ORDER BY year,title COLLATE NOCASE,id",
                    [id]
                )?);
                Ok(artist)
            }
            ["artists", s, "tracks"] => {
                let id = key(s.parse()?)?;
                one(&db, "artist_rows", id)?;
                tracks(
                    &db,
                    "album_artist=?1",
                    [id],
                    &format!("data->>'$.year',data->>'$.album.name' COLLATE NOCASE,album,{ORDER}"),
                )
            }
            ["tracks", "random"] => Ok(json!(rows(
                &db,
                "SELECT data FROM track_rows WHERE id IN (SELECT id FROM tracks ORDER BY random() LIMIT ?) ORDER BY random()",
                [number(&q, "limit", 200)?.clamp(1, 500)]
            )?)),
            ["tracks", s] => one(&db, "track_rows", key(s.parse()?)?),
            ["tracks", s, "chapters"] => {
                drop(db);
                self.chapters(s.parse()?)
            }
            ["tracks", s, "analysis"] => analysis(&db, key(s.parse()?)?),
            ["tracks", s, "lyrics"] => {
                let (text, source): (String, String) = db.query_row(
                    "SELECT lyrics,lyrics_source FROM tracks WHERE id=? AND lyrics IS NOT NULL",
                    [key(s.parse()?)?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let lines = tonearm_library::lyrics::parse(&text);
                if lines.is_empty() {
                    return Err("No lyrics for this track.".into());
                }
                Ok(
                    json!({"source":source,"synced":lines.iter().any(|(t,_)|t.is_some()),"lines":lines.into_iter().map(|(time,text)|json!({"timeMs":time,"text":text})).collect::<Vec<_>>()}),
                )
            }
            ["tracks", s, "folder"] => {
                let (root,dir,name):(i64,String,String)=db.query_row("SELECT f.root,f.dir,r.name FROM tracks t JOIN files f ON f.id=t.file JOIN roots r ON r.id=f.root WHERE t.id=?",
                    [key(s.parse()?)?],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
                Ok(folder_ref(root, &dir, &name))
            }
            ["search"] => search(&db, &q),
            ["library", "folders"] => folders(&db, &q, false),
            ["library", "folders", "tracks"] => folders(&db, &q, true),
            _ => Err("Unknown device library path.".into()),
        }
    }
}

/// A details view never schedules work on the phone.
fn analysis(db: &Connection, id: i64) -> Result<Value> {
    let (cache, lufs, peak): (Option<String>, Option<f64>, Option<f64>) = db.query_row(
        "SELECT f.result,x.lufs,x.peak_db FROM device_levels x
         LEFT JOIN device_fades f ON f.generation=x.generation WHERE x.track_id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let fade = cache.and_then(|s| serde_json::from_str(&s).ok());
    let mut view = crate::sound::analysis_view(fade.as_ref(), lufs, peak);
    let summary: Option<String> = db.query_row(
        "SELECT profile FROM discovery_audio WHERE track_id=?",
        [id],
        |r| r.get(0),
    )?;
    view["profile"] = summary
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok(view)
}

fn page(db: &Connection, path: &str, q: &Query) -> Result<Value> {
    let offset = number(q, "offset", 0)?.max(0);
    let limit = number(q, "limit", 100)?.clamp(1, 500);
    let (table, filter, order) = if path == "artists" {
        (
            "artist_rows",
            "data->>'$.albumCount'>0",
            "name COLLATE NOCASE,id",
        )
    } else {
        let order = match q.get("sort").map_or("title", String::as_str) {
            "title" => "title COLLATE NOCASE,artist_name COLLATE NOCASE,id",
            "artist" => "artist_name COLLATE NOCASE,year,title COLLATE NOCASE,id",
            "year" => "year DESC,artist_name COLLATE NOCASE,title COLLATE NOCASE,id",
            "added" => "added DESC,id DESC",
            _ => return Err("Unknown album order.".into()),
        };
        ("album_rows", "(?3 IS NULL OR artist=?3)", order)
    };
    let artist = q
        .get("artistId")
        .or_else(|| q.get("artist_id"))
        .map(|a| key(a.parse()?))
        .transpose()?;
    let (total, items): (i64, Vec<_>) = if path == "artists" {
        (
            db.query_row(
                &format!("SELECT count(*) FROM {table} WHERE {filter}"),
                [],
                |r| r.get(0),
            )?,
            rows(
                db,
                &format!(
                    "SELECT data FROM {table} WHERE {filter} ORDER BY {order} LIMIT ?1 OFFSET ?2"
                ),
                params![limit, offset],
            )?,
        )
    } else {
        (
            db.query_row(
                "SELECT count(*) FROM album_rows WHERE (?1 IS NULL OR artist=?1)",
                [artist],
                |r| r.get(0),
            )?,
            rows(
                db,
                &format!(
                    "SELECT data FROM {table} WHERE {filter} ORDER BY {order} LIMIT ?1 OFFSET ?2"
                ),
                params![limit, offset, artist],
            )?,
        )
    };
    Ok(json!({"items":items,"total":total,"offset":offset,"limit":limit}))
}

fn search(db: &Connection, q: &Query) -> Result<Value> {
    let text = q.get("q").map_or("", String::as_str).trim();
    if text.is_empty() {
        return Ok(json!({"albums":[],"artists":[],"tracks":[]}));
    }
    let limit = number(q, "limit", 20)?.clamp(1, 100);
    let words: Vec<_> = text
        .split_whitespace()
        .map(|s| {
            s.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        })
        .collect();
    let pattern = format!("%{}%", words.join("%"));
    let find = |table: &str, field: &str| {
        rows(
            db,
            &format!(
                "SELECT data FROM {table} WHERE {field} LIKE ? ESCAPE '\\' ORDER BY id LIMIT ?"
            ),
            params![pattern, limit],
        )
    };
    Ok(
        json!({"albums":find("album_rows","(title || ' ' || artist_name)")?,
        "artists":find("artist_rows","name")?,"tracks":find("track_rows","(title || ' ' || (data->>'$.artist.name') || ' ' || (data->>'$.album.name'))")?}),
    )
}

fn folder_ref(root: i64, path: &str, root_name: &str) -> Value {
    json!({"rootId":-root,"path":path,"name":if path.is_empty(){root_name}else{path.rsplit('/').next().unwrap_or(path)}})
}
fn folder(root: i64, path: &str, name: &str, count: i64, cover: Option<i64>) -> Value {
    let mut f = folder_ref(root, path, name);
    f["trackCount"] = json!(count);
    f["artworkId"] = json!(cover.map(|n| -n));
    f
}
fn folders(db: &Connection, q: &Query, recursive: bool) -> Result<Value> {
    let Some(s) = q.get("root") else {
        if recursive {
            return Err("Choose a device folder.".into());
        }
        let folders=db.prepare("SELECT r.id,r.name,count(t.id),min(a.cover) FROM roots r LEFT JOIN files f ON f.root=r.id LEFT JOIN tracks t ON t.file=f.id LEFT JOIN albums a ON a.id=t.album GROUP BY r.id ORDER BY r.name COLLATE NOCASE,r.id")?
            .query_map([],|r|Ok(folder(r.get(0)?,"",&r.get::<_,String>(1)?,r.get(2)?,r.get(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        return Ok(json!({"folder":null,"parents":[],"folders":folders,"tracks":[]}));
    };
    let root = key(s.parse()?)?;
    let name: String = db.query_row("SELECT name FROM roots WHERE id=?", [root], |r| r.get(0))?;
    let parts: Vec<_> = q
        .get("path")
        .map_or("", String::as_str)
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.contains(&"..") {
        return Err("Folder path is outside the chosen folder.".into());
    }
    let rel = parts.join("/");
    // Separate the folder itself from descendants so 'A' never matches 'AB'.
    let prefix = if rel.is_empty() {
        String::new()
    } else {
        format!("{rel}/")
    };
    let subtree = "root=?1 AND (dir=?2 OR substr(dir,1,length(?3))=?3)";
    if recursive {
        return tracks(
            db,
            subtree,
            params![root, rel, prefix, number(q, "offset", 0)?.max(0)],
            &format!("dir,data->>'$.album.name' COLLATE NOCASE,album,{ORDER} LIMIT 5000 OFFSET ?4"),
        );
    }
    let mut counts = BTreeMap::<String, (i64, Option<i64>)>::new();
    let mut total = 0;
    let mut art = None;
    let mut stmt=db.prepare("SELECT f.dir,count(*),min(a.cover) FROM files f JOIN tracks t ON t.file=f.id JOIN albums a ON a.id=t.album WHERE f.root=?1 AND (f.dir=?2 OR substr(f.dir,1,length(?3))=?3) GROUP BY f.dir ORDER BY f.dir")?;
    for row in stmt.query_map(params![root, rel, prefix], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<i64>>(2)?,
        ))
    })? {
        let (dir, count, cover) = row?;
        total += count;
        art = art.or(cover);
        if dir != rel
            && let Some(child) = dir.strip_prefix(&prefix).and_then(|d| d.split('/').next())
        {
            let item = counts.entry(child.to_owned()).or_default();
            item.0 += count;
            item.1 = item.1.or(cover);
        }
    }
    if total == 0 && !rel.is_empty() {
        return Err("Folder is no longer in the device library.".into());
    }
    let mut children: Vec<_> = counts
        .into_iter()
        .map(|(n, (c, a))| folder(root, &format!("{prefix}{n}"), &name, c, a))
        .collect();
    children.sort_by_cached_key(|f| f["name"].as_str().unwrap_or_default().to_lowercase());
    let parents: Vec<_> = (0..parts.len())
        .map(|i| folder_ref(root, &parts[..i].join("/"), &name))
        .collect();
    Ok(
        json!({"folder":folder(root,&rel,&name,total,art),"parents":parents,"folders":children,
        "tracks":tracks(db,"root=? AND dir=?",params![root,rel],&format!("data->>'$.album.name' COLLATE NOCASE,album,{ORDER}"))?}),
    )
}
